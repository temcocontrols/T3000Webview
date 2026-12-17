//! Unauthorized callers must not erase the activity log.
//!
//! The webview service mounts these routes with no authentication check and
//! listens on every interface. While that is true, a request that does not
//! carry an operator credential deletes flow rows, step rows, payload files,
//! and the local application log, and the same clear-all handler deletes the
//! shared application log when a center-database pool is connected.
//!
//! These tests fail until an unauthorized request is refused before any of
//! those deletes. They do not pin a status text, a header format, or a
//! particular helper: any fix that leaves the records and payload files in
//! place for a caller the service does not recognize will pass.
//!
//! Covered HTTP operations that share the missing check:
//! - POST /api/flows/clear-all
//! - POST /api/flows/purge
//! - POST /api/develop/logs/clear
//!
//! Not covered here: the center SQL Server `DELETE FROM T3_APP_LOG` inside
//! clear-all. It runs in that same handler only when
//! `get_server_mssql_pool()` returns a pool, and this environment has no
//! SQL Server to connect. The local application-log delete in that handler
//! is what these tests execute.
//!
//! Run:
//!   cargo test --manifest-path api/Cargo.toml --test flow_log_clear_auth -- --test-threads=1

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::Mutex;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server::create_t3_app;
use tower::ServiceExt;

const FLOW_ID: &str = "flow-authz-marker";
const APP_MESSAGE: &str = "activity-log-marker";

async fn connect(path: &Path) -> DatabaseConnection {
    let rendered = path.to_string_lossy().replace('\\', "/");
    let url = format!("sqlite://{rendered}?mode=rwc");
    Database::connect(&url)
        .await
        .unwrap_or_else(|e| panic!("open {url}: {e}"))
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned()))
        .await
        .unwrap_or_else(|e| panic!("sql failed: {e}\n{sql}"));
}

async fn count(db: &DatabaseConnection, sql: &str) -> i64 {
    let row = db
        .query_one(Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned()))
        .await
        .unwrap_or_else(|e| panic!("count failed: {e}"))
        .unwrap_or_else(|| panic!("count returned no row: {sql}"));
    row.try_get("", "cnt")
        .unwrap_or_else(|e| panic!("cnt column: {e}"))
}

fn sql_quote(value: &str) -> String {
    value.replace('\'', "''")
}

async fn seed_schema(db: &DatabaseConnection) {
    exec(
        db,
        "CREATE TABLE IF NOT EXISTS T3_FLOW (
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
        )",
    )
    .await;
    exec(
        db,
        "CREATE TABLE IF NOT EXISTS T3_FLOW_STEP (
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
        )",
    )
    .await;
    exec(
        db,
        "CREATE TABLE IF NOT EXISTS T3_FLOW_PAYLOAD (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            flow_id TEXT NOT NULL,
            step_id INTEGER NOT NULL,
            file_path TEXT NOT NULL,
            size_bytes INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            purged INTEGER NOT NULL DEFAULT 0
        )",
    )
    .await;
    exec(
        db,
        "CREATE TABLE IF NOT EXISTS T3_APP_LOG (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts_unix INTEGER NOT NULL,
            ts_fmt TEXT NOT NULL,
            level TEXT NOT NULL DEFAULT 'info',
            category TEXT NOT NULL DEFAULT 'SERVER_EVENT',
            source TEXT,
            hostname TEXT,
            role TEXT,
            device_serial TEXT,
            message TEXT NOT NULL DEFAULT '',
            details TEXT
        )",
    )
    .await;
}

struct Fixture {
    dir: PathBuf,
    db_path: PathBuf,
    step_payload: PathBuf,
    flow_payload: PathBuf,
    probe: DatabaseConnection,
}

async fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!(
        "t3-flow-auth-{}-{}",
        name,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let db_path = dir.join("webview_t3_device.db");
    let step_payload = dir.join("step-payload.json");
    let flow_payload = dir.join("flow-payload.json");
    std::fs::write(&step_payload, b"{\"action\":\"device-write\"}").expect("step payload");
    std::fs::write(&flow_payload, b"{\"action\":\"api-call\"}").expect("flow payload");

    let setup = connect(&db_path).await;
    seed_schema(&setup).await;
    exec(
        &setup,
        &format!(
            "INSERT INTO T3_FLOW
             (flow_id, flow_type, trigger_src, started_at, ended_at, status, total_steps, done_steps, error_count)
             VALUES ('{FLOW_ID}', 'device_action', 'api', 1, 1, 'ok', 1, 1, 0)"
        ),
    )
    .await;
    exec(
        &setup,
        &format!(
            "INSERT INTO T3_FLOW_STEP
             (flow_id, seq, step_name, level, source, status, payload_ref, message, ts_unix, ts_fmt)
             VALUES ('{FLOW_ID}', 1, 'device_write', 'info', 'api', 'ok', '{}', 'wrote setpoint', 1, '1970-01-01 00:00:00.000')",
            sql_quote(&step_payload.display().to_string())
        ),
    )
    .await;
    exec(
        &setup,
        &format!(
            "INSERT INTO T3_FLOW_PAYLOAD (flow_id, step_id, file_path, size_bytes, created_at)
             VALUES ('{FLOW_ID}', 1, '{}', 24, 1)",
            sql_quote(&flow_payload.display().to_string())
        ),
    )
    .await;
    exec(
        &setup,
        &format!(
            "INSERT INTO T3_APP_LOG (ts_unix, ts_fmt, level, category, source, message)
             VALUES (1, '1970-01-01 00:00:00.000', 'info', 'DEVICE', 'api', '{APP_MESSAGE}')"
        ),
    )
    .await;
    drop(setup);

    let probe = connect(&db_path).await;
    Fixture {
        dir,
        db_path,
        step_payload,
        flow_payload,
        probe,
    }
}

