use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::t3_device::points_service::{T3PointsService, CreateInputPointRequest, CreateOutputPointRequest, CreateVariablePointRequest};
use super::super::*;

pub(crate) async fn get_input_points(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite — batch_save writes to local SQLite
    let db = get_t3_device_conn!(state);

    match T3PointsService::get_input_points_by_device(&db, device_id).await {
        Ok(points) => Ok(Json(json!({
            "input_points": points,
            "count": points.len(),
            "message": "Input points retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_output_points(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite — batch_save writes to local SQLite
    let db = get_t3_device_conn!(state);

    match T3PointsService::get_output_points_by_device(&db, device_id).await {
        Ok(points) => Ok(Json(json!({
            "output_points": points,
            "count": points.len(),
            "message": "Output points retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn get_variable_points(
    State(state): State<T3AppState>,
    Path(device_id): Path<i32>,
) -> Result<Json<Value>, StatusCode> {
    // Always read from local SQLite — batch_save writes to local SQLite
    let db = get_t3_device_conn!(state);

    match T3PointsService::get_variable_points_by_device(&db, device_id).await {
        Ok(points) => Ok(Json(json!({
            "variable_points": points,
            "count": points.len(),
            "message": "Variable points retrieved successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn create_input_point(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateInputPointRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3PointsService::create_input_point(&db, payload).await;

    // ── MSSQL write (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::insert_row(pool, "INPUTS", &json_payload).await;
    }

    match sqlite_result {
        Ok(point) => Ok(Json(json!({
            "input_point": point,
            "message": "Input point created successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn create_output_point(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateOutputPointRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3PointsService::create_output_point(&db, payload).await;

    // ── MSSQL write (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::insert_row(pool, "OUTPUTS", &json_payload).await;
    }

    match sqlite_result {
        Ok(point) => Ok(Json(json!({
            "output_point": point,
            "message": "Output point created successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub(crate) async fn create_variable_point(
    State(state): State<T3AppState>,
    Json(payload): Json<CreateVariablePointRequest>,
) -> Result<Json<Value>, StatusCode> {
    let json_payload = serde_json::to_value(&payload)
        .map_err(|e| { eprintln!("Serialize error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;

    // ── SQLite write (always) ──
    let db = get_t3_device_conn!(state);
    let sqlite_result = T3PointsService::create_variable_point(&db, payload).await;

    // ── MSSQL write (if center DB active) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::insert_row(pool, "VARIABLES", &json_payload).await;
    }

    match sqlite_result {
        Ok(point) => Ok(Json(json!({
            "variable_point": point,
            "message": "Variable point created successfully"
        }))),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// T3000 Schedules Management Endpoints

