// Remote Points (Network Point window) Refresh API Routes
// Provides RESTful endpoints for refreshing the remote point table using GET_WEBVIEW_LIST action

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{debug, error, warn};

use crate::app_state::T3AppState;
use crate::entity::t3_device::remote_points;
use crate::t3_device::action17_refresh_helper::{lookup_action17_target, normalise_action17_response};
use crate::t3_device::ffi_sync_service::WebViewMessageType;
use sea_orm::sea_query::Expr;
use sea_orm::*;

// Entry type is the C++ read command id (ud_str.h READ_REMOTE_POINT = 40), the
// same convention Action 17 uses for READ_MISC (96) and READ_SETTING_COMMAND (98).
const READ_REMOTE_POINT: i32 = 40;

/// Number of remote point records in the panel (C++ BAC_REMOTE_POINT_COUNT).
const REMOTE_POINT_COUNT: i32 = 128;

/// Request payload for refreshing remote point(s) (index is optional)
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRemotePointRequest {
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

/// Creates and returns the remote point refresh API routes
pub fn create_remote_points_refresh_routes() -> Router<T3AppState> {
    Router::new()
        .route(
            "/remote-points/:serial/refresh",
            axum::routing::post(refresh_remote_points),
        )
        .route(
            "/remote-points/:serial/save-refreshed",
            axum::routing::post(save_refreshed_remote_points),
        )
}

/// Refresh remote point(s) from device using GET_WEBVIEW_LIST action (Action 17)
/// POST /api/t3_device/remote-points/:serial/refresh
/// Body: { "index": 5 } for single item, or {} for all items
/// Returns the raw data from device without saving to database
pub async fn refresh_remote_points(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<RefreshRemotePointRequest>,
) -> Result<Json<RefreshResponse>, (StatusCode, String)> {
    match payload.index {
        Some(idx) => {
            debug!("GET_WEBVIEW_LIST: Refreshing single remote point - Serial: {}, Index: {}", serial, idx);
        }
        None => {
            debug!("GET_WEBVIEW_LIST: Refreshing all remote points - Serial: {}", serial);
        }
    }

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
        "entryType": READ_REMOTE_POINT,  // 40 = Network Points (READ_REMOTE_POINT)
    });

    // Action 17 reads the inclusive range entryIndexStart..=entryIndexEnd
    // (both default to 0, which would only read the first remote point).
    if let Some(idx) = payload.index {
        refresh_json["entryIndexStart"] = json!(idx);
        refresh_json["entryIndexEnd"] = json!(idx);
    } else {
        refresh_json["entryIndexStart"] = json!(0);
        refresh_json["entryIndexEnd"] = json!(REMOTE_POINT_COUNT - 1);
    }

    match call_refresh_ffi(WebViewMessageType::GET_WEBVIEW_LIST as i32, refresh_json).await {
        Ok(response) => {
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

            let success = response_json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
            if !success {
                let error_msg = response_json
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown error from device");

                let debug_msg = response_json.get("debug").and_then(|v| v.as_str()).unwrap_or("");

                if debug_msg.contains("empty response") || error_msg.contains("not implemented") {
                    warn!("Action 17 not implemented in C++ for remote points: {}", debug_msg);
                    return Err((
                        StatusCode::NOT_IMPLEMENTED,
                        "GET_WEBVIEW_LIST (Action 17) for remote points is not yet implemented in C++. Please add case 17 to BacnetWebView_HandleWebViewMsg in T3000.exe".to_string(),
                    ));
                }

                error!("Device refresh failed: {}", error_msg);
                debug!(
                    "C++ response (truncated): {}",
                    crate::t3_socket::server::truncate_for_log(
                        &serde_json::to_string(&response_json).unwrap_or_default(),
                        512
                    )
                );
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("{} (Full response: {})", error_msg, response),
                ));
            }

            let items = response_json
                .get("items")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let count = items.len() as i32;

            debug!("Refreshed {} remote point(s) from device", count);
            Ok(Json(RefreshResponse {
                success: true,
                message: format!("Refreshed {} remote point(s) from device", count),
                items,
                count,
                timestamp: chrono::Utc::now().to_rfc3339(),
            }))
        }
        Err(e) => {
            error!("Failed to refresh remote points: {}", e);

            if e.contains("not implemented") || e.contains("empty response") {
                return Err((
                    StatusCode::NOT_IMPLEMENTED,
                    "GET_WEBVIEW_LIST (Action 17) for remote points is not yet implemented in C++. Please implement case 17 in BacnetWebView_HandleWebViewMsg in T3000.exe".to_string(),
                ));
            }

            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to refresh remote points: {}", e),
            ))
        }
    }
}

