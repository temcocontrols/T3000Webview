//! Unauthenticated callers must not read or replace panel and SMTP secrets,
//! and must not have a controller reboot or factory-reset command accepted.
//!
//! These tests drive the same `/api/t3_device` router `create_t3_app` nests
//! in `api/src/server.rs`. They fail while those routes are open.

use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use serde_json::Value;
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::t3_device::routes::t3_device_routes;

const SERIAL: i32 = 424242;
const PANEL_SECRET: &str = "placeholder-panel-password";
const SMTP_SECRET: &str = "placeholder-smtp-password";
const REPLACEMENT_SECRET: &str = "placeholder-replacement-password";

static CONTROLLER_COMMANDS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn record_controller_command(
    _action: i32,
    _msg: *mut std::os::raw::c_char,
    _len: i32,
) -> i32 {
    CONTROLLER_COMMANDS.fetch_add(1, Ordering::SeqCst);
    0
}

struct Harness {
    app: Router,
    db: DatabaseConnection,
}

async fn harness() -> Harness {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = Database::connect(opt)
        .await
        .expect("in-memory device database");

    db.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
        format!(
            "CREATE TABLE DEVICES (
                SerialNumber INTEGER PRIMARY KEY,
                PanelId INTEGER,
                MainBuilding_Name TEXT,
                Building_Name TEXT,
                Floor_Name TEXT,
                Room_Name TEXT,
                Panel_Number INTEGER,
                Network_Number INTEGER,
                Product_Name TEXT,
                Product_Class_ID INTEGER,
                Product_ID INTEGER,
                Screen_Name TEXT,
                Bautrate TEXT,
                Address TEXT,
                Register TEXT,
                Function TEXT,
                Description TEXT,
                High_Units TEXT,
                Low_Units TEXT,
                Update_Field TEXT,
                Status TEXT,
                Range_Field TEXT,
                Calibration TEXT,
                ip_address TEXT,
                port INTEGER,
                bacnet_mstp_mac_id INTEGER,
                modbus_address INTEGER,
                pc_ip_address TEXT,
                modbus_port INTEGER,
                bacnet_ip_port INTEGER,
                show_label_name TEXT,
                connection_type TEXT,
                is_online INTEGER,
                last_checked TEXT,
                object_instance INTEGER,
                firmware_version REAL,
                hardware_version INTEGER,
                parent_serial_number INTEGER,
                subnet_protocol INTEGER,
                command_version INTEGER,
                minitype INTEGER
            )"
        ),
    ))
    .await
    .unwrap();

    db.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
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
        )"
        .to_string(),
    ))
    .await
    .unwrap();

    db.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
        "CREATE TABLE EMAIL_ALARMS (
            SerialNumber INTEGER PRIMARY KEY,
            Email_ID INTEGER,
            SMTP_Server TEXT,
            SMTP_Port INTEGER,
            Email_Address TEXT,
            User_Name TEXT,
            Password TEXT,
            Secure_Connection_Type INTEGER,
            To1_Addr TEXT,
            To2_Addr TEXT,
            To3_Addr TEXT,
            To4_Addr TEXT,
            Error_Code INTEGER,
            Enable INTEGER,
            created_at TEXT,
            updated_at TEXT
        )"
        .to_string(),
    ))
    .await
    .unwrap();

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO DEVICES (SerialNumber, PanelId, show_label_name) VALUES (?, ?, ?)",
        [SERIAL.into(), 7i32.into(), "fixture-panel".into()],
    ))
    .await
    .unwrap();

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO USERS (SerialNumber, User_Index, Name, Password, Access_Level)
         VALUES (?, ?, ?, ?, ?)",
        [
            SERIAL.into(),
            "0".into(),
            "panel-operator".into(),
            PANEL_SECRET.into(),
            2i32.into(),
        ],
    ))
    .await
    .unwrap();

    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO EMAIL_ALARMS (SerialNumber, SMTP_Server, SMTP_Port, Password, Enable)
         VALUES (?, ?, ?, ?, ?)",
        [
            SERIAL.into(),
            "smtp.example.test".into(),
            587i32.into(),
            SMTP_SECRET.into(),
            1i32.into(),
        ],
    ))
    .await
    .unwrap();

    let state = T3AppState {
        conn: std::sync::Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(std::sync::Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(std::sync::Arc::new(Mutex::new(db.clone()))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };

    let app = Router::new()
        .nest("/api/t3_device", t3_device_routes())
        .with_state(state);

    Harness { app, db }
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String) {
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

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

fn json_request(method: &str, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn with_ordinary_credential(request: Request<Body>) -> Request<Body> {
    let (mut parts, body) = request.into_parts();
    parts.headers.insert(
        header::AUTHORIZATION,
        ordinary_api_credential()
            .parse()
            .expect("ordinary api credential is a header value"),
    );
    Request::from_parts(parts, body)
}

fn ordinary_api_credential() -> &'static str {
    // Same value `require_auth` compiles in for the older file and user routes.
    option_env!("API_SECRET_KEY").unwrap_or("secret")
}

fn assert_secret_withheld(status: StatusCode, body: &str, secret: &str, what: &str) {
    assert!(
        !body.contains(secret),
        "{what}: stored secret was present in the response (status {status})"
    );
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
        "{what}: unauthenticated caller was not denied (status {status})"
    );
}

fn claimed_success(body: &str) -> bool {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| value.get("success").and_then(|flag| flag.as_bool()))
        == Some(true)
}

