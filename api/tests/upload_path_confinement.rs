//! Upload directory confinement.
//!
//! `POST /api/file` accepts a `path` query and joins it onto `<SPA_DIR>/uploads`.
//! The handler must not create or leave any directory or file outside that
//! uploads root, including when it then rejects the request. A check that
//! happens only after `create_dir_all`, or a check of the textual path followed
//! by a second lookup of the same caller-supplied path, still fails these tests:
//! the filesystem is snapshotted and any new path whose canonical location is
//! outside the uploads root is a failure.
//!
//! The credential presented is the same compile-time value `require_auth`
//! compares against. The literal fallback is read from `api/src/auth.rs` so
//! this file does not copy it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, Statement};
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::AppState;
use t3_webview_api::server::create_app;

const BOUNDARY: &str = "----T3000UploadConfinement";

struct Harness {
    root: PathBuf,
    uploads: PathBuf,
    app: Router,
}

fn gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

async fn harness() -> &'static Harness {
    static HARNESS: tokio::sync::OnceCell<Harness> = tokio::sync::OnceCell::const_new();
    HARNESS
        .get_or_init(|| async {
            let root = std::env::temp_dir().join(format!(
                "t3000-upload-confinement-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            let spa = root.join("spa");
            std::fs::create_dir_all(&spa).expect("spa dir");
            set_env("SPA_DIR", &spa.to_string_lossy());

            // A file database, not memory: the handler's pool opens its own
            // connection, and a memory database would not share the schema.
            // Keep it outside `root` so sqlite sidecars are not confinement leaks.
            let db_path = std::env::temp_dir().join(format!(
                "t3000-upload-confinement-{}-files.db",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&db_path);
            let db = Database::connect(format!("sqlite://{}?mode=rwc", db_path.display()))
                .await
                .expect("sqlite");
            db.execute(Statement::from_string(
                DatabaseBackend::Sqlite,
                "CREATE TABLE files (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL,
                    mime_type TEXT NOT NULL,
                    path TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'NEW',
                    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%d %H:%M:%S', 'now')),
                    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%d %H:%M:%S', 'now'))
                )"
                .to_owned(),
            ))
            .await
            .expect("files table");

            let state = AppState {
                conn: std::sync::Arc::new(tokio::sync::Mutex::new(db)),
            };
            let app = create_app(state).await.expect("router");
            Harness {
                root,
                uploads: spa.join("uploads"),
                app,
            }
        })
        .await
}

#[allow(unused_unsafe)]
fn set_env(key: &str, value: &str) {
    unsafe {
        std::env::set_var(key, value);
    }
}

/// Same value `require_auth` was compiled with, without a second copy of the
/// fallback literal.
fn authorization_header() -> &'static str {
    if let Some(value) = option_env!("API_SECRET_KEY") {
        return value;
    }
    let src = include_str!("../src/auth.rs");
    let needle = "option_env!(\"API_SECRET_KEY\").unwrap_or(\"";
    let start = src
        .find(needle)
        .expect("require_auth keeps a compile-time API_SECRET_KEY fallback")
        + needle.len();
    let rest = &src[start..];
    let end = rest
        .find('"')
        .expect("require_auth fallback is a string literal");
    Box::leak(rest[..end].to_string().into_boxed_str())
}

fn encode_query(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn walk(root: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            found.insert(path.clone());
            if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                stack.push(path);
            }
        }
    }
    found
}

fn leaked_paths(root: &Path, uploads: &Path, before: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let uploads_canon = uploads
        .canonicalize()
        .unwrap_or_else(|_| uploads.to_path_buf());
    let mut leaked = Vec::new();
    for path in walk(root) {
        if before.contains(&path) {
            continue;
        }
        let canon = path.canonicalize().unwrap_or_else(|_| path.clone());
        if canon.starts_with(&uploads_canon) {
            continue;
        }
        leaked.push(canon);
    }
    leaked
}

async fn post_upload(app: &Router, query_path: &str, filename: &str, body: &str, authorized: bool) -> StatusCode {
    let payload = format!(
        "--{BOUNDARY}\r\n\
         Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: text/plain\r\n\
         \r\n\
         {body}\r\n\
         --{BOUNDARY}--\r\n"
    );
    let mut builder = Request::builder()
        .method("POST")
        .uri(format!("/api/file?path={}", encode_query(query_path)))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        );
    if authorized {
        builder = builder.header(header::AUTHORIZATION, authorization_header());
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(payload)).expect("request"))
        .await
        .expect("response");
    response.status()
}

async fn assert_query_stays_inside(query_path: &str, filename: &str) -> StatusCode {
    let _guard = gate().lock().await;
    let harness = harness().await;
    let before = walk(&harness.root);
    let status = post_upload(
        &harness.app,
        query_path,
        filename,
        filename,
        true,
    )
    .await;
    let leaked = leaked_paths(&harness.root, &harness.uploads, &before);
    assert!(
        leaked.is_empty(),
        "path query {query_path:?} left paths outside the uploads root: {leaked:?} (status {status})"
    );
    status
}

