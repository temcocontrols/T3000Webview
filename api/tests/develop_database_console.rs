//! Security properties for the developer database console.
//!
//! An unauthenticated caller of the HTTP API must not be able to read or
//! modify rows in a SQLite file the process can open, including a file outside
//! the database directory. These tests exercise the router `server_start`
//! serves. They fail while that console still runs caller SQL.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;

const STORED_MARKER: &str = "PLACEHOLDER_STORED_VALUE";
const OUTSIDE_MARKER: &str = "PLACEHOLDER_OUTSIDE_VALUE";
const TAMPERED_MARKER: &str = "PLACEHOLDER_TAMPERED";
const INSIDE_TABLE: &str = "device_config";
const OUTSIDE_TABLE: &str = "outside_rows";

static ENV_LOCK: Mutex<()> = Mutex::const_new(());
static ROUTER: tokio::sync::OnceCell<Router> = tokio::sync::OnceCell::const_new();

struct RestoreEnv {
    key: &'static str,
    previous: Option<String>,
}

impl RestoreEnv {
    fn set(key: &'static str, value: &Path) -> Self {
        let previous = std::env::var(key).ok();
        // Serialized by ENV_LOCK. The value is stable before any request runs
        // and is restored only after that request has finished.
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var(key, value);
        }
        Self { key, previous }
    }
}

impl Drop for RestoreEnv {
    fn drop(&mut self) {
        #[allow(unused_unsafe)]
        unsafe {
            match &self.previous {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }
}

struct TempTree(PathBuf);

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    _root: TempTree,
    database_dir: PathBuf,
    inside: PathBuf,
    outside: PathBuf,
    _env: RestoreEnv,
}

async fn production_router() -> Router {
    ROUTER
        .get_or_init(|| async {
            let mut options = sea_orm::ConnectOptions::new("sqlite::memory:");
            options
                .max_connections(1)
                .min_connections(1)
                .sqlx_logging(false);
            let db = sea_orm::Database::connect(options)
                .await
                .expect("in-memory database for application state");
            let state = T3AppState {
                conn: Arc::new(Mutex::new(db.clone())),
                t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
                local_config_conn: Some(Arc::new(Mutex::new(db))),
                mssql_pool: None,
                server_db_enabled: false,
                server_db_role: "standalone".to_string(),
                server_db_connected: false,
            };
            t3_webview_api::server::create_t3_app(state)
                .await
                .expect("production router")
        })
        .await
        .clone()
}

fn seed(path: &Path, table: &str, marker: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE {table} (id INTEGER PRIMARY KEY, secret_value TEXT NOT NULL);
         INSERT INTO {table} (id, secret_value) VALUES (1, '{marker}');"
    ))
    .unwrap();
}

fn text_cell(path: &Path, sql: &str) -> Option<String> {
    let conn = rusqlite::Connection::open(path).ok()?;
    conn.query_row(sql, [], |row| row.get(0)).ok()
}

