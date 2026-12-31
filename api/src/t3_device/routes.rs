use axum::{
    http::StatusCode,
    routing::{delete, get, post, put},
    Router,
};
use sea_orm::{DatabaseBackend, Statement, ConnectionTrait};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_state::T3AppState;
use crate::t3_device::routes::trendlog_enhanced_routes::create_trendlog_enhanced_routes;
use crate::t3_device::routes::trendlog_webmsg_routes::create_trendlog_webmsg_routes;
use crate::t3_device::routes::input_update_routes::create_input_update_routes;
use crate::t3_device::routes::output_update_routes::create_output_update_routes;
use crate::t3_device::routes::variable_update_routes::create_variable_update_routes;
use crate::t3_device::routes::input_batch_routes::create_input_batch_routes;
use crate::t3_device::routes::output_batch_routes::create_output_batch_routes;
use crate::t3_device::routes::variable_batch_routes::create_variable_batch_routes;
use crate::t3_device::routes::programs_batch_routes::create_programs_batch_routes;
use crate::t3_device::routes::schedules_batch_routes::create_schedules_batch_routes;
use crate::t3_device::routes::holidays_batch_routes::create_holidays_batch_routes;
use crate::t3_device::routes::pid_batch_routes::create_pid_batch_routes;
use crate::t3_device::routes::graphics_batch_routes::create_graphics_batch_routes;
use crate::t3_device::routes::input_refresh_routes::create_input_refresh_routes;
use crate::t3_device::routes::output_refresh_routes::create_output_refresh_routes;
use crate::t3_device::routes::variable_refresh_routes::create_variable_refresh_routes;
use crate::t3_device::routes::program_refresh_routes::create_program_refresh_routes;
use crate::t3_device::routes::pid_loop_refresh_routes::create_pid_loop_refresh_routes;
use crate::t3_device::routes::schedule_refresh_routes::create_schedule_refresh_routes;
use crate::t3_device::routes::holiday_refresh_routes::create_holiday_refresh_routes;
use crate::t3_device::routes::alarm_refresh_routes::create_alarm_refresh_routes;
use crate::t3_device::routes::alarm_log_routes::create_alarm_log_routes;
use crate::t3_device::routes::remote_points_refresh_routes::create_remote_points_refresh_routes;
use crate::t3_device::routes::buildings_routes::create_buildings_routes;
use crate::t3_device::routes::trendlog_refresh_routes::create_trendlog_refresh_routes;
// New feature routes - Arrays, Conversion Tables, Users, Custom Units
use crate::t3_device::routes::arrays_refresh_routes::create_arrays_refresh_routes;
use crate::t3_device::routes::arrays_update_routes::create_arrays_update_routes;
use crate::t3_device::routes::conversion_tables_refresh_routes::create_conversion_tables_refresh_routes;
use crate::t3_device::routes::conversion_tables_update_routes::create_conversion_tables_update_routes;
use crate::t3_device::routes::users_refresh_routes::create_users_refresh_routes;
use crate::t3_device::routes::users_update_routes::create_users_update_routes;
use crate::t3_device::routes::custom_units_refresh_routes::create_custom_units_refresh_routes;
use crate::t3_device::routes::custom_units_update_routes::create_custom_units_update_routes;
use crate::t3_device::routes::programs_update_routes::create_programs_update_routes;
use crate::t3_device::routes::schedules_update_routes::create_schedules_update_routes;
use crate::t3_device::routes::schedule_time_routes::create_schedule_time_routes;
use crate::t3_device::routes::holidays_update_routes::create_holidays_update_routes;
use crate::t3_device::routes::pid_controllers_update_routes::create_pid_controllers_update_routes;
use crate::t3_device::routes::graphics_update_routes::create_graphics_update_routes;
use crate::t3_device::routes::graphics_refresh_routes::create_graphics_refresh_routes;
use crate::t3_device::routes::alarms_update_routes::create_alarms_update_routes;
use crate::t3_device::routes::settings_routes::create_settings_routes;
use crate::t3_device::routes::specialized_routes::create_specialized_routes;
use crate::t3_device::routes::email_settings_routes::create_email_settings_routes;
use crate::t3_device::routes::expansion_io_routes::create_expansion_io_routes;