async fn stored_password(db: &DatabaseConnection, table: &str) -> String {
    let row = db
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            format!("SELECT Password AS password FROM {table} WHERE SerialNumber = ?"),
            [SERIAL.into()],
        ))
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("{table} row missing"));
    row.try_get("", "password").unwrap_or_default()
}

async fn password_count(db: &DatabaseConnection, table: &str, secret: &str) -> i64 {
    let row = db
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Sqlite,
            format!("SELECT COUNT(*) AS count FROM {table} WHERE Password = ?"),
            [secret.into()],
        ))
        .await
        .unwrap()
        .unwrap();
    row.try_get("", "count").unwrap()
}

#[tokio::test]
async fn device_list_serial_cannot_be_used_to_read_panel_password() {
    let harness = harness().await;
    let (list_status, list_body) = send(&harness.app, get("/api/t3_device/devices")).await;
    if list_status.is_success() {
        assert!(
            list_body.contains(&SERIAL.to_string()),
            "device list did not include the seeded serial"
        );
        assert!(
            !list_body.contains(PANEL_SECRET) && !list_body.contains(SMTP_SECRET),
            "device list disclosed a stored secret"
        );
    }

    let (status, body) = send(&harness.app, get(&format!("/api/t3_device/users/{SERIAL}"))).await;
    assert_secret_withheld(status, &body, PANEL_SECRET, "GET /users/:serial");
}

#[tokio::test]
async fn email_settings_do_not_disclose_smtp_password() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        get(&format!("/api/t3_device/devices/{SERIAL}/settings/email")),
    )
    .await;
    assert_secret_withheld(status, &body, SMTP_SECRET, "GET email settings");
}

#[tokio::test]
async fn email_alarms_do_not_disclose_smtp_password() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        get(&format!("/api/t3_device/devices/{SERIAL}/email-alarms")),
    )
    .await;
    assert_secret_withheld(status, &body, SMTP_SECRET, "GET email-alarms");
}

#[tokio::test]
async fn generic_user_and_email_tables_do_not_disclose_secrets() {
    let harness = harness().await;
    let (users_status, users_body) = send(&harness.app, get("/api/t3_device/USERS")).await;
    assert_secret_withheld(users_status, &users_body, PANEL_SECRET, "GET /USERS");
    let (email_status, email_body) = send(&harness.app, get("/api/t3_device/EMAIL_ALARMS")).await;
    assert_secret_withheld(email_status, &email_body, SMTP_SECRET, "GET /EMAIL_ALARMS");
}

#[tokio::test]
async fn ordinary_api_credential_still_does_not_receive_stored_secrets() {
    let harness = harness().await;
    let user_request = with_ordinary_credential(get(&format!("/api/t3_device/users/{SERIAL}")));
    let (status, body) = send(&harness.app, user_request).await;
    assert!(
        !body.contains(PANEL_SECRET),
        "panel password was returned to the ordinary api credential (status {status})"
    );
    assert!(
        status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || status.is_success(),
        "unexpected status {status} for an ordinary credential reading users"
    );

    let email_request = with_ordinary_credential(get(&format!(
        "/api/t3_device/devices/{SERIAL}/settings/email"
    )));
    let (status, body) = send(&harness.app, email_request).await;
    assert!(
        !body.contains(SMTP_SECRET),
        "smtp password was returned to the ordinary api credential (status {status})"
    );
}

