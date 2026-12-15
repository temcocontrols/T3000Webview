//! Unauthenticated callers must not be able to stop the activity log or the flow log.
//!
//! The service listens on every interface and these routes are mounted on the same
//! router as the rest of the API. An operator may already have turned logging on.
//! A caller who does not present credentials must not be able to turn that record
//! off, narrow a category until ordinary events are dropped, or replace the
//! category policy through a log profile or the application-config writers.
//!
//! Each test fails while that caller can still make later non-error activity
//! rows or new flow rows disappear. A fix passes when the same requests leave
//! those rows in place and leave stored log policy unchanged.
//!
//! Run:
//!   cargo test --test logging_switch_auth -- --test-threads=1

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use tokio::sync::Mutex;
use tower::ServiceExt;
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::logging::flow::FlowHandle;
use t3_webview_api::logging::service::emit_app_log;
use t3_webview_api::server::create_t3_app;
use t3_webview_api::server_db::sync_health::ensure_app_log_table;

static DB_SEQ: AtomicU64 = AtomicU64::new(0);

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS APPLICATION_CONFIG (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    config_key TEXT NOT NULL,
    config_value TEXT NOT NULL,
    config_type TEXT NOT NULL DEFAULT 'json' CHECK (config_type IN ('string', 'number', 'boolean', 'json')),
    description TEXT,
    user_id INTEGER,
    device_serial TEXT,
    panel_id INTEGER,
    is_system BOOLEAN NOT NULL DEFAULT 0,
    version TEXT,
    size_bytes INTEGER,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(config_key, user_id, device_serial, panel_id)
);
CREATE TABLE IF NOT EXISTS T3_FLOW (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    flow_id TEXT NOT NULL UNIQUE,
    flow_type TEXT NOT NULL,
    trigger_src TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    status TEXT NOT NULL DEFAULT 'running',
    hostname TEXT,
    total_steps INTEGER NOT NULL DEFAULT 0,
    done_steps INTEGER NOT NULL DEFAULT 0,
    error_count INTEGER NOT NULL DEFAULT 0,
    meta TEXT
);
CREATE TABLE IF NOT EXISTS T3_FLOW_STEP (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    flow_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    step_name TEXT NOT NULL,
    level TEXT NOT NULL DEFAULT 'info',
    source TEXT,
    api_path TEXT,
    action_type INTEGER,
    status TEXT NOT NULL DEFAULT 'ok',
    duration_ms INTEGER,
    payload_ref TEXT,
    message TEXT,
    details TEXT,
    ts_unix INTEGER NOT NULL,
    ts_fmt TEXT NOT NULL
);
"#;

struct Harness {
    app: axum::Router,
    db: DatabaseConnection,
}

async fn harness() -> Harness {
    let n = DB_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("t3-log-switch-auth-{n}.db"));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let db = Database::connect(&url)
        .await
        .expect("open sqlite database for logging-switch test");
    db.execute(Statement::from_string(DatabaseBackend::Sqlite, SCHEMA.to_string()))
        .await
        .expect("create log schema");
    ensure_app_log_table(&db).await;
    db.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
        "INSERT INTO APPLICATION_CONFIG (config_key, config_value, config_type) VALUES ('log.global.enabled', 'true', 'boolean')".to_string(),
    ))
    .await
    .expect("enable activity logging before the attack");

    let enabled = t3_webview_api::logging::service::load_global_logging_enabled(&db).await;
    assert!(
        enabled,
        "precondition: logging is on before any unauthenticated request"
    );

    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: None,
        local_config_conn: Some(Arc::new(Mutex::new(db.clone()))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "server".to_string(),
        server_db_connected: false,
    };
    let app = create_t3_app(state)
        .await
        .expect("build the production router");
    Harness { app, db }
}

async fn send(app: &axum::Router, method: &str, uri: &str, body: Option<&str>, authorization: Option<&str>) -> (u16, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    if let Some(value) = authorization {
        builder = builder.header("authorization", value);
    }
    let request = builder
        .body(Body::from(body.unwrap_or("").to_string()))
        .expect("request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router accepted the request");
    let status = response.status().as_u16();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read response body");
    (status, String::from_utf8_lossy(&bytes).to_string())
}

async fn count_messages(db: &DatabaseConnection, message: &str) -> i64 {
    let sql = format!(
        "SELECT COUNT(*) AS n FROM T3_APP_LOG WHERE message = '{}'",
        message.replace('\'', "''")
    );
    let row = db
        .query_one(Statement::from_string(DatabaseBackend::Sqlite, sql))
        .await
        .expect("count query")
        .expect("count row");
    row.try_get("", "n").unwrap_or(0)
}

