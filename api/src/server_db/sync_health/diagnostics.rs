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
    routing::{get, post},
    Router,
};
use chrono::{Local, NaiveDateTime, TimeZone};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::app_state::T3AppState;
use crate::error::Result;

// ============================================================================
// Sync Health Response
// ============================================================================

use super::*;

pub(crate) fn last_sync_age_secs(last_sync_time: &Option<String>) -> Option<i64> {
    let raw = last_sync_time.as_ref()?;
    let naive = NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S").ok()?;
    let local_dt = Local.from_local_datetime(&naive).single()?;
    Some(Local::now().timestamp() - local_dt.timestamp())
}

pub(crate) fn build_diagnostic_checks(
    health: &SyncHealthResponse,
    ini_cfg: &crate::ini_config::ServerDbIniConfig,
    sync_runs_on_this_pc: bool,
    role_mismatch: bool,
    server_proxy_error: Option<&str>,
) -> Vec<DiagnosticCheck> {
    let mut checks: Vec<DiagnosticCheck> = Vec::new();

    if role_mismatch {
        checks.push(DiagnosticCheck {
            severity: "error".into(),
            title: "INI and running service disagree — restart required".into(),
            detail: format!(
                "{}: enabled={}, role={}. Running service role={}. FFI startup uses INI at boot; dashboard uses runtime role.",
                crate::ini_config::ini_file_name(),
                ini_cfg.enabled, ini_cfg.role, health.role
            ),
            hint: Some(
                crate::app_config::brand_text(&format!(
                    "Restart the T3000 webview / Rust service after changing {}.",
                    crate::ini_config::ini_file_name()
                ))
                .into(),
            ),
        });
    }

    match health.role.as_str() {
        "standalone" => {
            checks.push(DiagnosticCheck {
                severity: "info".into(),
                title: "This PC: standalone (not Shared DB)".into(),
                detail: "Background FFI interval sync is disabled. Only realtime device writes are active.".into(),
                hint: Some(format!(
                    "Enable Shared DB + role=server in {} to use interval sync.",
                    crate::ini_config::ini_file_name()
                )),
            });
        }
        "client" => {
            let host = health
                .center_db_host
                .clone()
                .unwrap_or_else(|| "server PC".into());
            checks.push(DiagnosticCheck {
                severity: "info".into(),
                title: "This PC: CLIENT — FFI sync does not run here".into(),
                detail: format!(
                    "Dashboard Last Sync / Records Today are proxied from {}:9103 (not this machine).",
                    host
                ),
                hint: Some(
                    "To debug sync, open the dashboard or Develop → Logs on the server PC.".into(),
                ),
            });
            if let Some(err) = server_proxy_error {
                checks.push(DiagnosticCheck {
                    severity: "error".into(),
                    title: "Cannot reach server sync API".into(),
                    detail: err.to_string(),
                    hint: Some(
                        "Verify the server PC is online, port 9103 is open, and Database Config host matches the server IP.".into(),
                    ),
                });
            }
        }
        "server" => {
            checks.push(DiagnosticCheck {
                severity: "ok".into(),
                title: "This PC: SERVER — FFI sync host".into(),
                detail: format!(
                    "Dashboard sync KPIs are read from local DATA_SYNC_METADATA on {} (this machine).",
                    health.hostname
                ),
                hint: None,
            });
            if sync_runs_on_this_pc {
                checks.push(DiagnosticCheck {
                    severity: "ok".into(),
                    title: format!(
                        "{} allows FFI interval sync",
                        crate::ini_config::ini_file_name()
                    ),
                    detail: format!(
                        "enabled=1, role=server — service should run the FFI loop every {} seconds.",
                        health.sync_interval_secs
                    ),
                    hint: Some(
                        "If cycles still fail, check Activity Log category POLL (source ffi_sync) below.".into(),
                    ),
                });
            } else {
                checks.push(DiagnosticCheck {
                    severity: "error".into(),
                    title: format!(
                        "{} blocks FFI interval sync",
                        crate::ini_config::ini_file_name()
                    ),
                    detail: format!(
                        "Current INI: enabled={}, role={}. Need enabled=1 and role=server, then restart the service.",
                        ini_cfg.enabled, ini_cfg.role
                    ),
                    hint: Some(
                        "Activity Log STARTUP may show \"FFI Sync Service DISABLED\".".into(),
                    ),
                });
            }
        }
        _ => {}
    }

    if health.center_db_enabled && !health.center_db_connected {
        checks.push(DiagnosticCheck {
            severity: "error".into(),
            title: "Center database disconnected".into(),
            detail: health
                .center_db_message
                .clone()
                .unwrap_or_else(|| format!("Status: {}", health.center_db_status)),
            hint: Some("Use Test Connection on the dashboard or Database Config to fix connectivity.".into()),
        });
    }

    if health.writes_blocked {
        checks.push(DiagnosticCheck {
            severity: "error".into(),
            title: "Writes blocked — today counts forced to zero".into(),
            detail: "Center DB is enabled but unavailable; dashboard zeros Records/Devices Today even if old metadata exists.".into(),
            hint: None,
        });
    }

    if health.sampling_paused {
        checks.push(DiagnosticCheck {
            severity: "warn".into(),
            title: "FFI sampling paused".into(),
            detail: health
                .paused_reason
                .clone()
                .unwrap_or_else(|| "Sampling paused by policy.".into()),
            hint: None,
        });
    }

    if health.center_db_enabled && health.role == "server" && !health.mssql_pool_active {
        checks.push(DiagnosticCheck {
            severity: "warn".into(),
            title: "MSSQL pool inactive — sync cycles may be skipped".into(),
            detail: "When center DB mode is on but the pool is down, each cycle logs policy=center_db_skip_retry and writes no metadata.".into(),
            hint: Some("Restore SQL Server connectivity on this server PC.".into()),
        });
    }

    if let Some(age_secs) = last_sync_age_secs(&health.last_sync_time) {
        let interval = health.sync_interval_secs.max(30) as i64;
        if age_secs > interval * 3 {
            let severity = if age_secs > 86_400 { "error" } else { "warn" };
            checks.push(DiagnosticCheck {
                severity: severity.into(),
                title: "Last sync is stale".into(),
                detail: format!(
                    "Last successful FFI metadata write was {} ago ({}) — expected about every {}s.",
                    health.last_sync_ago.clone().unwrap_or_else(|| "?".into()),
                    health.last_sync_time.clone().unwrap_or_default(),
                    interval
                ),
                hint: Some(
                    "Open Activity Log, filter POLL, and look for policy= or GET_PANELS_LIST messages.".into(),
                ),
            });
        }
    } else if health.role == "server" && sync_runs_on_this_pc {
        checks.push(DiagnosticCheck {
            severity: "warn".into(),
            title: "No sync metadata recorded yet".into(),
            detail: "DATA_SYNC_METADATA has no FFI_BACKEND rows — the service may still be starting (30s delay) or cycles are failing.".into(),
            hint: None,
        });
    }

    if health.center_db_enabled
        && !health.writes_blocked
        && health.records_today.total == 0
        && health.devices_synced_today == 0
        && health.last_sync_time.is_some()
    {
        checks.push(DiagnosticCheck {
            severity: "warn".into(),
            title: "No sync activity today".into(),
            detail: "Last sync exists but Records Today and Devices Today are both zero (local midnight boundary).".into(),
            hint: Some(
                "Confirm sync cycles are completing on the server after midnight local time.".into(),
            ),
        });
    }

    if checks.is_empty() {
        checks.push(DiagnosticCheck {
            severity: "ok".into(),
            title: "No issues detected".into(),
            detail: "Sync health checks passed with current configuration.".into(),
            hint: None,
        });
    }

    checks
}

