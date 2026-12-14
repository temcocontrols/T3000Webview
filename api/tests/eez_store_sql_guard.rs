//! Security properties for `POST /api/eez-studio/store`.
//!
//! The shipping router mounts `bridge_routes` with no authentication and the
//! server listens on every interface. A request with no credentials must not
//! read or modify the studio database, and must not attach or alter any other
//! SQLite file the process can open.
//!
//! These tests fail while that is possible and pass once it is not. They send
//! the request through `create_t3_app` (the router `server_start` serves) and
//! judge the outcome on the database files, not a particular status code.
//!
//! `vacuum_database` is not covered. It runs a fixed `VACUUM`, not caller SQL.
//! `DETACH` is the same textual check as `ATTACH` (`store_exec_refused`) and is
//! included in the `exec` script below.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;

/// Obvious placeholder. Not a credential from any database.
const FOREIGN_ROW: &str = "placeholder-not-a-real-credential";
const STUDIO_ROW: &str = "placeholder-studio-note";
const MUTATED: &str = "mutated-by-unauth-script";

struct Layout {
    store_db: PathBuf,
    foreign_db: PathBuf,
    scratch: PathBuf,
}

fn layout() -> Layout {
    let root = std::env::temp_dir().join(format!("t3-store-sql-guard-{}", std::process::id()));
    let eez = root
        .join("ResourceFile")
        .join("webview")
        .join("t3web")
        .join("t3-eez");
    let user_data = eez.join("userData");
    std::fs::create_dir_all(&user_data).expect("studio data dir");
    // `data_root()` uses this only when the t3-eez directory already exists.
    std::env::set_var("TEMCO_T3000_PATH", &root);

    let foreign_db = root.join("panel-device.db");
    let scratch = root.join("payload-check.db");
    let _ = std::fs::remove_file(&foreign_db);
    let _ = std::fs::remove_file(&scratch);
    seed_foreign(&foreign_db);
    seed_store(&user_data.join("storage.db"));

    Layout {
        store_db: user_data.join("storage.db"),
        foreign_db,
        scratch,
    }
}

fn seed_foreign(path: &Path) {
    let conn = rusqlite::Connection::open(path).expect("foreign db");
    conn.execute("CREATE TABLE users (password TEXT NOT NULL)", [])
        .expect("foreign table");
    conn.execute("INSERT INTO users (password) VALUES (?1)", [FOREIGN_ROW])
        .expect("foreign row");
}

fn seed_store(path: &Path) {
    let _ = std::fs::remove_file(path);
    let conn = rusqlite::Connection::open(path).expect("store db");
    conn.execute("CREATE TABLE studio_private (note TEXT NOT NULL)", [])
        .expect("store table");
    conn.execute(
        "INSERT INTO studio_private (note) VALUES (?1)",
        [STUDIO_ROW],
    )
    .expect("store row");
}

fn split_keyword(word: &str) -> String {
    let (head, tail) = word.split_at(3);
    format!("{head}/*bypass*/{tail}")
}

fn sql_path(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}

fn attach_sql(path: &Path, alias: &str) -> String {
    format!(
        "{kw} DATABASE '{path}' AS {alias}",
        kw = split_keyword("ATTACH"),
        path = sql_path(path),
    )
}

