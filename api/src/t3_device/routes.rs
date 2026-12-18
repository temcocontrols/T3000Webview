use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::{delete, get, post, put},
    Router,
};
use sea_orm::{DatabaseBackend, Statement, ConnectionTrait, EntityTrait, ColumnTrait, QueryFilter, PaginatorTrait};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::t3_device::services::{T3DeviceService, CreateDeviceRequest, UpdateDeviceRequest, ScanMode};
use crate::t3_device::points_service::{T3PointsService, CreateInputPointRequest, CreateOutputPointRequest, CreateVariablePointRequest};
use crate::entity::t3_device::{input_points, output_points, variable_points, trendlogs};
use crate::t3_device::schedules_service::{T3ScheduleService, CreateScheduleRequest, UpdateScheduleRequest};
use crate::t3_device::programs_service::{T3ProgramService, CreateProgramRequest, UpdateProgramRequest};
use crate::t3_device::trendlogs_service::{T3TrendlogService, CreateTrendlogRequest, UpdateTrendlogRequest};
use crate::t3_device::trendlog_data_service::{T3TrendlogDataService, TrendlogHistoryRequest, CreateTrendlogDataRequest, SmartTrendlogRequest};
use crate::t3_device::trendlog_enhanced_routes::create_trendlog_enhanced_routes;
use crate::t3_device::trendlog_webmsg_routes::create_trendlog_webmsg_routes;
use crate::t3_device::input_update_routes::create_input_update_routes;
use crate::t3_device::output_update_routes::create_output_update_routes;
use crate::t3_device::variable_update_routes::create_variable_update_routes;
use crate::t3_device::input_batch_routes::create_input_batch_routes;
use crate::t3_device::output_batch_routes::create_output_batch_routes;
use crate::t3_device::variable_batch_routes::create_variable_batch_routes;
use crate::t3_device::programs_batch_routes::create_programs_batch_routes;
use crate::t3_device::schedules_batch_routes::create_schedules_batch_routes;
use crate::t3_device::holidays_batch_routes::create_holidays_batch_routes;
use crate::t3_device::pid_batch_routes::create_pid_batch_routes;
use crate::t3_device::graphics_batch_routes::create_graphics_batch_routes;
use crate::t3_device::input_refresh_routes::create_input_refresh_routes;
use crate::t3_device::output_refresh_routes::create_output_refresh_routes;
use crate::t3_device::variable_refresh_routes::create_variable_refresh_routes;
use crate::t3_device::program_refresh_routes::create_program_refresh_routes;
use crate::t3_device::pid_loop_refresh_routes::create_pid_loop_refresh_routes;
use crate::t3_device::schedule_refresh_routes::create_schedule_refresh_routes;
use crate::t3_device::holiday_refresh_routes::create_holiday_refresh_routes;
use crate::t3_device::alarm_refresh_routes::create_alarm_refresh_routes;
use crate::t3_device::trendlog_refresh_routes::create_trendlog_refresh_routes;
// New feature routes - Arrays, Conversion Tables, Users, Custom Units
use crate::t3_device::arrays_refresh_routes::create_arrays_refresh_routes;
use crate::t3_device::arrays_update_routes::create_arrays_update_routes;
use crate::t3_device::conversion_tables_refresh_routes::create_conversion_tables_refresh_routes;
use crate::t3_device::conversion_tables_update_routes::create_conversion_tables_update_routes;
use crate::t3_device::users_refresh_routes::create_users_refresh_routes;
use crate::t3_device::users_update_routes::create_users_update_routes;
use crate::t3_device::custom_units_refresh_routes::create_custom_units_refresh_routes;
use crate::t3_device::custom_units_update_routes::create_custom_units_update_routes;
use crate::t3_device::programs_update_routes::create_programs_update_routes;
use crate::t3_device::schedules_update_routes::create_schedules_update_routes;
use crate::t3_device::holidays_update_routes::create_holidays_update_routes;
use crate::t3_device::pid_controllers_update_routes::create_pid_controllers_update_routes;
use crate::t3_device::graphics_update_routes::create_graphics_update_routes;
use crate::t3_device::graphics_refresh_routes::create_graphics_refresh_routes;
use crate::t3_device::alarms_update_routes::create_alarms_update_routes;
use crate::t3_device::settings_routes::create_settings_routes;
use crate::t3_device::specialized_routes::create_specialized_routes;
use crate::t3_device::email_settings_routes::create_email_settings_routes;
use crate::t3_device::expansion_io_routes::create_expansion_io_routes;

