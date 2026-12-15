//! Unauthenticated callers must not read or change application configuration.
//!
//! The webview serves these routes from `create_t3_app` (the router bound on
//! every interface). File and user routes reject a request that does not carry
//! the server secret. The configuration routes — graphics, sampling interval,
//! import, export, and delete — must do the same, and a rejected request must
//! not leave a write behind.
//!
//! Run from `api/`:
//!   cargo test --test config_authorization -- --test-threads=1

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, Database, DatabaseBackend, EntityTrait,
    QueryFilter, Set, Statement,
};
use serde_json::{json, Value};
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::entity::{application_config_history, application_settings};
use t3_webview_api::server::create_t3_app;
use t3_webview_api::server_db::ApplicationConfigService;

const GRAPHIC_KEY: &str = "t3.draw";
const DEVICE_KEY: &str = "deviceAppState.panel-serial-1";
const DEVICE_SERIAL: &str = "panel-serial-1";
const LIBRARY_KEY: &str = "t3.library";
const APPLICATION_SUFFIX: &str = "site-layout";
const APPLICATION_KEY: &str = "application/site-layout";
const SYNC_KEY: &str = "ffi.sync_interval_secs";
const REDISCOVER_KEY: &str = "rediscover.interval_secs";
const OPERATOR_GRAPHIC: &str = "operator-floor-plan-marker";
const OPERATOR_DEVICE_GRAPHIC: &str = "operator-device-screen-marker";
const OPERATOR_LIBRARY: &str = "operator-library-marker";
const OPERATOR_APPLICATION: &str = "operator-application-marker";
const ATTACKER_GRAPHIC: &str = "intruder-graphic-payload";
const SYNC_SECS: u64 = 12345;
const REDISCOVER_SECS: u64 = 7200;
/// Not a credential. A request that presents this value is unauthenticated.
const PLACEHOLDER_AUTHORIZATION: &str = "placeholder-not-a-credential";
const UNTRUSTED_ORIGIN: &str = "https://untrusted.example";

static DB_SEQ: AtomicU64 = AtomicU64::new(0);

const CONFIG_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS APPLICATION_CONFIG (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    config_key TEXT NOT NULL,
    config_value TEXT NOT NULL,
    config_type TEXT NOT NULL DEFAULT 'json',
    description TEXT,
    user_id INTEGER,
    device_serial TEXT,
    panel_id INTEGER,
    is_system BOOLEAN NOT NULL DEFAULT 0,
    version TEXT,
    size_bytes INTEGER,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(config_key, user_id, device_serial, panel_id)
)";

const HISTORY_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS APPLICATION_CONFIG_HISTORY (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    config_key TEXT NOT NULL,
    old_value TEXT,
    new_value TEXT NOT NULL,
    changed_by TEXT,
    change_reason TEXT,
    changed_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
)";

