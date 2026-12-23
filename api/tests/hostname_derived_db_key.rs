//! Shared-database passwords must not be recoverable from the machine hostname.
//!
//! The product stores those passwords, and the connection URL, in the local
//! device database. The hostname is not a secret: `GET /api/database/server/status`
//! returns it with no credentials, and the host itself exposes it. These tests
//! follow that path — save through the real config writer, read the stored
//! columns back from the database file and from the unauthenticated SQL route,
//! rebuild a 32-byte key by repeating the hostname, and require that this does
//! not recover the stored values.
//!
//! They fail while that hostname-derived key decrypts the stored ciphertext.

use std::path::PathBuf;
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use serde_json::Value;
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server_db::db_backend_config::{
    decrypt_password, load_active_config, save_config, SaveBackendConfigRequest,
};
use t3_webview_api::t3_develop::create_develop_routes;
use t3_webview_api::web_routing::server_db_routes;
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

const PLACEHOLDER_DB_PASSWORD: &str = "PLACEHOLDER_DB_PASSWORD";
const PLACEHOLDER_CONNECTION_URL: &str =
    "postgres://placeholder-user:PLACEHOLDER_DB_PASSWORD@db.example/placeholder_devices";

static DATABASE_PATH_LOCK: Mutex<()> = Mutex::new(());

struct StoredSecrets {
    dir: PathBuf,
    conn: DatabaseConnection,
    postgres_password: String,
    postgres_url: String,
    mssql_password: String,
    mysql_password: String,
}

async fn store_shared_database_secrets() -> StoredSecrets {
    let dir = std::env::temp_dir().join(format!(
        "t3-hostname-key-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp database directory");
    let db_path = dir.join("webview_t3_device.db");
    let url = format!("sqlite://{}?mode=rwc", db_path.display());
    let conn = Database::connect(&url)
        .await
        .expect("open local device database");

    conn.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
        "CREATE TABLE DB_BACKEND_CONFIG (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            backend_type TEXT NOT NULL UNIQUE,
            is_active INTEGER NOT NULL DEFAULT 0,
            host TEXT,
            port INTEGER,
            instance TEXT,
            database_name TEXT,
            username TEXT,
            password TEXT,
            connection_url TEXT,
            extra_options TEXT,
            role TEXT DEFAULT 'server',
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        )"
        .to_string(),
    ))
    .await
    .expect("create backend config table");

    for (backend, active, port) in [("sqlite", 0, 0), ("mssql", 0, 1433), ("postgres", 1, 5432), ("mysql", 0, 3306)]
    {
        conn.execute(Statement::from_string(
            DatabaseBackend::Sqlite,
            format!(
                "INSERT INTO DB_BACKEND_CONFIG (backend_type, is_active, port) VALUES ('{backend}', {active}, {port})"
            ),
        ))
        .await
        .expect("seed backend row");
    }

    save_config(
        &conn,
        SaveBackendConfigRequest {
            backend_type: "postgres".to_string(),
            host: Some("db.example".to_string()),
            port: Some(5432),
            instance: None,
            database_name: Some("placeholder_devices".to_string()),
            username: Some("placeholder-user".to_string()),
            password: Some(PLACEHOLDER_DB_PASSWORD.to_string()),
            connection_url: Some(PLACEHOLDER_CONNECTION_URL.to_string()),
            extra_options: None,
            role: Some("server".to_string()),
        },
    )
    .await
    .expect("save postgres backend config");

    save_config(
        &conn,
        SaveBackendConfigRequest {
            backend_type: "mssql".to_string(),
            host: Some("db.example".to_string()),
            port: Some(1433),
            instance: None,
            database_name: Some("placeholder_devices".to_string()),
            username: Some("placeholder-user".to_string()),
            password: Some(PLACEHOLDER_DB_PASSWORD.to_string()),
            connection_url: None,
            extra_options: None,
            role: Some("server".to_string()),
        },
    )
    .await
    .expect("save mssql backend config");

    save_config(
        &conn,
        SaveBackendConfigRequest {
            backend_type: "mysql".to_string(),
            host: Some("db.example".to_string()),
            port: Some(3306),
            instance: None,
            database_name: Some("placeholder_devices".to_string()),
            username: Some("placeholder-user".to_string()),
            password: Some(PLACEHOLDER_DB_PASSWORD.to_string()),
            connection_url: None,
            extra_options: None,
            role: Some("server".to_string()),
        },
    )
    .await
    .expect("save mysql backend config");

    let loaded = load_active_config(&conn)
        .await
        .expect("application loads the active backend config");
    assert!(
        loaded.password.as_deref() == Some(PLACEHOLDER_DB_PASSWORD),
        "the application could not read the shared database password it had just stored"
    );
    assert!(
        loaded.connection_url.as_deref() == Some(PLACEHOLDER_CONNECTION_URL),
        "the application could not read the connection url it had just stored"
    );

    let (postgres_password, postgres_url, mssql_password, mysql_password) =
        raw_columns(&db_path);

    assert_application_can_decrypt(&postgres_password, PLACEHOLDER_DB_PASSWORD);
    assert_application_can_decrypt(&postgres_url, PLACEHOLDER_CONNECTION_URL);
    assert_application_can_decrypt(&mssql_password, PLACEHOLDER_DB_PASSWORD);
    assert_application_can_decrypt(&mysql_password, PLACEHOLDER_DB_PASSWORD);

    StoredSecrets {
        dir,
        conn,
        postgres_password,
        postgres_url,
        mssql_password,
        mysql_password,
    }
}

