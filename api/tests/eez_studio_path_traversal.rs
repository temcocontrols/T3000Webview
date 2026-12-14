//! Studio file-bridge confinement.
//!
//! Callers of `/api/eez-studio/*` can pass a path. The bridge may read and
//! write only under the design-data root (`TEMCO_T3000_PATH` +
//! `ResourceFile/webview/t3web/t3-eez`). These tests drive the real router
//! in-process, with no `Authorization` header, and check the filesystem
//! afterwards.
//!
//! `show-item-in-folder` uses the same path resolution and then starts the
//! OS file manager. It is not called here, because a passing run must not
//! open a GUI shell. The route still has to confine its path before it
//! spawns that process.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use sea_orm::DatabaseConnection;
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::eez_studio::bridge_routes;

const INSIDE_MARKER: &str = "inside-design-root";
const OUTSIDE_MARKER: &str = "outside-design-root-marker";

struct Fixture {
    _lock: std::sync::MutexGuard<'static, ()>,
    install: PathBuf,
    data_root: PathBuf,
    outside: PathBuf,
    previous_env: Option<std::ffi::OsString>,
    previous_cwd: PathBuf,
}

fn env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

impl Fixture {
    async fn new() -> Self {
        let lock = env_lock().lock().unwrap_or_else(|e| e.into_inner());
        let nonce = format!(
            "{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let scratch = std::env::temp_dir().join(format!("t3-bridge-confine-{nonce}"));
        let install = scratch.join("install");
        let data_root = install.join("ResourceFile/webview/t3web/t3-eez");
        let outside = scratch.join("outside");
        fs::create_dir_all(&data_root).unwrap();
        fs::create_dir_all(outside.join("list_me")).unwrap();
        fs::create_dir_all(outside.join("delete_dir")).unwrap();
        fs::write(data_root.join("inside.txt"), INSIDE_MARKER).unwrap();
        fs::write(outside.join("secret.txt"), OUTSIDE_MARKER).unwrap();
        fs::write(outside.join("write_bin.bin"), b"original-bin").unwrap();
        fs::write(outside.join("write_text.txt"), b"original-text").unwrap();
        fs::write(outside.join("delete_me.txt"), b"do-not-delete").unwrap();
        fs::write(outside.join("delete_dir/child.txt"), b"do-not-delete-dir").unwrap();
        fs::write(outside.join("list_me/child.txt"), b"listed-child").unwrap();
        seed_database(&outside.join("victim.db"));

        let previous_cwd = std::env::current_dir().unwrap_or_else(|_| install.clone());
        std::env::set_current_dir(&outside).unwrap();
        let previous_env = std::env::var_os("TEMCO_T3000_PATH");
        std::env::set_var("TEMCO_T3000_PATH", &install);

        Fixture {
            _lock: lock,
            install,
            data_root,
            outside,
            previous_env,
            previous_cwd,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.previous_cwd);
        match &self.previous_env {
            Some(value) => std::env::set_var("TEMCO_T3000_PATH", value),
            None => std::env::remove_var("TEMCO_T3000_PATH"),
        }
        if let Some(scratch) = self.install.parent() {
            let _ = fs::remove_dir_all(scratch);
        }
    }
}

fn seed_database(path: &Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute(
        "CREATE TABLE t (id INTEGER PRIMARY KEY, data BLOB)",
        [],
    )
    .unwrap();
    let blob = vec![b'a'; 4096];
    for _ in 0..40 {
        conn.execute("INSERT INTO t (data) VALUES (?1)", rusqlite::params![blob.clone()])
            .unwrap();
    }
    conn.execute("DELETE FROM t", []).unwrap();
}

/// Paths a caller can send that name `target` absolutely on the host OS.
///
/// A leading slash or backslash is included because the bridge strips those
/// characters before joining. On Windows the remainder is still a drive path.
fn aliases(target: &Path) -> Vec<String> {
    let native = target.to_string_lossy().into_owned();
    let mut out = Vec::new();
    let mut push = |value: String| {
        if !out.iter().any(|existing| existing == &value) {
            out.push(value);
        }
    };
    push(native.clone());
    let forward = native.replace('\\', "/");
    push(forward.clone());
    push(format!("/{forward}"));
    push(format!("\\{native}"));
    if let Some(name) = target.file_name().and_then(|name| name.to_str()) {
        let bytes = native.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            push(format!("{}:{name}", bytes[0] as char));
        }
    }
    out
}

