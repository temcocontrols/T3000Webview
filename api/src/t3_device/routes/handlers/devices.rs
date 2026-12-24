use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use sea_orm::{Statement, ConnectionTrait, EntityTrait, ColumnTrait, QueryFilter, PaginatorTrait};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::t3_device::services::{T3DeviceService, CreateDeviceRequest, UpdateDeviceRequest, ScanMode};
use crate::t3_device::points_service::T3PointsService;
use crate::entity::t3_device::{input_points, output_points, variable_points};
use super::super::*;

// T3000 Device Management Endpoints
pub(crate) async fn get_devices_with_stats(
    State(state): State<T3AppState>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite — it is kept in sync by the FFI sync cycle
    // and is the canonical local device list regardless of center DB mode.
    let db = get_t3_device_conn!(state);

    match T3DeviceService::get_all_devices_with_stats(&db).await {
        Ok(devices) => Ok(Json(json!({
            "devices": devices,
            "total": devices.len(),
            "message": "Devices retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

/// Run a device scan and upsert discovered devices into DB.
///
/// `mode: "udp"` runs only the UDP broadcast pass (fast — the C++
/// `RefreshNetWorkDeviceListByUDPFunc` equivalent). `mode: "full"` (default)
/// adds serial COM and Modbus TCP sub-port probing (the C++ `ScanAll` pass).
/// Devices unseen for 5 minutes are marked offline.
///
/// `deep: true` keeps the response fast: the UDP pass runs and is merged, then
/// serial COM + TCP sub-port probing continues in a detached task. Poll
/// `GET /api/t3_device/devices/deep-scan` to know when it finished.
#[derive(Deserialize)]
pub(crate) struct ScanAndRefreshRequest {
    #[serde(default = "default_timeout")]
    timeout: u64,
    #[serde(default)]
    mode: ScanMode,
    /// Run the slow passes (serial COM + TCP sub-ports) detached from the response.
    #[serde(default)]
    deep: bool,
}

pub(crate) fn default_timeout() -> u64 { 8 }

pub(crate) async fn scan_and_refresh_devices(
    State(state): State<T3AppState>,
    Json(body): Json<ScanAndRefreshRequest>,
) -> Result<Json<Value>, StatusCode> {
    let db = get_t3_device_conn!(state);

    let result = if body.deep {
        T3DeviceService::scan_and_refresh_fast(&db, body.timeout).await
    } else {
        T3DeviceService::scan_and_refresh(&db, body.timeout, body.mode).await
    };

    match result {
        Ok(result) => {
            let (deep_running, _, _) = T3DeviceService::deep_scan_status();
            tracing::info!(
                "[lan_scan] HTTP response ({}): {} scanned, {} in DB{}",
                result.mode,
                result.scanned_count,
                result.devices.len(),
                if deep_running { ", deep scan running" } else { "" }
            );
            Ok(Json(json!({
                "devices": result.devices,
                "total": result.devices.len(),
                "mode": result.mode,
                "scanned": result.scanned_count,
                "udp_count": result.udp_count,
                "serial_count": result.serial_count,
                "tcp_sub_count": result.tcp_sub_count,
                "com_ports": result.com_ports,
                "deep_scan": if deep_running { "running" } else { "idle" },
                "message": format!("Scan ({}) found {} device(s) ({} UDP, {} serial, {} TCP sub-port), {} total in database",
                    result.mode, result.scanned_count, result.udp_count, result.serial_count, result.tcp_sub_count, result.devices.len())
            })))
        }
        Err(e) => {
            tracing::error!("[lan_scan] scan_and_refresh failed: {:?}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Progress of the detached deep-discovery pass (serial COM + TCP sub-ports).
pub(crate) async fn deep_scan_status() -> Json<Value> {
    let (running, started_at, found) = T3DeviceService::deep_scan_status();
    Json(json!({
        "running": running,
        "started_at": started_at,
        "found": found,
    }))
}

/// `GET /api/t3_device/devices/t3000-db` — what the WebView can see in T3000's
/// own building database (`Database/Buildings/<b>/<b>.db` → `ALL_NODE`).
///
/// The FFI panel list (action 4) only carries devices the C++ engine discovered
/// over UDP, so RS485 devices (Tstat10/TSTAT7 on a COM port) never appear there.
/// This endpoint shows the source that does list them, which makes it easy to
/// confirm the import works without digging through logs.
pub(crate) async fn t3000_db_diagnostics() -> Json<Value> {
    let dir = crate::t3_device::t3000_building_db::resolve_database_dir();

    let (nodes, error) = match crate::t3_device::t3000_building_db::read_all_nodes().await {
        Ok(nodes) => (nodes, Value::Null),
        Err(e) => (Vec::new(), Value::String(e)),
    };

    Json(json!({
        "database_dir": dir.as_ref().map(|d| d.display().to_string()),
        "found": nodes.len(),
        "devices": nodes,
        "error": error,
    }))
}

pub(crate) async fn create_device(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateDeviceRequest>,
) -> Result<Json<Value>, StatusCode> {
    // ── Local SQLite write (always) ──
    // SQLite is the canonical local cache.  Write here first so the device tree
    // is populated regardless of whether a center DB is also enabled.
    let local_db = get_t3_device_conn!(state);
    let sqlite_result = T3DeviceService::create_device(&local_db, payload.clone()).await;
    if let Err(ref e) = sqlite_result {
        eprintln!("[create_device] SQLite write error (non-fatal if MSSQL follows): {:?}", e);
    }

    // ── MSSQL replication (if center DB is MSSQL) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_queries;
        let serial_number = payload.serial_number.unwrap_or(0);
        mssql_queries::upsert_device(
            pool,
            serial_number,
            payload.panel_id,
            payload.main_building_name.as_deref(),
            payload.building_name.as_deref(),
            payload.floor_name.as_deref(),
            payload.room_name.as_deref(),
            payload.panel_number,
            payload.network_number,
            payload.product_name.as_deref(),
            payload.product_class_id,
            payload.product_id,
            payload.bautrate.as_deref(),
            payload.address.as_deref(),
            payload.description.as_deref(),
            payload.status.as_deref(),
            payload.ip_address.as_deref(),
            payload.port,
            payload.bacnet_mstp_mac_id,
            payload.modbus_address.map(i32::from),
            payload.pc_ip_address.as_deref(),
            payload.modbus_port.map(i32::from),
            payload.bacnet_ip_port.map(i32::from),
            payload.show_label_name.as_deref(),
            payload.connection_type.as_deref(),
        )
            .await
            .map_err(|e| { eprintln!("MSSQL create device error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        let json_payload = serde_json::to_value(&payload)
            .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "device": json_payload,
            "id": serial_number,
            "message": "Device created successfully"
        })));
    }

    // ── SQLite-only path response ──
    match sqlite_result {
        Ok(device) => Ok(Json(json!({
            "device": device,
            "message": "Device created successfully"
        }))),
        Err(err) => {
            eprintln!("[create_device] Error: {:?}", err);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub(crate) async fn get_device_by_id(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite — kept in sync by the FFI cycle.
    let db = get_t3_device_conn!(state);

    match T3DeviceService::get_device_by_id(&db, device_id).await {
        Ok(Some(device)) => Ok(Json(json!({
            "device": device,
            "message": "Device found"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn update_device(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
    Json(payload): Json<UpdateDeviceRequest>,
) -> Result<Json<Value>, StatusCode> {
    // Serialize first so both SQLite and MSSQL can use the data.
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3DeviceService::update_device(&db, device_id, payload).await;
    if let Err(ref e) = sqlite_result {
        eprintln!("[update_device] SQLite write error: {:?}", e);
    }

    // ── MSSQL write (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        // Strip columns that don't exist in MSSQL DEVICES table
        let mut mssql_payload = json_payload.clone();
        if let Some(obj) = mssql_payload.as_object_mut() {
            obj.remove("is_online");
            obj.remove("last_checked");
            obj.remove("firmware_version");
            obj.remove("hardware_version");
            obj.remove("object_instance");
            obj.remove("parent_serial_number");
            obj.remove("subnet_protocol");
            obj.remove("command_version");
            obj.remove("minitype");
        }
        let _ = mssql_generic_crud::update_row(pool, "DEVICES", device_id, &mssql_payload).await;
    }

    match sqlite_result {
        Ok(Some(device)) => Ok(Json(json!({
            "device": device,
            "message": "Device updated successfully"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn delete_device(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite delete (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3DeviceService::delete_device(&db, device_id).await;

    // ── MSSQL delete (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::delete_row(pool, "DEVICES", device_id).await;
    }

    match sqlite_result {
        Ok(true) => Ok(Json(json!({ "message": "Device deleted successfully" }))),
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn delete_all_devices(
    State(state): State<T3AppState>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite delete all (always) ──
    let db = get_t3_device_conn!(state);
    let query = Statement::from_string(db.get_database_backend(), "DELETE FROM DEVICES".to_string());
    let sqlite_result = db.execute(query).await;

    // ── MSSQL delete all (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::delete_all(pool, "DEVICES").await;
    }

    match sqlite_result {
        Ok(result) => Ok(Json(json!({
            "message": "All devices deleted successfully",
            "rows_affected": result.rows_affected()
        }))),
        Err(err) => {
            eprintln!("[delete_all_devices] Error: {:?}", err);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub(crate) async fn get_device_with_points(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3DeviceService::get_device_with_points(&db, device_id).await {
        Ok(Some(device_with_points)) => Ok(Json(json!({
            "device": device_with_points,
            "message": "Device with points retrieved successfully"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// T3000 Points Management Endpoints

pub(crate) async fn get_all_points_by_device(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3PointsService::get_all_points_by_device(&db, device_id).await {
        Ok(points_data) => Ok(Json(json!({
            "data": points_data,
            "message": "All points retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

/// Check device online status
/// GET /api/t3_device/devices/:id/status
/// Get device points count (for smart auto-sync decision)
/// GET /api/t3_device/devices/:serial/points-count
pub(crate) async fn get_device_points_count(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db_guard = get_t3_device_conn!(state);
    let db: &sea_orm::DatabaseConnection = &db_guard;

    let input_count = input_points::Entity::find()
        .filter(input_points::Column::SerialNumber.eq(serial))
        .count(db)
        .await
        .unwrap_or(0);

    let output_count = output_points::Entity::find()
        .filter(output_points::Column::SerialNumber.eq(serial))
        .count(db)
        .await
        .unwrap_or(0);

    let variable_count = variable_points::Entity::find()
        .filter(variable_points::Column::SerialNumber.eq(serial))
        .count(db)
        .await
        .unwrap_or(0);

    Ok(Json(json!({
        "inputCount": input_count,
        "outputCount": output_count,
        "variableCount": variable_count,
        "totalCount": input_count + output_count + variable_count
    })))
}

/// Check device online status
/// GET /api/t3_device/devices/:id/status
pub(crate) async fn check_device_status(
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    use crate::t3_device::trendlog_webmsg_service::TrendlogWebMsgService;

    let service = TrendlogWebMsgService::new();

    match service.get_device_online_status(device_id).await {
        Ok(result) => {
            let status = if result.online { "online" } else { "offline" };
            Ok(Json(json!({
                "status": status,
                "responseTime": null,
                "onlineTime": result.online_time,
                "ageSeconds": result.age_seconds,
                "thresholdSeconds": result.threshold_seconds,
                "source": "GET_PANELS_LIST"
            })))
        }
        Err(_) => {
            Ok(Json(json!({
                "status": "offline",
                "responseTime": null,
                "onlineTime": null,
                "ageSeconds": null,
                "thresholdSeconds": 120,
                "source": "GET_PANELS_LIST"
            })))
        }
    }
}

