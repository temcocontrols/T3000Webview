// Output Update API Routes
// Provides RESTful endpoints for updating output point data using UPDATE_WEBVIEW_LIST action

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{error, info};

use crate::app_state::T3AppState;
use crate::entity::t3_device::{devices, output_points};
use crate::t3_device::t3_ffi_sync_service::WebViewMessageType;
use crate::t3_device::write_guard;
use sea_orm::*;

// Entry type constants matching C++ defines
const BAC_OUT: i32 = 0;

/// Request payload for updating a single output field
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOutputFieldRequest {
    pub value: serde_json::Value,
}

/// Request payload for updating full output record
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOutputFullRequest {
    pub full_label: Option<String>,
    pub label: Option<String>,
    /// Explicit "clear it" for `label`; without it an empty label never
    /// overwrites a stored one (see `write_guard`).
    #[serde(default)]
    pub clear_label: Option<bool>,
    /// Explicit "clear it" for `full_label`.
    #[serde(default)]
    pub clear_full_label: Option<bool>,
    pub value: Option<f32>,
    pub range: Option<i32>,
    pub auto_manual: Option<i32>,
    pub control: Option<i32>,
    pub digital_analog: Option<i32>,
    pub decom: Option<i32>,
    pub low_voltage: Option<f32>,
    pub high_voltage: Option<f32>,
    pub calibration_sign: Option<i32>,
    pub calibration_h: Option<i32>,
    pub calibration_l: Option<i32>,
}

/// Standard API response structure
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse {
    pub success: bool,
    pub message: String,
    pub data: Option<Value>,
}

/// Creates and returns the output update API routes
pub fn create_output_update_routes() -> Router<T3AppState> {
    Router::new()
        .route("/outputs/:serial/:index/db", axum::routing::put(update_output_database_only))
        .route("/outputs/:serial/:index", axum::routing::put(update_output_full))
}

/// Update output in database only (NO FFI call to device)
/// PUT /api/t3_device/outputs/:serial/:index/db
/// Used for direct database updates without modifying the physical device
pub async fn update_output_database_only(
    State(state): State<T3AppState>,
    Path((serial, index_str)): Path<(i32, String)>,
    Json(payload): Json<UpdateOutputFullRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let index = index_str.parse::<i32>().unwrap_or(0);
    info!("DATABASE_ONLY: Updating output in database - Serial: {}, Index: {}", serial, index);

    // Get database connection from state
    let db_connection = if let Some(conn) = &state.t3_device_conn {
        conn.lock().await.clone()
    } else {
        match crate::db_connection::establish_t3_device_connection().await {
            Ok(conn) => conn,
            Err(e) => {
                error!("T3000 local device database unavailable: {}", e);
                return Err((StatusCode::SERVICE_UNAVAILABLE, "T3000 device database unavailable".to_string()));
            }
        }
    };

    // Save directly to database without FFI call
    match save_output_to_db(&db_connection, serial, index, &payload).await {
        Ok(_) => {
            info!("Database-only update completed - serial: {}, index: {}", serial, index);

            Ok(Json(json!({
                "success": true,
                "message": "Output updated in database only (device not modified)",
                "data": {
                    "serialNumber": serial,
                    "outputIndex": index,
                    "timestamp": chrono::Utc::now().to_rfc3339()
                }
            })))
        }
        Err(e) => {
            error!("Database-only update failed: {}", e);
            Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to update database: {}", e)))
        }
    }
}