pub(crate) async fn fetch_recent_ffi_events(state: &T3AppState, limit: usize) -> Vec<AppLogEntry> {
    let mut merged: Vec<(i64, AppLogEntry)> = Vec::new();

    if let Some(pool) = crate::server_db_writer::get_server_mssql_pool() {
        for row in crate::server_db::mssql_queries::query_app_log(pool, None, Some("POLL"), 40)
            .await
            .unwrap_or_default()
        {
            if row["source"].as_str() != Some("ffi_sync") {
                continue;
            }
            let entry = json_to_log_entry(&row);
            merged.push((entry.ts_unix, entry));
        }
        for row in crate::server_db::mssql_queries::query_app_log(pool, None, Some("DEVICE"), 20)
            .await
            .unwrap_or_default()
        {
            if row["source"].as_str() != Some("ffi_sync") {
                continue;
            }
            let entry = json_to_log_entry(&row);
            merged.push((entry.ts_unix, entry));
        }
    }

    if let Some(db) = get_local_log_db_conn(state).await {
        ensure_app_log_table(&db).await;
        for row in query_sqlite_log_raw(&db, None, Some("POLL"), 40).await {
            if row["source"].as_str() != Some("ffi_sync") {
                continue;
            }
            let entry = json_to_log_entry(&row);
            merged.push((entry.ts_unix, entry));
        }
        for row in query_sqlite_log_raw(&db, None, Some("STARTUP"), 10).await {
            if row["source"].as_str() != Some("ffi_sync") {
                continue;
            }
            let entry = json_to_log_entry(&row);
            merged.push((entry.ts_unix, entry));
        }
    }

    merged.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    merged.dedup_by(|a, b| a.1.id == b.1.id && a.0 == b.0);
    merged
        .into_iter()
        .take(limit)
        .map(|(_, e)| e)
        .collect()
}

