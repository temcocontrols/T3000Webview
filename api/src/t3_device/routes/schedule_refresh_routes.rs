// Schedule Refresh API Routes
// Provides RESTful endpoints for refreshing schedule data using GET_WEBVIEW_LIST action

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{ debug, error, warn };

use crate::app_state::T3AppState;
use crate::entity::t3_device::schedules;
use crate::t3_device::action17_refresh_helper::{lookup_action17_target, normalise_action17_response};
use crate::t3_device::ffi_sync_service::WebViewMessageType;
use sea_orm::*;

// Entry type constants matching C++ defines
const BAC_SCH: i32 = 4;  // BAC_SCH = 4 per global_define.h

/// Request payload for refreshing a single schedule (index is optional)
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshScheduleRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i32>,
}

/// Response structure for refresh operations
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshResponse {
    pub success: bool,
    pub message: String,
    pub items: Vec<Value>,
    pub count: i32,
    pub timestamp: String,
}

/// Request payload for saving refreshed data
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRefreshedDataRequest {
    pub items: Vec<Value>,
}

/// Response structure for save operations
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveResponse {
    pub success: bool,
    pub message: String,
    pub saved_count: i32,
    pub timestamp: String,
}

/// Creates and returns the schedule refresh API routes
pub fn create_schedule_refresh_routes() -> Router<T3AppState> {
    Router::new()
        .route("/schedules/:serial/refresh", axum::routing::post(refresh_schedules))
        .route("/schedules/:serial/save-refreshed", axum::routing::post(save_refreshed_schedules))
}

/// Refresh schedule(s) from device using GET_WEBVIEW_LIST action (Action 17)
/// POST /api/t3-device/schedules/:serial/refresh
/// Body: { "index": 5 } for single item, or {} for all items
/// Returns the raw data from device without saving to database
pub async fn refresh_schedules(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<RefreshScheduleRequest>,
) -> Result<Json<RefreshResponse>, (StatusCode, String)> {
    match payload.index {
        Some(idx) => {
            debug!("GET_WEBVIEW_LIST: Refreshing single schedule - Serial: {}, Index: {}", serial, idx);
        }
        None => {
            debug!("GET_WEBVIEW_LIST: Refreshing all schedules - Serial: {}", serial);
        }
    }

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

    let (panel_id, object_instance) = lookup_action17_target(&db_connection, serial).await?;

    // Prepare refresh JSON for GET_WEBVIEW_LIST action
    let mut refresh_json = json!({
        "action": WebViewMessageType::GET_WEBVIEW_LIST as i32,
        "panelId": panel_id,
        "serialNumber": serial,
        "objectinstance": object_instance,
        "entryType": BAC_SCH,  // 4 = SCHEDULE
    });

    // Add entryIndex only if specified (omit for refresh all)
    if let Some(idx) = payload.index {
        refresh_json["entryIndex"] = json!(idx);
    }

    // Call FFI function
    match call_refresh_ffi(WebViewMessageType::GET_WEBVIEW_LIST as i32, refresh_json).await {
        Ok(response) => {
            // Parse C++ response
            let response_json: Value = match serde_json::from_str(&response) {
                Ok(json) => normalise_action17_response(json),
                Err(e) => {
                    error!("Failed to parse C++ response: {}", e);
                    return Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Invalid response from device: {}", e),
                    ));
                }
            };

            // Check if C++ returned success
            let success = response_json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
            if !success {
                let error_msg = response_json.get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown error from device");

                // Check if this is an "empty response" indicating unimplemented action
                let debug_msg = response_json.get("debug")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");

                if debug_msg.contains("empty response") || error_msg.contains("not implemented") {
                    warn!("Action 17 not implemented in C++: {}", debug_msg);
                    return Err((
                        StatusCode::NOT_IMPLEMENTED,
                        "GET_WEBVIEW_LIST (Action 17) is not yet implemented in C++. Please add case 17 to BacnetWebView_HandleWebViewMsg in T3000.exe".to_string(),
                    ));
                }

                error!("Device refresh failed: {}", error_msg);
                debug!("C++ response (truncated): {}", crate::t3_socket::server::truncate_for_log(&serde_json::to_string(&response_json).unwrap_or_default(), 512));
                return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("{} (Full response: {})", error_msg, response)));
            }

            // Extract items array from response
            let items = response_json.get("items")
                .and_then(|v| v.as_array()).cloned()
                .unwrap_or_default();

            let count = items.len() as i32;

            debug!("Refreshed {} schedule(s) from device", count);
            Ok(Json(RefreshResponse {
                success: true,
                message: format!("Refreshed {} schedule(s) from device", count),
                items,
                count,
                timestamp: chrono::Utc::now().to_rfc3339(),
            }))
        }
        Err(e) => {
            error!("Failed to refresh schedules: {}", e);

            // Provide helpful message if C++ hasn't implemented this action yet
            if e.contains("not implemented") || e.contains("empty response") {
                return Err((
                    StatusCode::NOT_IMPLEMENTED,
                    "GET_WEBVIEW_LIST (Action 17) is not yet implemented in C++. Please implement BacnetWebView_HandleWebViewMsg case 17 in T3000.exe".to_string(),
                ));
            }

            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to refresh schedules: {}", e),
            ))
        }
    }
}

