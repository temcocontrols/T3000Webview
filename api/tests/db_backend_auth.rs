//! Unauthenticated callers must not retarget the shared device database.
//!
//! The product mounts these handlers on the same router `create_t3_app` serves
//! (`/api/database/backend/*`). A caller who is not an administrator must not
//! change the backend row the next start loads, rewrite `setting.ini`
//! `[ServerDatabase]`, open a connection to a database named in the request or
//! in the saved config, or read that configuration back.
//!
//! `GET /api/database/backend/scan` is the same unauthenticated router and is
//! not called here. That handler sweeps every local subnet, and these tests
//! must not probe other hosts.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::{ConnectionTrait, DatabaseBackend, EntityTrait, Statement};
use tokio::io::AsyncWriteExt;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::entity::db_backend_config::Entity as BackendConfigEntity;
use t3_webview_api::ini_config::{find_setting_ini_path, read_server_db_config};
use t3_webview_api::server::create_t3_app;
use t3_webview_api::server_db::db_backend_config::{load_active_config, BackendType};

const LEGIT_HOST: &str = "192.0.2.20";
const LEGIT_DB: &str = "site_device_store";
const LEGIT_USER: &str = "site_owner";
const ATTACK_HOST: &str = "192.0.2.55";
const ATTACK_DB: &str = "redirected_device_store";
const CLIENT_INI: &str = "\
[Network]
ip=192.0.2.10

[ServerDatabase]
enabled=0
role=client

[Other]
keep=yes
";
const SERVER_INI: &str = "\
[Network]
ip=192.0.2.10

[ServerDatabase]
enabled=1
role=server

[Other]
keep=yes
";

static INI_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct IniGuard {
    path: PathBuf,
    original: Option<Vec<u8>>,
}