pub(crate) async fn build_sync_diagnostics(
    state: &T3AppState,
    server_proxy_error: Option<String>,
) -> Result<SyncDiagnosticsResponse> {
    let health = build_sync_health_response(state).await?;
    let ini_cfg = crate::ini_config::read_server_db_config_auto();
    let sync_runs_on_this_pc = ini_cfg.enabled && ini_cfg.role == "server";
    let role_mismatch = ini_cfg.enabled
        && health.role != "standalone"
        && ini_cfg.role != health.role;

    let metrics_source = if health.role == "client" {
        let host = health
            .center_db_host
            .clone()
            .unwrap_or_else(|| "server".into());
        format!("remote_server:{}", host)
    } else {
        "this_pc".to_string()
    };

    let ffi_sync_host = if health.role == "client" {
        health.center_db_host.clone()
    } else if sync_runs_on_this_pc {
        Some(health.hostname.clone())
    } else {
        None
    };

    let mut checks = build_diagnostic_checks(
        &health,
        &ini_cfg,
        sync_runs_on_this_pc,
        role_mismatch,
        server_proxy_error.as_deref(),
    );

    // Surface skip reasons from the latest POLL ffi_sync row when present.
    let recent_ffi_events = fetch_recent_ffi_events(state, 12).await;
    if let Some(ev) = recent_ffi_events.first() {
        if let Some(details) = ev.details.as_deref() {
            if details.contains("policy=center_db_skip_retry") {
                checks.push(DiagnosticCheck {
                    severity: "warn".into(),
                    title: "Latest cycle: center DB skip".into(),
                    detail: "Most recent ffi_sync POLL log shows policy=center_db_skip_retry — cycle wrote no metadata.".into(),
                    hint: Some("Restore MSSQL pool on this PC (server) or fix SQL connectivity.".into()),
                });
            } else if details.contains("policy=standalone_skip") {
                checks.push(DiagnosticCheck {
                    severity: "warn".into(),
                    title: "Latest cycle: standalone skip".into(),
                    detail: format!(
                        "FFI loop is skipping because center DB is disabled in {} at cycle time.",
                        crate::ini_config::ini_file_name()
                    ),
                    hint: None,
                });
            }
        }
        if ev.message.contains("GET_PANELS_LIST timed out") {
            checks.push(DiagnosticCheck {
                severity: "warn".into(),
                title: crate::app_config::brand_text("Latest cycle: T3000 FFI timeout"),
                detail: ev.message.clone(),
                hint: Some(crate::app_config::brand_text("Ensure T3000.exe is running and BacnetWebView_HandleWebViewMsg is available.").into()),
            });
        }
    }

    Ok(SyncDiagnosticsResponse {
        role: health.role,
        hostname: health.hostname,
        ini_role: ini_cfg.role,
        ini_center_db_enabled: ini_cfg.enabled,
        sync_runs_on_this_pc,
        role_mismatch,
        metrics_source,
        ffi_sync_host,
        event_log_scope: health.event_log_scope,
        event_log_note: health.event_log_note,
        checks,
        recent_ffi_events,
    })
}