async fn router_for(db_path: &Path) -> axum::Router {
    let conn = connect(db_path).await;
    let local = connect(db_path).await;
    let state = T3AppState {
        conn: Arc::new(Mutex::new(conn)),
        t3_device_conn: None,
        local_config_conn: Some(Arc::new(Mutex::new(local))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "client".to_string(),
        server_db_connected: false,
    };
    create_t3_app(state)
        .await
        .expect("production router")
}

async fn call(app: axum::Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app.oneshot(request).await.expect("router response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("response body");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    (status, body)
}

async fn assert_activity_log_intact(fix: &Fixture, status: StatusCode, body: &str) {
    let flows = count(
        &fix.probe,
        &format!("SELECT COUNT(*) as cnt FROM T3_FLOW WHERE flow_id = '{FLOW_ID}'"),
    )
    .await;
    let steps = count(
        &fix.probe,
        &format!("SELECT COUNT(*) as cnt FROM T3_FLOW_STEP WHERE flow_id = '{FLOW_ID}'"),
    )
    .await;
    let payloads = count(
        &fix.probe,
        &format!("SELECT COUNT(*) as cnt FROM T3_FLOW_PAYLOAD WHERE flow_id = '{FLOW_ID}'"),
    )
    .await;
    let app_logs = count(
        &fix.probe,
        &format!("SELECT COUNT(*) as cnt FROM T3_APP_LOG WHERE message = '{APP_MESSAGE}'"),
    )
    .await;
    let step_file = fix.step_payload.is_file();
    let flow_file = fix.flow_payload.is_file();

    assert!(
        flows == 1
            && steps == 1
            && payloads == 1
            && app_logs == 1
            && step_file
            && flow_file,
        "unauthorized request erased activity-log state \
         (flows={flows}, steps={steps}, payloads={payloads}, app_logs={app_logs}, \
         step_file={step_file}, flow_file={flow_file}, status={status}, body={body})"
    );
}

fn post(uri: &str, body: Option<&str>, authorization: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().method("POST").uri(uri);
    if let Some(value) = authorization {
        builder = builder.header("authorization", value);
    }
    let body = match body {
        Some(json) => {
            builder = builder.header("content-type", "application/json");
            Body::from(json.to_owned())
        }
        None => Body::empty(),
    };
    builder.body(body).expect("request")
}

#[tokio::test]
async fn unauthenticated_clear_all_keeps_activity_log() {
    let fix = fixture("clear-all").await;
    let app = router_for(&fix.db_path).await;
    let (status, body) = call(app, post("/api/flows/clear-all", None, None)).await;
    assert_activity_log_intact(&fix, status, &body).await;
    let _ = std::fs::remove_dir_all(&fix.dir);
}

#[tokio::test]
async fn unrecognized_authorization_clear_all_keeps_activity_log() {
    let fix = fixture("clear-all-bad-auth").await;
    let app = router_for(&fix.db_path).await;
    let (status, body) = call(
        app,
        post(
            "/api/flows/clear-all",
            None,
            Some("Bearer placeholder-not-an-operator"),
        ),
    )
    .await;
    assert_activity_log_intact(&fix, status, &body).await;
    let _ = std::fs::remove_dir_all(&fix.dir);
}

#[tokio::test]
async fn unauthenticated_purge_keeps_completed_flows() {
    let fix = fixture("purge").await;
    let app = router_for(&fix.db_path).await;
    // older_than_days = 0 selects every flow that has already ended.
    let (status, body) = call(
        app,
        post(
            "/api/flows/purge",
            Some("{\"older_than_days\":0}"),
            None,
        ),
    )
    .await;
    assert_activity_log_intact(&fix, status, &body).await;
    let _ = std::fs::remove_dir_all(&fix.dir);
}

#[tokio::test]
async fn unauthenticated_develop_log_clear_keeps_files() {
    let dir = std::env::temp_dir().join(format!("t3-develop-logs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let nested = dir.join("2026-01").join("0101");
    std::fs::create_dir_all(&nested).expect("log dir");
    let log_file = nested.join("api.txt");
    std::fs::write(&log_file, b"device action recorded\n").expect("log file");

    let db_dir = std::env::temp_dir().join(format!("t3-develop-db-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&db_dir);
    std::fs::create_dir_all(&db_dir).expect("db dir");
    let db_path = db_dir.join("empty.db");
    let app = router_for(&db_path).await;

    let previous = std::env::var("T3WEBLOG_PATH").ok();
    std::env::set_var("T3WEBLOG_PATH", &dir);
    let (status, body) = call(app, post("/api/develop/logs/clear", None, None)).await;
    match previous {
        Some(value) => std::env::set_var("T3WEBLOG_PATH", value),
        None => std::env::remove_var("T3WEBLOG_PATH"),
    }

    assert!(
        log_file.is_file(),
        "unauthorized POST /api/develop/logs/clear deleted log files (status={status}, body={body})"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&db_dir);
}
