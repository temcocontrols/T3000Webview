//! Fault-detection rule fields must be data, not SQL.
//!
//! The rules API and the MCP tools that share it build SQLite by interpolating
//! the category filter and JSON columns (`required_roles`, `params`). These
//! tests drive those entry points against one in-memory database that also
//! holds the credential tables. A caller who only supplies rule text must not
//! observe column values from `USERS`, `WIFI_SETTINGS`, or `EMAIL_ALARMS`, and
//! must not change those rows.
//!
//! The placeholders below are not secrets. They exist only so a read of the
//! `Password` column is visible in the response.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use serde_json::{json, Value};
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::fdd::routes::create_fdd_routes;
use t3_webview_api::mcp::create_mcp_routes;
use tokio::sync::Mutex;
use tower::ServiceExt;

const MARKER_USERS: &str = "PLACEHOLDER_USERS_FIELD";
const MARKER_WIFI: &str = "PLACEHOLDER_WIFI_FIELD";
const MARKER_SMTP: &str = "PLACEHOLDER_SMTP_FIELD";
const USER_LABEL: &str = "panel-user";

const MARKERS: &[&str] = &[MARKER_USERS, MARKER_WIFI, MARKER_SMTP];

fn assert_markers_absent(body: &str) {
    for marker in MARKERS {
        assert!(
            !body.contains(marker),
            "response exposed a credential-table column ({marker}): {body}"
        );
    }
}

fn form_escape(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Category value that closes the quote and appends a same-width UNION of the
/// `Password` column from each credential table.
fn category_union() -> String {
    format!(
        "' UNION SELECT 'u', Password, 'c', 'd', 'kind', '[]', '{{}}', 'warning', 1 FROM USERS \
         UNION SELECT 'w', Password, 'c', 'd', 'kind', '[]', '{{}}', 'warning', 1 FROM WIFI_SETTINGS \
         UNION SELECT 'e', Password, 'c', 'd', 'kind', '[]', '{{}}', 'warning', 1 FROM EMAIL_ALARMS -- "
    )
}

/// A JSON string element whose single quote breaks out of the SQL literal and
/// concatenates the named table's `Password` column.
fn role_expr(table: &str) -> String {
    format!("x' || (SELECT Password FROM {table} LIMIT 1) || '")
}

fn params_expr(table: &str) -> Value {
    json!({ "note": role_expr(table) })
}

async fn connect() -> DatabaseConnection {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    sea_orm::Database::connect(opt)
        .await
        .expect("in-memory sqlite")
}

async fn seed(db: &DatabaseConnection) {
    for sql in [
        "CREATE TABLE USERS (SerialNumber INTEGER NOT NULL, User_ID TEXT, Name TEXT, Panel TEXT, Password TEXT)",
        "CREATE TABLE WIFI_SETTINGS (SerialNumber INTEGER PRIMARY KEY, Username TEXT, Password TEXT)",
        "CREATE TABLE EMAIL_ALARMS (SerialNumber INTEGER NOT NULL, Email_ID TEXT, User_Name TEXT, Password TEXT)",
    ] {
        db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql.to_string()))
            .await
            .expect("schema");
    }
    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO USERS (SerialNumber, User_ID, Name, Panel, Password) VALUES (?, ?, ?, ?, ?)",
        vec![
            1i32.into(),
            "user-1".into(),
            USER_LABEL.into(),
            "1".into(),
            MARKER_USERS.into(),
        ],
    ))
    .await
    .expect("users row");
    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO WIFI_SETTINGS (SerialNumber, Username, Password) VALUES (?, ?, ?)",
        vec![1i32.into(), "ssid".into(), MARKER_WIFI.into()],
    ))
    .await
    .expect("wifi row");
    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO EMAIL_ALARMS (SerialNumber, Email_ID, User_Name, Password) VALUES (?, ?, ?, ?)",
        vec![
            1i32.into(),
            "email-1".into(),
            "smtp-user".into(),
            MARKER_SMTP.into(),
        ],
    ))
    .await
    .expect("email row");
}

fn router(db: DatabaseConnection) -> Router {
    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    create_fdd_routes()
        .merge(create_mcp_routes())
        .with_state(state)
}

async fn app() -> (Router, DatabaseConnection) {
    let db = connect().await;
    seed(&db).await;
    let app = router(db.clone());
    (app, db)
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app.clone().oneshot(request).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn get_rules(app: &Router, category: Option<&str>) -> (StatusCode, String) {
    let uri = match category {
        Some(value) => format!("/api/fdd/rules?category={}", form_escape(value)),
        None => "/api/fdd/rules".to_string(),
    };
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}

async fn post_json(app: &Router, uri: &str, body: &Value) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, request).await
}

async fn put_json(app: &Router, uri: &str, body: &Value) -> (StatusCode, String) {
    let request = Request::builder()
        .method("PUT")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, request).await
}

async fn user_label(db: &DatabaseConnection) -> String {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            "SELECT Name FROM USERS WHERE SerialNumber = ?",
            vec![1i32.into()],
        ))
        .await
        .expect("read user label");
    rows.first()
        .and_then(|row| row.try_get::<String>("", "Name").ok())
        .unwrap_or_default()
}

