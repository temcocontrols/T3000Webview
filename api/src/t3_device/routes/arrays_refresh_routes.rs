// Arrays Refresh API Routes
// Provides RESTful endpoints for refreshing array point data using GET_WEBVIEW_LIST action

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
use crate::entity::t3_device::array_points;
use crate::t3_device::action17_refresh_helper::{lookup_action17_target, normalise_action17_response};
use crate::t3_device::ffi_sync_service::WebViewMessageType;
use sea_orm::sea_query::Expr;
use sea_orm::*;

// Entry type constants matching C++ defines
// ENUM_ARRAY = 11 (from ud_str.h line 22)
const BAC_ARRAY: i32 = 11;

/// Number of array records in the panel (C++ BAC_ARRAY_ITEM_COUNT).
const ARRAY_ITEM_COUNT: i32 = 16;

/// Request payload for refreshing a single array (index is optional)
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshArrayRequest {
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

/// Creates and returns the array refresh API routes
pub fn create_arrays_refresh_routes() -> Router<T3AppState> {
    Router::new()
        .route("/arrays/:serial/refresh", axum::routing::post(refresh_arrays))
        .route("/arrays/:serial/save-refreshed", axum::routing::post(save_refreshed_arrays))
}

/// Refresh array(s) from device using GET_WEBVIEW_LIST action (Action 17)
/// POST /api/t3-device/arrays/:serial/refresh
/// Body: { "index": 5 } for single item, or {} for all items
/// Returns the raw data from device without saving to database
pub async fn refresh_arrays(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<RefreshArrayRequest>,
) -> Result<Json<RefreshResponse>, (StatusCode, String)> {
    match payload.index {
        Some(idx) => {
            debug!("GET_WEBVIEW_LIST: Refreshing single array - Serial: {}, Index: {}", serial, idx);
        }
        None => {
            debug!("GET_WEBVIEW_LIST: Refreshing all arrays - Serial: {}", serial);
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
        "entryType": BAC_ARRAY,  // 11 = ARRAY
    });

    // Action 17 reads the inclusive range entryIndexStart..=entryIndexEnd
    // (both default to 0, which would only read the first array).
    if let Some(idx) = payload.index {
        refresh_json["entryIndexStart"] = json!(idx);
        refresh_json["entryIndexEnd"] = json!(idx);
    } else {
        refresh_json["entryIndexStart"] = json!(0);
        refresh_json["entryIndexEnd"] = json!(ARRAY_ITEM_COUNT - 1);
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
                    warn!("Action 17 not implemented in C++ for arrays: {}", debug_msg);
                    return Err((
                        StatusCode::NOT_IMPLEMENTED,
                        "GET_WEBVIEW_LIST (Action 17) for arrays is not yet implemented in C++. Please add case 17 to BacnetWebView_HandleWebViewMsg in T3000.exe".to_string(),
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

            debug!("Refreshed {} array(s) from device", count);
            Ok(Json(RefreshResponse {
                success: true,
                message: format!("Refreshed {} array(s) from device", count),
                items,
                count,
                timestamp: chrono::Utc::now().to_rfc3339(),
            }))
        }
        Err(e) => {
            error!("Failed to refresh arrays: {}", e);

            // Provide helpful message if C++ hasn't implemented this action yet
            if e.contains("not implemented") || e.contains("empty response") {
                return Err((
                    StatusCode::NOT_IMPLEMENTED,
                    "GET_WEBVIEW_LIST (Action 17) for arrays is not yet implemented in C++. Please implement BacnetWebView_HandleWebViewMsg case 17 in T3000.exe".to_string(),
                ));
            }

            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to refresh arrays: {}", e),
            ))
        }
    }
}

/// Save refreshed arrays to database
/// POST /api/t3-device/arrays/:serial/save-refreshed
/// Body: { "items": [...] } - array of array data from refresh response
pub async fn save_refreshed_arrays(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<SaveRefreshedDataRequest>,
) -> Result<Json<SaveResponse>, (StatusCode, String)> {
    debug!("Saving {} refreshed array(s) to database - Serial: {}", payload.items.len(), serial);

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
    let saved_count = match save_arrays_to_db(&db_connection, serial, &payload.items).await {
        Ok(count) => count,
        Err(e) => {
            error!("Failed to save arrays to database: {}", e);
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to save to database: {}", e),
            ));
        }
    };

    debug!("Saved {} array(s) to database", saved_count);
    Ok(Json(SaveResponse {
        success: true,
        message: format!("Saved {} array(s) to database", saved_count),
        saved_count,
        timestamp: chrono::Utc::now().to_rfc3339(),
    }))
}

/// Save refreshed arrays to database.
///
/// Action 17 (GET_WEBVIEW_LIST, entryType 11) returns the array records with
/// `index`, `label` and `array_size` (C++ `Str_array_point`). The older field
/// spellings (`arrayIndex`/`array_index`, `arraySize`) are still accepted so
/// a payload built by an older page keeps working.
async fn save_arrays_to_db(
    db: &DatabaseConnection,
    serial: i32,
    items: &[Value],
) -> Result<i32, String> {
    let mut saved_count = 0;

    for item in items {
        // Extract array index (0-based)
        let array_index = item
            .get("index")
            .or_else(|| item.get("arrayIndex"))
            .or_else(|| item.get("array_index"))
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
            })
            .map(|v| v as i32);

        if array_index.is_none() {
            warn!("Skipping item without array index: {:?}", item);
            continue;
        }
        let array_index = array_index.unwrap();

        let label = item
            .get("label")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let array_size = item
            .get("arraySize")
            .or_else(|| item.get("array_size"))
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
            })
            .map(|v| v as i32);
        let panel = item
            .get("pid")
            .or_else(|| item.get("panel"))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            });

        // Find existing array record
        let existing_array = array_points::Entity::find()
            .filter(array_points::Column::SerialNumber.eq(serial))
            .filter(array_points::Column::ArrayIndex.eq(array_index.to_string()))
            .one(db)
            .await
            .map_err(|e| format!("Database query error: {}", e))?;

        if existing_array.is_some() {
            // SerialNumber alone is the entity's declared primary key, so ActiveModel::update
            // would rewrite every ARRAYS row of the device; scope the update to this index.
            let mut update = array_points::Entity::update_many()
                .filter(array_points::Column::SerialNumber.eq(serial))
                .filter(array_points::Column::ArrayIndex.eq(array_index.to_string()));

            // Update fields from C++ response
            if let Some(val) = &label {
                update = update.col_expr(array_points::Column::Label, Expr::value(val.clone()));
            }
            if let Some(val) = array_size {
                update = update.col_expr(array_points::Column::ArraySize, Expr::value(val));
            }
            if let Some(val) = &panel {
                update = update.col_expr(array_points::Column::Panel, Expr::value(val.clone()));
            }

            // Save to database
            update.exec(db).await
                .map_err(|e| format!("Failed to update array: {}", e))?;

            saved_count += 1;
        } else {
            // Create new record if it doesn't exist
            let new_array = array_points::ActiveModel {
                serial_number: Set(serial),
                array_id: Set(Some(format!("AR{}", array_index + 1))),
                array_index: Set(Some(array_index.to_string())),
                panel: Set(panel),
                label: Set(label),
                array_size: Set(array_size),
                status: Set(None),
            };

            new_array.insert(db).await
                .map_err(|e| format!("Failed to insert array: {}", e))?;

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
