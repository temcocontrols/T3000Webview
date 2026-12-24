use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
};
use sea_orm::{EntityTrait, ColumnTrait, QueryFilter};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::entity::t3_device::trendlogs;
use crate::t3_device::trendlogs_service::{T3TrendlogService, CreateTrendlogRequest, UpdateTrendlogRequest};
use super::super::*;

pub(crate) async fn get_trendlogs_by_device(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let panel_param = params.get("panel_id").cloned();
    eprintln!(
        "[trendlogs] start device_id={} panel_id={:?} mssql_active={}",
        device_id,
        panel_param,
        state.mssql_pool.is_some()
    );

    // ── SQLite-first branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogService::get_trendlogs_by_device(&db, device_id).await {
        Ok(mut trendlogs) => {
            eprintln!(
                "[trendlogs] sqlite rows device_id={} rows_before_filter={}",
                device_id,
                trendlogs.len()
            );
            // Optional: filter by panel_id query parameter
            if let Some(panel_id_str) = params.get("panel_id") {
                if let Ok(panel_id) = panel_id_str.parse::<i32>() {
                    trendlogs.retain(|t| t.panel_id == panel_id);
                }
            }

            // Deduplicate by trendlog_id: keep the row with the highest panel_id
            // (real device panel) and delete duplicates from the database.
            let mut best: std::collections::HashMap<String, trendlogs::Model> = std::collections::HashMap::new();
            let mut duplicate_ids: Vec<i32> = Vec::new();

            for t in trendlogs.iter() {
                let key = t.trendlog_id.clone();
                if let Some(existing) = best.get(&key) {
                    // Keep whichever has higher panel_id; mark the other for deletion
                    if t.panel_id > existing.panel_id {
                        duplicate_ids.push(existing.id);
                        best.insert(key, t.clone());
                    } else {
                        duplicate_ids.push(t.id);
                    }
                } else {
                    best.insert(key, t.clone());
                }
            }

            // Clean up duplicates from the database
            if !duplicate_ids.is_empty() {
                let _ = trendlogs::Entity::delete_many()
                    .filter(trendlogs::Column::Id.is_in(duplicate_ids.clone()))
                    .exec(&*db)
                    .await;
                // Return only the deduplicated entries
                trendlogs.retain(|t| !duplicate_ids.contains(&t.id));
            }

            Ok(Json(json!({
                "trendlogs": trendlogs,
                "count": trendlogs.len(),
                "device_id": device_id,
                "message": "Trendlogs retrieved successfully"
            })))
        },
        Err(e) => {
            eprintln!(
                "[trendlogs] sqlite error device_id={} panel_id={:?} error={}",
                device_id,
                panel_param,
                e
            );

            // ── MSSQL fallback branch ──
            if let Some(pool) = &state.mssql_pool {
                use crate::server_db::mssql_generic_crud;
                let mut trendlogs = mssql_generic_crud::select_by_device(pool, "TRENDLOGS", device_id)
                    .await
                    .map_err(|err| { eprintln!("MSSQL get trendlogs fallback error: {}", err); StatusCode::INTERNAL_SERVER_ERROR })?;
                eprintln!(
                    "[trendlogs] mssql fallback rows device_id={} rows_before_filter={}",
                    device_id,
                    trendlogs.len()
                );

                if let Some(panel_id_str) = params.get("panel_id") {
                    if let Ok(panel_id) = panel_id_str.parse::<i64>() {
                        trendlogs.retain(|t| t.get("PanelId").and_then(|v| v.as_i64()) == Some(panel_id));
                    }
                }

                eprintln!(
                    "[trendlogs] mssql fallback success device_id={} panel_id={:?} rows_after_filter={}",
                    device_id,
                    panel_param,
                    trendlogs.len()
                );

                return Ok(Json(json!({
                    "trendlogs": trendlogs,
                    "count": trendlogs.len(),
                    "device_id": device_id,
                    "message": "Trendlogs retrieved successfully"
                })));
            }

            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub(crate) async fn get_trendlog_stats(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite-first branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogService::get_trendlog_stats_by_device(&db, device_id).await {
        Ok(stats) => Ok(Json(json!({
            "data": stats,
            "message": "Trendlog statistics retrieved successfully"
        }))),
        Err(e) => {
            eprintln!("[trendlog_stats] sqlite error device_id={} error={}", device_id, e);

            // ── MSSQL fallback branch ──
            if let Some(pool) = &state.mssql_pool {
                use crate::server_db::mssql_generic_crud;
                let trendlogs = mssql_generic_crud::select_by_device(pool, "TRENDLOGS", device_id)
                    .await
                    .map_err(|err| { eprintln!("MSSQL trendlog stats fallback error: {}", err); StatusCode::INTERNAL_SERVER_ERROR })?;
                let count = mssql_generic_crud::count_by_device(pool, "TRENDLOGS", device_id)
                    .await
                    .map_err(|err| { eprintln!("MSSQL trendlog count fallback error: {}", err); StatusCode::INTERNAL_SERVER_ERROR })?;
                return Ok(Json(json!({
                    "data": {
                        "total_trendlogs": count,
                        "trendlogs": trendlogs,
                    },
                    "message": "Trendlog statistics retrieved successfully"
                })));
            }

            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub(crate) async fn get_trendlogs_with_config(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let trendlogs = mssql_generic_crud::select_by_device(pool, "TRENDLOGS", device_id)
            .await
            .map_err(|e| { eprintln!("MSSQL trendlogs config error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "data": trendlogs,
            "message": "Trendlogs with configuration retrieved successfully"
        })));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogService::get_trendlogs_with_config(&db, device_id).await {
        Ok(trendlogs_config) => Ok(Json(json!({
            "data": trendlogs_config,
            "message": "Trendlogs with configuration retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_all_trendlogs(
    State(state): State<T3AppState>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let trendlogs = mssql_generic_crud::select_all(pool, "TRENDLOGS", 1, 10000)
            .await
            .map_err(|e| { eprintln!("MSSQL all trendlogs error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "trendlogs": trendlogs,
            "count": trendlogs.len(),
            "message": "All trendlogs retrieved successfully"
        })));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogService::get_all_trendlogs_with_device_info(&db).await {
        Ok(trendlogs) => Ok(Json(json!({
            "trendlogs": trendlogs,
            "count": trendlogs.len(),
            "message": "All trendlogs retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn create_trendlog(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateTrendlogRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3TrendlogService::create_trendlog(&db, payload).await;

    // ── MSSQL write (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::insert_row(pool, "TRENDLOGS", &json_payload).await;
    }

    match sqlite_result {
        Ok(trendlog) => Ok(Json(json!({
            "trendlog": trendlog,
            "message": "Trendlog created successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_trendlog_by_index(
    State(state): State<T3AppState>,
    Path((device_id, trendlog_index)): Path<(i32, String)>,
) -> Result<Json<Value>, StatusCode> {
    // NOTE: MSSQL branch intentionally removed — querying T3000's internal SQL Server
    // via Tiberius crashes T3000 under concurrent access. Trendlog metadata is already
    // synced to SQLite via FFI Action 17 refresh, so SQLite is always correct and safe.

    // ── SeaORM / SQLite branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogService::get_trendlog_by_index(&db, device_id, trendlog_index).await {
        Ok(Some(trendlog)) => Ok(Json(json!({
            "trendlog": trendlog,
            "message": "Trendlog found"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn update_trendlog(
    State(state): State<T3AppState>,
    Path((device_id, trendlog_index)): Path<(i32, String)>,
    Json(payload): Json<UpdateTrendlogRequest>,
) -> Result<Json<Value>, StatusCode> {
    // NOTE: MSSQL branch removed — same reason as get_trendlog_by_index.
    // Use FFI to update live device data; SQLite stores the synced copy.

    // ── SeaORM / SQLite branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogService::update_trendlog(&db, device_id, trendlog_index, payload).await {
        Ok(Some(trendlog)) => Ok(Json(json!({
            "trendlog": trendlog,
            "message": "Trendlog updated successfully"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn delete_trendlog(
    State(state): State<T3AppState>,
    Path((device_id, trendlog_index)): Path<(i32, String)>,
) -> Result<Json<Value>, StatusCode> {
    // NOTE: MSSQL branch removed — same reason as get_trendlog_by_index.

    // ── SeaORM / SQLite branch ──
    let db = get_t3_device_conn!(state);

    match T3TrendlogService::delete_trendlog(&db, device_id, trendlog_index).await {
        Ok(true) => Ok(Json(json!({
            "message": "Trendlog deleted successfully"
        }))),
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