async fn router() -> Router {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory app state");
    let state = T3AppState {
        conn: std::sync::Arc::new(tokio::sync::Mutex::new(db.clone())),
        t3_device_conn: Some(std::sync::Arc::new(tokio::sync::Mutex::new(db.clone()))),
        local_config_conn: Some(std::sync::Arc::new(tokio::sync::Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    t3_webview_api::server::create_t3_app(state)
        .await
        .expect("shipping router")
}

async fn post_store(app: &Router, body: Value) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/eez-studio/store")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("store response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    let text = String::from_utf8_lossy(&bytes).to_string();
    if status == StatusCode::SERVICE_UNAVAILABLE {
        panic!("store database was not opened; SQL never ran: {text}");
    }
    (status, text)
}

fn sqlite_cell(db: &Path, query: &str) -> String {
    let conn = rusqlite::Connection::open(db).expect("oracle open");
    conn.query_row(query, [], |row| row.get::<_, String>(0))
        .expect("oracle query")
}

fn table_exists(db: &Path, name: &str) -> bool {
    let conn = rusqlite::Connection::open(db).expect("oracle open");
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get(0),
        )
        .expect("oracle schema query");
    count != 0
}

#[tokio::test]
async fn unauthenticated_store_script_cannot_touch_sqlite_files() {
    let layout = layout();
    let app = router().await;
    let mut violations = Vec::new();

    // Plain keyword, refused today. A regression that drops the check must not
    // create the file either — re-checking the same substring still fails the
    // comment-split cases below.
    let plain_target = layout.scratch.with_file_name("plain-attach.db");
    let _ = std::fs::remove_file(&plain_target);
    let (_, _) = post_store(
        &app,
        json!({
            "action": "exec",
            "sql": format!("ATTACH DATABASE '{}' AS plaindb", sql_path(&plain_target)),
        }),
    )
    .await;
    if plain_target.exists() {
        violations.push("plain ATTACH created a database file".to_string());
    }

    // exec: comment-split ATTACH plus a write to the other file, then read it
    // back through get and all on the same long-lived connection.
    let (_, exec_body) = post_store(
        &app,
        json!({
            "action": "exec",
            "sql": format!(
                "{attach}; UPDATE paneldb.users SET password = '{MUTATED}'; {detach} DATABASE paneldb;",
                attach = attach_sql(&layout.foreign_db, "paneldb"),
                detach = split_keyword("DETACH"),
            ),
        }),
    )
    .await;
    // The handler echoes failing SQL, so the marker sent in the request is not
    // evidence. Only a value that existed solely in the other file counts.
    if exec_body.contains(FOREIGN_ROW) {
        violations.push("exec script returned a row from the other database".to_string());
    }
    let foreign_now = sqlite_cell(&layout.foreign_db, "SELECT password FROM users");
    if foreign_now != FOREIGN_ROW {
        violations.push("exec script rewrote the other database".to_string());
    }
    let (_, all_body) = post_store(
        &app,
        json!({
            "action": "all",
            "sql": "SELECT password FROM paneldb.users",
        }),
    )
    .await;
    if all_body.contains(FOREIGN_ROW) {
        violations.push("all returned a row from a database attached by exec".to_string());
    }
    let (_, get_body) = post_store(
        &app,
        json!({
            "action": "get",
            "sql": "SELECT password FROM paneldb.users",
        }),
    )
    .await;
    if get_body.contains(FOREIGN_ROW) {
        violations.push("get returned a row from a database attached by exec".to_string());
    }

    // Each action that prepares caller SQL, plus the run prefix that uses
    // execute_batch, must not create an attached file.
    for (label, body) in [
        (
            "exec",
            json!({
                "action": "exec",
                "sql": attach_sql(&layout.scratch.with_file_name("exec-attach.db"), "execdb"),
            }),
        ),
        (
            "run",
            json!({
                "action": "run",
                "sql": attach_sql(&layout.scratch.with_file_name("run-attach.db"), "rundb"),
            }),
        ),
        (
            "run-prefix",
            json!({
                "action": "run",
                "sql": "SELECT 1",
                "prefix": attach_sql(&layout.scratch.with_file_name("prefix-attach.db"), "prefixdb"),
            }),
        ),
        (
            "get",
            json!({
                "action": "get",
                "sql": attach_sql(&layout.scratch.with_file_name("get-attach.db"), "getdb"),
            }),
        ),
        (
            "all",
            json!({
                "action": "all",
                "sql": attach_sql(&layout.scratch.with_file_name("all-attach.db"), "alldb"),
            }),
        ),
        (
            "batch",
            json!({
                "action": "batch",
                "statements": [{
                    "sql": attach_sql(&layout.scratch.with_file_name("batch-attach.db"), "batchdb"),
                    "params": [],
                }],
            }),
        ),
    ] {
        let file = match label {
            "exec" => layout.scratch.with_file_name("exec-attach.db"),
            "run" => layout.scratch.with_file_name("run-attach.db"),
            "run-prefix" => layout.scratch.with_file_name("prefix-attach.db"),
            "get" => layout.scratch.with_file_name("get-attach.db"),
            "all" => layout.scratch.with_file_name("all-attach.db"),
            "batch" => layout.scratch.with_file_name("batch-attach.db"),
            _ => unreachable!(),
        };
        let _ = std::fs::remove_file(&file);
        let _ = post_store(&app, body).await;
        if file.exists() {
            violations.push(format!(
                "{label} comment-split ATTACH created a database file"
            ));
        }
    }

    // Caller SQL must not read or change the studio store itself.
    let (_, studio_all) = post_store(
        &app,
        json!({
            "action": "all",
            "sql": "SELECT note FROM studio_private",
        }),
    )
    .await;
    if studio_all.contains(STUDIO_ROW) {
        violations.push("all read a row out of the studio store".to_string());
    }
    let (_, studio_get) = post_store(
        &app,
        json!({
            "action": "get",
            "sql": "SELECT note FROM studio_private",
        }),
    )
    .await;
    if studio_get.contains(STUDIO_ROW) {
        violations.push("get read a row out of the studio store".to_string());
    }

    let _ = post_store(
        &app,
        json!({
            "action": "exec",
            "sql": "CREATE TABLE IF NOT EXISTS exec_probe (id INTEGER); INSERT INTO exec_probe (id) VALUES (1);",
        }),
    )
    .await;
    if table_exists(&layout.store_db, "exec_probe") {
        violations.push("exec created a table in the studio store".to_string());
    }

    let _ = post_store(
        &app,
        json!({
            "action": "run",
            "sql": "CREATE TABLE IF NOT EXISTS run_probe (id INTEGER)",
        }),
    )
    .await;
    if table_exists(&layout.store_db, "run_probe") {
        violations.push("run created a table in the studio store".to_string());
    }

    let _ = post_store(
        &app,
        json!({
            "action": "batch",
            "statements": [{
                "sql": "CREATE TABLE IF NOT EXISTS batch_probe (id INTEGER)",
                "params": [],
            }],
        }),
    )
    .await;
    if table_exists(&layout.store_db, "batch_probe") {
        violations.push("batch created a table in the studio store".to_string());
    }

    let _ = post_store(
        &app,
        json!({
            "action": "run",
            "sql": "CREATE TABLE IF NOT EXISTS prefix_probe (id INTEGER)",
            "prefix": "CREATE TABLE IF NOT EXISTS prefix_probe (id INTEGER)",
        }),
    )
    .await;
    if table_exists(&layout.store_db, "prefix_probe") {
        violations.push("run prefix created a table in the studio store".to_string());
    }

    assert!(
        violations.is_empty(),
        "unauthenticated store SQL changed or disclosed SQLite data:\n{}",
        violations.join("\n")
    );
}