/// Save refreshed schedules to database
/// POST /api/t3-device/schedules/:serial/save-refreshed
/// Body: { "items": [...] } - array of schedule data from refresh response
pub async fn save_refreshed_schedules(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<SaveRefreshedDataRequest>,
) -> Result<Json<SaveResponse>, (StatusCode, String)> {
    debug!("Saving {} refreshed schedule(s) to database - Serial: {}", payload.items.len(), serial);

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

    // Save items to database
    let saved_count = match save_schedules_to_db(&db_connection, serial, &payload.items).await {
        Ok(count) => count,
        Err(e) => {
            error!("Failed to save schedules to database: {}", e);
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to save to database: {}", e),
            ));
        }
    };

    debug!("Saved {} schedule(s) to database", saved_count);
    Ok(Json(SaveResponse {
        success: true,
        message: format!("Saved {} schedule(s) to database", saved_count),
        saved_count,
        timestamp: chrono::Utc::now().to_rfc3339(),
    }))
}

/// Save refreshed schedules to database
async fn save_schedules_to_db(
    db: &DatabaseConnection,
    serial: i32,
    items: &[Value],
) -> Result<i32, String> {
    let mut saved_count = 0;

    for item in items {
        // Schedule id: the Action-17 payload carries `id` ("SCH1") + `index` (0-based).
        // Older callers send a numeric `scheduleId` / `scheduleIndex`.
        let schedule_id = item.get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| item.get("Schedule_ID").or_else(|| item.get("scheduleId")).and_then(|v| v.as_str()).map(|s| s.to_string()))
            .or_else(|| {
                item.get("index")
                    .or_else(|| item.get("scheduleIndex"))
                    .or_else(|| item.get("schedule_index"))
                    .and_then(|v| v.as_i64())
                    .map(|v| format!("SCH{}", v + 1))
            });

        if schedule_id.is_none() {
            warn!("Skipping item without schedule id/index: {:?}", item);
            continue;
        }
        let schedule_id = schedule_id.unwrap();

        // Find existing schedule record using schedule_id
        let existing_schedule = schedules::Entity::find()
            .filter(schedules::Column::SerialNumber.eq(serial))
            .filter(schedules::Column::ScheduleId.eq(&schedule_id))
            .one(db)
            .await
            .map_err(|e| format!("Database query error: {}", e))?;

        // Text a value from either the Action-17 key or the DB column name.
        let text_of = |keys: &[&str]| -> Option<String> {
            for key in keys {
                if let Some(v) = item.get(*key) {
                    if v.is_null() {
                        continue;
                    }
                    if let Some(s) = v.as_str() {
                        return Some(s.to_string());
                    }
                    if v.is_number() || v.is_boolean() {
                        return Some(v.to_string());
                    }
                }
            }
            None
        };

        let description = text_of(&["description", "Description", "full_label"]);
        let label = text_of(&["label", "Label"]);
        let auto_manual = text_of(&["auto_manual", "autoManual", "Auto_Manual"]);
        let output = text_of(&["output", "outputField", "output_field", "Output_Field"]);
        let status1 = text_of(&["state1", "status1", "Status1"]);
        let status2 = text_of(&["state2", "status2", "Status2"]);
        // Holiday cells store the text the SCHEDULE dialog shows (fall back to AR<n>).
        let holiday1 = text_of(&["holiday1_label"])
            .or_else(|| text_of(&["holiday1", "Holiday1"]))
            .filter(|s| !s.is_empty());
        let holiday2 = text_of(&["holiday2_label"])
            .or_else(|| text_of(&["holiday2", "Holiday2"]))
            .filter(|s| !s.is_empty());

        if let Some(schedule_model) = existing_schedule {
            // Update existing record
            let mut active_model: schedules::ActiveModel = schedule_model.into();

            if description.is_some() {
                active_model.description = Set(description);
            }
            if label.is_some() {
                active_model.label = Set(label);
            }
            if auto_manual.is_some() {
                active_model.auto_manual = Set(auto_manual);
            }
            if output.is_some() {
                active_model.output_field = Set(output);
            }
            if status1.is_some() {
                active_model.status1 = Set(status1);
            }
            if status2.is_some() {
                active_model.status2 = Set(status2);
            }
            if holiday1.is_some() {
                active_model.holiday1 = Set(holiday1);
            }
            if holiday2.is_some() {
                active_model.holiday2 = Set(holiday2);
            }

            // Save to database
            active_model.update(db).await
                .map_err(|e| format!("Failed to update schedule: {}", e))?;

            saved_count += 1;
        } else {
            let new_schedule = schedules::ActiveModel {
                serial_number: Set(serial),
                schedule_id: Set(Some(schedule_id.clone())),
                description: Set(description),
                label: Set(label),
                auto_manual: Set(auto_manual),
                output_field: Set(output),
                holiday1: Set(holiday1),
                status1: Set(status1),
                holiday2: Set(holiday2),
                status2: Set(status2),
                ..Default::default()
            };

            new_schedule.insert(db).await
                .map_err(|e| format!("Failed to insert schedule: {}", e))?;

            saved_count += 1;
        }
    }

    Ok(saved_count)
}

/// Call FFI function for refresh operations
async fn call_refresh_ffi(action: i32, refresh_json: Value) -> Result<String, String> {
    use crate::t3_device::ffi_sync_service::load_t3000_function;

    let input_str = refresh_json.to_string();
    debug!("Sending to C++ (Action {}): {}", action, input_str);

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
                        debug!("C++ Response (Action {}): {}", action, response);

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