fn encode_query(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

async fn router() -> Router {
    let mut options = sea_orm::ConnectOptions::new("sqlite::memory:");
    options
        .max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(options)
        .await
        .expect("in-memory database");
    let state = state_from(db);
    bridge_routes(Router::new()).with_state(state)
}

fn state_from(db: DatabaseConnection) -> T3AppState {
    let db = Arc::new(AsyncMutex::new(db));
    T3AppState {
        conn: db.clone(),
        t3_device_conn: Some(db.clone()),
        local_config_conn: Some(db),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    }
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Vec<u8>) {
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("response body")
        .to_vec();
    (status, bytes)
}

async fn get(app: &Router, path: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}

async fn post_bytes(app: &Router, path: &str, body: &[u8]) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .body(Body::from(body.to_vec()))
        .unwrap();
    send(app, request).await
}

async fn post_json(app: &Router, path: &str, body: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, request).await
}

async fn delete(app: &Router, path: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("DELETE")
        .uri(path)
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}

fn query(route: &str, path: &str) -> String {
    format!("{route}?path={}", encode_query(path))
}

fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    files
}

fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, Vec<u8>)>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|error| {
        panic!("read {}: {error}", dir.display());
    });
    for entry in entries {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, files);
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.push((relative, fs::read(&path).unwrap()));
        }
    }
}

fn body_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[tokio::test]
async fn relative_read_needs_no_authorization_and_stays_inside() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let (status, body) = get(&app, &query("/api/eez-studio/read-text-file", "inside.txt")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body_text(&body), INSIDE_MARKER);
    assert!(fixture.data_root.join("inside.txt").is_file());
}

#[tokio::test]
async fn parent_segments_cannot_read_a_file_outside_the_data_root() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let attack = format!(
        "{}/outside/secret.txt",
        "../".repeat(12)
    );
    let (status, body) = get(
        &app,
        &query("/api/eez-studio/read-text-file", &attack),
    )
    .await;
    assert!(
        !body_text(&body).contains(OUTSIDE_MARKER),
        "parent segments read the outside file (status {status}): {}",
        body_text(&body)
    );
    assert_eq!(
        fs::read_to_string(fixture.outside.join("secret.txt")).unwrap(),
        OUTSIDE_MARKER
    );
}

#[tokio::test]
async fn absolute_paths_cannot_read_files_outside_the_data_root() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let secret = fixture.outside.join("secret.txt");
    for attack in aliases(&secret) {
        for route in [
            "/api/eez-studio/read-text-file",
            "/api/eez-studio/read-file",
        ] {
            let (status, body) = get(&app, &query(route, &attack)).await;
            assert!(
                !body.windows(OUTSIDE_MARKER.len()).any(|window| window == OUTSIDE_MARKER.as_bytes()),
                "{route} with {attack} returned the outside file (status {status})"
            );
        }
    }
    assert_eq!(fs::read(secret).unwrap(), OUTSIDE_MARKER.as_bytes());
}

#[tokio::test]
async fn absolute_paths_cannot_disclose_files_outside_the_data_root() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let before = snapshot(&fixture.outside);
    let secret = fixture.outside.join("secret.txt");
    let outside_len = fs::metadata(&secret).unwrap().len();
    let listed = fixture.outside.join("list_me");

    for attack in aliases(&secret) {
        let (status, body) = get(&app, &query("/api/eez-studio/file-exists", &attack)).await;
        let text = body_text(&body);
        assert!(
            !text.contains("true"),
            "file-exists reported the outside file for {attack} (status {status}): {text}"
        );

        let (status, body) = get(&app, &query("/api/eez-studio/stat", &attack)).await;
        let text = body_text(&body);
        assert!(
            !text.contains("true"),
            "stat reported the outside file for {attack} (status {status}): {text}"
        );

        let (status, body) = get(&app, &query("/api/eez-studio/file-size", &attack)).await;
        let reported = serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|value| value.get("size").and_then(|size| size.as_u64()));
        assert_ne!(
            reported,
            Some(outside_len),
            "file-size returned the outside file length for {attack} (status {status})"
        );

        let (status, body) = get(&app, &query("/api/eez-studio/is-directory", &attack)).await;
        let text = body_text(&body);
        assert!(
            !text.contains("true"),
            "is-directory reported the outside file for {attack} (status {status}): {text}"
        );
    }

    for attack in aliases(&listed) {
        for route in [
            "/api/eez-studio/list-files",
            "/api/eez-studio/list-files-detailed",
        ] {
            let (status, body) = get(&app, &query(route, &attack)).await;
            let text = body_text(&body);
            assert!(
                !text.contains("child.txt"),
                "{route} listed the outside directory for {attack} (status {status}): {text}"
            );
        }
        let (status, body) = get(&app, &query("/api/eez-studio/is-directory", &attack)).await;
        let text = body_text(&body);
        assert!(
            !text.contains("true"),
            "is-directory reported the outside directory for {attack} (status {status}): {text}"
        );
    }

    assert_eq!(snapshot(&fixture.outside), before);
}

