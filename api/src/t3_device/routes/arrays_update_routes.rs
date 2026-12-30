// Arrays Update API Routes
// Provides RESTful endpoints for updating array point data using UPDATE_WEBVIEW_LIST action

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
use crate::entity::t3_device::{array_points, devices};
use crate::t3_device::ffi_sync_service::WebViewMessageType;
use sea_orm::sea_query::Expr;
use sea_orm::*;

// Entry type constants matching C++ defines
// ENUM_ARRAY = 11 (from ud_str.h line 22)
const BAC_ARRAY: i32 = 11;

/// Request payload for updating full array record
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateArrayFullRequest {
    pub label: Option<String>,
    pub array_size: Option<i32>,
}

/// Standard API response structure
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse {
    pub success: bool,
    pub message: String,
    pub data: Option<Value>,
}

/// Creates and returns the array update API routes
pub fn create_arrays_update_routes() -> Router<T3AppState> {
    Router::new()
        .route("/arrays/:serial/:index", axum::routing::put(update_array_full))
}

/// Update full array record using UPDATE_WEBVIEW_LIST action (Action 16)
/// PUT /api/t3-device/arrays/:serial/:index
pub async fn update_array_full(
    State(state): State<T3AppState>,
    Path((serial, index_str)): Path<(i32, String)>,
    Json(payload): Json<UpdateArrayFullRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let index = index_str.parse::<i32>().unwrap_or(0);
    info!("UPDATE_WEBVIEW_LIST: Updating full array record - Serial: {}, Index: {}", serial, index);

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

    // Collect updated field names and build the request - only the fields that were
    // sent are included, so an inline edit of one column leaves the rest of the record alone.
    let mut updated_fields = Vec::new();
    // C++ expects field names matching Str_array_point structure
    let mut input_json = json!({
        "action": WebViewMessageType::UPDATE_WEBVIEW_LIST as i32,
        "panelId": panel_id,
        "serialNumber": serial,
        "entryType": BAC_ARRAY,  // 11 = ARRAY
        "entryIndex": index,
    });
    if let Some(v) = &payload.label {
        updated_fields.push("label");
        input_json["label"] = json!(v);
    }
    if let Some(v) = payload.array_size {
        updated_fields.push("arraySize");
        input_json["array_size"] = json!(v);
    }

    // Call FFI function
    match call_update_ffi(WebViewMessageType::UPDATE_WEBVIEW_LIST as i32, input_json).await {
        Ok(_response) => {
            info!("Full array record updated successfully");

            // Now save to database
            match save_array_to_db(&db_connection, serial, index, &payload).await {
                Ok(_) => {
                    info!("Array record saved to database");
                }
                Err(e) => {
                    error!("Failed to save to database (device updated successfully): {}", e);
                }
            }

            Ok(Json(json!({
                "success": true,
                "message": "Array point updated successfully",
                "data": {
                    "serialNumber": serial,
                    "arrayIndex": index,
                    "updatedFields": updated_fields,
                    "timestamp": chrono::Utc::now().to_rfc3339()
                }
            })))
        }
        Err(e) => {
            error!("Failed to update array: {}", e);

            // Provide helpful message if C++ hasn't implemented this action yet
            if e.contains("not implemented") || e.contains("empty response") {
                return Err((
                    StatusCode::NOT_IMPLEMENTED,
                    "UPDATE_WEBVIEW_LIST (Action 16) for arrays is not yet implemented in C++. Please implement BacnetWebView_HandleWebViewMsg case 16 in T3000.exe".to_string(),
                ));
            }

            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to update array: {}", e),
            ))
        }
    }
}

/// Save updated array to database (upsert by SerialNumber + Array_Index).
async fn save_array_to_db(
    db: &DatabaseConnection,
    serial: i32,
    index: i32,
    payload: &UpdateArrayFullRequest,
) -> Result<(), String> {
    let existing = array_points::Entity::find()
        .filter(array_points::Column::SerialNumber.eq(serial))
        .filter(array_points::Column::ArrayIndex.eq(index.to_string()))
        .one(db)
        .await
        .map_err(|e| format!("Database query error: {}", e))?;

    if existing.is_some() {
        // SerialNumber alone is the entity's declared primary key, so ActiveModel::update
        // would rewrite every ARRAYS row of the device; scope the update to this index.
        let mut update = array_points::Entity::update_many()
            .filter(array_points::Column::SerialNumber.eq(serial))
            .filter(array_points::Column::ArrayIndex.eq(index.to_string()));
        if let Some(val) = &payload.label {
            update = update.col_expr(array_points::Column::Label, Expr::value(val.clone()));
        }
        if let Some(val) = payload.array_size {
            update = update.col_expr(array_points::Column::ArraySize, Expr::value(val));
        }
        update
            .exec(db)
            .await
            .map_err(|e| format!("Failed to update array in database: {}", e))?;
    } else {
        let new_array = array_points::ActiveModel {
            serial_number: Set(serial),
            array_id: Set(Some(format!("AR{}", index + 1))),
            array_index: Set(Some(index.to_string())),
            panel: Set(None),
            label: Set(payload.label.clone()),
            array_size: Set(payload.array_size),
            status: Set(None),
        };
        new_array
            .insert(db)
            .await
            .map_err(|e| format!("Failed to insert array in database: {}", e))?;
    }

    Ok(())
}

/// Call FFI function for update operations
async fn call_update_ffi(action: i32, input_json: Value) -> Result<String, String> {
    use crate::t3_device::ffi_sync_service::load_t3000_function;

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
        use crate::t3_device::ffi_sync_service::BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN;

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

                        // Check if response is empty or minimal (C++ not implemented)
                        if response.is_empty() || response == "{}" {
                            return Err("Action not implemented in C++ - empty response".to_string());
                        }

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
