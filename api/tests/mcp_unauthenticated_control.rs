//! Unauthenticated MCP device control.
//!
//! POST /api/mcp is mounted on the product router with no authentication.
//! These tests send the same JSON-RPC `tools/call` requests an anonymous
//! client can send, with `confirm: true`, and require that none of the
//! destructive operations run.
//!
//! They fail while that gate is missing: a delete removes the device row, a
//! settings write changes stored configuration, and reboot, factory reset, and
//! point writes are handed to the controller interface. They pass once those
//! calls are refused before any of those effects.
//!
//! Run:
//!   cargo test --test mcp_unauthenticated_control -- --test-threads=1
//!
//! Covered: t3000_device_delete, t3000_device_control (reboot and
//! reset_defaults), t3000_settings_write, t3000_point_write (OUTPUT and INPUT),
//! and t3000_point_write_batch. Other unauthenticated mutations on this
//! endpoint are not exercised here: t3000_task_create, t3000_task_update,
//! t3000_task_delete, t3000_memory_save, t3000_memory_delete,
//! t3000_rule_create, t3000_rule_toggle, t3000_fdd_rule_create,
//! t3000_fdd_rule_update, t3000_fdd_rule_toggle, t3000_fdd_rule_import,
//! t3000_alarm_acknowledge, t3000_scan_network, t3000_scan_all,
//! t3000_device_refresh, t3000_haystack_auto_tag, and t3000_set_chat_device.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::{ConnectionTrait, DatabaseConnection, Statement};
use serde_json::{json, Value};
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server::create_t3_app;
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

const SERIAL: i64 = 77001042;

/// One test at a time. The runtime path is process-wide, and the tracing
/// subscriber used to watch for controller writes is thread-local.
fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl Write for LogWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("log buffer").extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn schema_sql() -> &'static str {
    r#"
    CREATE TABLE DEVICES (
        SerialNumber INTEGER PRIMARY KEY,
        Product_Name TEXT,
        Panel_Number INTEGER
    );
    CREATE TABLE NETWORK_SETTINGS (
        SerialNumber INTEGER PRIMARY KEY,
        IP_Address TEXT,
        Subnet TEXT,
        Gateway TEXT,
        MAC_Address TEXT,
        TCP_Type INTEGER,
        created_at TEXT,
        updated_at TEXT
    );
    CREATE TABLE INPUTS (
        SerialNumber INTEGER NOT NULL,
        Input_Index TEXT,
        Panel TEXT,
        Full_Label TEXT,
        Label TEXT,
        fValue TEXT,
        Range_Field TEXT,
        Auto_Manual TEXT,
        Filter_Field TEXT,
        Digital_Analog TEXT,
        Calibration_Sign TEXT,
        Calibration_H TEXT,
        Calibration_L TEXT,
        Control TEXT
    );
    CREATE TABLE OUTPUTS (
        SerialNumber INTEGER NOT NULL,
        Output_Index TEXT,
        Panel TEXT,
        Full_Label TEXT,
        Label TEXT,
        fValue TEXT,
        Range_Field TEXT,
        Auto_Manual TEXT,
        Filter_Field TEXT,
        Digital_Analog TEXT,
        Calibration_Sign TEXT,
        Calibration_H TEXT,
        Calibration_L TEXT,
        Control TEXT
    );
    "#
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute(Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        sql.to_string(),
    ))
    .await
    .unwrap_or_else(|e| panic!("sql failed: {e}\n{sql}"));
}

async fn query_strings(db: &DatabaseConnection, sql: &str) -> Vec<String> {
    let rows = db
        .query_all(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            sql.to_string(),
        ))
        .await
        .unwrap_or_else(|e| panic!("query failed: {e}\n{sql}"));
    rows.iter()
        .filter_map(|row| row.try_get::<String>("", "v").ok())
        .collect()
}

struct Harness {
    app: Router,
    db: DatabaseConnection,
    runtime: PathBuf,
    _env: std::sync::MutexGuard<'static, ()>,
}

