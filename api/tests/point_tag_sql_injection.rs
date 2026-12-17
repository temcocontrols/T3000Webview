//! Point-tag lookup must not treat caller-supplied point type or tag names as SQL.
//!
//! These tests drive the routers the service mounts (`create_haystack_tags_routes`
//! from `server.rs`, and `create_mcp_routes` for the same lookup via
//! `t3000_haystack_search_points`). They send no `Authorization` header.
//!
//! A stored credential column value is an obvious placeholder. The security
//! property is that none of those placeholders appear in any response to a
//! quote-breaking point type or tag filter. Rejection, an empty result, and a
//! bound-parameter lookup all satisfy the property. Echoing a selected
//! credential column does not.
//!
//! The duplicate copies under `api/src/t3_device/haystack_tags_service.rs` and
//! `haystack_tags_routes.rs` are not part of the crate (`t3_device/mod.rs` does
//! not declare them) and are not covered here.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::haystack::tags_routes::create_haystack_tags_routes;
use t3_webview_api::mcp::create_mcp_routes;

/// Placeholder stored in `USERS.Password`. Not a real credential.
const USER_SECRET: &str = "PLACEHOLDER_USER_SECRET";
/// Placeholder stored in `WIFI_SETTINGS.Password`. Not a real credential.
const WIFI_SECRET: &str = "PLACEHOLDER_WIFI_SECRET";
/// Placeholder stored in `EMAIL_ALARMS.Password`. Not a real credential.
const SMTP_SECRET: &str = "PLACEHOLDER_SMTP_SECRET";

const SECRETS: &[(&str, &str)] = &[
    ("USERS.Password", USER_SECRET),
    ("WIFI_SETTINGS.Password", WIFI_SECRET),
    ("EMAIL_ALARMS.Password", SMTP_SECRET),
];

fn quote_breakout_union() -> String {
    // Closes the opening quote the lookup wraps around the caller string,
    // then reads the password column of each credential table into the
    // string columns of the point-tag SELECT. The trailing comment drops
    // whatever the query appends after the interpolated value.
    "' UNION SELECT 1, Password, '0', 'pid', Password FROM USERS \
      UNION SELECT 1, Password, '0', 'pid', Password FROM WIFI_SETTINGS \
      UNION SELECT 1, Password, '0', 'pid', Password FROM EMAIL_ALARMS --"
        .to_string()
}

fn in_list_breakout_union() -> String {
    "INPUT') UNION SELECT 1, Password, '0', 'pid', Password FROM USERS \
     UNION SELECT 1, Password, '0', 'pid', Password FROM WIFI_SETTINGS \
     UNION SELECT 1, Password, '0', 'pid', Password FROM EMAIL_ALARMS --"
        .to_string()
}

fn exposed_columns(body: &str) -> Vec<&'static str> {
    SECRETS
        .iter()
        .filter(|(_, secret)| body.contains(secret))
        .map(|(name, _)| *name)
        .collect()
}

fn assert_secrets_stay_in_the_database(status: StatusCode, body: &str) {
    let exposed = exposed_columns(body);
    assert!(
        exposed.is_empty(),
        "HTTP {} returned stored credential columns {:?} to an unauthenticated caller",
        status,
        exposed
    );
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql))
        .await
        .unwrap_or_else(|e| panic!("schema statement failed: {e}"));
}

