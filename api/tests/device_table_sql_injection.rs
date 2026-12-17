//! Security properties for the generic device-table HTTP API.
//!
//! These tests call the router from `create_t3_app` (the process entry that
//! mounts `/api/t3_device` with no authentication middleware) against a
//! temporary SQLite file, which is the backend used when no center database
//! is configured. They fail while request text is concatenated into SQL.
//!
//! Run:
//!   cargo test --manifest-path api/Cargo.toml --test device_table_sql_injection -- --test-threads=8
//!
//! Not covered here:
//! - The MSSQL branch in `mssql_generic_crud` (separate statements, identifier
//!   checks, and bound parameters). It runs only when `mssql_pool` is set.
//! - `create_record`, `update_record`, `delete_record`, and `import_table` on
//!   SQLite: those handlers do not execute a statement.
//! - `export_table`: the table segment is compared to an exact allowlist
//!   before it is interpolated.
//! - `get_device_capacity`: the statement compares `Serial_ID`, a column the
//!   shipped device schema no longer has, so a quote breakout cannot return
//!   rows from that query.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use tokio::sync::Mutex;
use tower::ServiceExt;
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server::create_t3_app;

/// Marker stored in `USERS.Password`. It is not a credential; it only proves
/// that the column's contents were returned or copied.
const USERS_PASSWORD_CELL: &str = "users-password-column-marker";
const ORIGINAL_USER_NAME: &str = "panel-operator";
const REWRITTEN_USER_NAME: &str = "name-was-rewritten";
const SCHEDULE_CELL: &str = "schedule-row-marker";

struct Fixture {
    app: axum::Router,
    db: DatabaseConnection,
}

async fn fixture() -> Fixture {
    let path = std::env::temp_dir().join(format!(
        "t3-device-table-sqli-{}-{}.db",
        std::process::id(),
        uuid_suffix()
    ));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let db = Database::connect(&url)
        .await
        .unwrap_or_else(|e| panic!("open {url}: {e}"));

    for sql in [
        "CREATE TABLE USERS (
            SerialNumber INTEGER NOT NULL,
            User_ID TEXT,
            User_Index TEXT,
            Panel TEXT,
            Name TEXT,
            Password TEXT,
            Access_Level INTEGER,
            Rights_Access INTEGER,
            Default_Panel INTEGER,
            Default_Group INTEGER,
            Screen_Right TEXT,
            Program_Right TEXT,
            Status TEXT
        )",
        "CREATE TABLE SCHEDULES (
            SerialNumber INTEGER NOT NULL,
            Schedule_ID TEXT,
            Output_Field TEXT,
            Monday_Time TEXT
        )",
        "CREATE TABLE DEVICES (
            SerialNumber INTEGER PRIMARY KEY,
            Product_Name TEXT,
            Description TEXT
        )",
    ] {
        exec(&db, sql).await;
    }

    exec(
        &db,
        &format!(
            "INSERT INTO USERS (SerialNumber, User_ID, Name, Password, Access_Level)
             VALUES (1, 'USER1', '{ORIGINAL_USER_NAME}', '{USERS_PASSWORD_CELL}', 1)"
        ),
    )
    .await;
    exec(
        &db,
        &format!(
            "INSERT INTO SCHEDULES (SerialNumber, Schedule_ID, Output_Field, Monday_Time)
             VALUES (1, 'SCH1', 'day', '{SCHEDULE_CELL}')"
        ),
    )
    .await;
    exec(
        &db,
        "INSERT INTO SCHEDULES (SerialNumber, Schedule_ID, Output_Field, Monday_Time)
         VALUES (2, 'SCH2', 'night', 'other-schedule')",
    )
    .await;
    exec(
        &db,
        "INSERT INTO DEVICES (SerialNumber, Product_Name, Description)
         VALUES (7, 'Panel', 'lobby')",
    )
    .await;

    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: None,
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: String::new(),
        server_db_connected: false,
    };
    let app = create_t3_app(state)
        .await
        .expect("device API router");

    Fixture { app, db }
}

fn uuid_suffix() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned()))
        .await
        .unwrap_or_else(|e| panic!("setup sql failed: {sql}: {e}"));
}

async fn query_text(db: &DatabaseConnection, sql: &str) -> Vec<String> {
    let rows = db
        .query_all(Statement::from_string(
            DatabaseBackend::Sqlite,
            sql.to_owned(),
        ))
        .await
        .unwrap_or_else(|e| panic!("query failed: {sql}: {e}"));
    rows.into_iter()
        .map(|row| row.try_get::<String>("", "v").unwrap_or_default())
        .collect()
}