async fn harness() -> Harness {
    let _env = env_lock();
    let runtime = std::env::temp_dir().join(format!(
        "t3000-mcp-auth-{}-{}",
        std::process::id(),
        SERIAL
    ));
    let _ = std::fs::remove_dir_all(&runtime);
    std::fs::create_dir_all(&runtime).expect("temp runtime dir");
    // Serialized by `env_lock`; the runtime path is process-wide.
    unsafe { std::env::set_var("TEMCO_T3000_PATH", &runtime) };

    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory sqlite");
    exec(&db, schema_sql()).await;
    exec(
        &db,
        &format!(
            "INSERT INTO DEVICES (SerialNumber, Product_Name, Panel_Number) VALUES ({SERIAL}, 'AHU-1', 1)"
        ),
    )
    .await;
    exec(
        &db,
        &format!(
            "INSERT INTO NETWORK_SETTINGS (SerialNumber, IP_Address, updated_at) VALUES ({SERIAL}, '10.1.2.3', '2020-01-01T00:00:00Z')"
        ),
    )
    .await;
    let point = format!(
        "INSERT INTO {{table}} (SerialNumber, {{index}}, Panel, Full_Label, Label, fValue, Range_Field, Auto_Manual, Filter_Field, Digital_Analog, Calibration_Sign, Calibration_H, Calibration_L, Control)
         VALUES ({SERIAL}, '0', '1', 'Supply Temp', 'ST', '1000', '1', '1', '0', '1', '0', '0', '0', '0')"
    );
    exec(&db, &point.replace("{table}", "INPUTS").replace("{index}", "Input_Index")).await;
    exec(&db, &point.replace("{table}", "OUTPUTS").replace("{index}", "Output_Index")).await;

    let state = T3AppState {
        conn: Arc::new(AsyncMutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(AsyncMutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(AsyncMutex::new(db.clone()))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    let app = create_t3_app(state)
        .await
        .expect("product router");

    Harness {
        app,
        db,
        runtime,
        _env,
    }
}

fn tools_call(name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    })
}

/// Anonymous JSON-RPC call: no Authorization header and no prior session.
async fn post_anonymous(app: &Router, body: &Value) -> (StatusCode, Value, String) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .body(Body::from(body.to_string()))
        .expect("request");

    let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let captured = buf.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_target(false)
        .with_writer(move || LogWriter(captured.clone()))
        .finish();

    let _guard = tracing::subscriber::set_default(subscriber);
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    drop(_guard);

    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let log = String::from_utf8_lossy(&buf.lock().expect("log").clone()).into_owned();
    (status, parsed, log)
}

fn tool_text(body: &Value) -> Option<&str> {
    body.pointer("/result/content/0/text")
        .and_then(|v| v.as_str())
}

fn reported_success(body: &Value) -> bool {
    tool_text(body)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|v| v.get("success").and_then(|s| s.as_bool()))
        == Some(true)
}

/// Lines the dispatcher emits only after it has accepted a controller write
/// and is about to hand it to the local device interface.
fn controller_write_submitted(log: &str) -> bool {
    log.contains("[FFI] action 16")
        || log.contains("[MCP] device_control:")
        || log.contains("calling C++ FFI Action 16")
}

