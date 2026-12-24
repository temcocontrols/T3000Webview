use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::t3_device::schedules_service::{T3ScheduleService, CreateScheduleRequest, UpdateScheduleRequest};
use super::super::*;

pub(crate) async fn get_schedules_by_device(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ScheduleService::get_schedules_by_device(&db, device_id).await {
        Ok(schedules) => Ok(Json(json!({
            "schedules": schedules,
            "count": schedules.len(),
            "device_id": device_id,
            "message": "Schedules retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_schedule_stats(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ScheduleService::get_schedule_stats_by_device(&db, device_id).await {
        Ok(stats) => Ok(Json(json!({
            "data": stats,
            "message": "Schedule statistics retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_all_schedules(
    State(state): State<T3AppState>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ScheduleService::get_all_schedules_with_device_info(&db).await {
        Ok(schedules) => Ok(Json(json!({
            "schedules": schedules,
            "count": schedules.len(),
            "message": "All schedules retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn create_schedule(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateScheduleRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3ScheduleService::create_schedule(&db, payload).await;

    // ── MSSQL write (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::insert_row(pool, "SCHEDULES", &json_payload).await;
    }

    match sqlite_result {
        Ok(schedule) => Ok(Json(json!({
            "schedule": schedule,
            "message": "Schedule created successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_schedule_by_id(
    State(state): State<T3AppState>,
    Path((device_id, schedule_id)): Path<(i32, String)>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    // Since schedules don't have a separate get by ID method, let's get all and filter
    match T3ScheduleService::get_schedules_by_device(&db, device_id).await {
        Ok(schedules) => {
            let schedule = schedules.into_iter()
                .find(|s| s.schedule_id.as_ref() == Some(&schedule_id));

            match schedule {
                Some(schedule) => Ok(Json(json!({
                    "schedule": schedule,
                    "message": "Schedule found"
                }))),
                None => Err(StatusCode::NOT_FOUND)
            }
        },
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn update_schedule(
    State(state): State<T3AppState>,
    Path((device_id, schedule_id)): Path<(i32, String)>,
    Json(payload): Json<UpdateScheduleRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always, primary) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3ScheduleService::update_schedule(&db, device_id, schedule_id.clone(), payload).await;

    // ── MSSQL write (if center DB active, best-effort) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        if let Ok(all) = mssql_generic_crud::select_by_device(pool, "SCHEDULES", device_id).await {
            let found = all.iter().find(|s| {
                s.get("Schedule_ID").and_then(|v| v.as_str()) == Some(&schedule_id)
                    || s.get("schedule_id").and_then(|v| v.as_str()) == Some(&schedule_id)
            });
            if let Some(s) = found {
                let row_id = s.get("id").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let _ = mssql_generic_crud::update_row(pool, "SCHEDULES", row_id, &json_payload).await;
            }
        }
    }

    match sqlite_result {
        Ok(Some(schedule)) => Ok(Json(json!({
            "schedule": schedule,
            "message": "Schedule updated successfully"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn delete_schedule(
    State(state): State<T3AppState>,
    Path((device_id, schedule_id)): Path<(i32, String)>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite delete (always, primary) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3ScheduleService::delete_schedule(&db, device_id, schedule_id.clone()).await;

    // ── MSSQL delete (if center DB active, best-effort) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        if let Ok(all) = mssql_generic_crud::select_by_device(pool, "SCHEDULES", device_id).await {
            let found = all.iter().find(|s| {
                s.get("Schedule_ID").and_then(|v| v.as_str()) == Some(&schedule_id)
                    || s.get("schedule_id").and_then(|v| v.as_str()) == Some(&schedule_id)
            });
            if let Some(s) = found {
                let row_id = s.get("id").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let _ = mssql_generic_crud::delete_row(pool, "SCHEDULES", row_id).await;
            }
        }
    }

    match sqlite_result {
        Ok(true) => Ok(Json(json!({ "message": "Schedule deleted successfully" }))),
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// T3000 Programs Management Endpoints

