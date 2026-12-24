//! Sync Health API
//!
//! Single aggregate endpoint `GET /api/sync/health` that returns everything
//! the dashboard needs about sync status and database health — role, center DB
//! connection state, last-sync time, records written today, DB size and path.
//!
//! All data is read from:
//!   - `T3AppState` (role, MSSQL pool, connections)
//!   - `DATA_SYNC_METADATA` table (last sync time, records today)
//!   - Filesystem (DB file size + path)
//!
//! Additionally provides:
//!   `GET  /api/sync/event-log`  — paginated sync event log
//!   `POST /api/sync/event-log`  — write one event (called by FFI sync loop)

use serde::{Deserialize, Serialize};
use std::time::Instant;


// ============================================================================
// Sync Health Response
// ============================================================================

use super::*;

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SyncHealthResponse {
    /// PC role: "server" | "client" | "standalone"
    pub role: String,
    /// Whether [ServerDatabase] enabled=1 in INI
    pub center_db_enabled: bool,
    /// Whether the center DB runtime connection is alive
    pub center_db_connected: bool,
    /// Detailed center DB runtime state.
    pub center_db_status: String,
    /// Human-readable center DB status message.
    pub center_db_message: Option<String>,
    /// Whether MSSQL pool is active (direct write path)
    pub mssql_pool_active: bool,
    /// Backend configured for Shared DB mode.
    pub backend_type: String,
    /// Backend currently servicing device data at runtime.
    pub runtime_backend_type: String,
    /// Whether writes are currently blocked because center DB is unavailable.
    pub writes_blocked: bool,
    /// Center DB host from the active backend config.
    pub center_db_host: Option<String>,
    /// Center DB port from the active backend config.
    pub center_db_port: Option<i32>,
    /// Center DB database name from the active backend config.
    pub center_db_database_name: Option<String>,
    /// Whether schema initialization is a valid next action.
    pub can_init_schema: bool,
    /// Hostname of this PC
    pub hostname: String,

    /// Last sync time (ISO string), null if never synced
    pub last_sync_time: Option<String>,
    /// How long ago the last sync was (e.g. "2 min ago")
    pub last_sync_ago: Option<String>,

    /// Records written today across all data types
    pub records_today: RecordsToday,

    /// Local SQLite DB size in bytes
    pub db_size_bytes: u64,
    /// Human-readable size (e.g. "245.3 MB")
    pub db_size_human: String,
    /// Absolute path to the DB folder
    pub db_folder_path: String,
    /// Absolute path to the DB file
    pub db_file_path: String,

    /// Total devices seen in sync today
    pub devices_synced_today: i64,

    /// Scope of /api/sync/event-log storage.
    /// Can be "local" or "hybrid" depending on center DB runtime state.
    pub event_log_scope: String,
    /// Human-readable note explaining event-log storage behavior.
    pub event_log_note: String,

    /// Whether FFI sampling is currently paused (center DB down)
    pub sampling_paused: bool,
    /// Human-readable reason for the pause, or null when active
    pub paused_reason: Option<String>,
    /// Current sync sampling interval in seconds.
    pub sync_interval_secs: u32,
}

#[derive(Clone)]
pub(crate) struct CachedSyncHealth {
    pub(crate) created_at: Instant,
    pub(crate) payload: SyncHealthResponse,
}

#[derive(Debug, Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RecordsToday {
    pub inputs: i64,
    pub outputs: i64,
    pub variables: i64,
    pub trendlogs: i64,
    pub total: i64,
}

// ============================================================================
// App Log Types  (T3_APP_LOG — replaces SYNC_EVENT_LOG and SYSTEM_LOGS)
// ============================================================================

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum EventLevel {
    Info,
    Warn,
    Error,
}

impl EventLevel {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            EventLevel::Info => "info",
            EventLevel::Warn => "warn",
            EventLevel::Error => "error",
        }
    }
    pub(crate) fn from_str(s: &str) -> Self {
        match s {
            "warn" => EventLevel::Warn,
            "error" => EventLevel::Error,
            _ => EventLevel::Info,
        }
    }
}

/// One row returned by GET /api/sync/event-log
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppLogEntry {
    pub id: i64,
    pub ts: String,
    pub ts_unix: i64,
    pub level: EventLevel,
    pub category: String,
    pub sink: Option<String>,
    pub source: Option<String>,
    pub hostname: Option<String>,
    pub role: Option<String>,
    pub device_serial: Option<String>,
    pub message: String,
    pub details: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InsertEventRequest {
    pub level: Option<EventLevel>,
    pub category: Option<String>,
    pub source: Option<String>,
    pub device_serial: Option<String>,
    pub message: String,
    pub details: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EventLogQuery {
    #[serde(default = "default_log_limit")]
    pub limit: u32,
    #[serde(default)]
    pub page: u32,
    pub level: Option<String>,
    pub category: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LogValidationAliasItem {
    pub(crate) raw_category: String,
    pub(crate) canonical_category: String,
    pub(crate) count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LogValidationUnknownItem {
    pub(crate) raw_category: String,
    pub(crate) count: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogCategoryConfig {
    pub category: String,
    pub display_name: String,
    pub description: String,
    pub group: String,         // "system" | "operational" | "debug"
    pub enabled: bool,
    pub detail_mode: String,   // "SUMMARY" | "FULL"
    pub min_level: String,     // "INFO" | "WARN" | "ERROR" | "DEBUG"
    pub target: String,        // "sqlite" | "mssql" | "both"
    pub sink_db: bool,
    pub sink_file: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLogSettingsRequest {
    pub settings: Vec<UpdateLogCategoryConfig>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLogCategoryConfig {
    pub category: String,
    pub enabled: bool,
    pub detail_mode: String,
    pub min_level: String,
    #[serde(default)]
    pub sink_db: Option<bool>,
    #[serde(default)]
    pub sink_file: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyLogProfileRequest {
    pub profile: String,
    #[serde(default)]
    pub ttl_sec: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetGlobalLoggingRequest {
    pub(crate) enabled: bool,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCheck {
    pub severity: String,
    pub title: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDiagnosticsResponse {
    /// Runtime role from the running service (same as GET /api/sync/health role).
    pub role: String,
    pub hostname: String,
    /// setting.ini [ServerDatabase] role (read from disk now).
    pub ini_role: String,
    pub ini_center_db_enabled: bool,
    /// True when setting.ini has enabled=1 and role=server (same gate as lib.rs FFI startup).
    pub sync_runs_on_this_pc: bool,
    /// True when ini role disagrees with runtime role (restart required).
    pub role_mismatch: bool,
    /// Where dashboard sync KPIs / metadata come from.
    pub metrics_source: String,
    pub ffi_sync_host: Option<String>,
    pub event_log_scope: String,
    pub event_log_note: String,
    pub checks: Vec<DiagnosticCheck>,
    pub recent_ffi_events: Vec<AppLogEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SamplingStatusResponse {
    pub(crate) paused: bool,
    pub(crate) pause_reason: Option<String>,
    pub(crate) sync_interval_secs: u32,
    pub(crate) service_running: bool,
}

#[derive(Deserialize, Default)]
pub(crate) struct PauseBody {
    pub(crate) reason: Option<String>,
}