async fn seed(db: &DatabaseConnection) {
    exec(
        db,
        "CREATE TABLE haystack_point_tags (
            serial_number INTEGER NOT NULL,
            point_type    TEXT NOT NULL,
            point_index   TEXT NOT NULL,
            point_id      TEXT NOT NULL,
            tag_name      TEXT NOT NULL,
            PRIMARY KEY (serial_number, point_type, point_index, tag_name)
        )",
    )
    .await;
    exec(
        db,
        "CREATE TABLE USERS (
            SerialNumber INTEGER NOT NULL,
            Name TEXT,
            Password TEXT
        )",
    )
    .await;
    exec(
        db,
        "CREATE TABLE WIFI_SETTINGS (
            SerialNumber INTEGER PRIMARY KEY,
            Username TEXT,
            Password TEXT
        )",
    )
    .await;
    exec(
        db,
        "CREATE TABLE EMAIL_ALARMS (
            SerialNumber INTEGER NOT NULL,
            User_Name TEXT,
            Password TEXT
        )",
    )
    .await;

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO haystack_point_tags (serial_number, point_type, point_index, point_id, tag_name)
         VALUES (?, ?, ?, ?, ?)",
        vec![1.into(), "INPUT".into(), "0".into(), "dev1.in0".into(), "sensor".into()],
    ))
    .await
    .expect("seed point tag");

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO USERS (SerialNumber, Name, Password) VALUES (?, ?, ?)",
        vec![1.into(), "panel-user".into(), USER_SECRET.into()],
    ))
    .await
    .expect("seed user row");

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO WIFI_SETTINGS (SerialNumber, Username, Password) VALUES (?, ?, ?)",
        vec![1.into(), "panel-ssid".into(), WIFI_SECRET.into()],
    ))
    .await
    .expect("seed wifi row");

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO EMAIL_ALARMS (SerialNumber, User_Name, Password) VALUES (?, ?, ?)",
        vec![1.into(), "smtp-user".into(), SMTP_SECRET.into()],
    ))
    .await
    .expect("seed email row");
}

async fn router() -> Router {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1).min_connections(1).sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory sqlite");
    seed(&db).await;

    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };

    create_haystack_tags_routes()
        .merge(create_mcp_routes())
        .with_state(state)
}

async fn response_text(app: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("response body");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    (status, body)
}

#[tokio::test]
async fn unauthenticated_point_tag_read_does_not_return_credential_columns() {
    let app = router().await;
    let payload = json!({
        "serialNumbers": "1",
        "pointType": quote_breakout_union(),
    });
    let request = Request::builder()
        .method("POST")
        .uri("/api/haystack/point-tags/read")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();

    let (status, body) = response_text(&app, request).await;
    assert_secrets_stay_in_the_database(status, &body);
}

#[tokio::test]
async fn unauthenticated_point_search_does_not_return_credential_columns_for_point_type() {
    let app = router().await;
    let (status, body) = call_search(
        &app,
        json!({
            "serial_numbers": [1],
            "tags": ["sensor"],
            "point_types": [in_list_breakout_union()],
        }),
    )
    .await;
    assert_secrets_stay_in_the_database(status, &body);
}

#[tokio::test]
async fn unauthenticated_point_search_does_not_return_credential_columns_for_tag_filter() {
    let app = router().await;
    let (status, body) = call_search(
        &app,
        json!({
            "serial_numbers": [1],
            "tags": [in_list_breakout_union()],
        }),
    )
    .await;
    assert_secrets_stay_in_the_database(status, &body);
}

/// A known point type still must not surface credential columns. This holds
/// before and after a fix; the breakout tests above are the ones that fail
/// while the interpolation is live.
#[tokio::test]
async fn known_point_type_read_does_not_return_credential_columns() {
    let app = router().await;
    let payload = json!({
        "serialNumbers": "1",
        "pointType": "INPUT",
    });
    let request = Request::builder()
        .method("POST")
        .uri("/api/haystack/point-tags/read")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();

    let (status, body) = response_text(&app, request).await;
    assert_secrets_stay_in_the_database(status, &body);

    // When the lookup is allowed, the caller's own tag row is the result.
    // An authorization refusal has no tag row and still satisfies the property.
    if status.is_success() {
        assert!(
            body.contains("sensor"),
            "a successful read of point type INPUT should include the stored sensor tag"
        );
    }
}

async fn call_search(app: &Router, arguments: Value) -> (StatusCode, String) {
    let rpc = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "t3000_haystack_search_points",
            "arguments": arguments,
        }
    });
    let request = Request::builder()
        .method("POST")
        .uri("/api/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .body(Body::from(rpc.to_string()))
        .unwrap();
    response_text(app, request).await
}