/// Save refreshed remote points to database
/// POST /api/t3_device/remote-points/:serial/save-refreshed
/// Body: { "items": [...] } - remote point data from the refresh response
pub async fn save_refreshed_remote_points(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<SaveRefreshedDataRequest>,
) -> Result<Json<SaveResponse>, (StatusCode, String)> {
    debug!(
        "Saving {} refreshed remote point(s) to database - Serial: {}",
        payload.items.len(),
        serial
    );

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

    let saved_count = match save_remote_points_to_db(&db_connection, serial, &payload.items).await {
        Ok(count) => count,
        Err(e) => {
            error!("Failed to save remote points to database: {}", e);
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to save to database: {}", e),
            ));
        }
    };

    debug!("Saved {} remote point(s) to database", saved_count);
    Ok(Json(SaveResponse {
        success: true,
        message: format!("Saved {} remote point(s) to database", saved_count),
        saved_count,
        timestamp: chrono::Utc::now().to_rfc3339(),
    }))
}

fn int_field(item: &Value, keys: &[&str]) -> Option<i32> {
    for key in keys {
        if let Some(v) = item.get(*key) {
            if let Some(i) = v
                .as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                .or_else(|| v.as_f64().map(|f| f as i64))
            {
                return Some(i as i32);
            }
        }
    }
    None
}