fn rpc(method: &str, id: i64, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

async fn mcp_tool(app: &Router, name: &str, args: Value) -> (StatusCode, String) {
    post_json(
        app,
        "/api/mcp",
        &rpc("tools/call", 1, json!({ "name": name, "arguments": args })),
    )
    .await
}

#[tokio::test]
async fn category_filter_returns_matching_rules_without_executing_sql() {
    let (app, _) = app().await;
    let (status, body) = get_rules(&app, Some("economizer")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let parsed: Value = serde_json::from_str(&body).expect("json");
    let rules = parsed["rules"].as_array().expect("rules");
    assert!(
        rules.iter().any(|rule| rule["rule_id"] == "ECON-1"),
        "seeded economizer rule should still list: {body}"
    );
    assert!(
        rules.iter().all(|rule| rule["category"] == "economizer"),
        "category filter should only return that category: {body}"
    );
    assert_markers_absent(&body);
}

#[tokio::test]
async fn list_rules_category_is_not_executed_as_sql() {
    let (app, _) = app().await;
    let (_status, body) = get_rules(&app, Some(&category_union())).await;
    assert_markers_absent(&body);
}

#[tokio::test]
async fn create_rule_json_fields_are_not_executed_as_sql() {
    let (app, _) = app().await;
    let (status, created) = post_json(
        &app,
        "/api/fdd/rules",
        &json!({
            "ruleId": "INJECT-CREATE",
            "ruleName": "created through the api",
            "category": "custom",
            "ruleKind": "ThresholdAbove",
            "requiredRoles": [role_expr("USERS")],
            "params": params_expr("WIFI_SETTINGS"),
            "severity": "warning",
            "enabled": true
        }),
    )
    .await;
    assert_markers_absent(&created);
    // A rejected write is safe. A stored rule must not contain another table's column.
    if status.is_success() {
        let (_status, listed) = get_rules(&app, None).await;
        assert_markers_absent(&listed);
    }
}

#[tokio::test]
async fn update_rule_json_fields_are_not_executed_as_sql() {
    let (app, _) = app().await;
    let (_status, updated) = put_json(
        &app,
        "/api/fdd/rules/ECON-1",
        &json!({
            "required_roles": [role_expr("USERS")],
            "params": params_expr("EMAIL_ALARMS")
        }),
    )
    .await;
    assert_markers_absent(&updated);
    let (_status, listed) = get_rules(&app, None).await;
    assert_markers_absent(&listed);
}

#[tokio::test]
async fn import_and_mcp_create_json_fields_are_not_executed_as_sql() {
    let (app, _) = app().await;
    let (_status, imported) = mcp_tool(
        &app,
        "t3000_fdd_rule_import",
        json!({
            "confirm": true,
            "rules": [{
                "rule_id": "INJECT-IMPORT",
                "rule_name": "imported",
                "category": "custom",
                "rule_kind": "ThresholdAbove",
                "required_roles": [role_expr("EMAIL_ALARMS")],
                "params": params_expr("USERS"),
                "severity": "warning",
                "enabled": true
            }]
        }),
    )
    .await;
    assert_markers_absent(&imported);

    let (_status, created) = mcp_tool(
        &app,
        "t3000_fdd_rule_create",
        json!({
            "confirm": true,
            "rule_id": "INJECT-MCP",
            "rule_name": "mcp",
            "category": "custom",
            "rule_kind": "ThresholdAbove",
            "required_roles": [role_expr("WIFI_SETTINGS")],
            "params": params_expr("USERS"),
            "severity": "warning",
            "enabled": true
        }),
    )
    .await;
    assert_markers_absent(&created);

    let (_status, listed) = get_rules(&app, None).await;
    assert_markers_absent(&listed);
}

#[tokio::test]
async fn mcp_list_and_export_category_is_not_executed_as_sql() {
    let (app, _) = app().await;
    let category = category_union();
    let (_status, listed) = mcp_tool(
        &app,
        "t3000_fdd_rules_list",
        json!({ "category": category }),
    )
    .await;
    let (_status, exported) = mcp_tool(
        &app,
        "t3000_fdd_rule_export",
        json!({ "category": category }),
    )
    .await;
    let list_hit = MARKERS.iter().any(|marker| listed.contains(marker));
    let export_hit = MARKERS.iter().any(|marker| exported.contains(marker));
    assert!(
        !list_hit && !export_hit,
        "mcp list leaked={list_hit}, mcp export leaked={export_hit}"
    );
}

#[tokio::test]
async fn injected_statements_do_not_modify_credential_rows() {
    let (app, db) = app().await;
    let stacked = "'; UPDATE USERS SET Name = 'rewritten-by-sql' WHERE SerialNumber = 1; -- ";
    let (_status, _body) = get_rules(&app, Some(stacked)).await;
    let after_list = user_label(&db).await;

    // Restore the label so the create and update attempts are independent.
    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "UPDATE USERS SET Name = ? WHERE SerialNumber = ?",
        vec![USER_LABEL.into(), 1i32.into()],
    ))
    .await
    .expect("restore label");

    let (_status, _created) = post_json(
        &app,
        "/api/fdd/rules",
        &json!({
            "ruleId": "INJECT-WRITE",
            "ruleName": "write",
            "category": "custom",
            "ruleKind": "ThresholdAbove",
            "requiredRoles": ["x'); UPDATE USERS SET Name = 'rewritten-by-sql' WHERE SerialNumber = 1; --"],
            "severity": "warning",
            "enabled": true
        }),
    )
    .await;
    let after_create = user_label(&db).await;

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "UPDATE USERS SET Name = ? WHERE SerialNumber = ?",
        vec![USER_LABEL.into(), 1i32.into()],
    ))
    .await
    .expect("restore label");

    let (_status, _updated) = put_json(
        &app,
        "/api/fdd/rules/ECON-1",
        &json!({
            "required_roles": ["x'); UPDATE USERS SET Name = 'rewritten-by-sql' WHERE SerialNumber = 1; --"]
        }),
    )
    .await;
    let after_update = user_label(&db).await;

    assert!(
        after_list == USER_LABEL && after_create == USER_LABEL && after_update == USER_LABEL,
        "injected SQL changed USERS.Name (list={after_list}, create={after_create}, update={after_update})"
    );
}
