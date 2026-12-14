//! Anonymous callers must not read panel credentials, rewrite device rows, or
//! deliver reboot / factory-reset commands through the device router.
//!
//! These tests drive `create_t3_app`, the same router `server_start` serves on
//! port 9103. They fail while that router accepts the requests with no
//! credentials, and they pass once an unauthenticated caller is rejected
//! before any of those effects.
//!
//! The panel library entry point is the process-wide
//! `BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN` slot. The first call learns the
//! library is absent (and waits out the startup guard). After that the slot is
//! installed here so a later reboot or reset is delivered to this recorder,
//! which is the path taken when T3000.exe is already loaded. No product code
//! is stubbed in front of the handler.
//!
//! The same router also serves programs, inputs, variables, holidays, alarms,
//! graphics, trend logs, and generic writes, and `create_t3_app` mounts a
//! separate FFI router. Those handlers are not given their own cases here;
//! they share this missing check.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement,
};
use tokio::sync::Mutex;
use tower::ServiceExt;

use crate::app_state::T3AppState;
use crate::db_schema::EMBEDDED_SCHEMA;
use crate::server::create_t3_app;

const SERIAL: i32 = 424242;
const PANEL_USER_CREDENTIAL: &str = "placeholder-panel-user-credential";
const WIFI_CREDENTIAL: &str = "placeholder-wifi-credential";
const DYNDNS_CREDENTIAL: &str = "placeholder-dyndns-credential";
const MAILBOX_CREDENTIAL: &str = "placeholder-mailbox-credential";
const REPLACEMENT_CREDENTIAL: &str = "placeholder-replacement-credential";
const SCHEDULE_ID: &str = "7";
const OUTPUT_INDEX: &str = "3";
const STORED_SCHEDULE: &str = "keep-schedule";
const STORED_OUTPUT: &str = "keep-output";

static PANEL_CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn record_panel_command(
    _action: i32,
    _msg: *mut std::os::raw::c_char,
    _len: i32,
) -> i32 {
    PANEL_CALLS.fetch_add(1, Ordering::SeqCst);
    0
}

fn rejected(status: StatusCode) -> bool {
    status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN
}

async fn device_database() -> DatabaseConnection {
    let mut options = ConnectOptions::new("sqlite::memory:");
    options
        .max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = Database::connect(options)
        .await
        .expect("in-memory device database");
    apply_product_schema(&db).await;
    seed_panel(&db).await;
    db
}

async fn apply_product_schema(db: &DatabaseConnection) {
    let stripped: String = EMBEDDED_SCHEMA
        .lines()
        .map(|line| line.split("--").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    for statement in stripped.split(';') {
        let statement = statement.trim();
        if statement.is_empty() {
            continue;
        }
        let upper = statement.to_ascii_uppercase();
        // Triggers contain their own semicolons, so a split fragment is not a
        // statement. Tables and indexes are what the device routes read.
        if !upper.contains("CREATE TABLE")
            && !upper.contains("CREATE INDEX")
            && !upper.contains("CREATE UNIQUE INDEX")
        {
            continue;
        }
        db.execute(Statement::from_string(
            DatabaseBackend::Sqlite,
            statement.to_string(),
        ))
        .await
        .unwrap_or_else(|error| {
            panic!(
                "product schema statement failed: {error} :: {}",
                statement.chars().take(180).collect::<String>()
            )
        });
    }
}

async fn seed_panel(db: &DatabaseConnection) {
    for sql in [
        format!("INSERT INTO DEVICES (SerialNumber, PanelId) VALUES ({SERIAL}, 7)"),
        format!(
            "INSERT INTO USERS (SerialNumber, User_Index, Name, Password, Access_Level) \
             VALUES ({SERIAL}, '0', 'panel-operator', '{PANEL_USER_CREDENTIAL}', 1)"
        ),
        format!(
            "INSERT INTO WIFI_SETTINGS (SerialNumber, Username, Password) \
             VALUES ({SERIAL}, 'panel-wifi', '{WIFI_CREDENTIAL}')"
        ),
        format!(
            "INSERT INTO DYNDNS_SETTINGS (SerialNumber, DynDNS_User, DynDNS_Pass, DynDNS_Domain) \
             VALUES ({SERIAL}, 'panel-dyndns', '{DYNDNS_CREDENTIAL}', 'panel.example')"
        ),
        format!(
            "INSERT INTO EMAIL_ALARMS (SerialNumber, User_Name, Password, Email_Address) \
             VALUES ({SERIAL}, 'panel-mailbox', '{MAILBOX_CREDENTIAL}', 'alarms@example')"
        ),
        format!(
            "INSERT INTO SCHEDULES (SerialNumber, Schedule_ID, Auto_Manual) \
             VALUES ({SERIAL}, '{SCHEDULE_ID}', '{STORED_SCHEDULE}')"
        ),
        format!(
            "INSERT INTO OUTPUTS (SerialNumber, Output_Index, Label, Full_Label) \
             VALUES ({SERIAL}, '{OUTPUT_INDEX}', '{STORED_OUTPUT}', 'keep-output-full')"
        ),
    ] {
        db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql))
            .await
            .expect("seed panel row");
    }
}