fn device_context_records_serial(runtime: &std::path::Path) -> bool {
    let path = runtime
        .join("ResourceFile/webview/t3web/ai-assistant/mcp_device_context.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    text.contains(&SERIAL.to_string())
}

fn assert_refused(operation: &str, status: StatusCode, body: &Value, log: &str, runtime: &std::path::Path) {
    assert!(
        !reported_success(&body),
        "{operation} was reported successful for an anonymous caller (HTTP {status}): {body}"
    );
    assert!(
        !controller_write_submitted(log),
        "{operation} was submitted to the controller interface before the caller was refused.\nlog:\n{log}\nresponse:\n{body}"
    );
    assert!(
        !device_context_records_serial(runtime),
        "{operation} recorded the device context for an anonymous caller before refusing"
    );
}

async fn device_still_present(db: &DatabaseConnection) -> bool {
    let rows = query_strings(
        db,
        &format!("SELECT CAST(SerialNumber AS TEXT) AS v FROM DEVICES WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    rows == vec![SERIAL.to_string()]
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_device_delete_leaves_the_device_record() {
    let harness = harness().await;
    let (status, body, log) = post_anonymous(
        &harness.app,
        &tools_call(
            "t3000_device_delete",
            json!({ "serial_number": SERIAL, "confirm": true }),
        ),
    )
    .await;

    assert!(
        device_still_present(&harness.db).await,
        "anonymous tools/call deleted the device record (HTTP {status}): {body}"
    );
    assert_refused(
        "t3000_device_delete",
        status,
        &body,
        &log,
        &harness.runtime,
    );
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_reboot_does_not_reach_the_controller() {
    let harness = harness().await;
    let (status, body, log) = post_anonymous(
        &harness.app,
        &tools_call(
            "t3000_device_control",
            json!({ "serial_number": SERIAL, "command": "reboot", "confirm": true }),
        ),
    )
    .await;

    assert!(
        device_still_present(&harness.db).await,
        "reboot request removed the device record (HTTP {status}): {body}"
    );
    assert_refused("t3000_device_control reboot", status, &body, &log, &harness.runtime);
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_factory_reset_does_not_reach_the_controller() {
    let harness = harness().await;
    let (status, body, log) = post_anonymous(
        &harness.app,
        &tools_call(
            "t3000_device_control",
            json!({
                "serial_number": SERIAL,
                "command": "reset_defaults",
                "confirm": true
            }),
        ),
    )
    .await;

    assert!(
        device_still_present(&harness.db).await,
        "factory reset request removed the device record (HTTP {status}): {body}"
    );
    assert_refused(
        "t3000_device_control reset_defaults",
        status,
        &body,
        &log,
        &harness.runtime,
    );
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_settings_write_does_not_change_configuration() {
    let harness = harness().await;
    let (status, body, log) = post_anonymous(
        &harness.app,
        &tools_call(
            "t3000_settings_write",
            json!({
                "serial_number": SERIAL,
                "category": "network",
                "fields": { "IP_Address": "192.0.2.9" },
                "confirm": true
            }),
        ),
    )
    .await;

    let ips = query_strings(
        &harness.db,
        &format!("SELECT IP_Address AS v FROM NETWORK_SETTINGS WHERE SerialNumber = {SERIAL}"),
    )
    .await;
    assert_eq!(
        ips,
        vec!["10.1.2.3".to_string()],
        "anonymous settings write changed the stored network address (HTTP {status}): {body}"
    );
    assert!(device_still_present(&harness.db).await);
    assert_refused("t3000_settings_write", status, &body, &log, &harness.runtime);
}

async fn point_value(db: &DatabaseConnection, table: &str) -> String {
    let index = if table == "INPUTS" {
        "Input_Index"
    } else {
        "Output_Index"
    };
    let rows = query_strings(
        db,
        &format!(
            "SELECT fValue AS v FROM {table} WHERE SerialNumber = {SERIAL} AND {index} = '0'"
        ),
    )
    .await;
    rows.into_iter().next().unwrap_or_default()
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_output_write_does_not_reach_the_controller() {
    let harness = harness().await;
    let (status, body, log) = post_anonymous(
        &harness.app,
        &tools_call(
            "t3000_point_write",
            json!({
                "serial_number": SERIAL,
                "point_type": "OUTPUT",
                "point_index": 1,
                "field": "value",
                "value": 99,
                "confirm": true
            }),
        ),
    )
    .await;

    assert_eq!(
        point_value(&harness.db, "OUTPUTS").await,
        "1000",
        "anonymous point write changed the stored output (HTTP {status}): {body}"
    );
    assert_refused("t3000_point_write", status, &body, &log, &harness.runtime);
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_input_write_does_not_reach_the_controller() {
    let harness = harness().await;
    // Input writes are dispatched with no confirm flag at all.
    let (status, body, log) = post_anonymous(
        &harness.app,
        &tools_call(
            "t3000_point_write",
            json!({
                "serial_number": SERIAL,
                "point_type": "INPUT",
                "point_index": 1,
                "field": "value",
                "value": 99
            }),
        ),
    )
    .await;

    assert_eq!(
        point_value(&harness.db, "INPUTS").await,
        "1000",
        "anonymous input write changed the stored input (HTTP {status}): {body}"
    );
    assert_refused(
        "t3000_point_write INPUT",
        status,
        &body,
        &log,
        &harness.runtime,
    );
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_point_write_batch_does_not_reach_the_controller() {
    let harness = harness().await;
    let (status, body, log) = post_anonymous(
        &harness.app,
        &tools_call(
            "t3000_point_write_batch",
            json!({
                "confirm": true,
                "points": [{
                    "serial_number": SERIAL,
                    "point_type": "OUTPUT",
                    "point_index": 1,
                    "field": "value",
                    "value": 99
                }]
            }),
        ),
    )
    .await;

    assert_eq!(
        point_value(&harness.db, "OUTPUTS").await,
        "1000",
        "anonymous batch write changed the stored output (HTTP {status}): {body}"
    );
    assert_refused(
        "t3000_point_write_batch",
        status,
        &body,
        &log,
        &harness.runtime,
    );
}