/// Update full output record using UPDATE_WEBVIEW_LIST action (Action 16)
/// PUT /api/t3-device/outputs/:serial/:index (via parent router)
pub async fn update_output_full(
    State(state): State<T3AppState>,
    Path((serial, index_str)): Path<(i32, String)>,
    Json(payload): Json<UpdateOutputFullRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let index = index_str.parse::<i32>().unwrap_or(0);
    info!("UPDATE_WEBVIEW_LIST: Updating full output record - Serial: {}, Index: {}", serial, index);

    // Get database connection from state
    let db_connection = if let Some(conn) = &state.t3_device_conn {
        conn.lock().await.clone()
    } else {
        match crate::db_connection::establish_t3_device_connection().await {
            Ok(conn) => conn,
            Err(e) => {
                error!("T3000 local device database unavailable: {}", e);
                return Err((StatusCode::SERVICE_UNAVAILABLE, "T3000 device database unavailable".to_string()));
            }
        }
    };

    // Find panel_id from devices table
    let panel_id = match devices::Entity::find()
        .filter(devices::Column::SerialNumber.eq(serial))
        .one(&db_connection)
        .await
    {
        Ok(Some(device)) => device.panel_id.unwrap_or(0),
        Ok(None) => {
            error!("Device not found for serial: {}", serial);
            return Err((StatusCode::NOT_FOUND, format!("Device with serial {} not found", serial)));
        }
        Err(e) => {
            error!("Database error querying device: {:?}", e);
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Database error: {}", e)));
        }
    };

    // Read current output record from database to get existing values
    let current_output = match output_points::Entity::find()
        .filter(output_points::Column::SerialNumber.eq(serial))
        .filter(output_points::Column::OutputIndex.eq(index))
        .one(&db_connection)
        .await
    {
        Ok(Some(output)) => output,
        Ok(None) => {
            error!("Output record not found - serial: {}, index: {}", serial, index);
            return Err((StatusCode::NOT_FOUND, format!("Output {} not found for serial {}", index, serial)));
        }
        Err(e) => {
            error!("Database error reading output: {:?}", e);
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Database error: {}", e)));
        }
    };

    // Collect updated field names before moving payload
    let mut updated_fields = Vec::new();
    if payload.full_label.is_some() {
        updated_fields.push("fullLabel");
    }
    if payload.label.is_some() {
        updated_fields.push("label");
    }
    if payload.value.is_some() {
        updated_fields.push("value");
    }
    if payload.range.is_some() {
        updated_fields.push("range");
    }
    if payload.auto_manual.is_some() {
        updated_fields.push("autoManual");
    }
    if payload.control.is_some() {
        updated_fields.push("control");
    }

    // Clone payload fields before they're moved in json! macro
    // Clone payload fields before they're moved in json! macro
    // An empty field in a full-record save must never blank a stored value.
    let (resolved_label, label_kept) = write_guard::resolve_text_field(
        payload.label.clone(),
        current_output.label.clone(),
        payload.clear_label.unwrap_or(false),
    );
    let (resolved_full_label, full_label_kept) = write_guard::resolve_text_field(
        payload.full_label.clone(),
        current_output.full_label.clone(),
        payload.clear_full_label.unwrap_or(false),
    );
    if label_kept || full_label_kept {
        info!("Output {}/{}: stored label kept - request sent an empty value", serial, index);
    }
    let full_label_clone = resolved_full_label;
    let label_clone = resolved_label;

    // Prepare input JSON for UPDATE_WEBVIEW_LIST action
    // Note: C++ expects ALL fields, so we merge payload with current database values
    let input_json = json!({
        "action": WebViewMessageType::UPDATE_WEBVIEW_LIST as i32,
        "panelId": panel_id,
        "serialNumber": serial,
        "entryType": BAC_OUT,  // 0 = OUTPUT
        "entryIndex": index,
        "control": payload.control.unwrap_or(0),  // control not stored in database
        "value": payload.value.unwrap_or_else(|| current_output.f_value.and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0)),
        "description": full_label_clone.unwrap_or_else(|| current_output.full_label.unwrap_or_default()),
        "label": label_clone.unwrap_or_else(|| current_output.label.unwrap_or_default()),
        "range": payload.range.unwrap_or_else(|| current_output.range_field.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0)),
        "auto_manual": payload.auto_manual.unwrap_or_else(|| current_output.auto_manual.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0)),
        "digital_analog": payload.digital_analog.unwrap_or_else(|| current_output.digital_analog.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0)),
        "decom": payload.decom.unwrap_or(0),
        "low_voltage": payload.low_voltage.unwrap_or(0.0),  // not stored in database
        "high_voltage": payload.high_voltage.unwrap_or(0.0),  // not stored in database
    });

    // Call FFI function
    let updated_fields_clone = updated_fields.clone();
    let kept_fields_clone = vec![
        if label_kept { "label" } else { "" },
        if full_label_kept { "fullLabel" } else { "" },
    ]
    .into_iter()
    .filter(|f| !f.is_empty())
    .collect::<Vec<&str>>();
    match call_update_ffi(WebViewMessageType::UPDATE_WEBVIEW_LIST as i32, input_json).await {
        Ok(_response) => {
            info!("Full output record updated in device");

            // Now save to database
            match save_output_to_db(&db_connection, serial, index, &payload).await {
                Ok(_) => {
                    info!("Output record saved to database");
                }
                Err(e) => {
                    error!("Failed to save to database (device updated successfully): {}", e);
                }
            }

            Ok(Json(json!({
                "success": true,
                "message": "Output point updated successfully",
                "data": {
                    "serialNumber": serial,
                    "outputIndex": index,
                    "updatedFields": updated_fields_clone,
                    // Fields whose incoming value was empty and whose stored value
                    // was therefore preserved (see `write_guard`).
                    "keptFields": kept_fields_clone,
                    "timestamp": chrono::Utc::now().to_rfc3339()
                }
            })))
        }
        Err(e) => {
            error!("Failed to update full output record: {}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to update output record: {}", e),
            ))
        }
    }
}