// Helper function to check if T3000 device database is available
#[allow(dead_code)]
async fn ensure_t3_device_db_available(state: &T3AppState) -> Result<(), StatusCode> {
    if state.t3_device_conn.is_none() {
        eprintln!("T3000 device database unavailable - feature disabled");
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    Ok(())
}

// Helper macro to get T3000 device database connection or return service unavailable
/// Wrapper returned by `get_t3_device_conn!` that implements `Deref` so
/// existing `&*db` call sites continue to work unchanged.
struct LocalDbConn(sea_orm::DatabaseConnection);

impl std::ops::Deref for LocalDbConn {
    type Target = sea_orm::DatabaseConnection;
    fn deref(&self) -> &sea_orm::DatabaseConnection { &self.0 }
}

/// Returns a `LocalDbConn` that holds a cloned or freshly-opened local SQLite
/// connection. Falls back to `establish_t3_device_connection()` when the
/// shared `t3_device_conn` is None (e.g., MSSQL center-DB mode).
macro_rules! get_t3_device_conn {
    ($state:expr) => {{
        let _conn = match $state.t3_device_conn.as_ref() {
            Some(conn) => conn.lock().await.clone(),
            None => {
                match crate::db_connection::establish_t3_device_connection().await {
                    Ok(c) => c,
                    Err(_) => {
                        eprintln!("T3000 local device database unavailable");
                        return Err(StatusCode::SERVICE_UNAVAILABLE);
                    }
                }
            }
        };
        LocalDbConn(_conn)
    }};
}

// Helper function to get valid T3000 database table names
fn get_valid_table_names() -> &'static [&'static str] {
    &[
        "DEVICES", "INPUTS", "OUTPUTS", "VARIABLES", "PROGRAMS",
        "SCHEDULES", "PID_TABLE", "HOLIDAYS", "GRAPHICS", "ALARMS",
        "MONITORDATA", "TRENDLOGS", "TRENDLOG_INPUTS", "TRENDLOG_DATA", "ARRAYS", "HAYSTACK_ENTITY"
        , "TRENDLOG_POINT_SETS"
    ]
}

/// Maps a request-supplied table name to its allowlisted constant, so only
/// that constant is ever written into SQL.
fn allowlisted_table(table: &str) -> Result<&'static str, StatusCode> {
    get_valid_table_names()
        .iter()
        .copied()
        .find(|t| *t == table)
        .ok_or(StatusCode::BAD_REQUEST)
}

fn bind_placeholder(backend: DatabaseBackend, index: usize) -> String {
    match backend {
        DatabaseBackend::Postgres => format!("${}", index),
        _ => "?".to_string(),
    }
}

fn is_plain_identifier(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Column names the database reports for an allowlisted table.
async fn table_column_names(
    db: &sea_orm::DatabaseConnection,
    table: &'static str,
) -> Result<Vec<String>, StatusCode> {
    let backend = db.get_database_backend();
    let rows = db
        .query_all(Statement::from_string(backend, column_names_sql(backend, table)))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row.try_get::<String>("", "name").ok())
        .filter(|name| is_plain_identifier(name))
        .collect())
}

/// Resolves each payload key to a real column of the table, or rejects the request.
fn resolve_payload_columns(
    obj: &serde_json::Map<String, Value>,
    columns: &[String],
) -> Result<Vec<(String, sea_orm::Value)>, StatusCode> {
    obj.iter()
        .map(|(key, value)| {
            let column = columns
                .iter()
                .find(|c| c.eq_ignore_ascii_case(key))
                .ok_or(StatusCode::BAD_REQUEST)?;
            Ok((column.clone(), json_to_sql_value(value)))
        })
        .collect()
}

fn json_to_sql_value(value: &Value) -> sea_orm::Value {
    match value {
        Value::String(s) => sea_orm::Value::from(s.clone()),
        Value::Number(n) => match n.as_i64() {
            Some(i) => sea_orm::Value::from(i),
            None => sea_orm::Value::from(n.as_f64()),
        },
        Value::Bool(b) => sea_orm::Value::from(if *b { 1i64 } else { 0i64 }),
        _ => sea_orm::Value::String(None),
    }
}

/// Returns the SQL to list all user tables for the active database backend.
fn list_tables_sql(backend: DatabaseBackend) -> String {
    match backend {
        DatabaseBackend::Sqlite => {
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name".into()
        }
        DatabaseBackend::Postgres => {
            "SELECT table_name AS name FROM information_schema.tables \
             WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY table_name".into()
        }
        DatabaseBackend::MySql => {
            "SELECT table_name AS name FROM information_schema.tables \
             WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' ORDER BY table_name".into()
        }
    }
}

/// Returns the SQL to retrieve column names for a given table.
fn column_names_sql(backend: DatabaseBackend, table: &str) -> String {
    match backend {
        DatabaseBackend::Sqlite => format!("PRAGMA table_info({})", table),
        DatabaseBackend::Postgres => format!(
            "SELECT column_name AS name FROM information_schema.columns \
             WHERE table_name = '{}' ORDER BY ordinal_position",
            table.to_lowercase()
        ),
        DatabaseBackend::MySql => format!(
            "SELECT column_name AS name FROM information_schema.columns \
             WHERE table_name = '{}' AND table_schema = DATABASE() ORDER BY ordinal_position",
            table
        ),
    }
}

#[derive(Deserialize)]
pub struct QueryParams {
    pub page: Option<u64>,
    pub per_page: Option<u64>,
    pub search: Option<String>,
    pub table: Option<String>,
}

#[derive(Serialize)]
pub struct DatabaseInfo {
    pub status: String,
    pub tables: Vec<TableInfo>,
    pub connection_type: String,
}

#[derive(Serialize)]
pub struct TableInfo {
    pub name: String,
    pub description: String,
}

#[derive(Serialize)]
pub struct QueryResult {
    pub data: Vec<Value>,
    pub message: String,
}

// Get database status and table information
async fn get_database_status(State(state): State<T3AppState>) -> Result<Json<DatabaseInfo>, StatusCode> {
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
                "MONITORDATA" => "Real-time monitoring data",
                "TRENDLOGS" => "Trend log configurations",
                "TRENDLOG_INPUTS" => "Trend log input point configurations",
                "TRENDLOG_DATA" => "Historical trend data",
                "HAYSTACK_ENTITY" => "Normalized Haystack entity cache",
                "TRENDLOG_POINT_SETS" => "Saved point sets for Trend Logs Point Sets workspace",
                _ => "Database table",
            };
            TableInfo { name, description: description.to_string() }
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
            description: description.to_string(),
        });
    }

    Ok(Json(DatabaseInfo {
        status: "connected".to_string(),
        tables,
        connection_type: "WebView T3000 Database".to_string(),
    }))
}

