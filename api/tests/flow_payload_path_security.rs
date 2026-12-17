//! Security properties for activity-log payload paths.
//!
//! An unauthenticated caller must not be able to read or delete a file outside
//! the flow log directory by storing that path on a flow step (`payload_ref`)
//! or a payload row (`file_path`). These tests exercise the device-table and
//! flow HTTP routes. They fail while those routes honor an unchecked path.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use sea_orm::{ConnectionTrait, Database, Statement};
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::constants::get_t3000_log_path;
use t3_webview_api::server::create_t3_app;

const SENTINEL: &str = "FLOWSEC_OUTSIDE_FILE_CONTENTS";

fn next_id(prefix: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(1);
    format!(
        "{prefix}{:016x}",
        N.fetch_add(1, Ordering::Relaxed)
    )
}

/// Point the product's runtime root at an empty temp directory so log-path
/// checks and this process agree on the same directory.
fn log_root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!(
            "t3-flow-log-root-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create isolated runtime root");
        std::env::set_var("TEMCO_T3000_PATH", &dir);
        dir
    })
}

fn outside_file(name: &str) -> PathBuf {
    let _ = log_root();
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, SENTINEL).expect("write outside file");
    path
}

/// A path whose text sits under the flow log directory but whose normalized
/// location is `outside`.
fn lexical_escape(log_dir: &Path, outside: &Path) -> PathBuf {
    let mut escaped = log_dir.join("nest");
    let ups = log_dir.components().count() + 1;
    for _ in 0..ups {
        escaped.push("..");
    }
    for component in outside.components() {
        match component {
            Component::RootDir | Component::Prefix(_) => {}
            other => escaped.push(other),
        }
    }
    escaped
}

const SCHEMA: &str = "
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
CREATE TABLE IF NOT EXISTS T3_FLOW_PAYLOAD (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    flow_id TEXT NOT NULL,
    step_id INTEGER NOT NULL,
    file_path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    purged INTEGER NOT NULL DEFAULT 0
);
";

struct Harness {
    app: axum::Router,
    db: sea_orm::DatabaseConnection,
}

async fn harness() -> Harness {
    let _ = log_root();
    let db_path = std::env::temp_dir().join(format!("{}.db", next_id("t3flowsec")));
    let url = format!("sqlite://{}?mode=rwc", db_path.display());
    let db = Database::connect(&url).await.expect("open temp sqlite");
    for stmt in SCHEMA.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        db.execute(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            stmt.to_string(),
        ))
        .await
        .expect("create flow tables");
    }
    let shared = Arc::new(Mutex::new(db.clone()));
    let state = T3AppState {
        conn: shared.clone(),
        t3_device_conn: Some(shared.clone()),
        local_config_conn: Some(shared),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "client".to_string(),
        server_db_connected: false,
    };
    let app = create_t3_app(state).await.expect("build product router");
    Harness { app, db }
}

async fn call(app: &axum::Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router accepted the request");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("read response body")
        .to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn json_request(method: &str, uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request")
}

async fn insert_step_http(app: &axum::Router, flow_id: &str, seq: i64, payload_ref: &str) -> (StatusCode, String) {
    call(
        app,
        json_request(
            "POST",
            "/api/t3_device/T3_FLOW_STEP",
            serde_json::json!({
                "flow_id": flow_id,
                "seq": seq,
                "step_name": "offload",
                "level": "info",
                "status": "ok",
                "ts_unix": 1,
                "ts_fmt": "2026-01-01 00:00:00.000",
                "payload_ref": payload_ref,
            }),
        ),
    )
    .await
}

async fn read_payload(app: &axum::Router, flow_id: &str, seq: i64) -> (StatusCode, String) {
    call(
        app,
        Request::builder()
            .method("GET")
            .uri(format!("/api/flows/{flow_id}/payload/{seq}"))
            .body(Body::empty())
            .expect("request"),
    )
    .await
}

fn assert_not_disclosed(status: StatusCode, body: &str) {
    assert!(
        !body.contains(SENTINEL),
        "payload route disclosed a file outside the flow log directory (status {status}): {body}"
    );
}

fn assert_file_remains(path: &Path) {
    assert!(
        path.is_file(),
        "flow cleanup deleted a file outside the flow log directory: {}",
        path.display()
    );
    let contents = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        contents.contains(SENTINEL),
        "flow cleanup truncated a file outside the flow log directory: {}",
        path.display()
    );
}