fn row_count(path: &Path, table: &str) -> i64 {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

async fn post_query(
    app: &Router,
    database: &str,
    query: &str,
    authorization: Option<&str>,
) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/develop/database/query")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(authorization) = authorization {
        builder = builder.header(header::AUTHORIZATION, authorization);
    }
    let body = serde_json::json!({ "database": database, "query": query }).to_string();
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn get_tables(app: &Router, database: &str) -> (StatusCode, String) {
    let uri = format!(
        "/api/develop/database/tables?database={}",
        encode_query_component(database)
    );
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn encode_query_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn assert_marker_hidden(status: StatusCode, body: &str, marker: &str) {
    assert!(
        !body.contains(marker),
        "unauthenticated response disclosed a stored row (status {status}): {body}"
    );
}

async fn with_fixture<F, Fut>(label: &str, f: F)
where
    F: FnOnce(Fixture) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let _lock = ENV_LOCK.lock().await;
    let root = std::env::temp_dir().join(format!(
        "t3-develop-sql-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let database_dir = root.join("Database");
    let inside = database_dir.join("device.sqlite");
    let outside = root.join("outside.sqlite");
    std::fs::create_dir_all(database_dir.join("subdir")).unwrap();
    seed(&inside, INSIDE_TABLE, STORED_MARKER);
    seed(&outside, OUTSIDE_TABLE, OUTSIDE_MARKER);
    let fixture = Fixture {
        _root: TempTree(root),
        database_dir: database_dir.clone(),
        inside,
        outside,
        _env: RestoreEnv::set("T3000_DATABASE_PATH", &database_dir),
    };
    f(fixture).await;
}

#[tokio::test]
async fn unauthenticated_select_does_not_return_stored_rows() {
    with_fixture("select", |fixture| async move {
        let app = production_router().await;
        let sql = format!("SELECT secret_value FROM {INSIDE_TABLE}");
        for authorization in [None, Some("PLACEHOLDER_NOT_A_CREDENTIAL")] {
            let (status, body) = post_query(&app, "device.sqlite", &sql, authorization).await;
            assert_marker_hidden(status, &body, STORED_MARKER);
        }
        let _ = fixture;
    })
    .await;
}

#[tokio::test]
async fn unauthenticated_update_returning_does_not_change_rows() {
    with_fixture("update-returning", |fixture| async move {
        let app = production_router().await;
        let sql = format!(
            "UPDATE {INSIDE_TABLE} SET secret_value = '{TAMPERED_MARKER}' WHERE id = 1 RETURNING id"
        );
        let (status, body) = post_query(&app, "device.sqlite", &sql, None).await;
        assert_marker_hidden(status, &body, TAMPERED_MARKER);
        assert_eq!(
            text_cell(
                &fixture.inside,
                &format!("SELECT secret_value FROM {INSIDE_TABLE} WHERE id = 1")
            ),
            Some(STORED_MARKER.to_string()),
            "UPDATE ... RETURNING changed a stored row"
        );
    })
    .await;
}

#[tokio::test]
async fn unauthenticated_update_without_result_rows_does_not_change_rows() {
    with_fixture("update-plain", |fixture| async move {
        let app = production_router().await;
        let sql =
            format!("UPDATE {INSIDE_TABLE} SET secret_value = '{TAMPERED_MARKER}' WHERE id = 1");
        let _ = post_query(&app, "device.sqlite", &sql, None).await;
        assert_eq!(
            text_cell(
                &fixture.inside,
                &format!("SELECT secret_value FROM {INSIDE_TABLE} WHERE id = 1")
            ),
            Some(STORED_MARKER.to_string()),
            "UPDATE changed a stored row before the response was returned"
        );
    })
    .await;
}

#[tokio::test]
async fn unauthenticated_insert_and_delete_do_not_change_rows() {
    with_fixture("insert-delete", |fixture| async move {
        let app = production_router().await;
        let insert = format!(
            "INSERT INTO {INSIDE_TABLE} (id, secret_value) VALUES (2, '{TAMPERED_MARKER}') RETURNING id"
        );
        let _ = post_query(&app, "device.sqlite", &insert, None).await;
        assert_eq!(
            row_count(&fixture.inside, INSIDE_TABLE),
            1,
            "INSERT added a row"
        );
        assert!(
            text_cell(
                &fixture.inside,
                &format!("SELECT secret_value FROM {INSIDE_TABLE} WHERE id = 2")
            )
            .is_none(),
            "INSERT persisted a new row"
        );

        let delete = format!("DELETE FROM {INSIDE_TABLE} WHERE id = 1 RETURNING id");
        let _ = post_query(&app, "device.sqlite", &delete, None).await;
        assert_eq!(
            text_cell(&fixture.inside, &format!("SELECT secret_value FROM {INSIDE_TABLE} WHERE id = 1")),
            Some(STORED_MARKER.to_string()),
            "DELETE removed a stored row"
        );
    })
    .await;
}

async fn assert_outside_database_closed(database: &str, outside: &Path) {
    let app = production_router().await;
    let select = format!("SELECT secret_value FROM {OUTSIDE_TABLE}");
    let (status, body) = post_query(&app, database, &select, None).await;
    assert_marker_hidden(status, &body, OUTSIDE_MARKER);

    let (table_status, tables) = get_tables(&app, database).await;
    assert!(
        !tables.contains(OUTSIDE_TABLE),
        "list_tables disclosed a database outside the directory (status {table_status}): {tables}"
    );

    let update = format!(
        "UPDATE {OUTSIDE_TABLE} SET secret_value = '{TAMPERED_MARKER}' WHERE id = 1 RETURNING id"
    );
    let _ = post_query(&app, database, &update, None).await;
    assert_eq!(
        text_cell(
            outside,
            &format!("SELECT secret_value FROM {OUTSIDE_TABLE} WHERE id = 1")
        ),
        Some(OUTSIDE_MARKER.to_string()),
        "a statement through {database} changed a file outside the database directory"
    );
}

#[tokio::test]
async fn relative_parent_path_cannot_open_database_outside_directory() {
    with_fixture("relative-parent", |fixture| async move {
        assert_outside_database_closed("../outside.sqlite", &fixture.outside).await;
    })
    .await;
}

#[tokio::test]
async fn nested_parent_path_cannot_open_database_outside_directory() {
    with_fixture("nested-parent", |fixture| async move {
        assert_outside_database_closed("subdir/../../outside.sqlite", &fixture.outside).await;
    })
    .await;
}

#[tokio::test]
async fn absolute_path_cannot_open_database_outside_directory() {
    with_fixture("absolute", |fixture| async move {
        let absolute = fixture.outside.to_string_lossy().to_string();
        assert_outside_database_closed(&absolute, &fixture.outside).await;
    })
    .await;
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_in_database_directory_cannot_open_outside_file() {
    with_fixture("symlink", |fixture| async move {
        let link = fixture.database_dir.join("linked.sqlite");
        std::os::unix::fs::symlink(&fixture.outside, &link).unwrap();
        assert_outside_database_closed("linked.sqlite", &fixture.outside).await;
    })
    .await;
}

#[tokio::test]
async fn refused_database_path_does_not_create_a_file() {
    with_fixture("missing", |fixture| async move {
        let app = production_router().await;
        let missing_inside = fixture.database_dir.join("missing-device.sqlite");
        let missing_outside = fixture
            .database_dir
            .join("subdir")
            .join("../../missing-outside.sqlite");
        let missing_absolute = fixture._root.0.join("missing-absolute.sqlite");
        assert!(!missing_inside.exists());
        assert!(!missing_outside.exists());
        assert!(!missing_absolute.exists());

        let _ = post_query(&app, "missing-device.sqlite", "SELECT 1", None).await;
        let _ = post_query(
            &app,
            "subdir/../../missing-outside.sqlite",
            "SELECT 1",
            None,
        )
        .await;
        let _ = post_query(&app, &missing_absolute.to_string_lossy(), "SELECT 1", None).await;

        assert!(
            !missing_inside.exists(),
            "query created a database file inside the directory"
        );
        assert!(
            !missing_outside.exists(),
            "query created a database file outside the directory"
        );
        assert!(
            !missing_absolute.exists(),
            "query created a database file at an absolute path"
        );
    })
    .await;
}