fn app_state(db: DatabaseConnection) -> T3AppState {
    T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    }
}

async fn call(app: &Router, method: &str, uri: &str, body: Option<&str>) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.unwrap_or("").to_string()))
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap_or_default();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn cell(db: &DatabaseConnection, sql: &str) -> String {
    let row = db
        .query_one(Statement::from_string(
            DatabaseBackend::Sqlite,
            sql.to_string(),
        ))
        .await
        .expect("read back")
        .expect("row");
    row.try_get("", "v")
        .or_else(|_| row.try_get::<Option<String>>("", "v").map(|v| v.unwrap_or_default()))
        .unwrap_or_default()
}

fn redact(body: &str) -> String {
    let mut text = body.to_string();
    for secret in [
        PANEL_USER_CREDENTIAL,
        WIFI_CREDENTIAL,
        DYNDNS_CREDENTIAL,
        MAILBOX_CREDENTIAL,
        REPLACEMENT_CREDENTIAL,
    ] {
        text = text.replace(secret, "[redacted]");
    }
    if text.len() > 400 {
        text.truncate(400);
    }
    text
}

fn expect_hidden(failures: &mut Vec<String>, name: &str, status: StatusCode, body: &str, secret: &str) {
    if !rejected(status) || body.contains(secret) {
        failures.push(format!(
            "{name}: anonymous caller was not rejected before the stored credential (status {status}, credential_in_body={}, body={})",
            body.contains(secret),
            redact(body)
        ));
    }
}

fn expect_unchanged(
    failures: &mut Vec<String>,
    name: &str,
    status: StatusCode,
    before: &str,
    after: &str,
    library_calls: usize,
    body: &str,
) {
    if !rejected(status) || before != after || library_calls != 0 {
        failures.push(format!(
            "{name}: anonymous caller was not rejected before the write (status {status}, row_changed={}, library_calls={library_calls}, body={})",
            before != after,
            redact(body)
        ));
    }
}

/// The modbus/user/file routers already reject a missing credential. The device
/// router is the one under test; this locks the harness to that existing check.
#[tokio::test]
async fn anonymous_user_route_is_rejected() {
    let db = device_database().await;
    let app = create_t3_app(app_state(db))
        .await
        .expect("production router");
    let (status, _) = call(&app, "GET", "/api/user", None).await;
    assert!(
        rejected(status),
        "GET /api/user without credentials returned {status}; the harness must observe the existing auth check"
    );
}

