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

use axum::{
    extract::State,
    response::Json,
};
use chrono::{Datelike, Local, TimeZone, Utc};
use sea_orm::*;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::{debug, warn};

use crate::app_state::T3AppState;
use crate::error::Result;

// ============================================================================
// Sync Health Response
// ============================================================================

// Split by concern; the router and the response builder stay here.
mod types;
mod logs;
mod settings;
mod diagnostics;

pub use self::types::*;
pub use self::logs::*;
pub(crate) use self::settings::*;
pub use self::diagnostics::*;

const SYNC_HEALTH_CACHE_TTL: Duration = Duration::from_secs(2);

pub(crate) fn sync_health_cache() -> &'static RwLock<Option<CachedSyncHealth>> {
    static CACHE: OnceLock<RwLock<Option<CachedSyncHealth>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

pub(crate) fn default_log_limit() -> u32 {
    50
}

// ============================================================================
// DB helpers
// ============================================================================

pub(crate) fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB"];
    if bytes == 0 {
        return "0 B".to_string();
    }
    let i = ((bytes as f64).ln() / 1024_f64.ln()).floor() as usize;
    let i = i.min(UNITS.len() - 1);
    format!("{:.1} {}", bytes as f64 / 1024_f64.powi(i as i32), UNITS[i])
}

pub(crate) fn time_ago(unix_ts: i64) -> String {
    let now = Utc::now().timestamp();
    let secs = now.saturating_sub(unix_ts);
    if secs < 60 {
        return "Just now".to_string();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{} min ago", mins);
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{} hr ago", hours);
    }
    format!("{} days ago", hours / 24)
}

pub(crate) async fn get_device_db_conn(state: &T3AppState) -> Option<sea_orm::DatabaseConnection> {
    if let Some(arc) = &state.t3_device_conn {
        return Some(arc.lock().await.clone());
    }
    if let Some(arc) = &state.local_config_conn {
        return Some(arc.lock().await.clone());
    }
    None
}

pub(crate) async fn get_local_log_db_conn(state: &T3AppState) -> Option<sea_orm::DatabaseConnection> {
    if let Some(arc) = &state.local_config_conn {
        return Some(arc.lock().await.clone());
    }
    if let Some(arc) = &state.t3_device_conn {
        return Some(arc.lock().await.clone());
    }
    None
}

