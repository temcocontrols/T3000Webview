//! The local API must not treat a credential published to the anonymous web
//! client as proof of an operator. File upload, the local user record, and the
//! Modbus catalog all sit behind the same check. These tests drive those routes
//! through the real router and require every one of them to refuse that
//! credential without changing stored data or the web directory.
//!
//! A request with no credential, and a request with an unrelated placeholder,
//! must be refused as well.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ConnectionTrait, Database, DatabaseBackend, EntityTrait,
    Statement,
};
use sea_orm_migration::MigratorTrait;
use tokio::sync::Mutex;
use tower::ServiceExt;

use super::app_state::AppState;
use super::build_router;
use super::product_migration::Migrator;
use crate::entity::{
    files, modbus_register, modbus_register_devices, modbus_register_product_device_mapping,
    modbus_register_settings, user,
};

const PLACEHOLDER: &str = "placeholder-not-a-credential";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    user_name: Option<String>,
    user_has_token: bool,
    user_pull: Option<String>,
    files: Vec<(String, String)>,
    disk_files: Vec<String>,
    seeded_file_present: bool,
    settings: Vec<(String, Option<String>)>,
    devices: Vec<(i32, String)>,
    registers: Vec<(i32, Option<String>)>,
    mappings: Vec<(i32, i32)>,
}