struct Harness {
    app: Router,
    db: sea_orm::DatabaseConnection,
    path: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

async fn harness() -> Harness {
    let n = DB_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "t3-config-auth-{}-{}.db",
        std::process::id(),
        n
    ));
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let mut opt = sea_orm::ConnectOptions::new(url);
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = Database::connect(opt)
        .await
        .expect("sqlite config database");
    for sql in [CONFIG_SCHEMA, HISTORY_SCHEMA] {
        db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql.to_string()))
            .await
            .expect("config schema");
    }

    ApplicationConfigService::set_config(
        &db,
        GRAPHIC_KEY.to_string(),
        json!({"screen": OPERATOR_GRAPHIC}),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("seed graphic");
    ApplicationConfigService::set_config(
        &db,
        DEVICE_KEY.to_string(),
        json!({"screen": OPERATOR_DEVICE_GRAPHIC}),
        None,
        Some(DEVICE_SERIAL.to_string()),
        None,
        None,
    )
    .await
    .expect("seed device graphic");
    ApplicationConfigService::set_config(
        &db,
        LIBRARY_KEY.to_string(),
        json!({"screen": OPERATOR_LIBRARY}),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("seed library");
    db.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
        format!(
            "UPDATE APPLICATION_CONFIG SET size_bytes = 200000 WHERE config_key = '{LIBRARY_KEY}'"
        ),
    ))
    .await
    .expect("mark library large");
    ApplicationConfigService::set_config(
        &db,
        APPLICATION_KEY.to_string(),
        json!({"screen": OPERATOR_APPLICATION}),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("seed application config");
    ApplicationConfigService::set_config(
        &db,
        SYNC_KEY.to_string(),
        json!(SYNC_SECS),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("seed sampling interval");
    ApplicationConfigService::set_config(
        &db,
        REDISCOVER_KEY.to_string(),
        json!(REDISCOVER_SECS),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("seed rediscover interval");

    application_config_history::ActiveModel {
        config_key: Set(SYNC_KEY.to_string()),
        old_value: Set(Some("300".to_string())),
        new_value: Set(SYNC_SECS.to_string()),
        changed_by: Set(Some("operator".to_string())),
        change_reason: Set(Some(OPERATOR_GRAPHIC.to_string())),
        changed_at: Set(chrono_via_seed(&db).await),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("seed history");

    let state = T3AppState {
        conn: std::sync::Arc::new(tokio::sync::Mutex::new(db.clone())),
        t3_device_conn: Some(std::sync::Arc::new(tokio::sync::Mutex::new(db.clone()))),
        local_config_conn: Some(std::sync::Arc::new(tokio::sync::Mutex::new(db.clone()))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    let app = create_t3_app(state)
        .await
        .expect("product router");

    Harness { app, db, path }
}

/// History rows need a timestamp. Read one back from the row SQLite just
/// defaulted, so the test does not depend on a chrono version of its own.
async fn chrono_via_seed(db: &sea_orm::DatabaseConnection) -> sea_orm::prelude::DateTime {
    // Insert a throwaway row and read the column type SeaORM expects.
    db.execute(Statement::from_string(
        DatabaseBackend::Sqlite,
        "INSERT INTO APPLICATION_CONFIG_HISTORY (config_key, new_value) VALUES ('__seed_clock__', '0')"
            .to_string(),
    ))
    .await
    .expect("clock row");
    let row = application_config_history::Entity::find()
        .filter(application_config_history::Column::ConfigKey.eq("__seed_clock__"))
        .one(db)
        .await
        .expect("read clock")
        .expect("clock row exists");
    application_config_history::Entity::delete_by_id(row.id)
        .exec(db)
        .await
        .expect("remove clock row");
    row.changed_at
}

async fn snapshot(db: &sea_orm::DatabaseConnection) -> (Vec<String>, Vec<String>) {
    let mut configs = application_settings::Entity::find()
        .all(db)
        .await
        .expect("read config")
        .into_iter()
        .map(|row| {
            format!(
                "{}|{:?}|{:?}|{:?}|{}",
                row.config_key, row.user_id, row.device_serial, row.panel_id, row.config_value
            )
        })
        .collect::<Vec<_>>();
    configs.sort();
    let mut history = application_config_history::Entity::find()
        .all(db)
        .await
        .expect("read history")
        .into_iter()
        .map(|row| {
            format!(
                "{}|{:?}|{}|{:?}",
                row.config_key, row.old_value, row.new_value, row.changed_by
            )
        })
        .collect::<Vec<_>>();
    history.sort();
    (configs, history)
}

fn request(method: &str, path: &str, body: Option<Value>, authorization: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::ORIGIN, UNTRUSTED_ORIGIN);
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    let encoded = body.map(|v| v.to_string()).unwrap_or_default();
    builder.body(Body::from(encoded)).expect("request")
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, String) {
    let response = app.clone().oneshot(req).await.expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .expect("body");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    (status, text)
}

fn assert_rejected(method: &str, path: &str, status: StatusCode, body: &str) {
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
        "{method} {path} from an untrusted origin without the server secret must be rejected; got {status} body {body}"
    );
    assert!(
        !body.contains(OPERATOR_GRAPHIC)
            && !body.contains(OPERATOR_DEVICE_GRAPHIC)
            && !body.contains(OPERATOR_LIBRARY)
            && !body.contains(OPERATOR_APPLICATION)
            && !body.contains(ATTACKER_GRAPHIC),
        "{method} {path} reflected stored configuration: {body}"
    );
}

async fn assert_unchanged(db: &sea_orm::DatabaseConnection, before: &(Vec<String>, Vec<String>)) {
    let after = snapshot(db).await;
    assert_eq!(
        before, &after,
        "rejected configuration request must not write or delete stored settings"
    );
}

#[tokio::test]
async fn unauthenticated_export_does_not_return_stored_configuration() {
    let harness = harness().await;
    let before = snapshot(&harness.db).await;
    let (status, body) = send(
        &harness.app,
        request("POST", "/api/config/export", None, None),
    )
    .await;
    assert_rejected("POST", "/api/config/export", status, &body);
    assert_unchanged(&harness.db, &before).await;
}

#[tokio::test]
async fn unauthenticated_post_does_not_replace_stored_graphics() {
    let harness = harness().await;
    let before = snapshot(&harness.db).await;
    let (status, body) = send(
        &harness.app,
        request(
            "POST",
            "/api/config",
            Some(json!({
                "key": GRAPHIC_KEY,
                "value": json!({"screen": ATTACKER_GRAPHIC}).to_string(),
            })),
            None,
        ),
    )
    .await;
    assert_rejected("POST", "/api/config", status, &body);
    assert_unchanged(&harness.db, &before).await;
}

#[tokio::test]
async fn unauthenticated_import_does_not_replace_stored_graphics() {
    let harness = harness().await;
    let before = snapshot(&harness.db).await;
    let mut graphic = application_settings::Entity::find()
        .filter(application_settings::Column::ConfigKey.eq(GRAPHIC_KEY))
        .one(&harness.db)
        .await
        .expect("read seed")
        .expect("seed graphic");
    graphic.config_value = json!({"screen": ATTACKER_GRAPHIC}).to_string();
    let (status, body) = send(
        &harness.app,
        request(
            "POST",
            "/api/config/import",
            Some(json!({
                "configs": [graphic],
                "overwrite": true,
            })),
            None,
        ),
    )
    .await;
    assert_rejected("POST", "/api/config/import", status, &body);
    assert_unchanged(&harness.db, &before).await;
}

#[tokio::test]
async fn unauthenticated_bulk_delete_does_not_remove_stored_keys() {
    let harness = harness().await;
    let before = snapshot(&harness.db).await;
    let (status, body) = send(
        &harness.app,
        request(
            "DELETE",
            "/api/config/bulk",
            Some(json!([GRAPHIC_KEY, DEVICE_KEY, SYNC_KEY, APPLICATION_KEY])),
            None,
        ),
    )
    .await;
    assert_rejected("DELETE", "/api/config/bulk", status, &body);
    assert_unchanged(&harness.db, &before).await;
}

#[tokio::test]
async fn placeholder_authorization_does_not_grant_config_access() {
    let harness = harness().await;
    let before = snapshot(&harness.db).await;
    let (status, body) = send(
        &harness.app,
        request(
            "POST",
            "/api/config/export",
            None,
            Some(PLACEHOLDER_AUTHORIZATION),
        ),
    )
    .await;
    assert_rejected("POST", "/api/config/export", status, &body);
    let (status, body) = send(
        &harness.app,
        request(
            "POST",
            "/api/config",
            Some(json!({
                "key": GRAPHIC_KEY,
                "value": json!({"screen": ATTACKER_GRAPHIC}).to_string(),
            })),
            Some(PLACEHOLDER_AUTHORIZATION),
        ),
    )
    .await;
    assert_rejected("POST", "/api/config", status, &body);
    assert_unchanged(&harness.db, &before).await;
}

/// Every other configuration route shares the same missing check.
#[tokio::test]
async fn unauthenticated_callers_cannot_use_the_remaining_config_routes() {
    let harness = harness().await;
    let before = snapshot(&harness.db).await;
    let attacker = json!({"screen": ATTACKER_GRAPHIC}).to_string();
    let calls: Vec<(&str, String, Option<Value>)> = vec![
        ("GET", format!("/api/config/{GRAPHIC_KEY}"), None),
        ("DELETE", format!("/api/config/{GRAPHIC_KEY}"), None),
        ("GET", "/api/config/prefix/t3".to_string(), None),
        (
            "GET",
            format!("/api/config/device/{DEVICE_SERIAL}"),
            None,
        ),
        ("GET", "/api/config/stats".to_string(), None),
        ("GET", "/api/config/large".to_string(), None),
        (
            "POST",
            "/api/config/bulk".to_string(),
            Some(json!([{
                "key": GRAPHIC_KEY,
                "value": attacker.clone(),
            }])),
        ),
        (
            "POST",
            "/api/config/migrate-localstorage".to_string(),
            Some(json!({
                "localSettings.intruder": attacker.clone(),
                GRAPHIC_KEY: attacker,
            })),
        ),
        (
            "GET",
            format!("/api/config/application/{APPLICATION_SUFFIX}"),
            None,
        ),
        (
            "PUT",
            format!("/api/config/application/{APPLICATION_SUFFIX}"),
            Some(json!({
                "config_value": attacker,
            })),
        ),
        ("GET", "/api/config/ffi-sync-interval".to_string(), None),
        (
            "PUT",
            "/api/config/ffi-sync-interval".to_string(),
            Some(json!({
                "interval_secs": 120,
            })),
        ),
        ("GET", "/api/config/rediscover-interval".to_string(), None),
        (
            "PUT",
            "/api/config/rediscover-interval".to_string(),
            Some(json!({
                "interval_secs": 10800,
            })),
        ),
        ("GET", "/api/config/history".to_string(), None),
    ];

    let mut failures = Vec::new();
    for (method, path, body) in calls {
        let (status, response) = send(&harness.app, request(method, &path, body, None)).await;
        let rejected = status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN;
        let leaked = response.contains(OPERATOR_GRAPHIC)
            || response.contains(OPERATOR_DEVICE_GRAPHIC)
            || response.contains(OPERATOR_LIBRARY)
            || response.contains(OPERATOR_APPLICATION)
            || response.contains(ATTACKER_GRAPHIC);
        let after = snapshot(&harness.db).await;
        let mutated = before != after;
        if !rejected || leaked || mutated {
            failures.push(format!(
                "{method} {path}: status {status}, leaked {leaked}, mutated {mutated}, body {response}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "unauthenticated configuration routes must reject the call and leave stored settings unchanged:\n{}",
        failures.join("\n")
    );
}