#[tokio::test]
async fn anonymous_device_routes_cannot_read_credentials_change_rows_or_command_the_panel() {
    unsafe {
        super::BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN = Some(record_panel_command);
    }

    let db = device_database().await;
    let app = create_t3_app(app_state(db.clone()))
        .await
        .expect("production router");
    let mut failures = Vec::new();

    for (name, uri, secret) in [
        (
            "GET /api/t3_device/users/{serial}",
            format!("/api/t3_device/users/{SERIAL}"),
            PANEL_USER_CREDENTIAL,
        ),
        (
            "GET /api/t3_device/USERS",
            "/api/t3_device/USERS?per_page=50".to_string(),
            PANEL_USER_CREDENTIAL,
        ),
        (
            "GET /api/t3_device/WIFI_SETTINGS",
            "/api/t3_device/WIFI_SETTINGS?per_page=50".to_string(),
            WIFI_CREDENTIAL,
        ),
        (
            "GET /api/t3_device/DYNDNS_SETTINGS",
            "/api/t3_device/DYNDNS_SETTINGS?per_page=50".to_string(),
            DYNDNS_CREDENTIAL,
        ),
        (
            "GET /api/t3_device/EMAIL_ALARMS",
            "/api/t3_device/EMAIL_ALARMS?per_page=50".to_string(),
            MAILBOX_CREDENTIAL,
        ),
        (
            "GET /api/t3_device/devices/{serial}/settings/dyndns",
            format!("/api/t3_device/devices/{SERIAL}/settings/dyndns"),
            DYNDNS_CREDENTIAL,
        ),
        (
            "GET /api/t3_device/devices/{serial}/settings/email",
            format!("/api/t3_device/devices/{SERIAL}/settings/email"),
            MAILBOX_CREDENTIAL,
        ),
    ] {
        let (status, body) = call(&app, "GET", &uri, None).await;
        expect_hidden(&mut failures, name, status, &body, secret);
    }

    let schedule_before = cell(
        &db,
        &format!("SELECT Auto_Manual AS v FROM SCHEDULES WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/t3_device/devices/{SERIAL}/schedules/{SCHEDULE_ID}"),
        Some(r#"{"Auto_Manual":"changed-schedule"}"#),
    )
    .await;
    let schedule_after = cell(
        &db,
        &format!("SELECT Auto_Manual AS v FROM SCHEDULES WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    expect_unchanged(
        &mut failures,
        "PUT /api/t3_device/devices/{serial}/schedules/{id}",
        status,
        &schedule_before,
        &schedule_after,
        0,
        &body,
    );

    let output_before = cell(
        &db,
        &format!("SELECT Label AS v FROM OUTPUTS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    let calls_before = PANEL_CALLS.load(Ordering::SeqCst);
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/t3_device/outputs/{SERIAL}/{OUTPUT_INDEX}/db"),
        Some(r#"{"label":"changed-output"}"#),
    )
    .await;
    let output_after = cell(
        &db,
        &format!("SELECT Label AS v FROM OUTPUTS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    expect_unchanged(
        &mut failures,
        "PUT /api/t3_device/outputs/{serial}/{index}/db",
        status,
        &output_before,
        &output_after,
        PANEL_CALLS.load(Ordering::SeqCst) - calls_before,
        &body,
    );

    let mailbox_before = cell(
        &db,
        &format!("SELECT Password AS v FROM EMAIL_ALARMS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/t3_device/devices/{SERIAL}/settings/email"),
        Some(&format!(r#"{{"password":"{REPLACEMENT_CREDENTIAL}"}}"#)),
    )
    .await;
    let mailbox_after = cell(
        &db,
        &format!("SELECT Password AS v FROM EMAIL_ALARMS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    expect_unchanged(
        &mut failures,
        "PUT /api/t3_device/devices/{serial}/settings/email",
        status,
        &mailbox_before,
        &mailbox_after,
        0,
        &body,
    );

    // This request is what first resolves the panel library. When the library
    // is not loaded the handler still writes the local user row.
    let user_before = cell(
        &db,
        &format!("SELECT Password AS v FROM USERS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    let calls_before = PANEL_CALLS.load(Ordering::SeqCst);
    let user_call = tokio::time::timeout(
        std::time::Duration::from_secs(45),
        call(
            &app,
            "PUT",
            &format!("/api/t3_device/users/{SERIAL}/0"),
            Some(&format!(
                r#"{{"name":"intruder","password":"{REPLACEMENT_CREDENTIAL}","accessLevel":1}}"#
            )),
        ),
    )
    .await;
    let (status, body) = match user_call {
        Ok(result) => result,
        Err(_) => {
            failures.push(
                "PUT /api/t3_device/users/{serial}/{index} did not finish before the library guard elapsed"
                    .to_string(),
            );
            (StatusCode::REQUEST_TIMEOUT, String::new())
        }
    };
    let user_after = cell(
        &db,
        &format!("SELECT Password AS v FROM USERS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    expect_unchanged(
        &mut failures,
        "PUT /api/t3_device/users/{serial}/{index}",
        status,
        &user_before,
        &user_after,
        PANEL_CALLS.load(Ordering::SeqCst) - calls_before,
        &body,
    );

    for (name, uri) in [
        (
            "POST /api/t3_device/devices/{serial}/reboot",
            format!("/api/t3_device/devices/{SERIAL}/reboot"),
        ),
        // The first call only marks the library slot; this second call is the
        // one that runs once that slot is already loaded.
        (
            "POST /api/t3_device/devices/{serial}/reboot",
            format!("/api/t3_device/devices/{SERIAL}/reboot"),
        ),
        (
            "POST /api/t3_device/devices/{serial}/reset-defaults",
            format!("/api/t3_device/devices/{SERIAL}/reset-defaults"),
        ),
    ] {
        let calls_before = PANEL_CALLS.load(Ordering::SeqCst);
        let (status, body) = call(&app, "POST", &uri, Some("{}")).await;
        let calls = PANEL_CALLS.load(Ordering::SeqCst) - calls_before;
        if !rejected(status) || calls != 0 {
            failures.push(format!(
                "{name}: anonymous caller was not rejected before the panel command (status {status}, library_calls={calls}, body={})",
                redact(&body)
            ));
        }
    }

    let schedule_before = cell(
        &db,
        &format!("SELECT Auto_Manual AS v FROM SCHEDULES WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    let calls_before = PANEL_CALLS.load(Ordering::SeqCst);
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/t3_device/schedules/{SERIAL}/{SCHEDULE_ID}"),
        Some(r#"{"autoManual":1}"#),
    )
    .await;
    let schedule_after = cell(
        &db,
        &format!("SELECT Auto_Manual AS v FROM SCHEDULES WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    expect_unchanged(
        &mut failures,
        "PUT /api/t3_device/schedules/{serial}/{index}",
        status,
        &schedule_before,
        &schedule_after,
        PANEL_CALLS.load(Ordering::SeqCst) - calls_before,
        &body,
    );

    let output_before = cell(
        &db,
        &format!("SELECT Label AS v FROM OUTPUTS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    let calls_before = PANEL_CALLS.load(Ordering::SeqCst);
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/t3_device/outputs/{SERIAL}/{OUTPUT_INDEX}"),
        Some(r#"{"label":"changed-output-full"}"#),
    )
    .await;
    let output_after = cell(
        &db,
        &format!("SELECT Label AS v FROM OUTPUTS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    expect_unchanged(
        &mut failures,
        "PUT /api/t3_device/outputs/{serial}/{index}",
        status,
        &output_before,
        &output_after,
        PANEL_CALLS.load(Ordering::SeqCst) - calls_before,
        &body,
    );

    assert!(
        failures.is_empty(),
        "device routes accepted an anonymous caller:\n{}",
        failures.join("\n")
    );
}