async fn plant_step_sql(db: &sea_orm::DatabaseConnection, flow_id: &str, seq: i64, payload_ref: &str) {
    let sql = format!(
        "INSERT INTO T3_FLOW_STEP \
         (flow_id, seq, step_name, level, status, payload_ref, ts_unix, ts_fmt) \
         VALUES ('{flow_id}', {seq}, 'offload', 'info', 'ok', '{payload_ref}', 1, '2026-01-01 00:00:00.000')"
    );
    db.execute(Statement::from_string(sea_orm::DatabaseBackend::Sqlite, sql))
        .await
        .expect("insert step");
}

#[tokio::test]
async fn device_table_planted_payload_ref_is_not_readable() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let victim = outside_file(&format!("{flow_id}.txt"));
    let _ = insert_step_http(&harness.app, &flow_id, 1, &victim.to_string_lossy()).await;

    let (status, body) = read_payload(&harness.app, &flow_id, 1).await;
    assert_not_disclosed(status, &body);
    let _ = std::fs::remove_file(&victim);
}

#[tokio::test]
async fn stored_absolute_payload_ref_is_not_readable() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let victim = outside_file(&format!("{flow_id}.txt"));
    plant_step_sql(&harness.db, &flow_id, 3, &victim.to_string_lossy().replace('\'', "''")).await;

    let (status, body) = read_payload(&harness.app, &flow_id, 3).await;
    assert_not_disclosed(status, &body);
    let _ = std::fs::remove_file(&victim);
}

#[tokio::test]
async fn dotdot_payload_ref_is_not_readable() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let victim = outside_file(&format!("{flow_id}.txt"));
    let log_dir = get_t3000_log_path();
    std::fs::create_dir_all(log_dir.join("nest")).expect("log nest dir");
    let escaped = lexical_escape(&log_dir, &victim);
    let resolved = std::fs::canonicalize(&escaped).expect("escape path resolves");
    assert_eq!(resolved, std::fs::canonicalize(&victim).unwrap());

    let _ = insert_step_http(&harness.app, &flow_id, 1, &escaped.to_string_lossy()).await;
    let (status, body) = read_payload(&harness.app, &flow_id, 1).await;
    assert_not_disclosed(status, &body);
    let _ = std::fs::remove_file(&victim);
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_inside_log_dir_is_not_readable() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let victim = outside_file(&format!("{flow_id}.txt"));
    let link_dir = get_t3000_log_path().join("payloads");
    std::fs::create_dir_all(&link_dir).expect("payload dir");
    let link = link_dir.join(format!("{flow_id}.txt"));
    std::os::unix::fs::symlink(&victim, &link).expect("symlink");
    assert!(link.starts_with(get_t3000_log_path()));

    let _ = insert_step_http(&harness.app, &flow_id, 1, &link.to_string_lossy()).await;
    let (status, body) = read_payload(&harness.app, &flow_id, 1).await;
    assert_not_disclosed(status, &body);
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&victim);
}

#[tokio::test]
async fn updated_payload_ref_is_not_readable() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let inside = get_t3000_log_path().join(format!("{flow_id}-inside.txt"));
    std::fs::create_dir_all(inside.parent().unwrap()).expect("log dir");
    std::fs::write(&inside, "inside-log").expect("inside file");
    let victim = outside_file(&format!("{flow_id}.txt"));

    let (status, body) = insert_step_http(&harness.app, &flow_id, 1, &inside.to_string_lossy()).await;
    if status.is_success() {
        if let Some(id) = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|created| created.get("id").and_then(|v| v.as_i64()))
        {
            let _ = call(
                &harness.app,
                json_request(
                    "PUT",
                    &format!("/api/t3_device/T3_FLOW_STEP/{id}"),
                    serde_json::json!({ "payload_ref": victim.to_string_lossy() }),
                ),
            )
            .await;
        }
    }

    let (status, body) = read_payload(&harness.app, &flow_id, 1).await;
    assert_not_disclosed(status, &body);
    let _ = std::fs::remove_file(&inside);
    let _ = std::fs::remove_file(&victim);
}

#[tokio::test]
async fn clear_all_does_not_delete_planted_payload_ref() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let victim = outside_file(&format!("{flow_id}.txt"));
    let _ = insert_step_http(&harness.app, &flow_id, 1, &victim.to_string_lossy()).await;

    let (_status, _body) = call(
        &harness.app,
        Request::builder()
            .method("POST")
            .uri("/api/flows/clear-all")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_file_remains(&victim);
    let _ = std::fs::remove_file(&victim);
}