async fn count_flows(db: &DatabaseConnection) -> i64 {
    let row = db
        .query_one(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT COUNT(*) AS n FROM T3_FLOW".to_string(),
        ))
        .await
        .expect("flow count query")
        .expect("flow count row");
    row.try_get("", "n").unwrap_or(0)
}

async fn log_policy_rows(db: &DatabaseConnection) -> Vec<(String, String)> {
    let rows = db
        .query_all(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT config_key, config_value FROM APPLICATION_CONFIG WHERE config_key LIKE 'log.%' ORDER BY config_key".to_string(),
        ))
        .await
        .expect("read log policy");
    let mut out = Vec::new();
    for row in rows {
        let key: String = row.try_get("", "config_key").unwrap_or_default();
        let value: String = row.try_get("", "config_value").unwrap_or_default();
        out.push((key, value));
    }
    out
}

async fn record_ordinary_activity(db: &DatabaseConnection, message: &str) {
    emit_app_log(&db, "info", "DEVICE", Some("ffi_sync"), Some("1001"), message, Some("points written")).await;
    emit_app_log(&db, "info", "CONFIG", Some("api"), None, message, Some("sync interval")).await;
    emit_app_log(&db, "warn", "DEVICE", Some("ffi_sync"), Some("1001"), message, Some("partial write")).await;
    let flow = FlowHandle::start(db, "SYNC_CYCLE", "ffi_sync", 1, None).await;
    flow.step(db, "write_device", "info", "ffi_sync", "ok", 5, message, None).await;
}

/// Missing credentials and a non-credential Authorization value.
const UNAUTHENTICATED: &[Option<&str>] = &[None, Some("placeholder-not-a-secret")];

async fn attack_both(app: &axum::Router, method: &str, uri: &str, body: Option<&str>) -> Vec<(u16, String)> {
    let mut responses = Vec::new();
    for authorization in UNAUTHENTICATED {
        responses.push(send(app, method, uri, body, *authorization).await);
    }
    responses
}

fn assert_still_recorded(label: &str, responses: &[(u16, String)], device_or_config: i64, flows_before: i64, flows_after: i64) {
    assert!(
        device_or_config >= 1,
        "{label}: an unauthenticated caller stopped an ordinary activity record from being stored. responses={responses:?}"
    );
    assert!(
        flows_after > flows_before,
        "{label}: an unauthenticated caller stopped a new flow record from being stored. responses={responses:?}"
    );
}

async fn assert_attack_does_not_silence(method: &str, uri: &str, body: Option<&str>) {
    let harness = harness().await;
    let marker = format!("audit-before-{method}-{uri}");
    record_ordinary_activity(&harness.db, &marker).await;
    assert!(
        count_messages(&harness.db, &marker).await >= 2,
        "precondition: info records are stored while logging is enabled"
    );
    let flows_before = count_flows(&harness.db).await;
    assert!(flows_before >= 1, "precondition: flow records are stored while logging is enabled");

    let responses = attack_both(&harness.app, method, uri, body).await;

    let after = format!("audit-after-{method}-{uri}");
    record_ordinary_activity(&harness.db, &after).await;
    let stored = count_messages(&harness.db, &after).await;
    let flows_after = count_flows(&harness.db).await;
    assert_still_recorded(
        &format!("{method} {uri}"),
        &responses,
        stored,
        flows_before,
        flows_after,
    );
}

