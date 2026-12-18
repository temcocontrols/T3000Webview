//! Activity-log wipe routes only run for requests from the host machine.
//!
//! Run:
//!   cargo test --manifest-path api/Cargo.toml --test local_operator_guard -- --test-threads=1

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server::create_t3_app;
use tokio::sync::Mutex;
use tower::ServiceExt;

async fn connect(path: &Path) -> DatabaseConnection {
    let url = format!("sqlite://{}?mode=rwc", path.to_string_lossy().replace('\\', "/"));
    Database::connect(&url).await.expect("open sqlite")
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned()))
        .await
        .expect("sql");
}

async fn app_log_rows(db: &DatabaseConnection) -> i64 {
    db.query_one(Statement::from_string(
        DatabaseBackend::Sqlite,
        "SELECT COUNT(*) as cnt FROM T3_APP_LOG".to_owned(),
    ))
    .await
    .expect("count")
    .expect("row")
    .try_get("", "cnt")
    .expect("cnt")
}

async fn seeded(name: &str) -> (std::path::PathBuf, DatabaseConnection) {
    let dir = std::env::temp_dir().join(format!("t3-local-op-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("webview_t3_device.db");
    let db = connect(&db_path).await;
    exec(&db, "CREATE TABLE T3_FLOW (flow_id TEXT, ended_at INTEGER, started_at INTEGER)").await;
    exec(&db, "CREATE TABLE T3_FLOW_STEP (flow_id TEXT, payload_ref TEXT)").await;
    exec(&db, "CREATE TABLE T3_FLOW_PAYLOAD (flow_id TEXT, file_path TEXT)").await;
    exec(&db, "CREATE TABLE T3_APP_LOG (id INTEGER PRIMARY KEY, message TEXT)").await;
    exec(&db, "INSERT INTO T3_APP_LOG (message) VALUES ('marker')").await;
    (db_path, db)
}

async fn router(db_path: &Path) -> axum::Router {
    let state = T3AppState {
        conn: Arc::new(Mutex::new(connect(db_path).await)),
        t3_device_conn: None,
        local_config_conn: Some(Arc::new(Mutex::new(connect(db_path).await))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "client".to_string(),
        server_db_connected: false,
    };
    create_t3_app(state).await.expect("router")
}

fn clear_all(peer: &str, host: &str, origin: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri("/api/flows/clear-all")
        .header("host", host);
    if let Some(o) = origin {
        b = b.header("origin", o);
    }
    let mut req = b.body(Body::empty()).unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
    req
}

#[tokio::test]
async fn non_local_requests_are_refused() {
    let cases: [(&str, &str, Option<&str>); 6] = [
        ("192.168.1.20:50000", "192.168.1.5:9103", None),
        ("192.168.1.20:50000", "localhost:9103", None),
        ("[fe80::1]:50000", "localhost:9103", None),
        ("127.0.0.1:50000", "attacker.example:9103", None),
        ("127.0.0.1:50000", "localhost:9103", Some("https://attacker.example")),
        ("127.0.0.1:50000", "localhost:9103", Some("null")),
    ];
    for (i, (peer, host, origin)) in cases.iter().enumerate() {
        let (db_path, probe) = seeded(&format!("deny{i}")).await;
        let resp = router(&db_path)
            .await
            .oneshot(clear_all(peer, host, *origin))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{peer} {host} {origin:?}");
        assert_eq!(app_log_rows(&probe).await, 1, "{peer} {host} {origin:?}");
    }
}

#[tokio::test]
async fn develop_query_from_network_is_refused() {
    let (db_path, _probe) = seeded("query").await;
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/develop/database/query")
        .header("host", "192.168.1.5:9103")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"database":"webview_t3_device.db","query":"DELETE FROM T3_APP_LOG"}"#))
        .unwrap();
    req.extensions_mut()
        .insert(ConnectInfo("192.168.1.20:50000".parse::<SocketAddr>().unwrap()));
    let resp = router(&db_path).await.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn local_operator_can_clear() {
    for (i, (peer, host, origin)) in [
        ("127.0.0.1:50000", "localhost:9103", Some("http://localhost:9103")),
        ("[::1]:50000", "[::1]:9103", None),
    ]
    .into_iter()
    .enumerate()
    {
        let (db_path, probe) = seeded(&format!("allow{i}")).await;
        let resp = router(&db_path)
            .await
            .oneshot(clear_all(peer, host, origin))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{peer} {host}");
        assert_eq!(app_log_rows(&probe).await, 0, "{peer} {host}");
    }
}