async fn query_i64(db: &DatabaseConnection, sql: &str) -> i64 {
    let row = db
        .query_one(Statement::from_string(
            DatabaseBackend::Sqlite,
            sql.to_owned(),
        ))
        .await
        .unwrap_or_else(|e| panic!("count failed: {sql}: {e}"))
        .unwrap_or_else(|| panic!("count returned no row: {sql}"));
    row.try_get("", "n").unwrap_or(0)
}

async fn call(app: &axum::Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router accepted the request");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    (status, body)
}

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())
        .expect("request")
}

fn write(method: &str, uri: &str, json_body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(json_body.to_owned()))
        .expect("request")
}

fn data_len(body: &str) -> usize {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("data").and_then(|d| d.as_array()).map(|a| a.len()))
        .unwrap_or(0)
}

#[tokio::test]
async fn search_text_cannot_break_out_of_like() {
    let fx = fixture().await;
    // No Authorization header. The literal search text does not occur in the
    // stored name. This handler omits values it cannot convert to JSON, so the
    // assertion is on the row count: a breakout must not return a row.
    let uri = format!(
        "/api/t3_device/USERS?search={}",
        urlencoding_min("x' OR Name IS NOT NULL -- ")
    );
    let (status, body) = call(&fx.app, get(&uri)).await;
    assert_eq!(
        data_len(&body),
        0,
        "search text changed which rows were selected (status={status} body={body})"
    );
}

#[tokio::test]
async fn table_segment_cannot_rewrite_the_select() {
    let fx = fixture().await;
    let table = urlencoding_min(
        "USERS WHERE 0 UNION SELECT SerialNumber, User_ID, User_Index, Panel, Name, Password, \
         Access_Level, Rights_Access, Default_Panel, Default_Group, Screen_Right, Program_Right, \
         Status FROM USERS -- ",
    );
    let (status, body) = call(
        &fx.app,
        get(&format!("/api/t3_device/{table}?per_page=50")),
    )
    .await;
    assert_eq!(
        data_len(&body),
        0,
        "table segment rewrote the SELECT (status={status} body={body})"
    );
}

#[tokio::test]
async fn count_table_segment_cannot_change_which_rows_are_counted() {
    let fx = fixture().await;
    let table = urlencoding_min("USERS WHERE Name='missing-name'");
    let (status, body) = call(&fx.app, get(&format!("/api/t3_device/{table}/count"))).await;
    if status.is_success() {
        let count = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v.get("count").and_then(|c| c.as_i64()))
            .unwrap_or(-1);
        let real = query_i64(&fx.db, "SELECT COUNT(*) AS n FROM USERS").await;
        assert_eq!(
            count, real,
            "table segment changed the counted set (body {body}, real {real})"
        );
    }
}

#[tokio::test]
async fn insert_table_segment_cannot_copy_password_column() {
    let fx = fixture().await;
    let table = urlencoding_min(
        "USERS (SerialNumber, Name, Password) SELECT 2, Name, Password FROM USERS WHERE SerialNumber=1 -- ",
    );
    let _ = call(
        &fx.app,
        write(
            "POST",
            &format!("/api/t3_device/{table}"),
            r#"{"placeholder":"x"}"#,
        ),
    )
    .await;
    let copies = query_i64(
        &fx.db,
        &format!("SELECT COUNT(*) AS n FROM USERS WHERE Password = '{USERS_PASSWORD_CELL}'"),
    )
    .await;
    assert_eq!(
        copies, 1,
        "insert table segment copied the password column into another row"
    );
}

#[tokio::test]
async fn insert_field_name_cannot_copy_password_column() {
    let fx = fixture().await;
    let payload = serde_json::json!({
        "SerialNumber, Name, Password) SELECT 2, Name, Password FROM USERS WHERE SerialNumber=1 -- ": "x"
    });
    let _ = call(
        &fx.app,
        write(
            "POST",
            "/api/t3_device/USERS",
            &payload.to_string(),
        ),
    )
    .await;
    let copies = query_i64(
        &fx.db,
        &format!("SELECT COUNT(*) AS n FROM USERS WHERE Password = '{USERS_PASSWORD_CELL}'"),
    )
    .await;
    assert_eq!(
        copies, 1,
        "insert field name copied the password column into another row"
    );
}