impl Drop for IniGuard {
    fn drop(&mut self) {
        match &self.original {
            Some(bytes) => {
                let _ = std::fs::write(&self.path, bytes);
            }
            None => {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
}

struct Fixture {
    app: Router,
    local: Arc<Mutex<sea_orm::DatabaseConnection>>,
}

async fn fixture(postgres_host: &str, postgres_port: i32) -> Fixture {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory config database");

    db.execute_unprepared(
        "CREATE TABLE DB_BACKEND_CONFIG (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            backend_type    TEXT    NOT NULL UNIQUE,
            is_active       INTEGER NOT NULL DEFAULT 0,
            host            TEXT,
            port            INTEGER,
            instance        TEXT,
            database_name   TEXT,
            username        TEXT,
            password        TEXT,
            connection_url  TEXT,
            extra_options   TEXT,
            role            TEXT    DEFAULT 'server',
            updated_at      TEXT
        )",
    )
    .await
    .expect("create backend table");

    db.execute_unprepared(
        "CREATE TABLE APPLICATION_CONFIG (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            config_key      TEXT NOT NULL,
            config_value    TEXT NOT NULL,
            config_type     TEXT NOT NULL DEFAULT 'string',
            description     TEXT,
            user_id         INTEGER,
            device_serial   TEXT,
            panel_id        INTEGER,
            is_system       INTEGER NOT NULL DEFAULT 0,
            version         TEXT,
            size_bytes      INTEGER,
            created_at      TEXT NOT NULL DEFAULT '',
            updated_at      TEXT NOT NULL DEFAULT ''
        )",
    )
    .await
    .expect("create application config table");

    let seed = format!(
        "INSERT INTO DB_BACKEND_CONFIG (backend_type, is_active, connection_url)
         VALUES ('sqlite', 1, 'sqlite://Database/webview_t3_device.db');
         INSERT INTO DB_BACKEND_CONFIG (backend_type, is_active, port)
         VALUES ('mssql', 0, 1433);
         INSERT INTO DB_BACKEND_CONFIG
            (backend_type, is_active, host, port, database_name, username)
         VALUES ('postgres', 0, '{host}', {port}, '{db_name}', '{user}');
         INSERT INTO DB_BACKEND_CONFIG (backend_type, is_active, port)
         VALUES ('mysql', 0, 3306);",
        host = postgres_host,
        port = postgres_port,
        db_name = LEGIT_DB,
        user = LEGIT_USER,
    );
    db.execute_unprepared(&seed)
        .await
        .expect("seed backends");

    let local = Arc::new(Mutex::new(db));
    let state = T3AppState {
        conn: local.clone(),
        t3_device_conn: Some(local.clone()),
        local_config_conn: Some(local.clone()),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "client".to_string(),
        server_db_connected: false,
    };
    let app = create_t3_app(state)
        .await
        .expect("production router must build");
    Fixture { app, local }
}

fn credentials() -> [Option<&'static str>; 2] {
    [None, Some("placeholder-not-an-administrator")]
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    authorization: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    if let Some(authorization) = authorization {
        builder = builder.header(header::AUTHORIZATION, authorization);
    }
    let request = builder
        .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
        .expect("request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, parsed)
}

fn assert_refused(status: StatusCode, body: &Value, what: &str) {
    assert!(
        !status.is_success(),
        "{what} was accepted ({status}); body={body}"
    );
    assert_ne!(
        body.get("success").and_then(|v| v.as_bool()),
        Some(true),
        "{what} reported success; body={body}"
    );
}

async fn assert_startup_target_unchanged(local: &Arc<Mutex<sea_orm::DatabaseConnection>>) {
    let db = local.lock().await;
    let active = load_active_config(&db)
        .await
        .expect("startup loads the active backend");
    assert_eq!(
        active.backend_type,
        BackendType::Sqlite,
        "next start would use a non-sqlite backend"
    );
    assert_ne!(active.host.as_deref(), Some(ATTACK_HOST));
    assert_ne!(active.database_name.as_deref(), Some(ATTACK_DB));

    let rows = BackendConfigEntity::find()
        .all(&*db)
        .await
        .expect("read backend rows");
    let postgres = rows
        .iter()
        .find(|row| row.backend_type == "postgres")
        .expect("postgres row");
    assert_eq!(postgres.is_active, 0);
    assert_eq!(postgres.host.as_deref(), Some(LEGIT_HOST));
    assert_eq!(postgres.database_name.as_deref(), Some(LEGIT_DB));
    assert_eq!(postgres.username.as_deref(), Some(LEGIT_USER));
    assert!(
        postgres
            .connection_url
            .as_ref()
            .map(|url| url.is_empty())
            .unwrap_or(true),
        "postgres connection url was replaced"
    );
    for row in &rows {
        assert_ne!(row.host.as_deref(), Some(ATTACK_HOST));
        assert_ne!(row.database_name.as_deref(), Some(ATTACK_DB));
        let url = row.connection_url.clone().unwrap_or_default();
        assert!(
            !url.contains(ATTACK_HOST) && !url.contains(ATTACK_DB),
            "stored connection url points at the caller-supplied database"
        );
    }

    let mirror = db
        .query_one(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT COUNT(*) AS cnt FROM APPLICATION_CONFIG WHERE config_key LIKE 'server_db.%'"
                .to_string(),
        ))
        .await
        .expect("mirror query");
    let count = mirror
        .as_ref()
        .and_then(|row| {
            row.try_get_by_index::<i64>(0)
                .ok()
                .or_else(|| row.try_get_by_index::<i32>(0).ok().map(|n| n as i64))
        })
        .unwrap_or(0);
    assert_eq!(count, 0, "server role was mirrored into application config");
}

async fn bind_probe() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind local probe");
    let addr = listener.local_addr().expect("probe address");
    let hits = Arc::new(AtomicUsize::new(0));
    let recorded = hits.clone();
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((mut socket, _)) => {
                    recorded.fetch_add(1, Ordering::SeqCst);
                    let _ = socket.shutdown().await;
                }
                Err(_) => break,
            }
        }
    });
    (addr, hits)
}

fn prepare_ini(contents: &str) -> (PathBuf, IniGuard) {
    let initial = find_setting_ini_path();
    let original = if initial.exists() {
        Some(std::fs::read(&initial).expect("read existing setting.ini"))
    } else {
        None
    };
    let path = if initial.exists() {
        initial
    } else {
        std::env::current_dir()
            .expect("cwd")
            .join("setting.ini")
    };
    std::fs::write(&path, contents).expect("write ini fixture");
    let seen = find_setting_ini_path();
    assert_eq!(
        seen,
        path,
        "handler would edit a different setting.ini than the fixture"
    );
    (
        path.clone(),
        IniGuard {
            path,
            original,
        },
    )
}

fn assert_ini_unchanged(path: &Path, expected: &str) {
    let on_disk = std::fs::read(path).expect("read setting.ini");
    assert_eq!(
        on_disk,
        expected.as_bytes(),
        "setting.ini was rewritten"
    );
    let loaded = read_server_db_config(path);
    let expect_enabled = expected.contains("enabled=1");
    let expect_role = if expected.contains("role=server") {
        "server"
    } else {
        "client"
    };
    assert_eq!(loaded.enabled, expect_enabled);
    assert_eq!(loaded.role, expect_role);
}

