use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
};
use sea_orm::{Statement, ConnectionTrait};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use super::super::*;

/// Get all records from a specific table
pub(crate) async fn get_table_records(
    State(state): State<T3AppState>,
    Path(table): Path<String>,
    Query(params): Query<QueryParams>,
) -> Result<Json<Value>, StatusCode> {
    let page = params.page.unwrap_or(1);
    let per_page = params.per_page.unwrap_or(10);

    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;

        let data = if let Some(search) = &params.search {
            mssql_generic_crud::search_rows(pool, &table, search, page, per_page)
                .await
                .map_err(|e| { eprintln!("MSSQL search error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?
        } else {
            mssql_generic_crud::select_all(pool, &table, page, per_page)
                .await
                .map_err(|e| { eprintln!("MSSQL select error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?
        };
        return Ok(Json(json!({
            "data": data,
            "message": format!("Retrieved {} records from {}", data.len(), table),
            "total": data.len()
        })));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);
    let backend = db.get_database_backend();

    let table = allowlisted_table(&table)?;
    let offset = (page - 1) * per_page;

    let statement = if let Some(search) = &params.search {
        let pattern = format!("%{}%", search);
        let query = format!(
            "SELECT * FROM {} WHERE name LIKE {} OR label LIKE {} LIMIT {} OFFSET {}",
            table, bind_placeholder(backend, 1), bind_placeholder(backend, 2), per_page, offset
        );
        Statement::from_sql_and_values(
            backend,
            query,
            [sea_orm::Value::from(pattern.clone()), sea_orm::Value::from(pattern)],
        )
    } else {
        Statement::from_string(backend, format!(
            "SELECT * FROM {} LIMIT {} OFFSET {}",
            table, per_page, offset
        ))
    };

    match db.query_all(statement).await {
        Ok(rows) => {
            let data: Vec<Value> = rows.into_iter().map(|row| {
                let mut obj = serde_json::Map::new();
            for column in row.column_names().iter() {
                    if let Ok(value) = row.try_get::<serde_json::Value>("", column) {
                        obj.insert(column.to_string(), value);
                    }
                }
                Value::Object(obj)
            }).collect();

            Ok(Json(json!({
                "data": data,
                "message": format!("Retrieved {} records from {}", data.len(), table),
                "total": data.len()
            })))
        }
        Err(e) => {
            eprintln!("Database error: {}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Get count of records in a specific table
pub(crate) async fn get_table_count(
    State(state): State<T3AppState>,
    Path(table): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;

        let count = mssql_generic_crud::count_rows(pool, &table)
            .await
            .map_err(|e| { eprintln!("MSSQL count error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "count": count,
            "table": table,
            "message": format!("Table {} has {} records", table, count)
        })));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);
    let table = allowlisted_table(&table)?;

    let query = format!("SELECT COUNT(*) as count FROM {}", table);

    match db.query_one(Statement::from_string(db.get_database_backend(), query)).await {
        Ok(Some(row)) => {
            let count: i64 = row.try_get("", "count").unwrap_or(0);
            Ok(Json(json!({
                "count": count,
                "table": table,
                "message": format!("Table {} has {} records", table, count)
            })))
        }
        Ok(None) => Ok(Json(json!({
            "count": 0,
            "table": table,
            "message": format!("Table {} is empty", table)
        }))),
        Err(e) => {
            eprintln!("Database error: {}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Create a new record in a specific table
pub(crate) async fn create_table_record(
    State(state): State<T3AppState>,
    Path(table): Path<String>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite write (always, primary) ──
    let db = get_t3_device_conn!(state);
    let table = allowlisted_table(&table)?;
    let backend = db.get_database_backend();
    let sqlite_result = if let Some(obj) = payload.as_object() {
        let known_columns = table_column_names(&db, table).await?;
        let fields = resolve_payload_columns(obj, &known_columns)?;
        if fields.is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
        let columns: Vec<&str> = fields.iter().map(|(c, _)| c.as_str()).collect();
        let placeholders: Vec<String> = (1..=fields.len()).map(|i| bind_placeholder(backend, i)).collect();
        let query = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            table, columns.join(", "), placeholders.join(", ")
        );
        let values = fields.into_iter().map(|(_, v)| v);
        db.execute(Statement::from_sql_and_values(backend, query, values)).await
    } else {
        return Err(StatusCode::BAD_REQUEST);
    };

    // ── MSSQL write (if center DB active, best-effort) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::insert_row(pool, &table, &payload).await;
    }

    match sqlite_result {
        Ok(result) => Ok(Json(json!({
            "message": format!("Record created successfully in {}", table),
            "id": result.last_insert_id(),
            "table": table
        }))),
        Err(e) => {
            eprintln!("Database error: {}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Update a record in a specific table
pub(crate) async fn update_table_record(
    State(state): State<T3AppState>,
    Path((table, id)): Path<(String, i32)>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite write (always, primary) ──
    let db = get_t3_device_conn!(state);
    let table = allowlisted_table(&table)?;
    let backend = db.get_database_backend();
    let sqlite_result = if let Some(obj) = payload.as_object() {
        let known_columns = table_column_names(&db, table).await?;
        let fields = resolve_payload_columns(obj, &known_columns)?;
        if fields.is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
        let updates: Vec<String> = fields
            .iter()
            .enumerate()
            .map(|(i, (column, _))| format!("{} = {}", column, bind_placeholder(backend, i + 1)))
            .collect();
        let query = format!(
            "UPDATE {} SET {} WHERE id = {}",
            table, updates.join(", "), bind_placeholder(backend, fields.len() + 1)
        );
        let values = fields
            .into_iter()
            .map(|(_, v)| v)
            .chain(std::iter::once(sea_orm::Value::from(id)));
        db.execute(Statement::from_sql_and_values(backend, query, values)).await
    } else {
        return Err(StatusCode::BAD_REQUEST);
    };

    // ── MSSQL write (if center DB active, best-effort) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::update_row(pool, &table, id, &payload).await;
    }

    match sqlite_result {
        Ok(_) => Ok(Json(json!({
            "message": format!("Record {} updated successfully in {}", id, table),
            "id": id,
            "table": table
        }))),
        Err(e) => {
            eprintln!("Database error: {}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Delete a record from a specific table
pub(crate) async fn delete_table_record(
    State(state): State<T3AppState>,
    Path((table, id)): Path<(String, i32)>,
) -> Result<Json<Value>, StatusCode> {
    // ── SQLite delete (always, primary) ──
    let db = get_t3_device_conn!(state);
    let table = allowlisted_table(&table)?;
    let backend = db.get_database_backend();
    let query = format!("DELETE FROM {} WHERE id = {}", table, bind_placeholder(backend, 1));
    let sqlite_result = db
        .execute(Statement::from_sql_and_values(backend, query, [sea_orm::Value::from(id)]))
        .await;

    // ── MSSQL delete (if center DB active, best-effort) ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let _ = mssql_generic_crud::delete_row(pool, &table, id).await;
    }

    match sqlite_result {
        Ok(_) => Ok(Json(json!({
            "message": format!("Record {} deleted successfully from {}", id, table),
            "id": id,
            "table": table
        }))),
        Err(e) => {
            eprintln!("Database error: {}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

// ============================================================================
// TRENDLOG DATA HANDLERS - For TrendLog IndexPage.vue historical data integration
// ============================================================================