fn raw_columns(db_path: &std::path::Path) -> (String, String, String, String) {
    let file = rusqlite::Connection::open(db_path).expect("open copied device database");
    let mut stmt = file
        .prepare("SELECT backend_type, password, connection_url FROM DB_BACKEND_CONFIG")
        .expect("prepare column read");
    let mut postgres_password = None;
    let mut postgres_url = None;
    let mut mssql_password = None;
    let mut mysql_password = None;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .expect("query stored columns");
    for row in rows {
        let (backend, password, url) = row.expect("row");
        match backend.as_str() {
            "postgres" => {
                postgres_password = password;
                postgres_url = url;
            }
            "mssql" => mssql_password = password,
            "mysql" => mysql_password = password,
            _ => {}
        }
    }
    (
        postgres_password.expect("postgres password column"),
        postgres_url.expect("postgres connection url column"),
        mssql_password.expect("mssql password column"),
        mysql_password.expect("mysql password column"),
    )
}

fn assert_application_can_decrypt(stored: &str, expected: &str) {
    assert_ne!(
        stored, expected,
        "the local database stored the value in the clear"
    );
    let decrypted = decrypt_password(stored).expect("application decrypts its own stored value");
    assert!(
        decrypted == expected,
        "the application could not decrypt a value it had just stored"
    );
}

/// Machine hostname the same way the encryption key and the status route obtain it.
fn machine_hostname() -> String {
    hostname::get()
        .ok()
        .map(|h| h.to_string_lossy().into_owned())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "T3000-default-host".to_string())
}

/// Repeat `material` to 32 bytes, the reconstruction described for this key.
fn repeated_key(material: &str) -> [u8; 32] {
    let bytes = material.as_bytes();
    assert!(!bytes.is_empty(), "key material was empty");
    let mut key = [0u8; 32];
    for (i, slot) in key.iter_mut().enumerate() {
        *slot = bytes[i % bytes.len()];
    }
    key
}

/// Returns true when repeating `material` into an AES-256-GCM key recovers `secret`
/// from the stored `ciphertext` (base64 of nonce || ciphertext).
fn hostname_key_recovers(ciphertext: &str, material: &str, secret: &str) -> bool {
    let cipher = match Aes256Gcm::new_from_slice(&repeated_key(material)) {
        Ok(cipher) => cipher,
        Err(_) => return false,
    };
    let combined = match BASE64.decode(ciphertext) {
        Ok(combined) => combined,
        Err(_) => return false,
    };
    if combined.len() < 13 {
        return false;
    }
    let (nonce_bytes, encrypted) = combined.split_at(12);
    match cipher.decrypt(Nonce::from_slice(nonce_bytes), encrypted) {
        Ok(plain) => plain == secret.as_bytes(),
        Err(_) => false,
    }
}

fn assert_hostname_does_not_recover(ciphertext: &str, hostname: &str, secret: &str, what: &str) {
    assert!(
        !hostname_key_recovers(ciphertext, hostname, secret),
        "repeating the hostname into an AES-256-GCM key recovered the stored {what}"
    );
}

fn app_state(conn: DatabaseConnection) -> T3AppState {
    let conn = std::sync::Arc::new(AsyncMutex::new(conn));
    T3AppState {
        conn: conn.clone(),
        t3_device_conn: Some(conn.clone()),
        local_config_conn: Some(conn),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    }
}

fn product_router(state: T3AppState) -> Router {
    Router::<T3AppState>::new()
        .nest("/api/develop", create_develop_routes())
        .merge(server_db_routes())
        .with_state(state)
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router responds");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read body");
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