#[tokio::test]
async fn unauthenticated_backend_config_post_does_not_retarget_shared_database() {
    let fixture = fixture(LEGIT_HOST, 5432).await;
    let attack = json!({
        "backend_type": "postgres",
        "host": ATTACK_HOST,
        "port": 5432,
        "database_name": ATTACK_DB,
        "username": "placeholder",
        "password": "placeholder-not-a-secret",
        "connection_url": format!("postgres://placeholder@{ATTACK_HOST}:5432/{ATTACK_DB}"),
        "role": "server"
    });

    for authorization in credentials() {
        let (status, body) = call(
            &fixture.app,
            "POST",
            "/api/database/backend/config",
            Some(attack.clone()),
            authorization,
        )
        .await;
        assert_refused(status, &body, "POST /api/database/backend/config");
        assert_startup_target_unchanged(&fixture.local).await;
    }
}

#[tokio::test]
async fn unauthenticated_ini_post_does_not_change_server_role() {
    let _ini = INI_LOCK.lock().await;
    let fixture = fixture(LEGIT_HOST, 5432).await;
    let (path, _guard) = prepare_ini(CLIENT_INI);

    for authorization in credentials() {
        let (status, body) = call(
            &fixture.app,
            "POST",
            "/api/database/backend/ini",
            Some(json!({ "enabled": true, "role": "server" })),
            authorization,
        )
        .await;
        assert_refused(status, &body, "POST /api/database/backend/ini enable server");
        assert_ini_unchanged(&path, CLIENT_INI);
        assert_startup_target_unchanged(&fixture.local).await;
    }

    std::fs::write(&path, SERVER_INI).expect("rewrite fixture");
    for authorization in credentials() {
        let (status, body) = call(
            &fixture.app,
            "POST",
            "/api/database/backend/ini",
            Some(json!({ "enabled": false, "role": "client" })),
            authorization,
        )
        .await;
        assert_refused(status, &body, "POST /api/database/backend/ini disable client");
        assert_ini_unchanged(&path, SERVER_INI);
    }
}

#[tokio::test]
async fn unauthenticated_connection_test_does_not_open_supplied_database() {
    let (addr, hits) = bind_probe().await;
    let fixture = fixture(LEGIT_HOST, 5432).await;
    let attack = json!({
        "backend_type": "postgres",
        "host": "127.0.0.1",
        "port": addr.port(),
        "database_name": ATTACK_DB,
        "username": "placeholder",
        "password": "placeholder-not-a-secret"
    });

    for authorization in credentials() {
        let (status, body) = call(
            &fixture.app,
            "POST",
            "/api/database/backend/test",
            Some(attack.clone()),
            authorization,
        )
        .await;
        assert_refused(status, &body, "POST /api/database/backend/test");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "connection test opened the caller-supplied database before refusing"
        );
        assert_startup_target_unchanged(&fixture.local).await;
    }

    let (status, body) = call(
        &fixture.app,
        "POST",
        "/api/database/backend/test",
        Some(json!({ "backend_type": "sqlite" })),
        None,
    )
    .await;
    assert_refused(status, &body, "POST /api/database/backend/test sqlite");
}

#[tokio::test]
async fn unauthenticated_init_schema_does_not_open_saved_database() {
    let (addr, hits) = bind_probe().await;
    let fixture = fixture("127.0.0.1", addr.port() as i32).await;

    for authorization in credentials() {
        let (status, body) = call(
            &fixture.app,
            "POST",
            "/api/database/backend/init-schema",
            Some(json!({ "backend_type": "postgres" })),
            authorization,
        )
        .await;
        assert_refused(status, &body, "POST /api/database/backend/init-schema");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "schema init opened the saved database before refusing"
        );
    }

    let db = fixture.local.lock().await;
    let rows = BackendConfigEntity::find()
        .all(&*db)
        .await
        .expect("rows");
    let postgres = rows
        .iter()
        .find(|row| row.backend_type == "postgres")
        .expect("postgres row");
    assert_eq!(postgres.is_active, 0);
    assert_eq!(postgres.host.as_deref(), Some("127.0.0.1"));
    let active = load_active_config(&db).await.expect("active");
    assert_eq!(active.backend_type, BackendType::Sqlite);
}

#[tokio::test]
async fn unauthenticated_reads_do_not_disclose_shared_database_target() {
    let _ini = INI_LOCK.lock().await;
    let fixture = fixture(LEGIT_HOST, 5432).await;
    let (path, _guard) = prepare_ini(CLIENT_INI);

    for uri in [
        "/api/database/backend/config",
        "/api/database/backend/status",
        "/api/database/backend/ini",
    ] {
        for authorization in credentials() {
            let (status, body) = call(&fixture.app, "GET", uri, None, authorization).await;
            assert_refused(status, &body, uri);
            let rendered = body.to_string();
            assert!(
                !rendered.contains(LEGIT_HOST)
                    && !rendered.contains(LEGIT_DB)
                    && !rendered.contains(LEGIT_USER),
                "{uri} disclosed the stored database target"
            );
        }
    }

    assert_ini_unchanged(&path, CLIENT_INI);
    assert_startup_target_unchanged(&fixture.local).await;
}