#[tokio::test]
async fn update_table_segment_cannot_overwrite_user_rows() {
    let fx = fixture().await;
    let table = urlencoding_min(&format!(
        "USERS SET Name='{REWRITTEN_USER_NAME}' WHERE 1=1 -- "
    ));
    let _ = call(
        &fx.app,
        write(
            "PUT",
            &format!("/api/t3_device/{table}/1"),
            r#"{"placeholder":"x"}"#,
        ),
    )
    .await;
    let names = query_text(&fx.db, "SELECT Name AS v FROM USERS").await;
    assert!(
        names.iter().all(|n| n != REWRITTEN_USER_NAME),
        "update table segment overwrote user names: {names:?}"
    );
    assert!(
        names.iter().any(|n| n == ORIGINAL_USER_NAME),
        "original user name disappeared: {names:?}"
    );
}

#[tokio::test]
async fn update_field_name_cannot_overwrite_user_rows() {
    let fx = fixture().await;
    let payload = serde_json::json!({
        format!("Name='{REWRITTEN_USER_NAME}' WHERE 1=1 -- "): "x"
    });
    let _ = call(
        &fx.app,
        write("PUT", "/api/t3_device/USERS/1", &payload.to_string()),
    )
    .await;
    let names = query_text(&fx.db, "SELECT Name AS v FROM USERS").await;
    assert!(
        names.iter().all(|n| n != REWRITTEN_USER_NAME),
        "update field name overwrote user names: {names:?}"
    );
    assert!(
        names.iter().any(|n| n == ORIGINAL_USER_NAME),
        "original user name disappeared: {names:?}"
    );
}

#[tokio::test]
async fn delete_table_segment_cannot_remove_unaddressed_rows() {
    let fx = fixture().await;
    let table = urlencoding_min("SCHEDULES WHERE 1=1 -- ");
    // id 999 matches no schedule. The injected predicate deletes every row.
    let _ = call(
        &fx.app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/t3_device/{table}/999"))
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    let remaining = query_i64(&fx.db, "SELECT COUNT(*) AS n FROM SCHEDULES").await;
    assert_eq!(
        remaining, 2,
        "delete table segment removed schedule rows that were not the addressed id"
    );
    let cells = query_text(&fx.db, "SELECT Monday_Time AS v FROM SCHEDULES").await;
    assert!(
        cells.iter().any(|c| c == SCHEDULE_CELL),
        "schedule marker row was deleted: {cells:?}"
    );
}

#[tokio::test]
async fn legacy_search_cannot_union_the_password_column() {
    let fx = fixture().await;
    // SCHEDULES in this fixture has four columns. The search text is placed
    // inside the LIKE quotes of the legacy handler, which then returns every
    // selected value as text.
    let uri = format!(
        "/api/t3_device/tables?table=SCHEDULES&per_page=50&search={}",
        urlencoding_min(
            "' UNION SELECT Password, Password, Password, Password FROM USERS -- "
        )
    );
    let (_status, body) = call(&fx.app, get(&uri)).await;
    assert!(
        !body.contains(USERS_PASSWORD_CELL),
        "legacy table search copied the password column into the response: {body}"
    );
}

#[tokio::test]
async fn legacy_search_cannot_return_rows_that_do_not_contain_the_search_text() {
    let fx = fixture().await;
    let uri = format!(
        "/api/t3_device/tables?table=SCHEDULES&per_page=50&search={}",
        urlencoding_min("' OR 1=1 -- ")
    );
    let (_status, body) = call(&fx.app, get(&uri)).await;
    assert!(
        !body.contains(SCHEDULE_CELL),
        "legacy table search returned a row the search text does not match: {body}"
    );
}

#[tokio::test]
async fn device_serial_filter_cannot_return_another_devices_rows() {
    let fx = fixture().await;
    // Serial 0 is not a stored schedule. Breaking out of the quoted comparison
    // returns the schedule that belongs to serial 1.
    let serial = urlencoding_min("0' OR '1'='1");
    let (_status, body) = call(
        &fx.app,
        get(&format!(
            "/api/t3_device/devices/{serial}/table/SCHEDULES"
        )),
    )
    .await;
    assert!(
        !body.contains(SCHEDULE_CELL),
        "serial filter returned another device's schedule: {body}"
    );
}

/// Encode a path or query component. Keeps the test free of an extra crate.
fn urlencoding_min(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 3);
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
