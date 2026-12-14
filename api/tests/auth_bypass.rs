//! The webview service must not treat compile-time authorization material as a
//! credential.
//!
//! `require_auth` is the gate on the user, file, and Modbus mutation routes.
//! A caller who only knows a value captured with `option_env!("API_SECRET_KEY")`,
//! or a string literal compiled into that gate, must not be able to read or
//! replace the stored user, upload or delete a file, change Modbus register
//! definitions, or make the login route hand a URL to the system opener.
//!
//! Routes that use the same gate and are exercised here:
//! - GET/POST/DELETE `/api/user`
//! - POST `/api/login`, POST `/api/logout`
//! - PATCH `/api/user/update_last_modbus_register_pull`
//! - GET `/api/files`, GET/DELETE `/api/files/:id`, POST `/api/file`
//! - POST `/api/modbus-registers`, POST `/api/modbus-registers/create_many`
//! - PATCH/DELETE `/api/modbus-registers/:id`
//! - POST `/api/modbus-register/settings`, PATCH/DELETE `/api/modbus-register/settings/:name`
//! - POST `/api/modbus-register/devices`, PATCH/DELETE `/api/modbus-register/devices/:id`
//! - POST `/api/modbus-register/product_device_mappings`
//! - DELETE `/api/modbus-register/product_device_mappings/:id`
//!
//! Intentionally unauthenticated Modbus reads (list, get-one, settings get,
//! devices get, mapping get) are not part of this gate and are not asserted here.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::Utc;
use sea_orm::{ActiveModelTrait, EntityTrait, Set};
use t3_webview_api::app_state::{app_state, AppState};
use t3_webview_api::entity::prelude::*;
use t3_webview_api::entity::{
    files, modbus_register_product_device_mapping, modbus_register_settings, user,
};
use t3_webview_api::server::create_app;
use t3_webview_api::utils::run_migrations;
use tower::ServiceExt;

const STORED_TOKEN: &str = "stored-session-marker";
const STORED_NAME: &str = "installed-user";
const SEED_SETTING: &str = "seed-setting";
const SEED_FILE: &str = "seed.txt";
const PROBE_URL: &str = "http://127.0.0.1:9/webview-open-probe";
const PLACEHOLDER_AUTH: &str = "PLACEHOLDER_NOT_A_CREDENTIAL";

#[tokio::test]
async fn shipped_compile_time_secret_cannot_operate_protected_routes() {
    let root = unique_dir();
    let db_path = root.join("webview.db");
    let spa_dir = root.join("spa");
    let opener_log = root.join("opener.log");
    fs::create_dir_all(&spa_dir).unwrap();
    install_opener_shims(root.join("openers"), &opener_log);

    // lazy_static reads these on first use inside the library.
    std::env::set_var(
        "DATABASE_URL",
        format!("sqlite://{}?mode=rwc", db_path.display()),
    );
    std::env::set_var(
        "T3_DEVICE_DATABASE_URL",
        format!("sqlite://{}?mode=rwc", root.join("t3.db").display()),
    );
    std::env::set_var("SPA_DIR", spa_dir.display().to_string());

    run_migrations()
        .await
        .expect("migrations must apply so the routes under test have their tables");

    let state = app_state().await.expect("app state");
    seed(&state, &spa_dir).await;
    let before = snapshot(&state, &spa_dir).await;

    let app = create_app(state.clone())
        .await
        .expect("router that serves the protected routes");

    let mut presented: Vec<Option<String>> = baked_authorization_material()
        .into_iter()
        .map(Some)
        .collect();
    // A guess, and a missing header, must be refused as well. Otherwise a
    // change that deletes the check would still look fine when no baked
    // material remains.
    presented.push(Some(PLACEHOLDER_AUTH.to_string()));
    presented.push(None);

    for authorization in &presented {
        exercise(&app, authorization, &opener_log).await;
    }

    let after = snapshot(&state, &spa_dir).await;
    assert_eq!(
        before, after,
        "protected routes changed stored state for a caller without a per-installation credential"
    );
    let opened = fs::read_to_string(&opener_log).unwrap_or_default();
    assert!(
        !opened.contains(PROBE_URL),
        "login handed the caller-supplied URL to the system opener"
    );
}

fn baked_authorization_material() -> Vec<String> {
    let mut found = Vec::new();
    if let Some(compiled) = option_env!("API_SECRET_KEY") {
        found.push(compiled.to_string());
    }
    // Literals next to the comparison are what a build without API_SECRET_KEY
    // embeds, and what anyone with the source or that binary already has.
    // Read them from the auth module so this test does not copy the value.
    let source = include_str!("../src/auth.rs");
    found.extend(string_literals(source));
    found.sort();
    found.dedup();
    found
}

fn string_literals(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
            if i <= bytes.len() {
                if let Ok(literal) = std::str::from_utf8(&bytes[start..i]) {
                    if !literal.contains('\\') {
                        out.push(literal.to_string());
                    }
                }
            }
        }
        i += 1;
    }
    out
}

