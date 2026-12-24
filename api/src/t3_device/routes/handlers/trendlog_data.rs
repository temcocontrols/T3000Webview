use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::t3_device::trendlog_data_service::{T3TrendlogDataService, TrendlogHistoryRequest, CreateTrendlogDataRequest, SmartTrendlogRequest};
use super::super::*;

/// Get trendlog history data for TrendLogChart component
pub(crate) async fn get_trendlog_history(
    State(state): State<T3AppState>,
    Path((device_id, trendlog_id)): Path<(i32, String)>,
    Json(mut payload): Json<TrendlogHistoryRequest>,
) -> Result<Json<Value>, StatusCode> {
    // Ensure the payload has the correct device_id and trendlog_id from the URL path
    payload.serial_number = device_id;
    payload.trendlog_id = trendlog_id.clone();

    // Log the history request
    let request_info = format!(
        "[Routes] Get trendlog history - Device: {}, TrendLog: {}, Panel: {}, Time: {} to {}, Limit: {:?}, SpecificPoints: {}",
        device_id,
        payload.trendlog_id,
        payload.panel_id,
        payload.start_time.as_deref().unwrap_or("N/A"),
        payload.end_time.as_deref().unwrap_or("N/A"),
        payload.limit,
        payload.specific_points.as_ref().map(|sp| sp.len()).unwrap_or(0)
    );
    eprintln!("{}", request_info);

    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_trendlog_service;

        let specific_points: Option<Vec<mssql_trendlog_service::SpecificPoint>> =
            payload.specific_points.as_ref().map(|sp| {
                sp.iter()
                    .map(|p| mssql_trendlog_service::SpecificPoint {
                        point_id: p.point_id.clone(),
                        point_type: p.point_type.clone(),
                        point_index: p.point_index,
                        panel_id: p.panel_id,
                    })
                    .collect()
            });

        let result = mssql_trendlog_service::get_trendlog_history(
            pool,
            device_id,
            payload.panel_id,
            &trendlog_id,
            payload.start_time.as_deref(),
            payload.end_time.as_deref(),
            payload.limit,
            payload.point_types.as_deref(),
            specific_points.as_deref(),
        )
        .await
        .map_err(|e| {
            eprintln!("MSSQL trendlog history error: {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

        return Ok(Json(result));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogDataService::get_trendlog_history(&db, payload).await {
        Ok(history_data) => {
            let success_info = format!(
                "[Routes] Trendlog history retrieved successfully - Device: {}",
                device_id
            );
            crate::logging::service::emit_app_log(
                &db,
                "info",
                "T3_Webview_API",
                Some("trendlog_routes"),
                None,
                &success_info,
                None,
            )
            .await;
            Ok(Json(history_data))
        },
        Err(error) => {
            let error_info = format!(
                "[Routes] Get trendlog history FAILED - Device: {}, TrendLog: {}, Error: {:?}",
                device_id,
                trendlog_id, // Use the path parameter instead of moved payload
                error
            );
            crate::logging::service::emit_app_log(
                &db,
                "error",
                "T3_Webview_API",
                Some("trendlog_routes"),
                None,
                &error_info,
                None,
            )
            .await;

            eprintln!("[Routes] Trendlog history error details: {:?}", error);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Get trendlog data statistics
pub(crate) async fn get_trendlog_data_stats(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let panel_id = params.get("panel_id")
        .and_then(|p| p.parse::<i32>().ok())
        .unwrap_or(1);

    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_trendlog_service;
        let stats = mssql_trendlog_service::get_data_statistics(pool, device_id, panel_id)
            .await
            .map_err(|e| { eprintln!("MSSQL stats error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(stats));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogDataService::get_data_statistics(&db, device_id, panel_id).await {
        Ok(stats) => Ok(Json(stats)),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

/// Get per-trendlog storage usage metrics (disk space, rate, estimates)
pub(crate) async fn get_trendlog_data_usage(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let panel_id = params.get("panel_id")
        .and_then(|p| p.parse::<i32>().ok())
        .unwrap_or(1);

    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_trendlog_service;
        let usage = mssql_trendlog_service::get_data_usage(pool, device_id, panel_id)
            .await
            .map_err(|e| { eprintln!("MSSQL usage error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(usage));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogDataService::get_data_usage(&db, device_id, panel_id).await {
        Ok(usage) => Ok(Json(usage)),
        Err(e) => {
            eprintln!("Trendlog usage error: {:?}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Get recent trendlog data for realtime display
pub(crate) async fn get_recent_trendlog_data(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let panel_id = params.get("panel_id")
        .and_then(|p| p.parse::<i32>().ok())
        .unwrap_or(1);

    let limit = params.get("limit")
        .and_then(|l| l.parse::<u64>().ok());

    let point_types = params.get("point_types")
        .map(|types| types.split(',').map(|s| s.to_string()).collect::<Vec<String>>());

    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_trendlog_service;
        let recent = mssql_trendlog_service::get_recent_data(pool, device_id, panel_id, point_types, limit)
            .await
            .map_err(|e| { eprintln!("MSSQL recent data error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(recent));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogDataService::get_recent_data(&db, device_id, panel_id, point_types, limit).await {
        Ok(recent_data) => {
            // Format the data with value scaling (same as history query)
            let formatted_data: Vec<serde_json::Value> = recent_data.iter().map(|data| {
                // Apply the same scaling logic as in history query
                let original_value = data.value.parse::<f64>().unwrap_or(0.0);
                let mut scaled_value = original_value;
                let was_scaled = original_value > 1000.0;

                if was_scaled {
                    scaled_value = original_value / 1000.0;
                }

                serde_json::json!({
                    "time": data.logging_time_fmt,
                    "value": scaled_value,
                    "point_id": data.point_id,
                    "point_type": data.point_type,
                    "point_index": data.point_index,
                    "units": data.units,
                    "range": data.range_field,
                    "raw_value": data.value,
                    "original_value": original_value,
                    "was_scaled": was_scaled,
                    "is_analog": data.digital_analog.as_ref().map(|da| da == "1").unwrap_or(true)
                })
            }).collect();

            Ok(Json(json!({
                "data": formatted_data,
                "count": formatted_data.len(),
                "message": "Recent trendlog data retrieved successfully"
            })))
        },
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

/// Smart trendlog data retrieval with source consolidation
pub(crate) async fn get_smart_trendlog_data(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
    Json(request): Json<SmartTrendlogRequest>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch — fall back to history query (smart features use same data) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_trendlog_service;
        let lookback_start = chrono::Local::now() - chrono::Duration::minutes(request.lookback_minutes as i64);
        let start_str = lookback_start.format("%Y-%m-%d %H:%M:%S").to_string();

        let specific_points: Option<Vec<mssql_trendlog_service::SpecificPoint>> =
            request.specific_points.as_ref().map(|sp| {
                sp.iter()
                    .map(|p| mssql_trendlog_service::SpecificPoint {
                        point_id: p.point_id.clone(),
                        point_type: p.point_type.clone(),
                        point_index: p.point_index,
                        panel_id: p.panel_id,
                    })
                    .collect()
            });

        let limit = request.max_points.map(|m| m as u64);
        let result = mssql_trendlog_service::get_trendlog_history(
            pool, device_id, request.panel_id, "",
            Some(&start_str), None, limit, None, specific_points.as_deref(),
        )
        .await
        .map_err(|e| { eprintln!("MSSQL smart data error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

        return Ok(Json(json!({
            "data": result["data"],
            "total_points": result["count"],
            "sources_used": ["MSSQL"],
            "consolidation_applied": false,
            "has_historical_data": result["count"].as_u64().unwrap_or(0) > 0,
            "message": "Smart trendlog data retrieved successfully"
        })));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    // Create smart trendlog request with device_id
    let smart_request = SmartTrendlogRequest {
        serial_number: device_id,
        panel_id: request.panel_id,
        lookback_minutes: request.lookback_minutes,
        data_sources: request.data_sources,
        specific_points: request.specific_points,
        consolidate_duplicates: request.consolidate_duplicates,
        max_points: request.max_points,
    };

    match T3TrendlogDataService::get_smart_trendlog_data(&db, smart_request).await {
        Ok(response) => Ok(Json(json!({
            "data": response.data,
            "total_points": response.total_points,
            "sources_used": response.sources_used,
            "consolidation_applied": response.consolidation_applied,
            "has_historical_data": response.has_historical_data,
            "message": "Smart trendlog data retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

/// Save realtime trendlog data from socket port 9104
pub(crate) async fn save_realtime_trendlog_data(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateTrendlogDataRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if state.server_db_enabled && !state.server_db_connected {
        if crate::server_db_writer::get_server_mssql_pool().is_none() {
            eprintln!("Realtime trendlog save blocked: center DB enabled but not connected");
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "success": false,
                    "error": "Center DB is enabled but not connected",
                    "hint": "Check server database config/connection and restart API service"
                })),
            ));
        }
        eprintln!("Realtime trendlog save: using runtime-reconnected MSSQL pool");
    }

    // ── MSSQL branch — uses startup pool or runtime-reconnected pool ──
    let effective_mssql_pool = state.mssql_pool.as_ref()
        .or_else(|| crate::server_db_writer::get_server_mssql_pool());
    if let Some(pool) = effective_mssql_pool {
        use crate::server_db::mssql_trendlog_service;
        eprintln!("Realtime trendlog save target: CENTER DB (MSSQL)");
        let parent_id = mssql_trendlog_service::save_realtime_data(
            pool,
            payload.serial_number,
            payload.panel_id,
            &payload.point_id,
            payload.point_index,
            &payload.point_type,
            &payload.value,
            payload.range_field.as_deref(),
            payload.digital_analog.as_deref(),
            payload.units.as_deref(),
        )
        .await
        .map_err(|e| {
            eprintln!("MSSQL realtime save error: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "success": false,
                    "error": "MSSQL realtime save failed",
                    "details": e.to_string()
                })),
            )
        })?;
        return Ok(Json(json!({
            "data": parent_id,
            "message": "Realtime trendlog data saved successfully"
        })));
    }

    // ── SeaORM branch ──
    if state.server_db_enabled {
        eprintln!("Realtime trendlog save target: CENTER DB (SeaORM backend)");
    } else {
        eprintln!("Realtime trendlog save target: LOCAL SQLite");
    }
    let db_connection = match state.t3_device_conn.as_ref() {
        Some(conn) => conn.lock().await.clone(),
        None => {
            if state.server_db_enabled {
                return Err((
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({
                        "success": false,
                        "error": "Center DB is enabled but not connected",
                        "hint": "Check server database config/connection and restart API service"
                    })),
                ));
            }
            match crate::db_connection::establish_t3_device_connection().await {
                Ok(conn) => conn,
                Err(_) => {
                    eprintln!("T3000 local device database unavailable");
                    return Err((
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({
                            "success": false,
                            "error": crate::app_config::brand_text("T3000 device database unavailable")
                        })),
                    ));
                }
            }
        }
    };

    match T3TrendlogDataService::save_realtime_data(&db_connection, payload).await {
        Ok(saved_data) => Ok(Json(json!({
            "data": saved_data,
            "message": "Realtime trendlog data saved successfully"
        }))),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({
                "success": false,
                "error": "Realtime trendlog data save failed",
                "details": e.to_string()
            })),
        )),
    }
}

/// Save realtime trendlog data batch from socket port 9104
pub(crate) async fn save_realtime_trendlog_batch(
    State(state): State<T3AppState>,
    Json(payload): Json<Vec<CreateTrendlogDataRequest>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    // Log the batch save request
    let request_info = format!(
        "[Routes] Realtime batch save request - {} data points",
        payload.len()
    );
    // Use a fresh direct connection to local SQLite (same pattern as TRENDLOG_CHART)
    // so flow logs work even when state.t3_device_conn is None (e.g. MSSQL backend).
    let log_db = crate::db_connection::establish_t3_device_connection().await
        .map_err(|e| e.to_string()).ok();
    if let Some(db) = log_db.as_ref() {
        crate::logging::service::emit_app_log(
            db,
            "info",
            "T3_Webview_API",
            Some("trendlog_routes"),
            None,
            &request_info,
            None,
        )
        .await;
    }

    // Flow logging (best-effort)
    // Build a TRENDLOG_POLL flow for this realtime batch.
    // sendPeriodicBatchRequest (TrendLogChart.vue) fires up to 3 parallel action=17
    // calls per interval (OUT / IN / VAR), then sends one batch here.  Each action=17
    // call is stored in PENDING_ACTION17_STEPS keyed by serial_number; we drain them
    // here so the flow reflects the actual number of FFI calls made (up to 3), plus
    // one batch_save step.
    //
    // If an HTTP action=15 pending flow exists (rare path), use that instead.
    let t0 = std::time::Instant::now();
    let flow_device   = payload.first().map(|p| p.serial_number).unwrap_or(0);
    let flow_panel    = payload.first().map(|p| p.panel_id).unwrap_or(0);
    let flow_pts      = payload.len();
    let flow_interval = payload.first().and_then(|p| p.sync_interval).unwrap_or(0);

    // Drain captured action=17 steps for this poll cycle (drained = removed from map).
    // poll_cycle_id is generated per interval by sendPeriodicBatchRequest and attached
    // to every action=17 call AND to every data point in the batch, so the correlation
    // is exact even when two chart pages are open on the same device simultaneously.
    let poll_cycle_id: String = payload.first()
        .and_then(|p| p.poll_cycle_id.as_deref())
        .map(|s| s.to_string())
        .unwrap_or_else(|| flow_device.to_string()); // fallback for older frontend builds
    let pending_ffi_steps: Vec<crate::t3_device::ffi_api_service::PendingFfiPollStep> = {
        let mut map = crate::t3_device::ffi_api_service::PENDING_ACTION17_STEPS.lock().await;
        map.remove(&poll_cycle_id).unwrap_or_default()
    };

    // Check for a pending flow left by an HTTP action=15 call (rare).
    let pending_fh: Option<crate::logging::flow::FlowHandle> = {
        let mut map = crate::t3_device::ffi_api_service::PENDING_REALTIME_FLOWS.lock().await;
        map.remove(&(flow_panel, flow_device)).map(|(fh, _)| fh)
    };

    let flow_opt: Option<crate::logging::flow::FlowHandle> = if pending_fh.is_some() {
        // HTTP action=15 path — flow already has ffi_poll step, just add batch_save.
        pending_fh
    } else if let Some(ref db) = log_db {
        let polled_panels: Vec<i32> = {
            let mut seen = std::collections::HashSet::new();
            payload.iter().filter_map(|p| {
                if seen.insert(p.panel_id) { Some(p.panel_id) } else { None }
            }).collect()
        };
        if !pending_ffi_steps.is_empty() {
            // Normal path: we have one ffi_poll_* step per action=17 call (up to 3).
            let total_steps = (pending_ffi_steps.len() + 1) as i64; // ffi_poll_* × N + batch_save
            let fh = crate::logging::flow::FlowHandle::start(
                db, "TRENDLOG_POLL", "realtime", total_steps,
                Some(&format!("device={} panels={:?} pts={} interval={}s ffi_calls={}",
                    flow_device, polled_panels, flow_pts, flow_interval, pending_ffi_steps.len())),
            ).await;
            // Replay each captured action=17 step with its full response detail.
            for step in &pending_ffi_steps {
                fh.step_ffi(db, &step.step_name, "info", "ffi", "ok",
                    step.elapsed_ms, &step.message, Some(&step.detail)).await;
            }
            Some(fh)
        } else {
            // Fallback: batch arrived before any action=17 step was captured.
            // Create a 2-step flow with a synthetic ffi_poll step.
            let fh = crate::logging::flow::FlowHandle::start(
                db, "TRENDLOG_POLL", "realtime", 2,
                Some(&format!("device={} panels={:?} pts={} interval={}s",
                    flow_device, polled_panels, flow_pts, flow_interval)),
            ).await;
            fh.step(db, "ffi_poll", "info", "vue_frontend", "ok", 0,
                &format!("action=17 GET_WEBVIEW_LIST — device={} panels={:?} pts={} (steps not captured)",
                    flow_device, polled_panels, flow_pts),
                None).await;
            Some(fh)
        }
    } else { None };

    if state.server_db_enabled && !state.server_db_connected {
        if crate::server_db_writer::get_server_mssql_pool().is_none() {
            let blocked_info =
                "[Routes] Realtime batch save blocked - center DB enabled but not connected";
            if let Some(db) = log_db.as_ref() {
                crate::logging::service::emit_app_log(
                    db,
                    "error",
                    "T3_Webview_API",
                    Some("trendlog_routes"),
                    None,
                    blocked_info,
                    None,
                )
                .await;
            }
            eprintln!("{}", blocked_info);
            if let (Some(ref db), Some(ref fh)) = (&log_db, &flow_opt) {
                fh.step(db, "batch_save", "error", "api", "blocked", 0,
                    "blocked — center DB enabled but not connected", None).await;
                fh.done(db, "blocked").await;
            }
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "success": false,
                    "error": "Center DB is enabled but not connected",
                    "hint": "Check server database config/connection and restart API service"
                })),
            ));
        }
        eprintln!("[Routes] Batch save: using runtime-reconnected MSSQL pool");
    }

    // ── MSSQL branch — uses startup pool or runtime-reconnected pool ──
    let effective_mssql_pool = state.mssql_pool.as_ref()
        .or_else(|| crate::server_db_writer::get_server_mssql_pool());
    if let Some(pool) = effective_mssql_pool {
        use crate::server_db::mssql_trendlog_service;
        if let Some(db) = log_db.as_ref() {
            crate::logging::service::emit_app_log(
                db,
                "info",
                "T3_Webview_API",
                Some("trendlog_routes"),
                None,
                "[Routes] Realtime batch save target: CENTER DB (MSSQL)",
                None,
            )
            .await;
        }
        let batch: Vec<mssql_trendlog_service::RealtimeDataPoint> = payload
            .iter()
            .map(|p| mssql_trendlog_service::RealtimeDataPoint {
                serial_number: p.serial_number,
                panel_id: p.panel_id,
                point_id: p.point_id.clone(),
                point_index: p.point_index,
                point_type: p.point_type.clone(),
                value: p.value.clone(),
                range_field: p.range_field.clone(),
                digital_analog: p.digital_analog.clone(),
                units: p.units.clone(),
            })
            .collect();
        let rows = mssql_trendlog_service::save_realtime_batch(pool, &batch)
            .await
            .map_err(|e| {
                eprintln!("MSSQL batch save error: {}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({
                        "success": false,
                        "error": "MSSQL batch save failed",
                        "details": e.to_string()
                    })),
                )
            })?;
        if let (Some(ref db), Some(ref fh)) = (&log_db, &flow_opt) {
            fh.step(db, "batch_save", "info", "mssql", "ok",
                t0.elapsed().as_millis() as i64,
                &format!("{} rows saved — device={} panel={} pts={} via MSSQL",
                    rows, flow_device, flow_panel, flow_pts), None).await;
            fh.done(db, "ok").await;
        }
        return Ok(Json(json!({
            "rows_affected": rows,
            "message": "Realtime trendlog batch data saved successfully"
        })));
    }

    // ── SeaORM branch ──
    if state.server_db_enabled {
        if let Some(db) = log_db.as_ref() {
            crate::logging::service::emit_app_log(
                db,
                "info",
                "T3_Webview_API",
                Some("trendlog_routes"),
                None,
                "[Routes] Realtime batch save target: CENTER DB (SeaORM backend)",
                None,
            )
            .await;
        }
    } else {
        if let Some(db) = log_db.as_ref() {
            crate::logging::service::emit_app_log(
                db,
                "info",
                "T3_Webview_API",
                Some("trendlog_routes"),
                None,
                "[Routes] Realtime batch save target: LOCAL SQLite",
                None,
            )
            .await;
        }
    }
    let db_connection = match state.t3_device_conn.as_ref() {
        Some(conn) => conn.lock().await.clone(),
        None => {
            if state.server_db_enabled {
                if let (Some(ref db), Some(ref fh)) = (&log_db, &flow_opt) {
                    fh.step(db, "batch_save", "error", "api", "blocked", 0,
                        "blocked — center DB enabled but t3_device_conn unavailable", None).await;
                    fh.done(db, "blocked").await;
                }
                return Err((
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({
                        "success": false,
                        "error": "Center DB is enabled but not connected",
                        "hint": "Check server database config/connection and restart API service"
                    })),
                ));
            }
            match crate::db_connection::establish_t3_device_connection().await {
                Ok(conn) => conn,
                Err(_) => {
                    eprintln!("T3000 local device database unavailable");
                    return Err((
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({
                            "success": false,
                            "error": crate::app_config::brand_text("T3000 device database unavailable")
                        })),
                    ));
                }
            }
        }
    };

    let payload_preview_points = payload
        .iter()
        .take(20)
        .map(|p| {
            serde_json::json!({
                "point_id": p.point_id,
                "point_type": p.point_type,
                "value": p.value,
            })
        })
        .collect::<Vec<_>>();

    match T3TrendlogDataService::save_realtime_batch(&db_connection, payload).await {
        Ok(rows_affected) => {
            let success_info = format!(
                "[Routes] Realtime batch save successful - {} rows affected",
                rows_affected
            );
            crate::logging::service::emit_app_log(
                &db_connection,
                "info",
                "T3_Webview_API",
                Some("trendlog_routes"),
                None,
                &success_info,
                None,
            )
            .await;

            if let (Some(ref db), Some(ref fh)) = (&log_db, &flow_opt) {
                // Build payload summary for detail file
                let payload_summary = serde_json::to_string_pretty(&serde_json::json!({
                    "pts": flow_pts,
                    "device": flow_device,
                    "panel": flow_panel,
                    "interval_s": flow_interval,
                    "rows_saved": rows_affected,
                    "points": payload_preview_points,
                })).unwrap_or_default();
                fh.step(db, "batch_save", "info", "db", "ok",
                    t0.elapsed().as_millis() as i64,
                    &format!("{} rows saved in {}ms — device={} panel={} pts={}",
                        rows_affected, t0.elapsed().as_millis(), flow_device, flow_panel, flow_pts),
                    Some(&payload_summary)).await;
                fh.done(db, "ok").await;
            }
            Ok(Json(json!({
                "rows_affected": rows_affected,
                "message": "Realtime trendlog batch data saved successfully"
            })))
        },
        Err(error) => {
            let error_info = format!(
                "[Routes] Realtime batch save FAILED - Error: {:?}",
                error
            );
            crate::logging::service::emit_app_log(
                &db_connection,
                "error",
                "T3_Webview_API",
                Some("trendlog_routes"),
                None,
                &error_info,
                None,
            )
            .await;

            eprintln!("[Routes] Realtime batch save error details: {:?}", error);
            if let (Some(ref db), Some(ref fh)) = (&log_db, &flow_opt) {
                fh.step(db, "batch_save", "error", "db", "error",
                    t0.elapsed().as_millis() as i64,
                    &format!("batch save failed — device={} panel={}: {:?}",
                        flow_device, flow_panel, error), None).await;
                fh.done(db, "error").await;
            }
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "success": false,
                    "error": "Realtime trendlog batch save failed",
                    "details": format!("{:?}", error)
                })),
            ))
        }
    }
}

/// Cleanup old trendlog data
pub(crate) async fn cleanup_old_trendlog_data(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let days_to_keep = params.get("days")
        .and_then(|d| d.parse::<i64>().ok())
        .unwrap_or(30); // Default keep 30 days

    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_trendlog_service;
        let rows_deleted = mssql_trendlog_service::cleanup_old_data(pool, device_id, days_to_keep)
            .await
            .map_err(|e| { eprintln!("MSSQL cleanup error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "rows_deleted": rows_deleted,
            "days_kept": days_to_keep,
            "message": "Old trendlog data cleaned up successfully"
        })));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogDataService::cleanup_old_data(&db, device_id, days_to_keep).await {
        Ok(rows_deleted) => Ok(Json(json!({
            "rows_deleted": rows_deleted,
            "days_kept": days_to_keep,
            "message": "Old trendlog data cleaned up successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// ============================================================================
// PROJECT POINT VIEW ENDPOINTS
// ============================================================================