/// Save refreshed remote points to database.
///
/// Action 17 (GET_WEBVIEW_LIST, entryType 40 = READ_REMOTE_POINT) returns one item per record with
/// `index` plus the fields the desktop Network Point window shows.
async fn save_remote_points_to_db(
    db: &DatabaseConnection,
    serial: i32,
    items: &[Value],
) -> Result<i32, String> {
    let mut saved_count = 0;

    for item in items {
        let index = match int_field(item, &["index", "remoteIndex", "remote_index"]) {
            Some(i) => i,
            None => {
                warn!("Skipping remote point without index: {:?}", item);
                continue;
            }
        };
        let index_text = index.to_string();

        let panel = item
            .get("pid")
            .or_else(|| item.get("panel"))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            });
        let description = item.get("description").and_then(|v| v.as_str()).map(|s| s.to_string());
        let status = item.get("status").and_then(|v| v.as_str()).map(|s| s.to_string());

        let point_number = int_field(item, &["point_number", "pointNumber"]);
        let point_type = int_field(item, &["point_type", "pointType"]);
        let point_panel = int_field(item, &["main_panel", "point_panel", "pointPanel"]);
        let sub_panel = int_field(item, &["device_id", "sub_panel", "subPanel"]);
        let network = int_field(item, &["network"]);
        let point_value = int_field(item, &["point_value", "pointValue"]);
        let auto_manual = int_field(item, &["auto_manual", "autoManual"]);
        let digital_analog = int_field(item, &["digital_analog", "digitalAnalog"]);
        let device_online = int_field(item, &["device_online", "deviceOnline"]);
        let product_id = int_field(item, &["product_id", "productId"]);
        let count_field = int_field(item, &["count", "count_field", "countField"]);
        let read_write = int_field(item, &["read_write", "readWrite"]);
        let time_remaining = int_field(item, &["time_remaining", "timeRemaining"]);
        let object_instance = int_field(item, &["object_instance", "objectInstance"]);

        let existing = remote_points::Entity::find()
            .filter(remote_points::Column::SerialNumber.eq(serial))
            .filter(remote_points::Column::RemoteIndex.eq(index_text.clone()))
            .one(db)
            .await
            .map_err(|e| format!("Database query error: {}", e))?;

        if existing.is_some() {
            // SerialNumber alone is the entity's declared primary key, so ActiveModel::update
            // would rewrite every REMOTE_POINTS row of the device; scope the update to this index.
            let mut update = remote_points::Entity::update_many()
                .filter(remote_points::Column::SerialNumber.eq(serial))
                .filter(remote_points::Column::RemoteIndex.eq(index_text.clone()));

            if let Some(val) = &panel {
                update = update.col_expr(remote_points::Column::Panel, Expr::value(val.clone()));
            }
            if let Some(val) = point_number {
                update = update.col_expr(remote_points::Column::PointNumber, Expr::value(val));
            }
            if let Some(val) = point_type {
                update = update.col_expr(remote_points::Column::PointType, Expr::value(val));
            }
            if let Some(val) = point_panel {
                update = update.col_expr(remote_points::Column::PointPanel, Expr::value(val));
            }
            if let Some(val) = sub_panel {
                update = update.col_expr(remote_points::Column::SubPanel, Expr::value(val));
            }
            if let Some(val) = network {
                update = update.col_expr(remote_points::Column::Network, Expr::value(val));
            }
            if let Some(val) = point_value {
                update = update.col_expr(remote_points::Column::PointValue, Expr::value(val));
            }
            if let Some(val) = auto_manual {
                update = update.col_expr(remote_points::Column::AutoManual, Expr::value(val));
            }
            if let Some(val) = digital_analog {
                update = update.col_expr(remote_points::Column::DigitalAnalog, Expr::value(val));
            }
            if let Some(val) = device_online {
                update = update.col_expr(remote_points::Column::DeviceOnline, Expr::value(val));
            }
            if let Some(val) = product_id {
                update = update.col_expr(remote_points::Column::ProductId, Expr::value(val));
            }
            if let Some(val) = count_field {
                update = update.col_expr(remote_points::Column::CountField, Expr::value(val));
            }
            if let Some(val) = read_write {
                update = update.col_expr(remote_points::Column::ReadWrite, Expr::value(val));
            }
            if let Some(val) = time_remaining {
                update = update.col_expr(remote_points::Column::TimeRemaining, Expr::value(val));
            }
            if let Some(val) = object_instance {
                update = update.col_expr(remote_points::Column::ObjectInstance, Expr::value(val));
            }
            if let Some(val) = &status {
                update = update.col_expr(remote_points::Column::Status, Expr::value(val.clone()));
            }
            if let Some(val) = &description {
                update = update.col_expr(remote_points::Column::Description, Expr::value(val.clone()));
            }

            update.exec(db).await.map_err(|e| format!("Failed to update remote point: {}", e))?;
            saved_count += 1;
        } else {
            let new_point = remote_points::ActiveModel {
                serial_number: Set(serial),
                remote_id: Set(Some(format!("REM{}", index + 1))),
                remote_index: Set(Some(index_text)),
                panel: Set(panel),
                point_number: Set(point_number),
                point_type: Set(point_type),
                point_panel: Set(point_panel),
                sub_panel: Set(sub_panel),
                network: Set(network),
                point_value: Set(point_value),
                auto_manual: Set(auto_manual),
                digital_analog: Set(digital_analog),
                device_online: Set(device_online),
                product_id: Set(product_id),
                count_field: Set(count_field),
                read_write: Set(read_write),
                time_remaining: Set(time_remaining),
                object_instance: Set(object_instance),
                status: Set(status),
                description: Set(description),
            };

            new_point
                .insert(db)
                .await
                .map_err(|e| format!("Failed to insert remote point: {}", e))?;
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

    tokio::task::spawn_blocking(|| unsafe {
        if !load_t3000_function() {
            return Err("T3000 functions not loaded".to_string());
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Failed to check T3000 functions: {}", e))??;

    tokio::task::spawn_blocking(move || {
        use crate::t3_device::ffi_sync_service::BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN;

        const BUFFER_SIZE: usize = 1048576; // 1MB buffer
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
                        debug!("C++ Response (Action {}): {}", action, response);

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