// ---------------------------------------------------------------------------
// Route submodules. Every `*_routes.rs` file lives in `t3_device/routes/` and
// is declared here. `t3_device/mod.rs` re-exports them, so the historical
// `crate::t3_device::<name>_routes::…` paths keep working unchanged.
// ---------------------------------------------------------------------------
pub mod alarms_update_routes;
pub mod alarm_refresh_routes;
pub mod alarm_log_routes;
pub mod remote_points_refresh_routes;
pub mod buildings_routes;
pub mod arrays_refresh_routes;
pub mod arrays_update_routes;
pub mod conversion_tables_refresh_routes;
pub mod conversion_tables_update_routes;
pub mod custom_units_refresh_routes;
pub mod custom_units_update_routes;
pub mod email_settings_routes;
pub mod expansion_io_routes;
pub mod graphics_batch_routes;
pub mod graphics_refresh_routes;
pub mod graphics_update_routes;
pub mod holidays_batch_routes;
pub mod holidays_update_routes;
pub mod holiday_refresh_routes;
pub mod input_batch_routes;
pub mod input_refresh_routes;
pub mod input_update_routes;
pub mod output_batch_routes;
pub mod output_refresh_routes;
pub mod output_update_routes;
pub mod pid_batch_routes;
pub mod pid_controllers_update_routes;
pub mod pid_loop_refresh_routes;
pub mod point_sets_routes;
pub mod programs_batch_routes;
pub mod programs_update_routes;
pub mod program_refresh_routes;
pub mod schedules_batch_routes;
pub mod schedules_update_routes;
pub mod schedule_time_routes;
pub mod schedule_refresh_routes;
pub mod settings_routes;
pub mod specialized_routes;
pub mod trendlog_enhanced_routes;
pub mod trendlog_monitor_routes;
pub mod trendlog_refresh_routes;
pub mod trendlog_webmsg_routes;
pub mod users_refresh_routes;
pub mod users_update_routes;
pub mod variable_batch_routes;
pub mod variable_refresh_routes;
pub mod variable_update_routes;



// Helper function to check if T3000 device database is available
#[allow(dead_code)]
pub(super) async fn ensure_t3_device_db_available(state: &T3AppState) -> Result<(), StatusCode> {
    if state.t3_device_conn.is_none() {
        eprintln!("T3000 device database unavailable - feature disabled");
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    Ok(())
}

// Helper macro to get T3000 device database connection or return service unavailable
/// Wrapper returned by `get_t3_device_conn!` that implements `Deref` so
/// existing `&*db` call sites continue to work unchanged.
pub(super) struct LocalDbConn(sea_orm::DatabaseConnection);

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
pub(super) fn get_valid_table_names() -> &'static [&'static str] {
    &[
        "DEVICES", "INPUTS", "OUTPUTS", "VARIABLES", "PROGRAMS",
        "SCHEDULES", "PID_TABLE", "HOLIDAYS", "GRAPHICS", "ALARMS",
        "MONITORDATA", "TRENDLOGS", "TRENDLOG_INPUTS", "TRENDLOG_DATA", "ARRAYS", "HAYSTACK_ENTITY"
        , "TRENDLOG_POINT_SETS", "ALARM_LOG", "REMOTE_POINTS"
    ]
}

/// Maps a request-supplied table name to its allowlisted constant, so only
/// that constant is ever written into SQL.
pub(super) fn allowlisted_table(table: &str) -> Result<&'static str, StatusCode> {
    get_valid_table_names()
        .iter()
        .copied()
        .find(|t| *t == table)
        .ok_or(StatusCode::BAD_REQUEST)
}

pub(super) fn bind_placeholder(backend: DatabaseBackend, index: usize) -> String {
    match backend {
        DatabaseBackend::Postgres => format!("${}", index),
        _ => "?".to_string(),
    }
}

pub(super) fn is_plain_identifier(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Column names the database reports for an allowlisted table.
pub(super) async fn table_column_names(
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
pub(super) fn resolve_payload_columns(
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

pub(super) fn json_to_sql_value(value: &Value) -> sea_orm::Value {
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
pub(super) fn list_tables_sql(backend: DatabaseBackend) -> String {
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
pub(super) fn column_names_sql(backend: DatabaseBackend, table: &str) -> String {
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


// Handler bodies live in `routes/handlers/*.rs` (one module per domain).
// Declared here 鈥?after the `get_t3_device_conn!` macro 鈥?so the macro stays
// in textual scope for every handler module.
mod handlers;
use handlers::*;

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
        .merge(create_schedule_time_routes())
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
        .merge(create_alarm_log_routes())
        .merge(create_trendlog_refresh_routes())
        .merge(create_graphics_refresh_routes())  // ENABLED
        .merge(create_arrays_refresh_routes())  // ENABLED
        .merge(create_remote_points_refresh_routes())  // Network Points (entryType 18)
        .merge(create_buildings_routes())  // Buildings list (read only, from T3000.db)
        .merge(create_conversion_tables_refresh_routes())  // ENABLED (renamed from tables)
        .merge(create_users_refresh_routes())  // ENABLED
        .merge(create_custom_units_refresh_routes())  // ENABLED
}

// ============================================================================
// GENERIC TABLE HANDLERS
// Supports both SeaORM (PG/MySQL/SQLite) and MSSQL (tiberius) backends
// ============================================================================