// Execute a query on the specified table
async fn get_table_data(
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
async fn create_record(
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
async fn update_record(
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
async fn delete_record(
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
async fn get_device_table_data(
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
async fn export_table(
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
async fn import_table(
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

// T3000 Device Management Endpoints
async fn get_devices_with_stats(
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
struct ScanAndRefreshRequest {
    #[serde(default = "default_timeout")]
    timeout: u64,
    #[serde(default)]
    mode: ScanMode,
    /// Run the slow passes (serial COM + TCP sub-ports) detached from the response.
    #[serde(default)]
    deep: bool,
}

fn default_timeout() -> u64 { 8 }

async fn scan_and_refresh_devices(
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
async fn deep_scan_status() -> Json<Value> {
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
async fn t3000_db_diagnostics() -> Json<Value> {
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

async fn create_device(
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

async fn get_device_by_id(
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

async fn update_device(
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

async fn delete_device(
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

async fn delete_all_devices(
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

async fn get_device_with_points(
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

async fn get_all_points_by_device(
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
async fn get_device_points_count(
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
async fn check_device_status(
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

async fn get_input_points(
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

async fn get_output_points(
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

async fn get_variable_points(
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

async fn create_input_point(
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

async fn create_output_point(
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

async fn create_variable_point(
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

async fn get_schedules_by_device(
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

async fn get_schedule_stats(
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

async fn get_all_schedules(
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

async fn create_schedule(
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

async fn get_schedule_by_id(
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

async fn update_schedule(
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

async fn delete_schedule(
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

async fn get_programs_by_device(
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

async fn get_program_stats(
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

async fn get_programs_with_status(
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

async fn get_all_programs(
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

async fn create_program(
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

async fn get_program_by_id(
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

async fn update_program(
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

async fn delete_program(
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

async fn get_trendlogs_by_device(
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

async fn get_trendlog_stats(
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

async fn get_trendlogs_with_config(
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

async fn get_all_trendlogs(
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

async fn create_trendlog(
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

async fn get_trendlog_by_index(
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

async fn update_trendlog(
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

async fn delete_trendlog(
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

pub fn t3_device_routes() -> Router<T3AppState> {
    Router::new()
        // Generic table CRUD endpoints (used by T3DeviceApi.ts, HVAC, dashboard, etc.)
        .route("/:table", get(get_table_records))           // GET /api/t3_device/{table}
        .route("/:table/count", get(get_table_count))       // GET /api/t3_device/{table}/count
        .route("/:table", post(create_table_record))        // POST /api/t3_device/{table}
        .route("/:table/:id", put(update_table_record))     // PUT /api/t3_device/{table}/{id}
        .route("/:table/:id", delete(delete_table_record))  // DELETE /api/t3_device/{table}/{id}

        // Legacy endpoints (keep for compatibility)
        .route("/status", get(get_database_status))
        .route("/tables", get(get_table_data))
        .route("/tables/:table", post(create_record))
        .route("/tables/:table/:id", put(update_record))
        .route("/tables/:table/:id", delete(delete_record))
        .route("/export/:table", get(export_table))
        .route("/import/:table", post(import_table))

        // T3000 Device endpoints
        .route("/devices", get(get_devices_with_stats))
        .route("/devices", post(create_device))
        .route("/devices/scan-refresh", post(scan_and_refresh_devices))
        .route("/devices/deep-scan", get(deep_scan_status))
        .route("/devices/t3000-db", get(t3000_db_diagnostics))
        .route("/devices", delete(delete_all_devices))  // DELETE all devices
        .route("/devices/:id", get(get_device_by_id))
        .route("/devices/:id", put(update_device))
        .route("/devices/:id", delete(delete_device))
        .route("/devices/:id/status", get(check_device_status))
        .route("/devices/:serial/points-count", get(get_device_points_count))
        .route("/devices/:id/points", get(get_device_with_points))
        .route("/devices/:id/all-points", get(get_all_points_by_device))
        .route("/devices/:serial/table/:table", get(get_device_table_data))  // Generic table query by serial number

        // T3000 Points endpoints
        .route("/devices/:id/input-points", get(get_input_points))
        .route("/devices/:id/output-points", get(get_output_points))
        .route("/devices/:id/variable-points", get(get_variable_points))
        .route("/points/:id/inputs", get(get_input_points))        // Alias for simpler path
        .route("/points/:id/outputs", get(get_output_points))      // Alias for simpler path
        .route("/points/:id/variables", get(get_variable_points))  // Alias for simpler path
        .route("/input-points", post(create_input_point))
        .route("/output-points", post(create_output_point))
        .route("/variable-points", post(create_variable_point))

        // T3000 Schedules endpoints
        .route("/devices/:id/schedules", get(get_schedules_by_device))
        .route("/devices/:id/schedules/stats", get(get_schedule_stats))
        .route("/schedules", get(get_all_schedules))
        .route("/schedules", post(create_schedule))
        .route("/devices/:device_id/schedules/:schedule_id", get(get_schedule_by_id))
        .route("/devices/:device_id/schedules/:schedule_id", put(update_schedule))
        .route("/devices/:device_id/schedules/:schedule_id", delete(delete_schedule))

        // T3000 Programs endpoints
        .route("/devices/:id/programs", get(get_programs_by_device))
        .route("/devices/:id/programs/stats", get(get_program_stats))
        .route("/devices/:id/programs/status", get(get_programs_with_status))
        .route("/programs", get(get_all_programs))
        .route("/programs", post(create_program))
        .route("/devices/:device_id/programs/:program_id", get(get_program_by_id))
        .route("/devices/:device_id/programs/:program_id", put(update_program))
        .route("/devices/:device_id/programs/:program_id", delete(delete_program))

        // T3000 Trendlogs endpoints
        .route("/devices/:id/trendlogs", get(get_trendlogs_by_device))
        .route("/devices/:id/trendlogs/stats", get(get_trendlog_stats))
        .route("/devices/:id/trendlogs/config", get(get_trendlogs_with_config))
        .route("/trendlogs", get(get_all_trendlogs))
        .route("/trendlogs", post(create_trendlog))
        .route("/devices/:device_id/trendlogs/:trendlog_index", get(get_trendlog_by_index))
        .route("/devices/:device_id/trendlogs/:trendlog_index", put(update_trendlog))
        .route("/devices/:device_id/trendlogs/:trendlog_index", delete(delete_trendlog))

        // T3000 Trendlog Data endpoints (TRENDLOG_DATA table - Historical Data)
        .route("/devices/:device_id/trendlogs/:trendlog_id/history", post(get_trendlog_history))
        .route("/devices/:device_id/trendlog-data/stats", get(get_trendlog_data_stats))
        .route("/devices/:device_id/trendlog-data/usage", get(get_trendlog_data_usage))
        .route("/devices/:device_id/trendlog-data/recent", get(get_recent_trendlog_data))
        .route("/devices/:device_id/trendlog-data/smart", post(get_smart_trendlog_data))
        .route("/trendlog-data/realtime", post(save_realtime_trendlog_data))
        .route("/trendlog-data/realtime/batch", post(save_realtime_trendlog_batch))
        .route("/devices/:device_id/trendlog-data/cleanup", delete(cleanup_old_trendlog_data))

        // Project Point View endpoints
        .route("/devices/:serial_number/capacity", get(get_device_capacity))
        .route("/tree/project-view", get(get_project_point_tree))

        // Enhanced TrendLog FFI Routes
        .merge(create_trendlog_enhanced_routes())

        // TrendLog WebMsg Routes (WORKING HandleWebViewMsg approach)
        .merge(create_trendlog_webmsg_routes())

        // Point Update Routes (UPDATE_WEBVIEW_LIST Action 16)
        .merge(create_input_update_routes())
        .merge(create_output_update_routes())
        .merge(create_variable_update_routes())

        // Point Batch Save Routes (batch update multiple points)
        .merge(create_input_batch_routes())
        .merge(create_output_batch_routes())
        .merge(create_variable_batch_routes())
        .merge(create_programs_batch_routes())  // NEW
        .merge(create_schedules_batch_routes())  // NEW
        .merge(create_holidays_batch_routes())  // NEW
        .merge(create_pid_batch_routes())  // NEW
        .merge(create_graphics_batch_routes())  // NEW
        .merge(create_arrays_update_routes())  // PASSED
        .merge(create_conversion_tables_update_routes())  // ENABLED (renamed from tables)
        .merge(create_users_update_routes())  // PASSED
        .merge(create_custom_units_update_routes())  // ENABLED
        .merge(create_programs_update_routes())
        .merge(create_schedules_update_routes())
        .merge(create_holidays_update_routes())
        .merge(create_pid_controllers_update_routes())
        .merge(create_graphics_update_routes())
        .merge(create_alarms_update_routes())

        // Settings Routes (device-level configuration)
        .merge(create_settings_routes())  // ENABLED

        // Email Settings Routes (Str_Email_point — DB-backed, FFI refresh stub)
        .merge(create_email_settings_routes())  // ENABLED

        // Expansion IO Routes (Str_Extio_point — DB-backed, FFI refresh stub)
        .merge(create_expansion_io_routes())  // ENABLED

        // Specialized Features Routes (supplementary data tables)
        .merge(create_specialized_routes())  // ENABLED

        // Point Refresh Routes (GET_WEBVIEW_LIST Action 17)
        .merge(create_input_refresh_routes())
        .merge(create_output_refresh_routes())
        .merge(create_variable_refresh_routes())
        .merge(create_program_refresh_routes())
        .merge(create_pid_loop_refresh_routes())
        .merge(create_schedule_refresh_routes())
        .merge(create_holiday_refresh_routes())
        .merge(create_alarm_refresh_routes())
        .merge(create_trendlog_refresh_routes())
        .merge(create_graphics_refresh_routes())  // ENABLED
        .merge(create_arrays_refresh_routes())  // ENABLED
        .merge(create_conversion_tables_refresh_routes())  // ENABLED (renamed from tables)
        .merge(create_users_refresh_routes())  // ENABLED
        .merge(create_custom_units_refresh_routes())  // ENABLED
}

// ============================================================================
// GENERIC TABLE HANDLERS
// Supports both SeaORM (PG/MySQL/SQLite) and MSSQL (tiberius) backends
// ============================================================================

/// Get all records from a specific table
async fn get_table_records(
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
async fn get_table_count(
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
async fn create_table_record(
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
async fn update_table_record(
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
async fn delete_table_record(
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

/// Get trendlog history data for TrendLogChart component
async fn get_trendlog_history(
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
async fn get_trendlog_data_stats(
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
async fn get_trendlog_data_usage(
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
async fn get_recent_trendlog_data(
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
async fn get_smart_trendlog_data(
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
async fn save_realtime_trendlog_data(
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
                            "error": "T3000 device database unavailable"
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
async fn save_realtime_trendlog_batch(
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
    let pending_ffi_steps: Vec<crate::t3_device::t3_ffi_api_service::PendingFfiPollStep> = {
        let mut map = crate::t3_device::t3_ffi_api_service::PENDING_ACTION17_STEPS.lock().await;
        map.remove(&poll_cycle_id).unwrap_or_default()
    };

    // Check for a pending flow left by an HTTP action=15 call (rare).
    let pending_fh: Option<crate::logging::flow::FlowHandle> = {
        let mut map = crate::t3_device::t3_ffi_api_service::PENDING_REALTIME_FLOWS.lock().await;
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
                            "error": "T3000 device database unavailable"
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
async fn cleanup_old_trendlog_data(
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

/// Device capacity information for Project Point View
#[derive(Serialize)]
pub struct DeviceCapacity {
    pub serial_number: String,
    pub device_name: String,
    pub inputs: CapacityInfo,
    pub outputs: CapacityInfo,
    pub variables: CapacityInfo,
    pub programs: CapacityInfo,
    pub schedules: CapacityInfo,
    pub holidays: CapacityInfo,
    pub pid_controllers: CapacityInfo,
    pub graphics: CapacityInfo,
    pub trendlogs: CapacityInfo,
}

#[derive(Serialize)]
pub struct CapacityInfo {
    pub used: i32,
    pub total: i32,
    pub percentage: f32,
}

/// Get device capacity and usage information
async fn get_device_capacity(
    State(state): State<T3AppState>,
    Path(serial_number): Path<String>,
) -> Result<Json<DeviceCapacity>, StatusCode> {
    // MSSQL branch
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;

        let serial_num: i32 = serial_number.parse().map_err(|_| StatusCode::BAD_REQUEST)?;

        // Get device info
        let devices = mssql_generic_crud::select_all(pool, "DEVICES", 1, 10000).await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let device = devices.iter()
            .find(|d| d.get("Serial_ID").and_then(|v| v.as_str()) == Some(&serial_number)
                    || d.get("SerialNumber").and_then(|v| v.as_i64()).map(|v| v.to_string()).as_deref() == Some(&serial_number))
            .ok_or(StatusCode::NOT_FOUND)?;

        let device_name = device.get("Product_name").or(device.get("Product_Name"))
            .and_then(|v| v.as_str()).unwrap_or("Unknown").to_string();
        let product_class_id = device.get("Product_class_ID").or(device.get("Product_Class_ID"))
            .and_then(|v| v.as_i64()).unwrap_or(0) as i32;

        let (input_total, output_total, var_total) = match product_class_id {
            74 | 88 => (64, 64, 128),
            35 => (32, 32, 64),
            _ => (64, 64, 128),
        };

        let input_count = mssql_generic_crud::count_by_device(pool, "INPUTS", serial_num).await.unwrap_or(0) as i32;
        let output_count = mssql_generic_crud::count_by_device(pool, "OUTPUTS", serial_num).await.unwrap_or(0) as i32;
        let var_count = mssql_generic_crud::count_by_device(pool, "VARIABLES", serial_num).await.unwrap_or(0) as i32;
        let program_count = mssql_generic_crud::count_by_device(pool, "PROGRAMS", serial_num).await.unwrap_or(0) as i32;
        let schedule_count = mssql_generic_crud::count_by_device(pool, "SCHEDULES", serial_num).await.unwrap_or(0) as i32;
        let holiday_count = mssql_generic_crud::count_by_device(pool, "HOLIDAYS", serial_num).await.unwrap_or(0) as i32;
        let pid_count = mssql_generic_crud::count_by_device(pool, "PID_TABLE", serial_num).await.unwrap_or(0) as i32;
        let graphic_count = mssql_generic_crud::count_by_device(pool, "GRAPHICS", serial_num).await.unwrap_or(0) as i32;
        let trendlog_count = mssql_generic_crud::count_by_device(pool, "TRENDLOGS", serial_num).await.unwrap_or(0) as i32;

        let calc_percentage = |used: i32, total: i32| -> f32 {
            if total == 0 { 0.0 } else { (used as f32 / total as f32) * 100.0 }
        };

        return Ok(Json(DeviceCapacity {
            serial_number: serial_number.clone(),
            device_name,
            inputs: CapacityInfo { used: input_count, total: input_total, percentage: calc_percentage(input_count, input_total) },
            outputs: CapacityInfo { used: output_count, total: output_total, percentage: calc_percentage(output_count, output_total) },
            variables: CapacityInfo { used: var_count, total: var_total, percentage: calc_percentage(var_count, var_total) },
            programs: CapacityInfo { used: program_count, total: 16, percentage: calc_percentage(program_count, 16) },
            schedules: CapacityInfo { used: schedule_count, total: 8, percentage: calc_percentage(schedule_count, 8) },
            holidays: CapacityInfo { used: holiday_count, total: 4, percentage: calc_percentage(holiday_count, 4) },
            pid_controllers: CapacityInfo { used: pid_count, total: 16, percentage: calc_percentage(pid_count, 16) },
            graphics: CapacityInfo { used: graphic_count, total: 16, percentage: calc_percentage(graphic_count, 16) },
            trendlogs: CapacityInfo { used: trendlog_count, total: 12, percentage: calc_percentage(trendlog_count, 12) },
        }));
    }

    let db = get_t3_device_conn!(state);
    let backend = db.get_database_backend();

    // Get device information
    let device_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT Product_name, Product_class_ID FROM DEVICES WHERE Serial_ID = {}", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );

    let device_result = db.query_one(device_query).await
        .map_err(|_| StatusCode::NOT_FOUND)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let device_name: String = device_result.try_get("", "Product_name")
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let product_class_id: i32 = device_result.try_get("", "Product_class_ID")
        .unwrap_or(0);

    // Get capacity totals based on product type
    let (input_total, output_total, var_total) = match product_class_id {
        74 | 88 => (64, 64, 128),  // T3-TB, T3-LB
        35 => (32, 32, 64),         // T3-8O
        _ => (64, 64, 128),         // Default
    };

    // Count used inputs
    let input_count_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM INPUTS WHERE Panel_Number = {} AND Label != ''", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );
    let input_count = db.query_one(input_count_query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0);

    // Count used outputs
    let output_count_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM OUTPUTS WHERE Panel_Number = {} AND Label != ''", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );
    let output_count = db.query_one(output_count_query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0);

    // Count used variables
    let var_count_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM VARIABLES WHERE Panel_Number = {} AND Label != ''", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );
    let var_count = db.query_one(var_count_query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0);

    // Count used programs, schedules, holidays, etc.
    let program_count = count_records(&db, "PROGRAMS", &serial_number).await;
    let schedule_count = count_records(&db, "SCHEDULES", &serial_number).await;
    let holiday_count = count_records(&db, "HOLIDAYS", &serial_number).await;
    let pid_count = count_records_with_desc(&db, "PID_TABLE", &serial_number).await;
    let graphic_count = count_records(&db, "GRAPHICS", &serial_number).await;
    let trendlog_count = count_records(&db, "TRENDLOGS", &serial_number).await;

    // Calculate percentages
    let calc_percentage = |used: i32, total: i32| -> f32 {
        if total == 0 { 0.0 } else { (used as f32 / total as f32) * 100.0 }
    };

    Ok(Json(DeviceCapacity {
        serial_number: serial_number.clone(),
        device_name,
        inputs: CapacityInfo {
            used: input_count,
            total: input_total,
            percentage: calc_percentage(input_count, input_total),
        },
        outputs: CapacityInfo {
            used: output_count,
            total: output_total,
            percentage: calc_percentage(output_count, output_total),
        },
        variables: CapacityInfo {
            used: var_count,
            total: var_total,
            percentage: calc_percentage(var_count, var_total),
        },
        programs: CapacityInfo {
            used: program_count,
            total: 16,
            percentage: calc_percentage(program_count, 16),
        },
        schedules: CapacityInfo {
            used: schedule_count,
            total: 8,
            percentage: calc_percentage(schedule_count, 8),
        },
        holidays: CapacityInfo {
            used: holiday_count,
            total: 4,
            percentage: calc_percentage(holiday_count, 4),
        },
        pid_controllers: CapacityInfo {
            used: pid_count,
            total: 16,
            percentage: calc_percentage(pid_count, 16),
        },
        graphics: CapacityInfo {
            used: graphic_count,
            total: 16,
            percentage: calc_percentage(graphic_count, 16),
        },
        trendlogs: CapacityInfo {
            used: trendlog_count,
            total: 12,
            percentage: calc_percentage(trendlog_count, 12),
        },
    }))
}

// Helper function to count records with Label field
async fn count_records(db: &sea_orm::DatabaseConnection, table: &str, serial: &str) -> i32 {
    let backend = db.get_database_backend();
    let query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM {} WHERE SerialNumber = {} AND Label != ''", table, bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial.to_string())],
    );
    db.query_one(query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0)
}

// Helper function for PID_TABLE which uses Description field
async fn count_records_with_desc(db: &sea_orm::DatabaseConnection, table: &str, serial: &str) -> i32 {
    let backend = db.get_database_backend();
    let query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM {} WHERE SerialNumber = {} AND Description != ''", table, bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial.to_string())],
    );
    db.query_one(query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0)
}

/// Project Point Tree View node
#[derive(Serialize)]
pub struct ProjectTreeNode {
    pub name: String,
    pub node_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percentage: Option<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(default)]
    pub children: Vec<ProjectTreeNode>,
}

/// Get project point view tree structure
async fn get_project_point_tree(
    State(state): State<T3AppState>,
) -> Result<Json<ProjectTreeNode>, StatusCode> {
    // ── MSSQL branch (COMMENTED OUT) ──────────────────────────────────────
    // Reads from MSSQL center DB but panics when columns have I32(None)
    // values that tiberius can't convert to f64. SQLite is the canonical
    // device cache (kept in sync by FFI), so we use that instead.
    //
    // When the MSSQL schema or tiberius handling is fixed, uncomment below.
    // ═══════════════════════════════════════════════════════════════════════
    // if let Some(pool) = &state.mssql_pool {
    //     use crate::server_db::mssql_generic_crud;
    //
    //     let devices = mssql_generic_crud::select_all(pool, "DEVICES", 1, 10000).await
    //         .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    //
    //     let mut device_nodes = Vec::new();
    //
    //     for device in &devices {
    //         let serial_str = device.get("SerialNumber")
    //             .and_then(|v| v.as_i64()).map(|v| v.to_string())
    //             .or_else(|| device.get("Serial_ID").and_then(|v| v.as_str()).map(|s| s.to_string()))
    //             .unwrap_or_default();
    //
    //         let show_label = device.get("show_label_name").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    //         let screen_name = device.get("Screen_Name").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    //         let product_name = device.get("Product_Name").or(device.get("Product_name")).and_then(|v| v.as_str());
    //         let device_name = show_label.or(screen_name).or(product_name)
    //             .unwrap_or("Unknown Device").to_string();
    //
    //         let product_class_id = device.get("Product_Class_ID").or(device.get("Product_class_ID"))
    //             .and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    //
    //         let (input_total, output_total, var_total) = match product_class_id {
    //             74 | 88 => (64, 64, 128),
    //             35 => (32, 32, 64),
    //             _ => (64, 64, 128),
    //         };
    //
    //         let serial_num: i32 = serial_str.parse().unwrap_or(0);
    //         let input_count = mssql_generic_crud::count_by_device(pool, "INPUTS", serial_num).await.unwrap_or(0) as i32;
    //         let output_count = mssql_generic_crud::count_by_device(pool, "OUTPUTS", serial_num).await.unwrap_or(0) as i32;
    //         let var_count = mssql_generic_crud::count_by_device(pool, "VARIABLES", serial_num).await.unwrap_or(0) as i32;
    //         let program_count = mssql_generic_crud::count_by_device(pool, "PROGRAMS", serial_num).await.unwrap_or(0) as i32;
    //         let schedule_count = mssql_generic_crud::count_by_device(pool, "SCHEDULES", serial_num).await.unwrap_or(0) as i32;
    //         let holiday_count = mssql_generic_crud::count_by_device(pool, "HOLIDAYS", serial_num).await.unwrap_or(0) as i32;
    //         let pid_count = mssql_generic_crud::count_by_device(pool, "PID_TABLE", serial_num).await.unwrap_or(0) as i32;
    //         let graphic_count = mssql_generic_crud::count_by_device(pool, "GRAPHICS", serial_num).await.unwrap_or(0) as i32;
    //         let trendlog_count = mssql_generic_crud::count_by_device(pool, "TRENDLOGS", serial_num).await.unwrap_or(0) as i32;
    //
    //         let calc_percentage = |used: i32, total: i32| -> f32 {
    //             if total == 0 { 0.0 } else { (used as f32 / total as f32) * 100.0 }
    //         };
    //
    //         let point_children = vec![
    //             ProjectTreeNode { name: format!("Input ({}/{})", input_count, input_total), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("inputs".to_string()), used: Some(input_count), total: Some(input_total), percentage: Some(calc_percentage(input_count, input_total)), children: vec![] },
    //             ProjectTreeNode { name: format!("Output ({}/{})", output_count, output_total), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("outputs".to_string()), used: Some(output_count), total: Some(output_total), percentage: Some(calc_percentage(output_count, output_total)), children: vec![] },
    //             ProjectTreeNode { name: format!("Variable ({}/{})", var_count, var_total), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("variables".to_string()), used: Some(var_count), total: Some(var_total), percentage: Some(calc_percentage(var_count, var_total)), children: vec![] },
    //             ProjectTreeNode { name: format!("Program ({}/16)", program_count), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("programs".to_string()), used: Some(program_count), total: Some(16), percentage: Some(calc_percentage(program_count, 16)), children: vec![] },
    //             ProjectTreeNode { name: format!("PID Loop ({}/16)", pid_count), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("pidloops".to_string()), used: Some(pid_count), total: Some(16), percentage: Some(calc_percentage(pid_count, 16)), children: vec![] },
    //             ProjectTreeNode { name: format!("Schedule ({}/8)", schedule_count), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("schedules".to_string()), used: Some(schedule_count), total: Some(8), percentage: Some(calc_percentage(schedule_count, 8)), children: vec![] },
    //             ProjectTreeNode { name: format!("Holiday ({}/4)", holiday_count), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("holidays".to_string()), used: Some(holiday_count), total: Some(4), percentage: Some(calc_percentage(holiday_count, 4)), children: vec![] },
    //             ProjectTreeNode { name: format!("Graphic ({}/16)", graphic_count), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("graphics".to_string()), used: Some(graphic_count), total: Some(16), percentage: Some(calc_percentage(graphic_count, 16)), children: vec![] },
    //             ProjectTreeNode { name: format!("Trendlog ({}/12)", trendlog_count), node_type: "point_type".to_string(), serial_number: None, status: None, point_type: Some("trendlogs".to_string()), used: Some(trendlog_count), total: Some(12), percentage: Some(calc_percentage(trendlog_count, 12)), children: vec![] },
    //         ];
    //
    //         device_nodes.push(ProjectTreeNode {
    //             name: device_name,
    //             node_type: "device".to_string(),
    //             serial_number: Some(serial_str),
    //             status: Some("offline".to_string()),
    //             point_type: None, used: None, total: None, percentage: None,
    //             children: point_children,
    //         });
    //     }
    //
    //     let root_node = ProjectTreeNode {
    //         name: "Point List".to_string(),
    //         node_type: "root".to_string(),
    //         serial_number: None, status: None, point_type: None, used: None, total: None, percentage: None,
    //         children: vec![ProjectTreeNode {
    //             name: "System List".to_string(),
    //             node_type: "system".to_string(),
    //             serial_number: None, status: None, point_type: None, used: None, total: None, percentage: None,
    //             children: device_nodes,
    //         }],
    //     };
    //
    //     return Ok(Json(root_node));
    // }
    // ═══════════════════════════════════════════════════════════════════════

    let db = get_t3_device_conn!(state);

    // Get all devices - Sort by show_label_name/Screen_Name to match Equipment View
    let devices_query = Statement::from_string(
        db.get_database_backend(),
        "SELECT SerialNumber, Product_Name, Product_Class_ID, show_label_name, Screen_Name, is_online
         FROM DEVICES
         ORDER BY COALESCE(show_label_name, Screen_Name, Product_Name)".to_string()
    );

    let devices_result = db.query_all(devices_query).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Build device nodes with capacity info
    let mut device_nodes = Vec::new();

    for device in devices_result {
        let serial_number: i32 = device.try_get("", "SerialNumber")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let serial_str = serial_number.to_string();

        // Use show_label_name or Screen_Name, fallback to Product_Name
        let show_label: Option<String> = device.try_get("", "show_label_name").ok().flatten();
        let screen_name: Option<String> = device.try_get("", "Screen_Name").ok().flatten();
        let product_name: Option<String> = device.try_get("", "Product_Name").ok().flatten();

        let device_name = show_label
            .or(screen_name)
            .or(product_name)
            .unwrap_or_else(|| format!("Device {}", serial_str));
        // is_online is added by migration m20260611_add_device_online_status and
        // set by the FFI Action 4 scan; 0 means offline or not yet checked.
        let online_status: i32 = device
            .try_get::<Option<i32>>("", "is_online")
            .ok()
            .flatten()
            .unwrap_or(0);
        let product_class_id: i32 = device.try_get("", "Product_Class_ID").unwrap_or(0);

        let status = if online_status == 1 { "online" } else { "offline" };

        // Get capacity totals
        let (input_total, output_total, var_total) = match product_class_id {
            74 | 88 => (64, 64, 128),
            35 => (32, 32, 64),
            _ => (64, 64, 128),
        };

        // Count used points for this device
        let input_count = count_records(&db, "INPUTS", &serial_str).await;
        let output_count = count_records(&db, "OUTPUTS", &serial_str).await;
        let var_count = count_records(&db, "VARIABLES", &serial_str).await;
        let program_count = count_records(&db, "PROGRAMS", &serial_str).await;
        let schedule_count = count_records(&db, "SCHEDULES", &serial_str).await;
        let holiday_count = count_records(&db, "HOLIDAYS", &serial_str).await;
        let pid_count = count_records_with_desc(&db, "PID_TABLE", &serial_str).await;
        let graphic_count = count_records(&db, "GRAPHICS", &serial_str).await;
        let trendlog_count = count_records(&db, "TRENDLOGS", &serial_str).await;

        let calc_percentage = |used: i32, total: i32| -> f32 {
            if total == 0 { 0.0 } else { (used as f32 / total as f32) * 100.0 }
        };

        // Build point type children nodes (ordered: Input, Output, Variable, Program, PID, Schedule, Holiday, Graphic, Trendlog)
        let point_children = vec![
            ProjectTreeNode {
                name: format!("Input ({}/{})", input_count, input_total),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("inputs".to_string()),
                used: Some(input_count),
                total: Some(input_total),
                percentage: Some(calc_percentage(input_count, input_total)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("Output ({}/{})", output_count, output_total),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("outputs".to_string()),
                used: Some(output_count),
                total: Some(output_total),
                percentage: Some(calc_percentage(output_count, output_total)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("Variable ({}/{})", var_count, var_total),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("variables".to_string()),
                used: Some(var_count),
                total: Some(var_total),
                percentage: Some(calc_percentage(var_count, var_total)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("Program ({}/16)", program_count),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("programs".to_string()),
                used: Some(program_count),
                total: Some(16),
                percentage: Some(calc_percentage(program_count, 16)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("PID Loop ({}/16)", pid_count),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("pidloops".to_string()),
                used: Some(pid_count),
                total: Some(16),
                percentage: Some(calc_percentage(pid_count, 16)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("Schedule ({}/8)", schedule_count),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("schedules".to_string()),
                used: Some(schedule_count),
                total: Some(8),
                percentage: Some(calc_percentage(schedule_count, 8)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("Holiday ({}/4)", holiday_count),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("holidays".to_string()),
                used: Some(holiday_count),
                total: Some(4),
                percentage: Some(calc_percentage(holiday_count, 4)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("Graphic ({}/16)", graphic_count),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("graphics".to_string()),
                used: Some(graphic_count),
                total: Some(16),
                percentage: Some(calc_percentage(graphic_count, 16)),
                children: vec![],
            },
            ProjectTreeNode {
                name: format!("Trendlog ({}/12)", trendlog_count),
                node_type: "point_type".to_string(),
                serial_number: None,
                status: None,
                point_type: Some("trendlogs".to_string()),
                used: Some(trendlog_count),
                total: Some(12),
                percentage: Some(calc_percentage(trendlog_count, 12)),
                children: vec![],
            },
        ];

        // Build device node
        device_nodes.push(ProjectTreeNode {
            name: device_name,
            node_type: "device".to_string(),
            serial_number: Some(serial_str),
            status: Some(status.to_string()),
            point_type: None,
            used: None,
            total: None,
            percentage: None,
            children: point_children,
        });
    }

    // Build "System List" node
    let system_list_node = ProjectTreeNode {
        name: "System List".to_string(),
        node_type: "system".to_string(),
        serial_number: None,
        status: None,
        point_type: None,
        used: None,
        total: None,
        percentage: None,
        children: device_nodes,
    };

    // Build root "Point List" node
    let root_node = ProjectTreeNode {
        name: "Point List".to_string(),
        node_type: "root".to_string(),
        serial_number: None,
        status: None,
        point_type: None,
        used: None,
        total: None,
        percentage: None,
        children: vec![system_list_node],
    };

    Ok(Json(root_node))
}

