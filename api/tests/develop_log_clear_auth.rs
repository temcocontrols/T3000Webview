//! Unauthenticated callers must not be able to erase on-disk diagnostic logs.
//!
//! `POST /api/develop/logs/clear` is mounted by the production router
//! (`create_t3_app`, the router `server_start` serves). These tests plant log
//! files, send the clear request the way an unauthenticated network client
//! would, and require every planted file to still hold its original bytes.
//!
//! They fail while that request deletes the webview log directory. A fix that
//! refuses before any deletion, or that does not mount the route on this
//! router, makes them pass. A refusal that still deletes or truncates a file
//! does not.
//!
//! Not covered here, because they are different operations: the developer
//! log read routes (`/logs/get`, `/logs/dates`, `/logs/files`, `/logs/content`),
//! the developer file browser and database query routes, and
//! `POST /api/flows/clear-all` / `POST /api/flows/purge`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use sea_orm::DatabaseConnection;
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server::create_t3_app;

/// `T3WEBLOG_PATH` is process-global. Keep the tests that set it from overlapping.
static LOG_PATH_LOCK: Mutex<()> = Mutex::new(());

const NESTED_LOG: &str = "operator changed controller setpoint at 09:00";
const TOP_LEVEL_LOG: &str = "webview service started";
const NON_TEXT_LOG: &[u8] = b"binary diagnostic trace";
const OUTSIDE_LOG: &str = "history that lives outside the log directory";

struct RestoredEnv {
    key: &'static str,
    previous: Option<String>,
}

impl Drop for RestoredEnv {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(value) => std::env::set_var(self.key, value),
            None => std::env::remove_var(self.key),
        }
    }
}

fn plant_text(dir: &Path, relative: &str, body: &str) -> PathBuf {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create log dir");
    std::fs::write(&path, body).expect("write log");
    path
}

fn plant_bytes(dir: &Path, relative: &str, body: &[u8]) -> PathBuf {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create log dir");
    std::fs::write(&path, body).expect("write log");
    path
}

struct PlantedLogs {
    root: PathBuf,
    nested: PathBuf,
    top_level: PathBuf,
    non_text: PathBuf,
    outside: PathBuf,
}

fn plant_logs(label: &str) -> PlantedLogs {
    let root = std::env::temp_dir().join(format!(
        "t3-develop-log-clear-{}-{}-{}",
        label,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let log_dir = root.join("logs");
    let outside_dir = root.join("outside");
    let planted = PlantedLogs {
        nested: plant_text(&log_dir, "2026-01/0121/controller.txt", NESTED_LOG),
        top_level: plant_text(&log_dir, "service.txt", TOP_LEVEL_LOG),
        non_text: plant_bytes(&log_dir, "2026-01/0121/trace.bin", NON_TEXT_LOG),
        outside: plant_text(&outside_dir, "kept.txt", OUTSIDE_LOG),
        root,
    };
    planted
}

impl Drop for PlantedLogs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

async fn production_router() -> Router {
    let mut options = sea_orm::ConnectOptions::new("sqlite::memory:");
    options
        .max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db: DatabaseConnection = sea_orm::Database::connect(options)
        .await
        .expect("in-memory sqlite");
    let db = std::sync::Arc::new(AsyncMutex::new(db));
    let state = T3AppState {
        conn: db.clone(),
        t3_device_conn: Some(db.clone()),
        local_config_conn: Some(db),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    create_t3_app(state)
        .await
        .expect("production router")
}

async fn post_clear(app: &Router, uri: &str, authorization: Option<&str>, body: Body) -> StatusCode {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    let response = app
        .clone()
        .oneshot(builder.body(body).expect("request"))
        .await
        .expect("router must respond");
    let status = response.status();
    let _ = axum::body::to_bytes(response.into_body(), 1024 * 1024).await;
    status
}

fn assert_logs_intact(planted: &PlantedLogs, status: StatusCode, label: &str) {
    let nested = std::fs::read_to_string(&planted.nested).unwrap_or_default();
    let top = std::fs::read_to_string(&planted.top_level).unwrap_or_default();
    let non_text = std::fs::read(&planted.non_text).unwrap_or_default();
    let outside = std::fs::read_to_string(&planted.outside).unwrap_or_default();
    assert_eq!(
        nested, NESTED_LOG,
        "{label}: nested diagnostic log was deleted or changed (response {status})"
    );
    assert_eq!(
        top, TOP_LEVEL_LOG,
        "{label}: top-level diagnostic log was deleted or changed (response {status})"
    );
    assert_eq!(
        non_text, NON_TEXT_LOG,
        "{label}: non-text diagnostic file was deleted or changed (response {status})"
    );
    assert_eq!(
        outside, OUTSIDE_LOG,
        "{label}: a file outside the log directory was deleted or changed (response {status})"
    );
}

/// The production router, with the log directory pointed at `planted`.
async fn router_for(planted: &PlantedLogs) -> (Router, RestoredEnv) {
    let previous = std::env::var("T3WEBLOG_PATH").ok();
    std::env::set_var("T3WEBLOG_PATH", planted.root.join("logs"));
    let app = production_router().await;
    (
        app,
        RestoredEnv {
            key: "T3WEBLOG_PATH",
            previous,
        },
    )
}

#[tokio::test]
async fn unauthenticated_clear_leaves_diagnostic_logs_in_place() {
    let _lock = LOG_PATH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let planted = plant_logs("no-auth");
    let (app, _env) = router_for(&planted).await;

    let status = post_clear(&app, "/api/develop/logs/clear", None, Body::empty()).await;

    assert_logs_intact(&planted, status, "unauthenticated POST /api/develop/logs/clear");
}

#[tokio::test]
async fn clear_naming_another_directory_does_not_delete_logs_or_that_directory() {
    let _lock = LOG_PATH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let planted = plant_logs("other-path");
    let (app, _env) = router_for(&planted).await;

    let outside = planted.root.join("outside");
    let body = serde_json::json!({
        "path": outside,
        "date": "2026-01/0121",
        "file": "controller.txt",
    })
    .to_string();
    let status = post_clear(
        &app,
        "/api/develop/logs/clear",
        None,
        Body::from(body),
    )
    .await;

    assert_logs_intact(
        &planted,
        status,
        "unauthenticated POST naming a different directory",
    );

    // A query path must not retarget the deletion either.
    let query_uri = format!(
        "/api/develop/logs/clear?path={}&date=2026-01/0121&file=controller.txt",
        outside.display()
    );
    let status = post_clear(&app, &query_uri, None, Body::empty()).await;
    assert_logs_intact(
        &planted,
        status,
        "unauthenticated POST with a different directory in the query",
    );
}

#[tokio::test]
async fn unrecognized_authorization_does_not_delete_diagnostic_logs() {
    let _lock = LOG_PATH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let planted = plant_logs("bad-auth");
    let (app, _env) = router_for(&planted).await;

    let status = post_clear(
        &app,
        "/api/develop/logs/clear",
        Some("placeholder-not-a-credential"),
        Body::empty(),
    )
    .await;

    assert_logs_intact(
        &planted,
        status,
        "POST /api/develop/logs/clear with an unrecognized Authorization value",
    );
}