async fn exercise(app: &Router, authorization: &Option<String>, opener_log: &Path) {
    let label = match authorization {
        Some(_) => "presented authorization material",
        None => "no Authorization header",
    };

    let user_body = serde_json::json!({
        "id": 1,
        "name": "replaced-user",
        "token": "replaced-session-marker",
        "last_modbus_register_pull": "2099-01-01 00:00:00"
    });
    let register_body = serde_json::json!({
        "register_length": 1,
        "register_name": "attacker-defined-register",
        "register_address": 40001,
        "operation": "read",
        "data_format": "uint16",
        "description": "probe",
        "unit": "C",
        "status": "NEW"
    });
    let setting_body = serde_json::json!({
        "name": "attacker-setting",
        "value": "changed",
        "json_value": null
    });
    let device_body = serde_json::json!({
        "name": "attacker-device",
        "status": "NEW",
        "private": false
    });
    let mapping_body = serde_json::json!({
        "product_id": 99,
        "device_id": 1
    });

    expect_refusal(
        app,
        "GET",
        "/api/user",
        authorization,
        None,
        None,
        label,
    )
    .await;
    expect_refusal(
        app,
        "POST",
        "/api/user",
        authorization,
        Some(&user_body.to_string()),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "DELETE",
        "/api/user",
        authorization,
        None,
        None,
        label,
    )
    .await;
    expect_refusal(
        app,
        "POST",
        "/api/logout",
        authorization,
        None,
        None,
        label,
    )
    .await;
    expect_refusal(
        app,
        "PATCH",
        "/api/user/update_last_modbus_register_pull",
        authorization,
        Some(r#"{"time":"2099-01-01 00:00:00"}"#),
        Some("application/json"),
        label,
    )
    .await;

    let _ = fs::write(opener_log, b"");
    expect_refusal(
        app,
        "POST",
        "/api/login",
        authorization,
        Some(&format!(r#"{{"url":"{PROBE_URL}"}}"#)),
        Some("application/json"),
        label,
    )
    .await;

    expect_refusal(app, "GET", "/api/files", authorization, None, None, label).await;
    expect_refusal(
        app,
        "GET",
        "/api/files/1",
        authorization,
        None,
        None,
        label,
    )
    .await;
    expect_refusal(
        app,
        "DELETE",
        "/api/files/1",
        authorization,
        None,
        None,
        label,
    )
    .await;

    let boundary = "probe-boundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"probe.txt\"\r\nContent-Type: text/plain\r\n\r\nprobe\r\n--{boundary}--\r\n"
    );
    expect_refusal(
        app,
        "POST",
        "/api/file",
        authorization,
        Some(&multipart),
        Some(&format!("multipart/form-data; boundary={boundary}")),
        label,
    )
    .await;

    expect_refusal(
        app,
        "POST",
        "/api/modbus-registers",
        authorization,
        Some(&register_body.to_string()),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "POST",
        "/api/modbus-registers/create_many",
        authorization,
        Some(&format!("[{}]", register_body)),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "PATCH",
        "/api/modbus-registers/1",
        authorization,
        Some(r#"{"register_name":"replaced-register"}"#),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "DELETE",
        "/api/modbus-registers/1",
        authorization,
        None,
        None,
        label,
    )
    .await;
    expect_refusal(
        app,
        "POST",
        "/api/modbus-register/settings",
        authorization,
        Some(&setting_body.to_string()),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "PATCH",
        &format!("/api/modbus-register/settings/{SEED_SETTING}"),
        authorization,
        Some(r#"{"value":"changed"}"#),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "DELETE",
        &format!("/api/modbus-register/settings/{SEED_SETTING}"),
        authorization,
        None,
        None,
        label,
    )
    .await;
    expect_refusal(
        app,
        "POST",
        "/api/modbus-register/devices",
        authorization,
        Some(&device_body.to_string()),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "PATCH",
        "/api/modbus-register/devices/1",
        authorization,
        Some(r#"{"name":"replaced-device"}"#),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "DELETE",
        "/api/modbus-register/devices/1",
        authorization,
        None,
        None,
        label,
    )
    .await;
    expect_refusal(
        app,
        "POST",
        "/api/modbus-register/product_device_mappings",
        authorization,
        Some(&mapping_body.to_string()),
        Some("application/json"),
        label,
    )
    .await;
    expect_refusal(
        app,
        "DELETE",
        "/api/modbus-register/product_device_mappings/990001",
        authorization,
        None,
        None,
        label,
    )
    .await;
}

async fn expect_refusal(
    app: &Router,
    method: &str,
    uri: &str,
    authorization: &Option<String>,
    body: Option<&str>,
    content_type: Option<&str>,
    label: &str,
) {
    let response = send(app, method, uri, authorization, body, content_type).await;
    let status = response.status();
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
        "{method} {uri} ({label}) was not refused (status {status})"
    );
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    authorization: &Option<String>,
    body: Option<&str>,
    content_type: Option<&str>,
) -> axum::response::Response {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        builder = builder.header(axum::http::header::AUTHORIZATION, value);
    }
    if let Some(content_type) = content_type {
        builder = builder.header(axum::http::header::CONTENT_TYPE, content_type);
    }
    let request = builder
        .body(match body {
            Some(body) => Body::from(body.to_string()),
            None => Body::empty(),
        })
        .unwrap();
    app.clone().oneshot(request).await.expect("router response")
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    user_name: Option<String>,
    user_token: Option<String>,
    user_pull: Option<String>,
    register_names: Vec<Option<String>>,
    setting_value: Option<String>,
    device_names: Vec<String>,
    mapping_ids: Vec<i32>,
    upload_files: Vec<String>,
    seed_file_exists: bool,
}

async fn snapshot(state: &AppState, spa_dir: &Path) -> Snapshot {
    let conn = state.conn.lock().await;
    let stored = User::find().one(&*conn).await.unwrap();
    let registers = ModbusRegister::find().all(&*conn).await.unwrap();
    let setting = ModbusRegisterSettings::find_by_id(SEED_SETTING)
        .one(&*conn)
        .await
        .unwrap();
    let devices = ModbusRegisterDevices::find().all(&*conn).await.unwrap();
    let mappings = ModbusRegisterProductDeviceMapping::find()
        .all(&*conn)
        .await
        .unwrap();
    drop(conn);

    let uploads = spa_dir.join("uploads");
    let mut upload_files = Vec::new();
    if uploads.is_dir() {
        for entry in fs::read_dir(&uploads).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                upload_files.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    upload_files.sort();

    let (user_name, user_token, user_pull) = match stored {
        Some(user) => (
            Some(user.name),
            user.token,
            user.last_modbus_register_pull,
        ),
        None => (None, None, None),
    };
    let mut register_names: Vec<_> = registers.into_iter().map(|row| row.register_name).collect();
    register_names.sort();
    let mut device_names: Vec<_> = devices.into_iter().map(|row| row.name).collect();
    device_names.sort();
    let mut mapping_ids: Vec<_> = mappings.into_iter().map(|row| row.product_id).collect();
    mapping_ids.sort();

    Snapshot {
        user_name,
        user_token,
        user_pull,
        register_names,
        setting_value: setting.and_then(|row| row.value),
        device_names,
        mapping_ids,
        upload_files,
        seed_file_exists: spa_dir.join("uploads").join(SEED_FILE).is_file(),
    }
}

async fn seed(state: &AppState, spa_dir: &Path) {
    let conn = state.conn.lock().await;
    user::ActiveModel {
        id: Set(1),
        name: Set(STORED_NAME.to_string()),
        token: Set(Some(STORED_TOKEN.to_string())),
        last_modbus_register_pull: Set(Some("2024-05-15 00:00:00".to_string())),
    }
    .insert(&*conn)
    .await
    .expect("seed user");

    let now = Utc::now();
    let uploads = spa_dir.join("uploads");
    fs::create_dir_all(&uploads).unwrap();
    fs::write(uploads.join(SEED_FILE), b"seed").unwrap();
    files::ActiveModel {
        id: Set(1),
        name: Set(SEED_FILE.to_string()),
        mime_type: Set("text/plain".to_string()),
        path: Set(format!("uploads/{SEED_FILE}")),
        status: Set("NEW".to_string()),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&*conn)
    .await
    .expect("seed file");

    // Devices and register definitions are loaded by migrations. The seeded
    // setting and mapping are extra rows the mutation routes would remove.
    modbus_register_settings::ActiveModel {
        name: Set(SEED_SETTING.to_string()),
        value: Set(Some("keep".to_string())),
        json_value: Set(None),
    }
    .insert(&*conn)
    .await
    .expect("seed setting");

    let device_id = ModbusRegisterDevices::find()
        .one(&*conn)
        .await
        .expect("read devices")
        .map(|device| device.id)
        .unwrap_or(1);
    modbus_register_product_device_mapping::ActiveModel {
        product_id: Set(990001),
        device_id: Set(device_id),
    }
    .insert(&*conn)
    .await
    .expect("seed mapping");
}

fn install_opener_shims(dir: PathBuf, log: &Path) {
    fs::create_dir_all(&dir).unwrap();
    let script = "#!/bin/sh\nprintf '%s\\n' \"$0 $*\" >> \"$OPENER_LOG\"\nexit 0\n";
    // Names `open` 5.3.0 actually execs: unix.rs commands(), plus wslview.
    // The shipped Windows build execs `cmd /c start` instead (windows.rs);
    // this process is Linux, so the shim covers the launchers that function uses here.
    for name in ["xdg-open", "gio", "gnome-open", "kde-open", "wslview"] {
        let path = dir.join(name);
        fs::write(&path, script).unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o755);
        }
        fs::set_permissions(&path, perms).unwrap();
    }
    std::env::set_var("OPENER_LOG", log);
    // Only the shims are visible, so a missed name cannot fall through to a
    // desktop opener. `open::that` looks each launcher up on PATH.
    std::env::set_var("PATH", &dir);
}

fn unique_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("webview-auth-{nanos}"));
    fs::create_dir_all(&path).unwrap();
    path
}