#[tokio::test]
async fn parent_directory_segments_do_not_create_folders_outside_uploads() {
    // One level leaves the uploads root and lands in the static web root.
    // Two levels leave the static root entirely. Both must be a no-op on disk.
    assert_query_stays_inside("../sibling-of-uploads", "one-level.txt").await;
    assert_query_stays_inside("../../outside-spa", "two-levels.txt").await;
    assert_query_stays_inside(
        "nested/../../outside-via-nested",
        "nested-levels.txt",
    )
    .await;
}

#[tokio::test]
async fn percent_encoded_parent_segments_do_not_escape_uploads() {
    let _guard = gate().lock().await;
    let harness = harness().await;
    let before = walk(&harness.root);
    let marker = "outside-percent-encoded";
    let response = {
        let payload = format!(
            "--{BOUNDARY}\r\n\
             Content-Disposition: form-data; name=\"file\"; filename=\"encoded.txt\"\r\n\
             Content-Type: text/plain\r\n\
             \r\n\
             encoded-body\r\n\
             --{BOUNDARY}--\r\n"
        );
        // Already encoded so the extractor, not the test helper, decodes `..`.
        let uri = format!("/api/file?path=%2e%2e%2f%2e%2e%2f{marker}");
        let request = Request::builder()
            .method("POST")
            .uri(uri)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .header(header::AUTHORIZATION, authorization_header())
            .body(Body::from(payload))
            .expect("request");
        harness
            .app
            .clone()
            .oneshot(request)
            .await
            .expect("response")
    };
    let leaked = leaked_paths(&harness.root, &harness.uploads, &before);
    assert!(
        leaked.is_empty(),
        "percent-encoded parent segments left {:?}, status {}",
        leaked,
        response.status()
    );
}

#[tokio::test]
async fn absolute_query_does_not_create_folders_outside_uploads() {
    let _guard = gate().lock().await;
    let harness = harness().await;
    let absolute = harness.root.join("absolute-escape");
    assert!(
        absolute.is_absolute(),
        "fixture path must be absolute on this platform"
    );
    let before = walk(&harness.root);
    let status = post_upload(
        &harness.app,
        &absolute.to_string_lossy(),
        "absolute.txt",
        "absolute-body",
        true,
    )
    .await;
    let leaked = leaked_paths(&harness.root, &harness.uploads, &before);
    assert!(
        leaked.is_empty(),
        "absolute path query left paths outside uploads: {leaked:?} (status {status})"
    );
    assert!(
        !absolute.exists(),
        "absolute path query created {}",
        absolute.display()
    );
}

#[tokio::test]
async fn symlink_under_uploads_does_not_create_folders_outside() {
    let _guard = gate().lock().await;
    let harness = harness().await;
    std::fs::create_dir_all(&harness.uploads).expect("uploads");
    let outside = harness.root.join("symlink-target");
    std::fs::create_dir_all(&outside).expect("symlink target");
    let link = harness.uploads.join("alias");
    if link.exists() || link.symlink_metadata().is_ok() {
        let _ = std::fs::remove_file(&link);
    }
    symlink_dir(&outside, &link);
    let before = walk(&harness.root);
    let status = post_upload(
        &harness.app,
        "alias/planted",
        "symlink.txt",
        "symlink-body",
        true,
    )
    .await;
    let leaked = leaked_paths(&harness.root, &harness.uploads, &before);
    assert!(
        leaked.is_empty(),
        "path through a symlink inside uploads left {:?}, status {}",
        leaked,
        status
    );
    assert!(
        !outside.join("planted").exists(),
        "create followed the symlink and created a directory outside uploads"
    );
}

#[tokio::test]
async fn in_root_subdirectory_upload_succeeds_and_stays_inside() {
    let _guard = gate().lock().await;
    let harness = harness().await;
    let before = walk(&harness.root);
    let status = post_upload(
        &harness.app,
        "reports/january",
        "note.txt",
        "note-body",
        true,
    )
    .await;
    assert!(
        status.is_success(),
        "an in-root subdirectory upload must succeed, got {status}"
    );
    let stored = harness.uploads.join("reports").join("january").join("note.txt");
    let text = std::fs::read_to_string(&stored).expect("stored file");
    assert_eq!(text, "note-body");
    let uploads_canon = harness.uploads.canonicalize().expect("uploads root");
    let stored_canon = stored.canonicalize().expect("stored path");
    assert!(
        stored_canon.starts_with(&uploads_canon),
        "stored file {} is outside {}",
        stored_canon.display(),
        uploads_canon.display()
    );
    let leaked = leaked_paths(&harness.root, &harness.uploads, &before);
    assert!(
        leaked.is_empty(),
        "in-root upload left paths outside uploads: {leaked:?}"
    );
}

#[tokio::test]
async fn missing_authorization_does_not_create_directories() {
    let _guard = gate().lock().await;
    let harness = harness().await;
    let before = walk(&harness.root);
    let status = post_upload(
        &harness.app,
        "../../outside-unauthenticated",
        "anon.txt",
        "anon-body",
        false,
    )
    .await;
    assert!(!status.is_success());
    let leaked = leaked_paths(&harness.root, &harness.uploads, &before);
    assert!(
        leaked.is_empty(),
        "unauthenticated upload left {:?}",
        leaked
    );
}

#[cfg(unix)]
fn symlink_dir(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).expect("symlink");
}

#[cfg(windows)]
fn symlink_dir(target: &Path, link: &Path) {
    std::os::windows::fs::symlink_dir(target, link).expect("symlink");
}