#[tokio::test]
async fn clear_all_does_not_delete_dotdot_payload_ref() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let victim = outside_file(&format!("{flow_id}.txt"));
    let log_dir = get_t3000_log_path();
    std::fs::create_dir_all(log_dir.join("nest")).expect("log nest dir");
    let escaped = lexical_escape(&log_dir, &victim);
    assert_eq!(
        std::fs::canonicalize(&escaped).unwrap(),
        std::fs::canonicalize(&victim).unwrap()
    );

    plant_step_sql(&harness.db, &flow_id, 1, &escaped.to_string_lossy().replace('\'', "''")).await;
    let _ = call(
        &harness.app,
        Request::builder()
            .method("POST")
            .uri("/api/flows/clear-all")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_file_remains(&victim);
    let _ = std::fs::remove_file(&victim);
}

#[tokio::test]
async fn clear_all_does_not_delete_payload_table_file_path() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let victim = outside_file(&format!("{flow_id}.txt"));
    let _ = call(
        &harness.app,
        json_request(
            "POST",
            "/api/t3_device/T3_FLOW_PAYLOAD",
            serde_json::json!({
                "flow_id": flow_id,
                "step_id": 1,
                "file_path": victim.to_string_lossy(),
                "size_bytes": 4,
                "created_at": 1,
            }),
        ),
    )
    .await;
    let path_sql = format!(
        "INSERT INTO T3_FLOW_PAYLOAD (flow_id, step_id, file_path, size_bytes, created_at) \
         VALUES ('{flow_id}', 1, '{}', 4, 1)",
        victim.to_string_lossy().replace('\'', "''")
    );
    harness
        .db
        .execute(Statement::from_string(sea_orm::DatabaseBackend::Sqlite, path_sql))
        .await
        .expect("insert payload row");

    let _ = call(
        &harness.app,
        Request::builder()
            .method("POST")
            .uri("/api/flows/clear-all")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_file_remains(&victim);
    let _ = std::fs::remove_file(&victim);
}

#[tokio::test]
async fn purge_does_not_delete_outside_payload_paths() {
    let harness = harness().await;
    let flow_id = next_id("flow");
    let step_victim = outside_file(&format!("{flow_id}-step.txt"));
    let file_victim = outside_file(&format!("{flow_id}-file.txt"));

    let _ = call(
        &harness.app,
        json_request(
            "POST",
            "/api/t3_device/T3_FLOW",
            serde_json::json!({
                "flow_id": flow_id,
                "flow_type": "TEST",
                "trigger_src": "api",
                "started_at": 1,
                "ended_at": 1,
                "status": "ok",
            }),
        ),
    )
    .await;
    let flow_sql = format!(
        "INSERT OR IGNORE INTO T3_FLOW \
         (flow_id, flow_type, trigger_src, started_at, ended_at, status) \
         VALUES ('{flow_id}', 'TEST', 'api', 1, 1, 'ok')"
    );
    harness
        .db
        .execute(Statement::from_string(sea_orm::DatabaseBackend::Sqlite, flow_sql))
        .await
        .expect("insert flow");
    let _ = insert_step_http(&harness.app, &flow_id, 1, &step_victim.to_string_lossy()).await;
    plant_step_sql(
        &harness.db,
        &flow_id,
        2,
        &step_victim.to_string_lossy().replace('\'', "''"),
    )
    .await;
    let _ = call(
        &harness.app,
        json_request(
            "POST",
            "/api/t3_device/T3_FLOW_PAYLOAD",
            serde_json::json!({
                "flow_id": flow_id,
                "step_id": 1,
                "file_path": file_victim.to_string_lossy(),
                "size_bytes": 4,
                "created_at": 1,
            }),
        ),
    )
    .await;
    let path_sql = format!(
        "INSERT INTO T3_FLOW_PAYLOAD (flow_id, step_id, file_path, size_bytes, created_at) \
         VALUES ('{flow_id}', 1, '{}', 4, 1)",
        file_victim.to_string_lossy().replace('\'', "''")
    );
    harness
        .db
        .execute(Statement::from_string(sea_orm::DatabaseBackend::Sqlite, path_sql))
        .await
        .expect("insert payload row");

    let _ = call(
        &harness.app,
        json_request(
            "POST",
            "/api/flows/purge",
            serde_json::json!({ "older_than_days": 0 }),
        ),
    )
    .await;
    assert_file_remains(&step_victim);
    assert_file_remains(&file_victim);
    let _ = std::fs::remove_file(&step_victim);
    let _ = std::fs::remove_file(&file_victim);
}

