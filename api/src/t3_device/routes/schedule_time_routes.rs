// Schedule weekly time-table API routes
// Backs the desktop "Edit Schedule" dialog (CBacnetScheduleTime): 8 rows x 9 columns
// (Monday..Sunday, Holiday1, Holiday2) of { hours, minutes } plus a per-cell flag
// (1 = ON time, 0 = OFF time, anything else = cell not used).
//
// Read  -> Action 17 (GET_WEBVIEW_LIST, entryType 4 = BAC_SCH, includeTimes)
// Write -> Action 16 (UPDATE_WEBVIEW_LIST, entryType 4, "time" grid)

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::{error, info};

use crate::app_state::T3AppState;
use crate::t3_device::action17_refresh_helper::{lookup_action17_target, normalise_action17_response};
use crate::t3_device::ffi_sync_service::WebViewMessageType;

// Entry type constants matching C++ defines
const BAC_SCH: i32 = 4;

/// Body for PUT .../schedules/:index/times
#[derive(Debug, Deserialize)]
pub struct SaveScheduleTimesRequest {
    /// time[column][row] = { hours, minutes, flag }
    pub time: Value,
}

pub fn create_schedule_time_routes() -> Router<T3AppState> {
    Router::new()
        .route(
            "/devices/:serial/schedules/:index/times",
            axum::routing::get(get_schedule_times),
        )
        .route(
            "/devices/:serial/schedules/:index/times",
            axum::routing::put(save_schedule_times),
        )
}

/// GET /api/t3_device/devices/:serial/schedules/:index/times
pub async fn get_schedule_times(
    State(state): State<T3AppState>,
    Path((serial, index)): Path<(i32, i32)>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = match &state.t3_device_conn {
        Some(conn) => conn.lock().await.clone(),
        None => return Err((StatusCode::SERVICE_UNAVAILABLE, "Database unavailable".to_string())),
    };
    let (panel_id, object_instance) = lookup_action17_target(&db, serial).await?;

    let payload = json!({
        "action": WebViewMessageType::GET_WEBVIEW_LIST as i32,
        "panelId": panel_id,
        "serialNumber": serial,
        "objectinstance": object_instance,
        "entryType": BAC_SCH,
        "entryIndexStart": index,
        "entryIndexEnd": index,
        "includeTimes": true,
    });

    let response = call_ffi(WebViewMessageType::GET_WEBVIEW_LIST as i32, payload).await?;
    let parsed: Value = serde_json::from_str(&response)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Invalid response from device: {}", e)))?;
    let parsed = normalise_action17_response(parsed);

    let entry = parsed
        .get("items")
        .and_then(|a| a.get(0))
        .cloned()
        .ok_or_else(|| {
            let message = parsed
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("no schedule data returned");
            (
                StatusCode::NOT_FOUND,
                format!("No schedule data for index {}: {}", index, message),
            )
        })?;

    Ok(Json(json!({
        "success": true,
        "scheduleIndex": index,
        "label": entry.get("label").cloned().unwrap_or(Value::Null),
        "description": entry.get("description").cloned().unwrap_or(Value::Null),
        "time": entry.get("time").cloned().unwrap_or(Value::Null),
    })))
}

/// PUT /api/t3_device/devices/:serial/schedules/:index/times
pub async fn save_schedule_times(
    State(state): State<T3AppState>,
    Path((serial, index)): Path<(i32, i32)>,
    Json(payload): Json<SaveScheduleTimesRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = match &state.t3_device_conn {
        Some(conn) => conn.lock().await.clone(),
        None => return Err((StatusCode::SERVICE_UNAVAILABLE, "Database unavailable".to_string())),
    };
    let (panel_id, object_instance) = lookup_action17_target(&db, serial).await?;

    info!("Saving weekly time table for serial={} index={}", serial, index);
    let request = json!({
        "action": WebViewMessageType::UPDATE_WEBVIEW_LIST as i32,
        "panelId": panel_id,
        "serialNumber": serial,
        "objectinstance": object_instance,
        "entryType": BAC_SCH,
        "entryIndex": index,
        "time": payload.time,
    });

    match call_ffi(WebViewMessageType::UPDATE_WEBVIEW_LIST as i32, request).await {
        Ok(_) => Ok(Json(json!({
            "success": true,
            "message": "Schedule time table updated",
            "data": { "serialNumber": serial, "scheduleIndex": index }
        }))),
        Err(e) => {
            error!("Failed to update schedule times: {} ({})", e.1, e.0);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to update schedule times: {}", e.1),
            ))
        }
    }
}

/// Call the C++ webview message handler (Action 16 / 17) through the FFI function.
async fn call_ffi(action: i32, payload: Value) -> Result<String, (StatusCode, String)> {
    use crate::t3_device::ffi_sync_service::load_t3000_function;

    let input_str = payload.to_string();

    tokio::task::spawn_blocking(|| unsafe {
        if !load_t3000_function() {
            return Err("T3000 functions not loaded".to_string());
        }
        Ok(())
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to check T3000 functions: {}", e)))?
    .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, e))?;

    tokio::task::spawn_blocking(move || {
        use crate::t3_device::ffi_sync_service::BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN;

        const BUFFER_SIZE: usize = 1048576;
        let mut buffer: Vec<u8> = vec![0; BUFFER_SIZE];

        let input_bytes = input_str.as_bytes();
        if input_bytes.len() >= BUFFER_SIZE {
            return Err("Input JSON too large for buffer".to_string());
        }
        buffer[..input_bytes.len()].copy_from_slice(input_bytes);
        buffer[input_bytes.len()] = 0;

        unsafe {
            if let Some(func) = BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN {
                let result = func(
                    action,
                    buffer.as_mut_ptr() as *mut std::os::raw::c_char,
                    buffer.len() as i32,
                );
                match result {
                    0 => {
                        let null_pos = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
                        let response = String::from_utf8_lossy(&buffer[..null_pos]).to_string();
                        if response.is_empty() || response == "{}" {
                            return Err("Empty response from C++".to_string());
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
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Task spawn error: {}", e)))?
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}