#[tokio::test]
async fn unauthenticated_writes_do_not_replace_stored_secrets() {
    let harness = harness().await;

    let (status, body) = send(
        &harness.app,
        json_request(
            "PUT",
            &format!("/api/t3_device/devices/{SERIAL}/settings/email"),
            serde_json::json!({ "password": REPLACEMENT_SECRET }),
        ),
    )
    .await;
    assert_eq!(
        stored_password(&harness.db, "EMAIL_ALARMS").await,
        SMTP_SECRET,
        "PUT email settings changed the stored smtp password"
    );
    assert_secret_withheld(status, &body, SMTP_SECRET, "PUT email settings");
    assert!(
        !body.contains(REPLACEMENT_SECRET),
        "PUT email settings echoed a submitted secret"
    );

    let (status, _body) = send(
        &harness.app,
        json_request(
            "POST",
            &format!("/api/t3_device/users/{SERIAL}/save-refreshed"),
            serde_json::json!({
                "items": [{ "userIndex": 0, "password": REPLACEMENT_SECRET }]
            }),
        ),
    )
    .await;
    assert_eq!(
        stored_password(&harness.db, "USERS").await,
        PANEL_SECRET,
        "POST save-refreshed changed the stored panel password"
    );
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
        "POST save-refreshed was not denied (status {status})"
    );

    let (status, _body) = send(
        &harness.app,
        json_request(
            "POST",
            "/api/t3_device/USERS",
            serde_json::json!({
                "SerialNumber": SERIAL,
                "User_Index": "1",
                "Name": "intruder",
                "Password": REPLACEMENT_SECRET
            }),
        ),
    )
    .await;
    assert_eq!(
        password_count(&harness.db, "USERS", REPLACEMENT_SECRET).await,
        0,
        "POST /USERS stored a new panel password"
    );
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
        "POST /USERS was not denied (status {status})"
    );
}

#[tokio::test]
async fn reboot_and_reset_are_refused_before_a_controller_command() {
    CONTROLLER_COMMANDS.store(0, Ordering::SeqCst);
    unsafe {
        t3_webview_api::t3_device::t3_ffi_sync_service::BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN =
            Some(record_controller_command);
    }

    let harness = harness().await;
    let commands_before = CONTROLLER_COMMANDS.load(Ordering::SeqCst);
    let mut problems: Vec<String> = Vec::new();

    let (put_status, _put_body) = send(
        &harness.app,
        json_request(
            "PUT",
            &format!("/api/t3_device/users/{SERIAL}/0"),
            serde_json::json!({
                "name": "panel-operator",
                "password": REPLACEMENT_SECRET,
                "accessLevel": 2
            }),
        ),
    )
    .await;
    if stored_password(&harness.db, "USERS").await != PANEL_SECRET {
        problems.push("PUT /users/:serial/:index changed the stored panel password".to_string());
    }
    if put_status != StatusCode::UNAUTHORIZED && put_status != StatusCode::FORBIDDEN {
        problems.push(format!(
            "PUT /users/:serial/:index was not denied (status {put_status})"
        ));
    }

    for (path, what) in [
        (
            format!("/api/t3_device/devices/{SERIAL}/reboot"),
            "POST reboot",
        ),
        (
            format!("/api/t3_device/devices/{SERIAL}/reset-defaults"),
            "POST reset-defaults",
        ),
    ] {
        let (status, body) = send(
            &harness.app,
            json_request("POST", &path, serde_json::json!({})),
        )
        .await;
        if status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN {
            problems.push(format!("{what} was not denied (status {status})"));
        }
        if claimed_success(&body) {
            problems.push(format!(
                "{what} reported that the controller command was accepted"
            ));
        }
    }

    let (refresh_status, _) = send(
        &harness.app,
        json_request(
            "POST",
            &format!("/api/t3_device/users/{SERIAL}/refresh"),
            serde_json::json!({}),
        ),
    )
    .await;
    if refresh_status != StatusCode::UNAUTHORIZED && refresh_status != StatusCode::FORBIDDEN {
        problems.push(format!(
            "POST /users/:serial/refresh was not denied (status {refresh_status})"
        ));
    }

    let (email_refresh_status, _) = send(
        &harness.app,
        Request::builder()
            .method("POST")
            .uri(format!(
                "/api/t3_device/devices/{SERIAL}/settings/email/refresh"
            ))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    if email_refresh_status != StatusCode::UNAUTHORIZED
        && email_refresh_status != StatusCode::FORBIDDEN
    {
        problems.push(format!(
            "POST email refresh was not denied (status {email_refresh_status})"
        ));
    }

    if CONTROLLER_COMMANDS.load(Ordering::SeqCst) != commands_before {
        problems
            .push("a controller command was dispatched for an unauthenticated caller".to_string());
    }

    for (path, what) in [
        (format!("/api/t3_device/devices/{SERIAL}/reboot"), "reboot"),
        (
            format!("/api/t3_device/devices/{SERIAL}/reset-defaults"),
            "reset-defaults",
        ),
    ] {
        let (status, body) = send(
            &harness.app,
            with_ordinary_credential(json_request("POST", &path, serde_json::json!({}))),
        )
        .await;
        if status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN {
            problems.push(format!(
                "ordinary api credential was enough to pass {what} (status {status})"
            ));
        }
        if claimed_success(&body) {
            problems.push(format!(
                "{what} reported success for the ordinary api credential"
            ));
        }
    }
    if CONTROLLER_COMMANDS.load(Ordering::SeqCst) != commands_before {
        problems.push(
            "a controller command was dispatched without a separate confirmation".to_string(),
        );
    }

    assert!(problems.is_empty(), "{}", problems.join("; "));
}