pub(crate) async fn get_sync_diagnostics(State(state): State<T3AppState>) -> Result<Json<SyncDiagnosticsResponse>> {
    let diagnostics = build_sync_diagnostics(&state, None).await?;
    Ok(Json(diagnostics))
}

pub(crate) async fn get_server_sync_diagnostics(
    State(state): State<T3AppState>,
) -> Json<serde_json::Value> {
    if !state.server_db_enabled || state.server_db_role != "client" {
        return Json(serde_json::json!({
            "ok": false,
            "error": "Not in client mode"
        }));
    }

    let server_ip = if let Some(ref local_conn) = state.local_config_conn {
        let db = local_conn.lock().await;
        crate::server_db::db_backend_config::load_active_config(&db)
            .await
            .ok()
            .and_then(|cfg| cfg.host)
    } else {
        None
    };

    let Some(server_ip) = server_ip else {
        return Json(serde_json::json!({
            "ok": false,
            "error": "Server IP not configured"
        }));
    };

    match fetch_server_get_raw(&server_ip, 9103, "/api/sync/diagnostics").await {
        Ok(body) => Json(serde_json::json!({ "ok": true, "serverIp": server_ip, "diagnostics": body })),
        Err(e) => Json(serde_json::json!({ "ok": false, "error": e, "serverIp": server_ip })),
    }
}

// Router
// ============================================================================

pub fn sync_health_routes() -> Router<T3AppState> {
    Router::new()
        .route("/api/sync/health", get(get_sync_health))
        .route("/api/sync/health/ping", get(ping_center_db))
        .route("/api/sync/diagnostics", get(get_sync_diagnostics))
        .route("/api/sync/server-diagnostics", get(get_server_sync_diagnostics))
        .route("/api/sync/server-health", get(get_server_sync_metrics))
        .route("/api/sync/event-log", get(get_event_log))
        .route("/api/sync/event-log", post(post_event))
        .route("/api/logs/settings", get(get_log_settings))
        .route("/api/logs/validation", get(get_log_validation))
        .route("/api/logs/profile/current", get(get_log_profile_current))
        .route("/api/logs/settings", axum::routing::put(put_log_settings))
        .route("/api/logs/profile/apply", post(apply_log_profile))
        .route("/api/logs/profile/disable", post(disable_log_profile))
        .route("/api/logs/enabled", get(get_logging_enabled))
        .route("/api/logs/enabled", axum::routing::put(put_logging_enabled))
        // FFI sampling control
        .route("/api/sync/sampling/status", get(get_sampling_status))
        .route("/api/sync/sampling/pause", post(post_sampling_pause))
        .route("/api/sync/sampling/resume", post(post_sampling_resume))
        .route("/api/sync/trigger", post(post_trigger_sync))
}

// ============================================================================
// GET /api/sync/sampling/status
// Returns real-time FFI sampling state: paused/active, pause reason, interval.
// ============================================================================

pub(crate) async fn get_sampling_status() -> Json<SamplingStatusResponse> {
    use crate::app_state::{get_pause_reason, is_sampling_paused};
    use crate::t3_device::ffi_sync_service::is_logging_service_running;

    // Read interval from DB config (same path used elsewhere), fallback 300s
    let sync_interval_secs = crate::t3_device::ffi_sync_service::T3000MainService::get_service()
        .map(|_| 300u32) // service is opaque; get from config API
        .unwrap_or(300);

    Json(SamplingStatusResponse {
        paused: is_sampling_paused(),
        pause_reason: get_pause_reason(),
        sync_interval_secs,
        service_running: is_logging_service_running(),
    })
}

// ============================================================================
// POST /api/sync/sampling/pause
// Body: { "reason": "optional human-readable reason" }
// Manually pause FFI sampling.
// ============================================================================

pub(crate) async fn post_sampling_pause(
    body: Option<Json<PauseBody>>,
) -> Json<serde_json::Value> {
    let reason = body
        .and_then(|b| b.reason.clone())
        .unwrap_or_else(|| "manually paused via API".to_string());
    crate::app_state::set_sampling_paused(&reason);
    Json(serde_json::json!({ "ok": true, "paused": true, "reason": reason }))
}

// ============================================================================
// POST /api/sync/sampling/resume
// Manually resume FFI sampling (clears any pause).
// ============================================================================