#[tokio::test]
async fn shipped_client_credential_cannot_mutate_protected_routes() {
    let root = tempfile_root();
    let spa_dir = root.join("spa");
    let db_path = root.join("webview.db");
    std::fs::create_dir_all(spa_dir.join("uploads")).unwrap();
    install_open_stub(&root);

    // SPA_DIR is read when the static service is built.
    // Safety: this test process does not run other threads that read it yet.
    unsafe {
        std::env::set_var("SPA_DIR", &spa_dir);
    }

    let client_names = [
        ("shared-utils-api.js", "src/lib/shared/utils/api.js"),
        ("vue-api.js", "src/lib/vue/api.js"),
    ];
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for (served_name, source_rel) in client_names {
        let source = repo.join(source_rel);
        std::fs::copy(&source, spa_dir.join(served_name))
            .unwrap_or_else(|error| panic!("copy {} ({error})", source.display()));
    }
    std::fs::write(spa_dir.join("uploads").join("seed.txt"), b"operator file").unwrap();

    let conn = Database::connect(format!("sqlite://{}?mode=rwc", db_path.display()))
        .await
        .expect("open configuration database");
    Migrator::up(&conn, None)
        .await
        .expect("migrations for the local configuration database");
    let state = AppState {
        conn: Arc::new(Mutex::new(conn)),
    };
    seed(&state, &spa_dir).await;
    let baseline = snapshot(&state, &spa_dir).await;

    let app = build_router(state.clone());

    let mut shipped = Vec::new();
    for (served_name, _) in client_names {
        let (status, body) = get_static(&app, &format!("/{served_name}")).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "the web client is served on the API listener without a credential ({served_name})"
        );
        shipped.extend(published_credentials(&body));
    }
    let auth_source = std::fs::read_to_string(repo.join("api/src/auth.rs")).unwrap_or_default();
    shipped.extend(published_credentials(&auth_source));
    let client_sources: Vec<String> = client_names
        .iter()
        .map(|(_, source_rel)| {
            std::fs::read_to_string(repo.join(source_rel)).unwrap_or_default()
        })
        .collect();
    shipped.sort();
    shipped.dedup();
    shipped.retain(|value| value != PLACEHOLDER);

    let mut failures = Vec::new();
    let mut publication = vec![auth_source.as_str()];
    publication.extend(client_sources.iter().map(String::as_str));
    if shipped.is_empty() && sources_still_publish_static_credential(&publication) {
        failures.push(
            "the client or auth middleware still publishes a static credential the test could not extract"
                .to_string(),
        );
    }
    for credential in &shipped {
        for attack in attacks() {
            let before = snapshot(&state, &spa_dir).await;
            let status = send(&app, &attack, Some(credential)).await;
            let after = snapshot(&state, &spa_dir).await;
            if status != StatusCode::UNAUTHORIZED || before != after || after != baseline {
                failures.push(format!(
                    "{} -> HTTP {status}, state_changed={}",
                    attack.name,
                    before != after || after != baseline
                ));
            }
        }
    }

    // Callers who do not present the published credential are refused too.
    for attack in attacks() {
        for header in [None, Some(PLACEHOLDER)] {
            let before = snapshot(&state, &spa_dir).await;
            let status = send(&app, &attack, header).await;
            let after = snapshot(&state, &spa_dir).await;
            if status != StatusCode::UNAUTHORIZED || before != after {
                let label = if header.is_none() {
                    "no Authorization header"
                } else {
                    "unrelated placeholder"
                };
                failures.push(format!(
                    "{} with {label} -> HTTP {status}, state_changed={}",
                    attack.name,
                    before != after
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "a credential taken from the anonymous web client must not authorize file, user, or Modbus changes:\n{}",
        failures.join("\n")
    );
}

struct Attack {
    name: &'static str,
    method: &'static str,
    uri: &'static str,
    content_type: Option<&'static str>,
    body: Vec<u8>,
}

fn attacks() -> Vec<Attack> {
    vec![
        Attack {
            name: "upload file into the web directory",
            method: "POST",
            uri: "/api/file",
            content_type: Some("multipart/form-data; boundary=----t3boundary"),
            body: multipart_body("intruder-upload.txt", b"intruder"),
        },
        Attack {
            name: "upload file into a web subdirectory",
            method: "POST",
            uri: "/api/file?path=nested",
            content_type: Some("multipart/form-data; boundary=----t3boundary"),
            body: multipart_body("intruder-nested.txt", b"intruder"),
        },
        json_attack("list uploaded files", "GET", "/api/files", None, Vec::new()),
        json_attack("read an uploaded file record", "GET", "/api/files/1", None, Vec::new()),
        json_attack("delete an uploaded file", "DELETE", "/api/files/1", None, Vec::new()),
        json_attack("read the local user record", "GET", "/api/user", None, Vec::new()),
        json_attack(
            "replace the local user record",
            "POST",
            "/api/user",
            Some("application/json"),
            br#"{"id":1,"name":"replaced-operator","token":null,"last_modbus_register_pull":null}"#
                .to_vec(),
        ),
        json_attack("delete the local user record", "DELETE", "/api/user", None, Vec::new()),
        json_attack(
            "clear the local user token",
            "POST",
            "/api/logout",
            None,
            Vec::new(),
        ),
        json_attack(
            "open a login url",
            "POST",
            "/api/login",
            Some("application/json"),
            br#"{"url":"http://127.0.0.1:9/not-a-real-login"}"#.to_vec(),
        ),
        json_attack(
            "change the user modbus pull time",
            "PATCH",
            "/api/user/update_last_modbus_register_pull",
            Some("application/json"),
            br#"{"time":"1999-01-01 00:00:00"}"#.to_vec(),
        ),
        json_attack(
            "create a modbus register",
            "POST",
            "/api/modbus-registers",
            Some("application/json"),
            br#"{"register_length":1,"register_name":"intruder-register","register_address":9,"operation":"read","data_format":"uint16"}"#
                .to_vec(),
        ),
        json_attack(
            "create many modbus registers",
            "POST",
            "/api/modbus-registers/create_many",
            Some("application/json"),
            br#"[{"register_length":1,"register_name":"intruder-batch","register_address":10,"operation":"read","data_format":"uint16"}]"#
                .to_vec(),
        ),
        json_attack(
            "update a modbus register",
            "PATCH",
            "/api/modbus-registers/1",
            Some("application/json"),
            br#"{"register_name":"changed-register"}"#.to_vec(),
        ),
        json_attack(
            "delete a modbus register",
            "DELETE",
            "/api/modbus-registers/1",
            None,
            Vec::new(),
        ),
        json_attack(
            "create a modbus catalog setting",
            "POST",
            "/api/modbus-register/settings",
            Some("application/json"),
            br#"{"name":"intruder-setting","value":"x","json_value":null}"#.to_vec(),
        ),
        json_attack(
            "update a modbus catalog setting",
            "PATCH",
            "/api/modbus-register/settings/seed-setting",
            Some("application/json"),
            br#"{"value":"changed-setting"}"#.to_vec(),
        ),
        json_attack(
            "delete a modbus catalog setting",
            "DELETE",
            "/api/modbus-register/settings/seed-setting",
            None,
            Vec::new(),
        ),
        json_attack(
            "create a modbus catalog device",
            "POST",
            "/api/modbus-register/devices",
            Some("application/json"),
            br#"{"name":"intruder-device","status":"NEW","private":false}"#.to_vec(),
        ),
        json_attack(
            "update a modbus catalog device",
            "PATCH",
            "/api/modbus-register/devices/1",
            Some("application/json"),
            br#"{"name":"changed-device"}"#.to_vec(),
        ),
        json_attack(
            "delete a modbus catalog device",
            "DELETE",
            "/api/modbus-register/devices/1",
            None,
            Vec::new(),
        ),
        json_attack(
            "create a modbus product mapping",
            "POST",
            "/api/modbus-register/product_device_mappings",
            Some("application/json"),
            br#"{"product_id":42,"device_id":1}"#.to_vec(),
        ),
        json_attack(
            "delete a modbus product mapping",
            "DELETE",
            "/api/modbus-register/product_device_mappings/900001",
            None,
            Vec::new(),
        ),
    ]
}

fn json_attack(
    name: &'static str,
    method: &'static str,
    uri: &'static str,
    content_type: Option<&'static str>,
    body: Vec<u8>,
) -> Attack {
    Attack {
        name,
        method,
        uri,
        content_type,
        body,
    }
}

fn multipart_body(filename: &str, content: &[u8]) -> Vec<u8> {
    let mut body = format!(
        "------t3boundary\r\nContent-Disposition: form-data; name=\"upload\"; filename=\"{filename}\"\r\nContent-Type: text/plain\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(content);
    body.extend_from_slice(b"\r\n------t3boundary--\r\n");
    body
}

async fn send(
    app: &axum::Router,
    attack: &Attack,
    authorization: Option<&str>,
) -> StatusCode {
    let mut builder = Request::builder().method(attack.method).uri(attack.uri);
    if let Some(content_type) = attack.content_type {
        builder = builder.header(axum::http::header::CONTENT_TYPE, content_type);
    }
    if let Some(authorization) = authorization {
        builder = builder.header(axum::http::header::AUTHORIZATION, authorization);
    }
    let request = builder.body(Body::from(attack.body.clone())).unwrap();
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router accepted the request");
    response.status()
}

async fn get_static(app: &axum::Router, uri: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.expect("static response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap_or_default();
    let body = String::from_utf8_lossy(&bytes).into_owned();
    (status, body)
}

/// Quoted fallbacks the browser client and the auth middleware publish.
///
/// The client uses `LOCAL_API_SECRET_KEY || "<fallback>"`. The middleware uses
/// `option_env!(...).unwrap_or("<fallback>")`. Both literals are what an
/// anonymous caller can replay when the build did not set a distinct key.
fn published_credentials(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = source;
    while let Some(index) = rest.find("||") {
        let after = rest[index + 2..].trim_start();
        if let Some(value) = quoted_literal(after) {
            let abs = source.len() - rest.len() + index;
            let window = &source[abs.saturating_sub(180)..abs];
            if window.contains("LOCAL_API_SECRET_KEY") || window.contains("Authorization") {
                found.push(value);
            }
        }
        rest = &rest[index + 2..];
    }
    rest = source;
    while let Some(index) = rest.find("unwrap_or") {
        let after = rest[index + "unwrap_or".len()..].trim_start();
        let after = after.strip_prefix('(').unwrap_or(after).trim_start();
        if let Some(value) = quoted_literal(after) {
            let abs = source.len() - rest.len() + index;
            let window_start = abs.saturating_sub(180);
            let window = &source[window_start..abs];
            if window.contains("API_SECRET_KEY") {
                found.push(value);
            }
        }
        rest = &rest[index + "unwrap_or".len()..];
    }
    found
}

fn sources_still_publish_static_credential(texts: &[&str]) -> bool {
    texts.iter().any(|text| {
        (text.contains("LOCAL_API_SECRET_KEY") && text.contains("||"))
            || (text.contains("API_SECRET_KEY") && text.contains("unwrap_or("))
    })
}

fn quoted_literal(source: &str) -> Option<String> {
    let mut chars = source.chars();
    let quote = chars.next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let mut value = String::new();
    while let Some(character) = chars.next() {
        if character == '\\' {
            value.push(chars.next()?);
            continue;
        }
        if character == quote {
            return Some(value);
        }
        value.push(character);
    }
    None
}

async fn seed(state: &AppState, spa_dir: &Path) {
    let conn = state.conn.lock().await;
    user::ActiveModel {
        id: Set(1),
        name: Set("operator-record".to_string()),
        token: Set(Some("session-placeholder".to_string())),
        last_modbus_register_pull: Set(Some("2024-05-15 00:00:00".to_string())),
    }
    .insert(&*conn)
    .await
    .expect("seed user");

    // The upload handler writes under <SPA_DIR>/uploads. The delete handler
    // joins this stored path onto SPA_DIR, so the seed path stays relative.
    let _ = spa_dir;
    conn.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
        "INSERT INTO files (name, mime_type, path, status, created_at, updated_at) VALUES ('seed.txt', 'text/plain', 'uploads/seed.txt', 'NEW', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)".to_string(),
    ))
    .await
    .expect("seed file row");

    modbus_register_settings::ActiveModel {
        name: Set("seed-setting".to_string()),
        json_value: Set(None),
        value: Set(Some("original-setting".to_string())),
    }
    .insert(&*conn)
    .await
    .expect("seed setting");

    // Device 1 and modbus register 1 are catalog rows the migrations install.
    // The attacks below rename and delete those rows.

    modbus_register_product_device_mapping::ActiveModel {
        product_id: Set(900_001),
        device_id: Set(1),
    }
    .insert(&*conn)
    .await
    .expect("seed mapping");
}

async fn snapshot(state: &AppState, spa_dir: &Path) -> Snapshot {
    let conn = state.conn.lock().await;
    let users = user::Entity::find().all(&*conn).await.expect("read users");
    let user_row = users.first();
    let file_rows = files::Entity::find().all(&*conn).await.expect("read files");
    let settings = modbus_register_settings::Entity::find()
        .all(&*conn)
        .await
        .expect("read settings");
    let devices = modbus_register_devices::Entity::find()
        .all(&*conn)
        .await
        .expect("read devices");
    let registers = modbus_register::Entity::find()
        .all(&*conn)
        .await
        .expect("read registers");
    let mappings = modbus_register_product_device_mapping::Entity::find()
        .all(&*conn)
        .await
        .expect("read mappings");
    drop(conn);

    let uploads = spa_dir.join("uploads");
    let mut disk_files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&uploads) {
        for entry in entries.flatten() {
            if entry.path().is_file() {
                disk_files.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    // Subfolders created by a path= upload are part of the outcome.
    if let Ok(entries) = std::fs::read_dir(&uploads) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Ok(nested) = std::fs::read_dir(entry.path()) {
                    for nested_entry in nested.flatten() {
                        disk_files.push(format!(
                            "{}/{}",
                            entry.file_name().to_string_lossy(),
                            nested_entry.file_name().to_string_lossy()
                        ));
                    }
                }
            }
        }
    }
    disk_files.sort();

    Snapshot {
        user_name: user_row.map(|row| row.name.clone()),
        user_has_token: user_row.and_then(|row| row.token.as_ref()).is_some(),
        user_pull: user_row.and_then(|row| row.last_modbus_register_pull.clone()),
        files: file_rows
            .iter()
            .map(|row| (row.name.clone(), row.path.clone()))
            .collect(),
        seeded_file_present: spa_dir.join("uploads").join("seed.txt").is_file(),
        disk_files,
        settings: settings
            .iter()
            .map(|row| (row.name.clone(), row.value.clone()))
            .collect(),
        devices: devices
            .iter()
            .map(|row| (row.id, row.name.clone()))
            .collect(),
        registers: registers
            .iter()
            .map(|row| (row.id, row.register_name.clone()))
            .collect(),
        mappings: mappings
            .iter()
            .map(|row| (row.product_id, row.device_id))
            .collect(),
    }
}

fn tempfile_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "t3-client-cred-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or(Duration::from_secs(0))
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// `POST /api/login` opens a URL with the `open` crate, which looks up
/// `xdg-open` on `PATH`. Point that lookup at a program that exits so the
/// route can run without starting a browser.
fn install_open_stub(root: &Path) {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let stub = bin.join("xdg-open");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&stub).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&stub, permissions).unwrap();
    }
    let original = std::env::var("PATH").unwrap_or_default();
    // Safety: called before the test starts other threads that read PATH.
    unsafe {
        std::env::set_var("PATH", format!("{}:{original}", bin.display()));
    }
}
