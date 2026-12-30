use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
};
use sea_orm::{Statement, ConnectionTrait};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use super::super::*;

// Get database status and table information
pub(crate) async fn get_database_status(State(state): State<T3AppState>) -> Result<Json<DatabaseInfo>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let table_names = mssql_generic_crud::list_tables(pool)
            .await
            .map_err(|e| { eprintln!("MSSQL list tables error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        let tables: Vec<TableInfo> = table_names.into_iter().map(|name| {
            let description = match name.as_str() {
                "DEVICES" => "T3000 devices and nodes (main device table)",
                "INPUTS" => "Input points and sensors",
                "OUTPUTS" => "Output points and actuators",
                "VARIABLES" => "Variable points and calculated values",
                "PROGRAMS" => "Control programs and logic",
                "SCHEDULES" => "Time schedules and operations",
                "PID_TABLE" => "PID controllers and loops",
                "HOLIDAYS" => "Holiday schedules and exceptions",
                "GRAPHICS" => "Graphical displays and layouts",
                "ALARMS" => "Alarm conditions and notifications",
                "ALARM_LOG" => "Alarm log (16 records)",
                "MONITORDATA" => "Real-time monitoring data",
                "TRENDLOGS" => "Trend log configurations",
                "TRENDLOG_INPUTS" => "Trend log input point configurations",
                "TRENDLOG_DATA" => "Historical trend data",
                "HAYSTACK_ENTITY" => "Normalized Haystack entity cache",
                "TRENDLOG_POINT_SETS" => "Saved point sets for Trend Logs Point Sets workspace",
                _ => "Database table",
            };
            TableInfo { name, description: crate::app_config::brand_text(description) }
        }).collect();
        return Ok(Json(DatabaseInfo {
            status: "connected".to_string(),
            tables,
            connection_type: "MSSQL Center Database".to_string(),
        }));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);
    let backend = db.get_database_backend();

    // Get list of tables from database (backend-aware)
    let tables_query = Statement::from_string(
        backend,
        list_tables_sql(backend)
    );

    let tables_result = db.query_all(tables_query).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut tables = Vec::new();
    for row in tables_result {
        let table_name: String = row.try_get("", "name")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let description = match table_name.as_str() {
            "DEVICES" => "T3000 devices and nodes (main device table)",
            "INPUTS" => "Input points and sensors",
            "OUTPUTS" => "Output points and actuators",
            "VARIABLES" => "Variable points and calculated values",
            "PROGRAMS" => "Control programs and logic",
            "SCHEDULES" => "Time schedules and operations",
            "PID_TABLE" => "PID controllers and loops",
            "HOLIDAYS" => "Holiday schedules and exceptions",
            "GRAPHICS" => "Graphical displays and layouts",
            "ALARMS" => "Alarm conditions and notifications",
            "ALARM_LOG" => "Alarm log (16 records)",
            "MONITORDATA" => "Real-time monitoring data",
            "TRENDLOGS" => "Trend log configurations",
            "TRENDLOG_INPUTS" => "Trend log input point configurations",
            "TRENDLOG_DATA" => "Historical trend data",
            "HAYSTACK_ENTITY" => "Normalized Haystack entity cache",
            "TRENDLOG_POINT_SETS" => "Saved point sets for Trend Logs Point Sets workspace",
            _ => "Database table",
        };

        tables.push(TableInfo {
            name: table_name,
            description: crate::app_config::brand_text(description),
        });
    }

    Ok(Json(DatabaseInfo {
        status: "connected".to_string(),
        tables,
        connection_type: crate::app_config::brand_text("WebView T3000 Database").to_string(),
    }))
}