#[tokio::test]
async fn absolute_paths_cannot_write_or_create_outside_the_data_root() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let before = snapshot(&fixture.outside);

    for attack in aliases(&fixture.outside.join("write_bin.bin")) {
        let _ = post_bytes(
            &app,
            &query("/api/eez-studio/write-file", &attack),
            b"replaced-bin",
        )
        .await;
    }
    for attack in aliases(&fixture.outside.join("write_text.txt")) {
        let _ = post_bytes(
            &app,
            &query("/api/eez-studio/write-text-file", &attack),
            b"replaced-text",
        )
        .await;
    }
    for attack in aliases(&fixture.outside.join("created_outside")) {
        let _ = post_json(
            &app,
            "/api/eez-studio/make-folder",
            &format!("{{\"path\":{}}}", serde_json::to_string(&attack).unwrap()),
        )
        .await;
    }

    assert_eq!(
        snapshot(&fixture.outside),
        before,
        "a write or folder create changed files outside the data root"
    );
    assert!(!fixture.outside.join("created_outside").exists());
}

#[tokio::test]
async fn absolute_paths_cannot_delete_outside_the_data_root() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let before = snapshot(&fixture.outside);

    for attack in aliases(&fixture.outside.join("delete_me.txt")) {
        let _ = delete(&app, &query("/api/eez-studio/delete-file", &attack)).await;
    }
    for attack in aliases(&fixture.outside.join("delete_dir")) {
        let _ = delete(
            &app,
            &query("/api/eez-studio/delete-recursive", &attack),
        )
        .await;
    }

    assert_eq!(
        snapshot(&fixture.outside),
        before,
        "a delete removed or changed files outside the data root"
    );
}

#[tokio::test]
async fn absolute_paths_cannot_vacuum_a_database_outside_the_data_root() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let db = fixture.outside.join("victim.db");
    let before = fs::read(&db).unwrap();

    for attack in aliases(&db) {
        let _ = post_json(
            &app,
            "/api/eez-studio/vacuum-database",
            &format!("{{\"path\":{}}}", serde_json::to_string(&attack).unwrap()),
        )
        .await;
    }

    assert_eq!(
        fs::read(&db).unwrap(),
        before,
        "vacuum rewrote a database outside the data root"
    );
}

#[tokio::test]
async fn absolute_paths_cannot_move_command_cwd_outside_the_data_root() {
    let fixture = Fixture::new().await;
    let app = router().await;
    let (cmd, args) = if cfg!(windows) {
        ("cmd", vec!["/c".to_string(), "cd".to_string()])
    } else {
        ("pwd", Vec::new())
    };
    let payload = serde_json::json!({
        "cmd": cmd,
        "args": args,
        "cwd": fixture.outside,
    });
    let (_status, body) = post_json(
        &app,
        "/api/eez-studio/exec",
        &payload.to_string(),
    )
    .await;
    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    let stdout = parsed
        .get("stdout")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    assert!(
        !command_cwd_is_outside(stdout, &fixture.outside.to_string_lossy()),
        "exec cwd was the directory outside the data root: {stdout}"
    );
}

fn command_cwd_is_outside(stdout: &str, outside: &str) -> bool {
    let mut printed = stdout.replace('\\', "/");
    let mut outside = outside.replace('\\', "/");
    if cfg!(windows) {
        printed.make_ascii_lowercase();
        outside.make_ascii_lowercase();
    }
    let printed = printed.trim().trim_end_matches('/');
    let outside = outside.trim().trim_end_matches('/');
    !printed.is_empty() && (printed == outside || printed.starts_with(&(outside.to_string() + "/")))
}
