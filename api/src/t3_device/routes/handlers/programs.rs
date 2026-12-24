use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::t3_device::programs_service::{T3ProgramService, CreateProgramRequest, UpdateProgramRequest};
use super::super::*;

pub(crate) async fn get_programs_by_device(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ProgramService::get_programs_by_device(&db, device_id).await {
        Ok(programs) => Ok(Json(json!({
            "programs": programs,
            "count": programs.len(),
            "device_id": device_id,
            "message": "Programs retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_program_stats(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ProgramService::get_program_stats_by_device(&db, device_id).await {
        Ok(stats) => Ok(Json(json!({
            "data": stats,
            "message": "Program statistics retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_programs_with_status(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ProgramService::get_programs_with_status(&db, device_id).await {
        Ok(programs_status) => Ok(Json(json!({
            "data": programs_status,
            "message": "Programs with status retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_all_programs(
    State(state): State<T3AppState>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ProgramService::get_all_programs_with_device_info(&db).await {
        Ok(programs) => Ok(Json(json!({
            "programs": programs,
            "count": programs.len(),
            "message": "All programs retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn create_program(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateProgramRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3ProgramService::create_program(&db, payload).await;

    // ── MSSQL write (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::insert_row(pool, "PROGRAMS", &json_payload).await;
    }

    match sqlite_result {
        Ok(program) => Ok(Json(json!({
            "program": program,
            "message": "Program created successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_program_by_id(
    State(state): State<T3AppState>,
    Path((device_id, program_id)): Path<(i32, String)>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite
    let db = get_t3_device_conn!(state);

    match T3ProgramService::get_program_by_id(&db, device_id, program_id).await {
        Ok(Some(program)) => Ok(Json(json!({
            "program": program,
            "message": "Program found"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn update_program(
    State(state): State<T3AppState>,
    Path((device_id, program_id)): Path<(i32, String)>,
    Json(payload): Json<UpdateProgramRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always, primary) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3ProgramService::update_program(&db, device_id, program_id.clone(), payload).await;

    // ── MSSQL write (if center DB active, best-effort) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        if let Ok(all) = mssql_generic_crud::select_by_device(pool, "PROGRAMS", device_id).await {
            let found = all.iter().find(|p| {
                p.get("Program_ID").and_then(|v| v.as_str()) == Some(&program_id)
                    || p.get("program_id").and_then(|v| v.as_str()) == Some(&program_id)
            });
            if let Some(p) = found {
                let row_id = p.get("id").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let _ = mssql_generic_crud::update_row(pool, "PROGRAMS", row_id, &json_payload).await;
            }
        }
    }

    match sqlite_result {
        Ok(Some(program)) => Ok(Json(json!({
            "program": program,
            "message": "Program updated successfully"
        }))),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn delete_program(
    State(state): State<T3AppState>,
    Path((device_id, program_id)): Path<(i32, String)>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite delete (always, primary) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3ProgramService::delete_program(&db, device_id, program_id.clone()).await;

    // ── MSSQL delete (if center DB active, best-effort) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        if let Ok(all) = mssql_generic_crud::select_by_device(pool, "PROGRAMS", device_id).await {
            let found = all.iter().find(|p| {
                p.get("Program_ID").and_then(|v| v.as_str()) == Some(&program_id)
                    || p.get("program_id").and_then(|v| v.as_str()) == Some(&program_id)
            });
            if let Some(p) = found {
                let row_id = p.get("id").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let _ = mssql_generic_crud::delete_row(pool, "PROGRAMS", row_id).await;
            }
        }
    }

    match sqlite_result {
        Ok(true) => Ok(Json(json!({ "message": "Program deleted successfully" }))),
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// T3000 Trendlogs Management Endpoints