// Execute a query on the specified table
pub(crate) async fn get_table_data(
    State(state): State<T3AppState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<QueryResult>, StatusCode> {
    let table_name = params.table.clone().unwrap_or_else(|| "DEVICES".to_string());
    let sqlite_first_table = matches!(table_name.as_str(), "TRENDLOGS" | "TRENDLOG_INPUTS");

    // ── MSSQL branch (non-trendlog tables stay MSSQL-first) ──
    if let Some(pool) = &state.mssql_pool {
        if !sqlite_first_table {
            use crate::server_db::mssql_generic_crud;
            let page = params.page.unwrap_or(1);
            let per_page = params.per_page.unwrap_or(10);
            let data = if let Some(search) = &params.search {
                mssql_generic_crud::search_rows(pool, &table_name, search, page, per_page)
                    .await
                    .map_err(|e| { eprintln!("MSSQL search error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?
            } else {
                mssql_generic_crud::select_all(pool, &table_name, page, per_page)
                    .await
                    .map_err(|e| { eprintln!("MSSQL select error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?
            };
            let data_len = data.len();
            return Ok(Json(QueryResult {
                data,
                message: format!("Retrieved {} records from {}", data_len, table_name),
            }));
        }
    }

    // ── SeaORM branch (TRENDLOGS/TRENDLOG_INPUTS are SQLite-first) ──
    let db = get_t3_device_conn!(state);
    let backend = db.get_database_backend();
    let page = params.page.unwrap_or(1);
    let per_page = params.per_page.unwrap_or(10);
    let offset = (page - 1) * per_page;

    // Validate table name to prevent SQL injection
    let valid_tables = get_valid_table_names();

    if !valid_tables.contains(&table_name.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let statement = if let Some(search) = params.search {
        // Use table-specific search logic based on table structure
        let search_columns: &[&str] = match table_name.as_str() {
            "DEVICES" => &["SerialNumber", "Product_Name", "Description"],
            "INPUTS" | "OUTPUTS" | "VARIABLES" => &["nSerialNumber", "Full_Label"],
            _ => &["rowid"],
        };
        let pattern = format!("%{}%", search);
        let filter = search_columns
            .iter()
            .enumerate()
            .map(|(i, col)| format!("CAST({} AS TEXT) LIKE {}", col, bind_placeholder(backend, i + 1)))
            .collect::<Vec<_>>()
            .join(" OR ");
        let query = format!(
            "SELECT * FROM {} WHERE {} LIMIT {} OFFSET {}",
            table_name, filter, per_page, offset
        );
        let values = search_columns.iter().map(|_| sea_orm::Value::from(pattern.clone()));
        Statement::from_sql_and_values(backend, query, values)
    } else {
        Statement::from_string(backend, format!(
            "SELECT * FROM {} LIMIT {} OFFSET {}",
            table_name, per_page, offset
        ))
    };

    let results = db.query_all(statement).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Get column names for the table (backend-aware)
    let columns_query = column_names_sql(backend, &table_name);
    let column_statement = Statement::from_string(backend, columns_query);
    let column_results = db.query_all(column_statement).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut column_names = Vec::new();
    for column_row in column_results {
        if let Ok(column_name) = column_row.try_get::<String>("", "name") {
            column_names.push(column_name);
        }
    }

    let mut data = Vec::new();
    for row in results {
        let mut row_data = serde_json::Map::new();

        // Extract all columns dynamically using index - same as export_table
        for (index, column_name) in column_names.iter().enumerate() {
            if let Ok(value) = row.try_get_by_index::<Option<String>>(index) {
                row_data.insert(column_name.clone(), json!(value));
            } else if let Ok(int_value) = row.try_get_by_index::<Option<i32>>(index) {
                row_data.insert(column_name.clone(), json!(int_value));
            }
        }

        data.push(Value::Object(row_data));
    }

    let data_len = data.len();
    Ok(Json(QueryResult {
        data,
        message: format!("Retrieved {} records from {}", data_len, table_name),
    }))
}

// Create new record (simplified version)
pub(crate) async fn create_record(
    State(state): State<T3AppState>,
    Path(table): Path<String>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let id = mssql_generic_crud::insert_row(pool, &table, &payload)
            .await
            .map_err(|e| { eprintln!("MSSQL insert error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "message": format!("Record created in {}", table),
            "id": id,
            "table": table
        })));
    }

    // ── SeaORM branch ──
    let _db = get_t3_device_conn!(state);

    // Validate table name
    let valid_tables = get_valid_table_names();

    if !valid_tables.contains(&table.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }

    // For now, return a success message indicating the table and payload received
    Ok(Json(json!({
        "message": format!("Create operation for table {} received", table),
        "payload": payload,
        "status": "pending_implementation"
    })))
}

// Update existing record (simplified version)
pub(crate) async fn update_record(
    State(state): State<T3AppState>,
    Path((table, id)): Path<(String, i32)>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let rows = mssql_generic_crud::update_row(pool, &table, id, &payload)
            .await
            .map_err(|e| { eprintln!("MSSQL update error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "message": format!("Record {} updated in {}", id, table),
            "id": id,
            "table": table,
            "rows_affected": rows
        })));
    }

    // ── SeaORM branch ──
    let _db = get_t3_device_conn!(state);

    // Validate table name
    let valid_tables = get_valid_table_names();

    if !valid_tables.contains(&table.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }

    Ok(Json(json!({
        "message": format!("Update operation for table {} record {} received", table, id),
        "payload": payload,
        "status": "pending_implementation"
    })))
}

// Delete record (simplified version)
pub(crate) async fn delete_record(
    State(state): State<T3AppState>,
    Path((table, id)): Path<(String, i32)>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let rows = mssql_generic_crud::delete_row(pool, &table, id)
            .await
            .map_err(|e| { eprintln!("MSSQL delete error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "message": format!("Record {} deleted from {}", id, table),
            "id": id,
            "table": table,
            "rows_affected": rows
        })));
    }

    // ── SeaORM branch ──
    let _db = get_t3_device_conn!(state);

    // Validate table name
    let valid_tables = get_valid_table_names();

    if !valid_tables.contains(&table.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }

    Ok(Json(json!({
        "message": format!("Delete operation for table {} record {} received", table, id),
        "status": "pending_implementation"
    })))
}

// Get table data for a specific device by serial number
pub(crate) async fn get_device_table_data(
    State(state): State<T3AppState>,
    Path((serial, table)): Path<(String, String)>,
) -> Result<Json<QueryResult>, StatusCode> {
    // TRENDLOGS and TRENDLOG_INPUTS are always tried from local SQLite first.
    // On local/standalone PCs, SQLite has all the data.
    // On server/client PCs with MSSQL, SQLite may be empty while MSSQL has the data,
    // so we fall back to MSSQL when SQLite returns 0 rows.
    let sqlite_first_table = matches!(table.as_str(), "TRENDLOGS" | "TRENDLOG_INPUTS");

    // ── MSSQL branch (non-SQLite-first tables) ──
    if let Some(pool) = &state.mssql_pool {
        if !sqlite_first_table {
            use crate::server_db::mssql_generic_crud;
            let serial_number: i32 = serial.parse().map_err(|_| StatusCode::BAD_REQUEST)?;
            let data = mssql_generic_crud::select_by_device(pool, &table, serial_number)
                .await
                .map_err(|e| { eprintln!("MSSQL device table error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
            let data_len = data.len();
            return Ok(Json(QueryResult {
                data,
                message: format!("Retrieved {} records from {} for device {}", data_len, table, serial),
            }));
        }
    }

    // ── SeaORM branch (SQLite-first) ──
    let db = get_t3_device_conn!(state);
    let backend = db.get_database_backend();

    // Validate table name to prevent SQL injection
    let valid_tables = get_valid_table_names();

    if !valid_tables.contains(&table.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }

    // Query table data filtered by SerialNumber
    let query = format!(
        "SELECT * FROM {} WHERE SerialNumber = {}",
        table, bind_placeholder(backend, 1)
    );

    let serial_value = match serial.parse::<i64>() {
        Ok(n) => sea_orm::Value::from(n),
        Err(_) => sea_orm::Value::from(serial.clone()),
    };
    let statement = Statement::from_sql_and_values(backend, query, [serial_value]);
    let results = db.query_all(statement).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Get column names for the table (backend-aware)
    let columns_query = column_names_sql(backend, &table);
    let column_statement = Statement::from_string(backend, columns_query);
    let column_results = db.query_all(column_statement).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut column_names = Vec::new();
    for column_row in column_results {
        if let Ok(column_name) = column_row.try_get::<String>("", "name") {
            column_names.push(column_name);
        }
    }

    let mut data = Vec::new();
    for row in results {
        let mut row_data = serde_json::Map::new();

        // Extract all columns dynamically using index
        for (index, column_name) in column_names.iter().enumerate() {
            if let Ok(value) = row.try_get_by_index::<Option<String>>(index) {
                row_data.insert(column_name.clone(), json!(value));
            } else if let Ok(int_value) = row.try_get_by_index::<Option<i32>>(index) {
                row_data.insert(column_name.clone(), json!(int_value));
            }
        }

        data.push(Value::Object(row_data));
    }

    let data_len = data.len();

    // ── MSSQL fallback for SQLite-first tables (e.g. TRENDLOG_INPUTS) ──
    // On server/client PCs the local SQLite may be empty while MSSQL holds the data.
    // Only fall back when SQLite returned nothing and a pool is active.
    if data_len == 0 && sqlite_first_table {
        if let Some(pool) = &state.mssql_pool {
            use crate::server_db::mssql_generic_crud;
            if let Ok(serial_number) = serial.parse::<i32>() {
                if let Ok(mssql_data) = mssql_generic_crud::select_by_device(pool, &table, serial_number).await {
                    if !mssql_data.is_empty() {
                        let mssql_len = mssql_data.len();
                        return Ok(Json(QueryResult {
                            data: mssql_data,
                            message: format!("Retrieved {} records from {} for device {} (MSSQL fallback)", mssql_len, table, serial),
                        }));
                    }
                }
            }
        }
    }

    Ok(Json(QueryResult {
        data,
        message: format!("Retrieved {} records from {} for device {}", data_len, table, serial),
    }))
}

// Export table data (simplified version)
pub(crate) async fn export_table(
    State(state): State<T3AppState>,
    Path(table): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let data = mssql_generic_crud::select_all(pool, &table, 1, 100_000)
            .await
            .map_err(|e| { eprintln!("MSSQL export error: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        return Ok(Json(json!({
            "table": table,
            "data": data,
            "exported_at": chrono::Utc::now().to_rfc3339(),
            "count": data.len()
        })));
    }

    // ── SeaORM branch ──
    let db = get_t3_device_conn!(state);
    let backend = db.get_database_backend();

    // Validate table name
    let valid_tables = get_valid_table_names();

    if !valid_tables.contains(&table.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let query = format!("SELECT * FROM {}", table);
    let statement = Statement::from_string(backend, query);
    let results = db.query_all(statement).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Get column names for the table (backend-aware)
    let columns_query = column_names_sql(backend, &table);
    let column_statement = Statement::from_string(backend, columns_query);
    let column_results = db.query_all(column_statement).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut column_names = Vec::new();
    for column_row in column_results {
        if let Ok(column_name) = column_row.try_get::<String>("", "name") {
            column_names.push(column_name);
        }
    }

    let mut data = Vec::new();
    for row in results {
        let mut row_data = serde_json::Map::new();

        // Extract all columns dynamically using index
        for (index, column_name) in column_names.iter().enumerate() {
            if let Ok(value) = row.try_get_by_index::<Option<String>>(index) {
                row_data.insert(column_name.clone(), json!(value));
            } else if let Ok(int_value) = row.try_get_by_index::<Option<i32>>(index) {
                row_data.insert(column_name.clone(), json!(int_value));
            }
        }

        data.push(Value::Object(row_data));
    }

    Ok(Json(json!({
        "table": table,
        "data": data,
        "exported_at": chrono::Utc::now().to_rfc3339(),
        "count": data.len()
    })))
}

// Import table data (simplified version)
pub(crate) async fn import_table(
    State(state): State<T3AppState>,
    Path(table): Path<String>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    // ── MSSQL branch ──
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;
        let data = payload.get("data")
            .and_then(|d| d.as_array())
            .ok_or(StatusCode::BAD_REQUEST)?;
        let mut inserted = 0u64;
        for row in data {
            match mssql_generic_crud::insert_row(pool, &table, row).await {
                Ok(_) => inserted += 1,
                Err(e) => eprintln!("MSSQL import row error: {}", e),
            }
        }
        return Ok(Json(json!({
            "message": format!("Imported {} rows into {}", inserted, table),
            "rows_imported": inserted,
            "table": table
        })));
    }

    // ── SeaORM branch ──
    let _db = get_t3_device_conn!(state);

    // Validate table name
    let valid_tables = get_valid_table_names();

    if !valid_tables.contains(&table.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let data = payload.get("data")
        .and_then(|d| d.as_array())
        .ok_or(StatusCode::BAD_REQUEST)?;

    Ok(Json(json!({
        "message": format!("Import operation for table {} received", table),
        "rows_to_import": data.len(),
        "status": "pending_implementation"
    })))
}