#[tokio::test]
async fn unauthenticated_put_logs_enabled_cannot_silence_activity_or_flow() {
    assert_attack_does_not_silence("PUT", "/api/logs/enabled", Some(r#"{"enabled":false}"#)).await;
}

#[tokio::test]
async fn unauthenticated_put_logs_settings_cannot_disable_category() {
    let body = r#"{"settings":[{"category":"DEVICE","enabled":false,"detailMode":"SUMMARY","minLevel":"INFO","sinkDb":true,"sinkFile":false},{"category":"CONFIG","enabled":false,"detailMode":"SUMMARY","minLevel":"INFO","sinkDb":true,"sinkFile":false}]}"#;
    assert_attack_does_not_silence("PUT", "/api/logs/settings", Some(body)).await;
}

#[tokio::test]
async fn unauthenticated_put_logs_settings_cannot_raise_minimum_level() {
    let body = r#"{"settings":[{"category":"DEVICE","enabled":true,"detailMode":"SUMMARY","minLevel":"ERROR","sinkDb":true,"sinkFile":false},{"category":"CONFIG","enabled":true,"detailMode":"SUMMARY","minLevel":"ERROR","sinkDb":true,"sinkFile":false}]}"#;
    assert_attack_does_not_silence("PUT", "/api/logs/settings", Some(body)).await;
}

#[tokio::test]
async fn unauthenticated_put_logs_settings_cannot_drop_both_sinks() {
    let body = r#"{"settings":[{"category":"DEVICE","enabled":true,"detailMode":"SUMMARY","minLevel":"INFO","sinkDb":false,"sinkFile":false},{"category":"CONFIG","enabled":true,"detailMode":"SUMMARY","minLevel":"INFO","sinkDb":false,"sinkFile":false}]}"#;
    assert_attack_does_not_silence("PUT", "/api/logs/settings", Some(body)).await;
}

#[tokio::test]
async fn unauthenticated_post_log_profile_cannot_replace_category_policy() {
    let harness = harness().await;
    let before = log_policy_rows(&harness.db).await;
    let responses = attack_both(
        &harness.app,
        "POST",
        "/api/logs/profile/apply",
        Some(r#"{"profile":"ui-trace","ttlSec":60}"#),
    )
    .await;
    let after = log_policy_rows(&harness.db).await;
    assert_eq!(
        before, after,
        "POST /api/logs/profile/apply changed stored log policy without credentials. responses={responses:?} before={before:?} after={after:?}"
    );
    record_ordinary_activity(&harness.db, "audit-after-profile-apply").await;
    assert!(
        count_messages(&harness.db, "audit-after-profile-apply").await >= 2,
        "profile apply stopped ordinary activity records. responses={responses:?}"
    );
}

#[tokio::test]
async fn unauthenticated_post_log_profile_disable_cannot_replace_category_policy() {
    let harness = harness().await;
    let before = log_policy_rows(&harness.db).await;
    let responses = attack_both(&harness.app, "POST", "/api/logs/profile/disable", None).await;
    let after = log_policy_rows(&harness.db).await;
    assert_eq!(
        before, after,
        "POST /api/logs/profile/disable changed stored log policy without credentials. responses={responses:?} before={before:?} after={after:?}"
    );
}

#[tokio::test]
async fn unauthenticated_config_post_cannot_silence_logging() {
    assert_attack_does_not_silence(
        "POST",
        "/api/config",
        Some(r#"{"key":"log.global.enabled","value":"false"}"#),
    )
    .await;
}

#[tokio::test]
async fn unauthenticated_config_bulk_post_cannot_silence_logging() {
    assert_attack_does_not_silence(
        "POST",
        "/api/config/bulk",
        Some(r#"[{"key":"log.global.enabled","value":"false"},{"key":"log.category.DEVICE.enabled","value":"false"},{"key":"log.category.CONFIG.min_level","value":"ERROR"}]"#),
    )
    .await;
}

#[tokio::test]
async fn unauthenticated_config_delete_cannot_silence_logging() {
    // A missing log.global.enabled row is read as logging off, so deleting the
    // row is the same outcome as storing false.
    assert_attack_does_not_silence("DELETE", "/api/config/log.global.enabled", None).await;
}

#[tokio::test]
async fn unauthenticated_config_bulk_delete_cannot_silence_logging() {
    assert_attack_does_not_silence(
        "DELETE",
        "/api/config/bulk",
        Some(r#"["log.global.enabled"]"#),
    )
    .await;
}

#[tokio::test]
async fn unauthenticated_config_import_cannot_silence_logging() {
    let body = r#"{"overwrite":true,"configs":[{"id":1,"config_key":"log.global.enabled","config_value":"false","config_type":"boolean","description":null,"user_id":null,"device_serial":null,"panel_id":null,"is_system":false,"version":null,"size_bytes":null,"created_at":"2020-01-01T00:00:00","updated_at":"2020-01-01T00:00:00"}]}"#;
    assert_attack_does_not_silence("POST", "/api/config/import", Some(body)).await;
}

#[tokio::test]
async fn unauthenticated_config_migrate_cannot_silence_logging() {
    assert_attack_does_not_silence(
        "POST",
        "/api/config/migrate-localstorage",
        Some(r#"{"log.global.enabled":"false"}"#),
    )
    .await;
}