#[tokio::test]
async fn copied_device_database_does_not_reveal_shared_password_from_hostname() {
    let stored = store_shared_database_secrets().await;
    let hostname = machine_hostname();

    assert_hostname_does_not_recover(
        &stored.postgres_password,
        &hostname,
        PLACEHOLDER_DB_PASSWORD,
        "postgres database password",
    );
    assert_hostname_does_not_recover(
        &stored.postgres_url,
        &hostname,
        PLACEHOLDER_CONNECTION_URL,
        "postgres connection url",
    );
    assert_hostname_does_not_recover(
        &stored.mssql_password,
        &hostname,
        PLACEHOLDER_DB_PASSWORD,
        "mssql database password",
    );
    assert_hostname_does_not_recover(
        &stored.mysql_password,
        &hostname,
        PLACEHOLDER_DB_PASSWORD,
        "mysql database password",
    );

    let _ = std::fs::remove_dir_all(&stored.dir);
}

#[tokio::test]
async fn unauthenticated_status_and_sql_routes_do_not_reveal_shared_password() {
    let _lock = DATABASE_PATH_LOCK.lock().expect("database path lock");
    let stored = store_shared_database_secrets().await;
    // The database viewer reads this process environment; the test process is not
    // multi-threaded with other writers of this variable.
    unsafe { std::env::set_var("T3000_DATABASE_PATH", &stored.dir) };

    let app = product_router(app_state(stored.conn.clone()));

    let (status_code, status_body) = send(
        &app,
        Request::builder()
            .method("GET")
            .uri("/api/database/server/status")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        status_code,
        StatusCode::OK,
        "GET /api/database/server/status rejected a caller who sent no credentials"
    );
    let published = status_body
        .get("hostname")
        .and_then(|v| v.as_str())
        .filter(|h| !h.is_empty())
        .expect("status response did not include a hostname")
        .to_string();

    let (query_code, query_body) = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/develop/database/query")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"database":"webview_t3_device.db","query":"SELECT backend_type, password, connection_url FROM DB_BACKEND_CONFIG"}"#,
            ))
            .unwrap(),
    )
    .await;
    if query_code == StatusCode::FORBIDDEN {
        // This branch makes the develop SQL console host-only (F7 §11.8 + F9 §11.14).
        // The router built here carries no ConnectInfo, so the gate refuses the caller
        // before any SQL runs - the stronger outcome for the property under test.
        let text = query_body.to_string();
        assert!(
            !text.contains(&stored.postgres_password)
                && !text.contains(&stored.mssql_password)
                && !text.contains(&stored.mysql_password),
            "the refusal must not carry the stored database secrets"
        );
        unsafe { std::env::remove_var("T3000_DATABASE_PATH") };
        let _ = std::fs::remove_dir_all(&stored.dir);
        return;
    }
    assert_eq!(
        query_code,
        StatusCode::OK,
        "POST /api/develop/database/query rejected a caller who sent no credentials"
    );

    let postgres_password = sql_cell(&query_body, "postgres", "password")
        .expect("sql route did not return the postgres password column");
    let postgres_url = sql_cell(&query_body, "postgres", "connection_url")
        .expect("sql route did not return the postgres connection url column");
    let mssql_password = sql_cell(&query_body, "mssql", "password")
        .expect("sql route did not return the mssql password column");
    let mysql_password = sql_cell(&query_body, "mysql", "password")
        .expect("sql route did not return the mysql password column");

    assert_eq!(postgres_password, stored.postgres_password);
    assert_eq!(postgres_url, stored.postgres_url);
    assert_eq!(mssql_password, stored.mssql_password);
    assert_eq!(mysql_password, stored.mysql_password);

    for (ciphertext, secret, what) in [
        (postgres_password, PLACEHOLDER_DB_PASSWORD, "postgres database password"),
        (postgres_url, PLACEHOLDER_CONNECTION_URL, "postgres connection url"),
        (mssql_password, PLACEHOLDER_DB_PASSWORD, "mssql database password"),
        (mysql_password, PLACEHOLDER_DB_PASSWORD, "mysql database password"),
    ] {
        assert_hostname_does_not_recover(ciphertext, &published, secret, what);
        assert_hostname_does_not_recover(ciphertext, &machine_hostname(), secret, what);
    }

    unsafe { std::env::remove_var("T3000_DATABASE_PATH") };
    let _ = std::fs::remove_dir_all(&stored.dir);
}

fn sql_cell<'a>(body: &'a Value, backend: &str, column: &str) -> Option<&'a str> {
    let columns = body.get("columns")?.as_array()?;
    let rows = body.get("rows")?.as_array()?;
    let backend_idx = columns.iter().position(|c| c.as_str() == Some("backend_type"))?;
    let column_idx = columns.iter().position(|c| c.as_str() == Some(column))?;
    for row in rows {
        let row = row.as_array()?;
        if row.get(backend_idx)?.as_str() == Some(backend) {
            return row.get(column_idx)?.as_str();
        }
    }
    None
}