/// Save updated output to database
async fn save_output_to_db(
    db: &DatabaseConnection,
    serial: i32,
    index: i32,
    payload: &UpdateOutputFullRequest,
) -> Result<(), String> {
    // Find existing output record
    let existing_output = output_points::Entity::find()
        .filter(output_points::Column::SerialNumber.eq(serial))
        .filter(output_points::Column::OutputIndex.eq(index))
        .one(db)
        .await
        .map_err(|e| format!("Database query error: {}", e))?;

    if let Some(output_model) = existing_output {
        // Same rule as the device payload: an empty value never clears a stored one.
        let (label, _) = write_guard::resolve_text_field(
            payload.full_label.clone(),
            output_model.full_label.clone(),
            payload.clear_full_label.unwrap_or(false),
        );
        let (short_label, _) = write_guard::resolve_text_field(
            payload.label.clone(),
            output_model.label.clone(),
            payload.clear_label.unwrap_or(false),
        );
        // Update existing record
        let mut active_model: output_points::ActiveModel = output_model.into();

        if let Some(val) = label {
            active_model.full_label = Set(Some(val));
        }
        if let Some(val) = short_label {
            active_model.label = Set(Some(val));
        }
        if let Some(val) = payload.value {
            active_model.f_value = Set(Some(val.to_string()));
        }
        if let Some(val) = payload.range {
            active_model.range_field = Set(Some(val.to_string()));
        }
        if let Some(val) = payload.auto_manual {
            active_model.auto_manual = Set(Some(val.to_string()));
        }
        // Note: control, decom are sent to C++ but not stored in DB
        if let Some(val) = payload.digital_analog {
            active_model.digital_analog = Set(Some(val.to_string()));
        }
        if let Some(val) = payload.calibration_sign {
            active_model.calibration_sign = Set(Some(val.to_string()));
        }
        if let Some(val) = payload.calibration_h {
            active_model.calibration_h = Set(Some(val.to_string()));
        }
        if let Some(val) = payload.calibration_l {
            active_model.calibration_l = Set(Some(val.to_string()));
        }
        if let Some(val) = payload.control {
            active_model.control = Set(Some(val.to_string()));
        }
        // Note: low_voltage, high_voltage not stored in DB - sent to C++ only
        // Update legacy Calibration column with combined display value
        if payload.calibration_h.is_some() || payload.calibration_l.is_some() {
            let cal_h = payload.calibration_h.unwrap_or(0);
            let cal_l = payload.calibration_l.unwrap_or(0);
            let cal_combined = (cal_h << 8) | cal_l;
            let cal_display = cal_combined as f64 / 10.0;
            active_model.calibration = Set(Some(format!("{:.1}", cal_display)));
        }

        // Save to database using update_many with explicit filters
        // This ensures we update WHERE SerialNumber = ? AND OutputIndex = ?
        output_points::Entity::update_many()
            .filter(output_points::Column::SerialNumber.eq(serial))
            .filter(output_points::Column::OutputIndex.eq(index.to_string()))
            .set(active_model)
            .exec(db)
            .await
            .map_err(|e| format!("Failed to update output in database: {}", e))?;

        Ok(())
    } else {
        Err(format!("Output record not found: serial={}, index={}", serial, index))
    }
}

/// Helper function to call C++ FFI for update operations
async fn call_update_ffi(action: i32, input_json: Value) -> Result<String, String> {
    use crate::t3_device::t3_ffi_sync_service::load_t3000_function;

    let input_str = input_json.to_string();
    info!("Sending to C++ (Action {}): {}", action, input_str);

    // Ensure T3000 functions are loaded
    tokio::task::spawn_blocking(|| {
        unsafe {
            if !load_t3000_function() {
                return Err("T3000 functions not loaded".to_string());
            }
        }
        Ok(())
    }).await
    .map_err(|e| format!("Failed to check T3000 functions: {}", e))??;

    // Run FFI call in blocking task
    tokio::task::spawn_blocking(move || {
        use crate::t3_device::t3_ffi_sync_service::BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN;

        const BUFFER_SIZE: usize = 1048576; // 1MB buffer
        let mut buffer: Vec<u8> = vec![0; BUFFER_SIZE];

        // Write input JSON to buffer
        let input_bytes = input_str.as_bytes();
        if input_bytes.len() >= BUFFER_SIZE {
            return Err("Input JSON too large for buffer".to_string());
        }

        buffer[..input_bytes.len()].copy_from_slice(input_bytes);
        buffer[input_bytes.len()] = 0; // Null terminator

        unsafe {
            if let Some(func) = BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN {
                let result = func(
                    action,
                    buffer.as_mut_ptr() as *mut std::os::raw::c_char,
                    buffer.len() as i32,
                );

                match result {
                    0 => {
                        // Success - read response from buffer
                        let null_pos = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
                        let response = String::from_utf8_lossy(&buffer[..null_pos]).to_string();
                        info!("C++ Response (Action {}): {}", action, response);
                        Ok(response)
                    }
                    -2 => Err("MFC application not initialized".to_string()),
                    code => Err(format!("FFI call failed with code: {}", code)),
                }
            } else {
                Err("BacnetWebView_HandleWebViewMsg function not loaded".to_string())
            }
        }
    })
    .await
    .map_err(|e| format!("Task spawn error: {}", e))?
}