pub(crate) async fn post_sampling_resume() -> Json<serde_json::Value> {
    crate::app_state::set_sampling_active();
    Json(serde_json::json!({ "ok": true, "paused": false }))
}

// ============================================================================
// POST /api/sync/trigger
// Fires an immediate sync cycle in the background (non-blocking).
// Returns immediately; the sync runs concurrently.
// ============================================================================

pub(crate) async fn post_trigger_sync() -> Json<serde_json::Value> {
    use crate::t3_device::ffi_sync_service::sync_logging_data_once;

    if crate::app_state::is_sampling_paused() {
        return Json(serde_json::json!({
            "ok": false,
            "error": "sampling is paused — resume before triggering sync"
        }));
    }

    tokio::spawn(async move {
        if let Err(e) = sync_logging_data_once().await {
            tracing::warn!("manual sync trigger failed: {}", e);
        }
    });

    Json(serde_json::json!({ "ok": true, "message": "sync triggered in background" }))
}

// ============================================================================
// GET /api/sync/server-health
// Proxies to the server PC's /api/sync/health endpoint using a raw TCP
// connection (no extra dependencies required).  Only meaningful in client mode.
// Returns a small subset: devicesSyncedToday, recordsToday, lastSyncAgo,
// lastSyncTime, serverHostname.
// ============================================================================
pub(crate) async fn get_server_sync_metrics(
    State(state): State<T3AppState>,
) -> Json<serde_json::Value> {
    if !state.server_db_enabled || state.server_db_role != "client" {
        return Json(serde_json::json!({
            "ok": false,
            "error": "Not in client mode"
        }));
    }

    // Get the configured server host (SQL Server host == server PC IP)
    let server_ip = if let Some(ref local_conn) = state.local_config_conn {
        let db = local_conn.lock().await;
        crate::server_db::db_backend_config::load_active_config(&db)
            .await
            .ok()
            .and_then(|cfg| cfg.host)
    } else {
        None
    };

    let Some(server_ip) = server_ip else {
        return Json(serde_json::json!({
            "ok": false,
            "error": "Server IP not configured"
        }));
    };

    match fetch_server_get_raw(&server_ip, 9103, "/api/sync/health").await {
        Ok(body) => {
            // Extract only the fields we need.
            // /api/sync/health serialises with rename_all = "camelCase", so
            // index with camelCase keys here.
            Json(serde_json::json!({
                "ok": true,
                "devicesSyncedToday": body["devicesSyncedToday"],
                "recordsToday": {
                    "total":     body["recordsToday"]["total"],
                    "inputs":    body["recordsToday"]["inputs"],
                    "outputs":   body["recordsToday"]["outputs"],
                    "variables": body["recordsToday"]["variables"],
                    "trendlogs": body["recordsToday"]["trendlogs"],
                },
                "lastSyncAgo":  body["lastSyncAgo"],
                "lastSyncTime": body["lastSyncTime"],
                "serverHostname": body["hostname"],
            }))
        }
        Err(e) => Json(serde_json::json!({ "ok": false, "error": e })),
    }
}

/// Raw HTTP/1.1 GET over a plain TCP stream — no TLS, no extra crates.
pub(crate) async fn fetch_server_get_raw(
    host: &str,
    port: u16,
    path: &str,
) -> std::result::Result<serde_json::Value, String> {
    let addr = format!("{}:{}", host, port);

    let mut stream = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::TcpStream::connect(&addr),
    )
    .await
    .map_err(|_| format!("Connect to {} timed out", addr))?
    .map_err(|e| format!("TCP connect error: {}", e))?;

    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: application/json\r\n\r\n",
        path, host
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|e| format!("Write error: {}", e))?;

    let mut buf = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut buf))
        .await
        .map_err(|_| "Read timed out".to_string())?
        .map_err(|e| format!("Read error: {}", e))?;

    let raw = String::from_utf8_lossy(&buf);
    // HTTP response: headers\r\n\r\nbody
    let body = raw
        .find("\r\n\r\n")
        .map(|i| &raw[i + 4..])
        .ok_or_else(|| "No HTTP body in response".to_string())?;

    serde_json::from_str(body.trim()).map_err(|e| format!("JSON parse error: {}", e))
}