pub(crate) async fn resolve_db_info(
    state: &T3AppState,
    server_status: &crate::web_routing::ServerDbStatus,
) -> (u64, String, String, String) {
    // Shared DB mode: prefer MSSQL-reported size/path.
    if server_status.enabled {
        let host = server_status.host.clone().unwrap_or_else(|| "SQL Server".to_string());
        let db_name = server_status
            .database_name
            .clone()
            .unwrap_or_else(|| "(unknown-db)".to_string());

        if let Some(pool) = &state.mssql_pool {
            if let Ok(mut conn) = pool.get().await {
                // Total allocated DB size in bytes (sum of all files in current DB)
                let size_bytes = if let Ok(stream) = conn
                    .query(
                        "SELECT CAST(SUM(CAST(size AS BIGINT)) * 8192 AS BIGINT) AS total_bytes FROM sys.database_files",
                        &[],
                    )
                    .await
                {
                    stream
                        .into_row()
                        .await
                        .ok()
                        .flatten()
                        .and_then(|r| r.get::<i64, _>(0))
                        .unwrap_or(0)
                        .max(0) as u64
                } else {
                    0
                };

                // Try to get one physical file path for visibility.
                let physical_path = if let Ok(stream) = conn
                    .query(
                        "SELECT TOP 1 physical_name FROM sys.database_files ORDER BY file_id",
                        &[],
                    )
                    .await
                {
                    if let Some(row) = stream.into_row().await.ok().flatten() {
                        row.get::<&str, _>(0).map(|s| s.to_string())
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some(path) = physical_path {
                    let folder = std::path::Path::new(&path)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| format!("{} / {}", host, db_name));
                    return (size_bytes, format_bytes(size_bytes), folder, path);
                }

                // If no path was returned, fall back to host/db target text.
                return (
                    size_bytes,
                    if size_bytes > 0 {
                        format_bytes(size_bytes)
                    } else {
                        "N/A".to_string()
                    },
                    format!("{} / {}", host, db_name),
                    format!("{} / {}", host, db_name),
                );
            }
        }

        // Shared mode configured but no active pool/lookup failed.
        return (
            0,
            "N/A".to_string(),
            format!("{} / {}", host, db_name),
            format!("{} / {}", host, db_name),
        );
    }

    // Standalone mode: local SQLite size/path from runtime DB URL.
    let raw_url = crate::utils::T3_DEVICE_DATABASE_URL.clone();
    let rel_path = raw_url
        .strip_prefix("sqlite://")
        .unwrap_or("Database/webview_t3_device.db")
        .to_string();
    let db_path_abs = {
        let p = std::path::Path::new(&rel_path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(p)
        }
    };

    let db_size_bytes = std::fs::metadata(&db_path_abs).map(|m| m.len()).unwrap_or(0);
    let db_size_human = format_bytes(db_size_bytes);
    let db_folder_path = db_path_abs
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let db_file_path = db_path_abs.to_string_lossy().to_string();
    (db_size_bytes, db_size_human, db_folder_path, db_file_path)
}

// ============================================================================
// GET /api/sync/health
// ============================================================================

pub(crate) async fn get_sync_health(State(state): State<T3AppState>) -> Result<Json<SyncHealthResponse>> {
    {
        let cache_guard = sync_health_cache().read().await;
        if let Some(cached) = cache_guard.as_ref() {
            if cached.created_at.elapsed() <= SYNC_HEALTH_CACHE_TTL {
                debug!(
                    cache_age_ms = cached.created_at.elapsed().as_millis() as u64,
                    "GET /api/sync/health cache hit"
                );
                return Ok(Json(cached.payload.clone()));
            }
        }
    }

    let response = build_sync_health_response(&state).await?;
    {
        let mut cache_guard = sync_health_cache().write().await;
        *cache_guard = Some(CachedSyncHealth {
            created_at: Instant::now(),
            payload: response.clone(),
        });
    }
    Ok(Json(response))
}

pub(crate) async fn build_sync_health_response(state: &T3AppState) -> Result<SyncHealthResponse> {
    let total_started = Instant::now();

    let resolve_status_started = Instant::now();
    let server_status = crate::web_routing::resolve_server_db_status(state).await;
    let resolve_status_elapsed_ms = resolve_status_started.elapsed().as_millis() as u64;
    let hostname = server_status.hostname.clone();

    let role = if !server_status.enabled {
        "standalone".to_string()
    } else {
        server_status.role.clone()
    };

    // Shared DB mode is always modeled as MSSQL from the dashboard perspective,
    // even when connectivity/schema state is unhealthy.
    let backend_type = if server_status.enabled {
        "mssql".to_string()
    } else {
        server_status.configured_backend.clone()
    };

    let runtime_backend_type = if server_status.enabled {
        "mssql".to_string()
    } else {
        server_status.runtime_backend.clone()
    };

    let writes_blocked = server_status.writes_blocked;

    let resolve_db_info_started = Instant::now();
    let (db_size_bytes, db_size_human, db_folder_path, db_file_path) =
        resolve_db_info(state, &server_status).await;
    let resolve_db_info_elapsed_ms = resolve_db_info_started.elapsed().as_millis() as u64;

    // Query DATA_SYNC_METADATA for last sync + records today
    let mut last_sync_time: Option<String> = None;
    let mut last_sync_ago: Option<String> = None;
    let mut records_today = RecordsToday::default();
    let mut devices_synced_today: i64 = 0;

    let metadata_started = Instant::now();
    if let Some(db) = get_device_db_conn(state).await {
        let backend = db.get_database_backend();
        // -- Last sync time (most recent LOGGING_DATA_CYCLE or any FFI record)
        let raw_last = db
            .query_one(sea_orm::Statement::from_string(
                backend,
                r#"SELECT MAX(sync_time) AS t FROM DATA_SYNC_METADATA
                   WHERE sync_method = 'FFI_BACKEND'"#
                    .to_string(),
            ))
            .await
            .ok()
            .flatten();

        if let Some(row) = raw_last {
            if let Ok(ts) = row.try_get::<i64>("", "t") {
                let dt = Local.timestamp_opt(ts, 0).single();
                last_sync_time = dt.map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string());
                last_sync_ago = Some(time_ago(ts));
            }
        }

        // -- Today's midnight timestamp
        let today_start = {
            let now = Local::now();
            Local
                .with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
                .single()
                .map(|d| d.timestamp())
                .unwrap_or_else(|| Utc::now().timestamp() - 86400)
        };

        // Records today by type
        let today_rows = db
            .query_all(sea_orm::Statement::from_string(
                backend,
                format!(
                    r#"SELECT data_type, SUM(records_synced) AS total
                       FROM DATA_SYNC_METADATA
                       WHERE sync_time >= {} AND sync_method = 'FFI_BACKEND'
                       GROUP BY data_type"#,
                    today_start
                ),
            ))
            .await
            .unwrap_or_default();

        for row in today_rows {
            let dt: String = row.try_get("", "data_type").unwrap_or_default();
            let total: i64 = row.try_get("", "total").unwrap_or(0);
            match dt.as_str() {
                "INPUTS" => records_today.inputs += total,
                "OUTPUTS" => records_today.outputs += total,
                "VARIABLES" => records_today.variables += total,
                "TRENDLOG_DATA" | "TRENDLOG_DETAIL" => records_today.trendlogs += total,
                _ => {}
            }
        }
        records_today.total =
            records_today.inputs + records_today.outputs + records_today.variables + records_today.trendlogs;

        // Distinct devices synced today
        let dev_row = db
            .query_one(sea_orm::Statement::from_string(
                backend,
                format!(
                    r#"SELECT COUNT(DISTINCT serial_number) AS cnt
                       FROM DATA_SYNC_METADATA
                       WHERE sync_time >= {} AND sync_method = 'FFI_BACKEND'
                         AND serial_number != 'ALL'"#,
                    today_start
                ),
            ))
            .await
            .ok()
            .flatten();

        if let Some(row) = dev_row {
            devices_synced_today = row.try_get::<i64>("", "cnt").unwrap_or(0);
        }
    }
    let metadata_elapsed_ms = metadata_started.elapsed().as_millis() as u64;

    // In center DB mode with blocked writes, do not surface historical local
    // metadata as "today" counts. Keep dashboard counts explicitly at zero.
    if server_status.enabled && writes_blocked {
        records_today = RecordsToday::default();
        devices_synced_today = 0;
    }

    let sync_interval_secs = if let Some(db) = get_local_log_db_conn(state).await {
        crate::server_db::config_api::get_sync_interval_secs(&db)
            .await
            .unwrap_or(300)
    } else {
        300
    };

    let total_elapsed_ms = total_started.elapsed().as_millis() as u64;
    if total_elapsed_ms > 1500 {
        warn!(
            elapsed_ms = total_elapsed_ms,
            resolve_status_ms = resolve_status_elapsed_ms,
            resolve_db_info_ms = resolve_db_info_elapsed_ms,
            metadata_ms = metadata_elapsed_ms,
            center_db_enabled = server_status.enabled,
            center_db_status = %server_status.center_db_status,
            "GET /api/sync/health slow response"
        );
    } else {
        debug!(
            elapsed_ms = total_elapsed_ms,
            resolve_status_ms = resolve_status_elapsed_ms,
            resolve_db_info_ms = resolve_db_info_elapsed_ms,
            metadata_ms = metadata_elapsed_ms,
            center_db_enabled = server_status.enabled,
            center_db_status = %server_status.center_db_status,
            "GET /api/sync/health completed"
        );
    }

    let (event_log_scope, event_log_note) = if server_status.mssql_pool_active {
        (
            "hybrid".to_string(),
            "Activity Log can include local SQLite rows and center MSSQL rows.".to_string(),
        )
    } else {
        (
            "local".to_string(),
            "Activity Log entries are stored locally on this PC. DB sink falls back to local SQLite when center DB is unavailable.".to_string(),
        )
    };

    let response = SyncHealthResponse {
        role,
        center_db_enabled: server_status.enabled,
        center_db_connected: server_status.server_connected,
        center_db_status: server_status.center_db_status,
        center_db_message: server_status.center_db_message,
        mssql_pool_active: server_status.mssql_pool_active,
        backend_type,
        runtime_backend_type,
        writes_blocked,
        center_db_host: server_status.host,
        center_db_port: server_status.port,
        center_db_database_name: server_status.database_name,
        can_init_schema: server_status.can_init_schema,
        hostname,
        last_sync_time,
        last_sync_ago,
        records_today,
        db_size_bytes,
        db_size_human,
        db_folder_path,
        db_file_path,
        devices_synced_today,
        event_log_scope,
        event_log_note,
        sampling_paused: crate::app_state::is_sampling_paused(),
        paused_reason: crate::app_state::get_pause_reason(),
        sync_interval_secs,
    };

    Ok(response)
}

// ============================================================================
// T3_APP_LOG — SQLite raw table helpers
// ============================================================================

