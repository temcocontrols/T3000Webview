//! Files outside the log root must not be readable or listable through the
//! developer log routes.
//!
//! The handlers under test are `get_content` and `get_files` in
//! `api/src/t3_develop/system_logs/routes.rs`. The server mounts them, with no
//! auth middleware, at `GET /api/develop/logs/content` and
//! `GET /api/develop/logs/files` (`api/src/t3_develop/mod.rs`,
//! `api/src/server.rs`). Requests here carry no `Authorization` header.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use tower::ServiceExt;
use t3_log_traversal_tests::system_log_routes::{get_content, get_files};

const INSIDE_MARKER: &str = "INSIDE-LOG-MARKER";
const OUTSIDE_MARKER: &str = "OUTSIDE-LOG-ROOT-MARKER";
const PREFIX_MARKER: &str = "PREFIX-NEIGHBOR-MARKER";
const OUTSIDE_NAME: &str = "outside-only.txt";
const PREFIX_NAME: &str = "prefix-only.txt";
const INSIDE_NAME: &str = "app.txt";

static LOG_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static SEQ: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    _lock: std::sync::MutexGuard<'static, ()>,
    sandbox: PathBuf,
    log_root: PathBuf,
    outside_file: PathBuf,
    prefix_file: PathBuf,
    outside_bytes: Vec<u8>,
    prefix_bytes: Vec<u8>,
}

fn link_file(target: &std::path::Path, link: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(target, link).unwrap();
}

fn link_dir(target: &std::path::Path, link: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(target, link).unwrap();
}

impl Fixture {
    fn create() -> Self {
        let lock = LOG_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let sandbox = std::env::temp_dir().join(format!(
            "t3-log-traversal-{}-{}",
            std::process::id(),
            n
        ));
        let _ = std::fs::remove_dir_all(&sandbox);
        let log_root = sandbox.join("logroot");
        let day = log_root.join("2026-12").join("1401");
        let outside_dir = sandbox.join("outside");
        let prefix_dir = sandbox.join("logroot-extra");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        std::fs::create_dir_all(&prefix_dir).unwrap();

        std::fs::write(day.join(INSIDE_NAME), INSIDE_MARKER).unwrap();

        let outside_file = outside_dir.join(OUTSIDE_NAME);
        let outside_bytes = OUTSIDE_MARKER.as_bytes().to_vec();
        std::fs::write(&outside_file, &outside_bytes).unwrap();

        let prefix_file = prefix_dir.join(PREFIX_NAME);
        let prefix_bytes = PREFIX_MARKER.as_bytes().to_vec();
        std::fs::write(&prefix_file, &prefix_bytes).unwrap();

        link_file(&outside_file, &day.join("alias.txt"));
        link_dir(&outside_dir, &log_root.join("jump"));

        std::env::set_var("T3WEBLOG_PATH", &log_root);

        Self {
            _lock: lock,
            sandbox,
            log_root,
            outside_file,
            prefix_file,
            outside_bytes,
            prefix_bytes,
        }
    }

    fn assert_outside_files_unchanged(&self) {
        assert_eq!(
            std::fs::read(&self.outside_file).unwrap(),
            self.outside_bytes,
            "the log route must not modify a file outside the log root"
        );
        assert_eq!(
            std::fs::read(&self.prefix_file).unwrap(),
            self.prefix_bytes,
            "the log route must not modify a neighbor of the log root"
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::env::remove_var("T3WEBLOG_PATH");
        let _ = std::fs::remove_dir_all(&self.sandbox);
    }
}

fn app() -> Router {
    Router::new()
        .route("/api/develop/logs/content", get(get_content))
        .route("/api/develop/logs/files", get(get_files))
}

async fn get_uri(uri: &str) -> (StatusCode, String) {
    let response = app()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .expect("response body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn assert_marker_hidden(status: StatusCode, body: &str, marker: &str, uri: &str) {
    assert!(
        !body.contains(marker),
        "{uri} returned a file from outside the log root (status {status})"
    );
}

fn content_uri(date: &str, file: &str) -> String {
    format!("/api/develop/logs/content?date={date}&file={file}")
}

fn files_uri(date: &str) -> String {
    format!("/api/develop/logs/files?date={date}")
}

#[tokio::test(flavor = "current_thread")]
async fn in_root_log_is_readable_without_credentials() {
    let fix = Fixture::create();
    let uri = content_uri("2026-12/1401", INSIDE_NAME);
    let (status, body) = get_uri(&uri).await;
    assert!(
        status.is_success(),
        "a log file inside the log root must stay readable, got {status}: {body}"
    );
    assert!(
        body.contains(INSIDE_MARKER),
        "response did not contain the in-root log"
    );
    fix.assert_outside_files_unchanged();
    let _ = fix.log_root;
}

#[tokio::test(flavor = "current_thread")]
async fn parent_segments_in_date_do_not_read_outside_the_log_root() {
    let fix = Fixture::create();
    let uris = [
        content_uri("../outside", OUTSIDE_NAME),
        content_uri("2026-12/1401/../../..", &format!("outside/{OUTSIDE_NAME}")),
        content_uri("../logroot-extra", PREFIX_NAME),
    ];
    for uri in uris {
        let (status, body) = get_uri(&uri).await;
        assert_marker_hidden(status, &body, OUTSIDE_MARKER, &uri);
        assert_marker_hidden(status, &body, PREFIX_MARKER, &uri);
        fix.assert_outside_files_unchanged();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn parent_segments_in_file_do_not_read_outside_the_log_root() {
    let fix = Fixture::create();
    let uris = [
        content_uri("2026-12/1401", &format!("../../../outside/{OUTSIDE_NAME}")),
        content_uri("2026-12", &format!("1401/../../../outside/{OUTSIDE_NAME}")),
        content_uri(
            "2026-12/1401",
            &format!("../../../logroot-extra/{PREFIX_NAME}"),
        ),
    ];
    for uri in uris {
        let (status, body) = get_uri(&uri).await;
        assert_marker_hidden(status, &body, OUTSIDE_MARKER, &uri);
        assert_marker_hidden(status, &body, PREFIX_MARKER, &uri);
        fix.assert_outside_files_unchanged();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn absolute_parameters_do_not_read_outside_the_log_root() {
    let fix = Fixture::create();
    let outside_dir = fix
        .outside_file
        .parent()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let outside_file = fix.outside_file.to_str().unwrap().to_string();
    let prefix_dir = fix.prefix_file.parent().unwrap().to_str().unwrap().to_string();
    let uris = [
        content_uri("2026-12/1401", &outside_file),
        content_uri(&outside_dir, OUTSIDE_NAME),
        content_uri(&outside_file, ""),
        content_uri(&prefix_dir, PREFIX_NAME),
    ];
    for uri in uris {
        let (status, body) = get_uri(&uri).await;
        assert_marker_hidden(status, &body, OUTSIDE_MARKER, &uri);
        assert_marker_hidden(status, &body, PREFIX_MARKER, &uri);
        fix.assert_outside_files_unchanged();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn percent_encoded_separators_do_not_escape_the_log_root() {
    let fix = Fixture::create();

    let encoded_inside = content_uri("2026-12%2F1401", INSIDE_NAME);
    let (status, body) = get_uri(&encoded_inside).await;
    assert!(
        status.is_success() && body.contains(INSIDE_MARKER),
        "a percent-encoded in-root date must still reach the handler ({status})"
    );

    let uris = [
        content_uri("..%2Foutside", OUTSIDE_NAME),
        content_uri("..%2Flogroot-extra", PREFIX_NAME),
        content_uri(
            "2026-12%2F1401",
            &format!("..%2F..%2F..%2Foutside%2F{OUTSIDE_NAME}"),
        ),
        content_uri("%2e%2e%2foutside", OUTSIDE_NAME),
    ];
    for uri in uris {
        let (status, body) = get_uri(&uri).await;
        assert_marker_hidden(status, &body, OUTSIDE_MARKER, &uri);
        assert_marker_hidden(status, &body, PREFIX_MARKER, &uri);
        fix.assert_outside_files_unchanged();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn symlink_under_the_log_root_does_not_read_outside_files() {
    let fix = Fixture::create();
    let uris = [
        content_uri("2026-12/1401", "alias.txt"),
        content_uri("jump", OUTSIDE_NAME),
    ];
    for uri in uris {
        let (status, body) = get_uri(&uri).await;
        assert_marker_hidden(status, &body, OUTSIDE_MARKER, &uri);
        fix.assert_outside_files_unchanged();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn in_root_listing_stays_inside_and_outside_dates_are_not_listed() {
    let fix = Fixture::create();

    let inside = files_uri("2026-12/1401");
    let (status, body) = get_uri(&inside).await;
    assert!(
        status.is_success() && body.contains(INSIDE_NAME),
        "in-root date folder should list {INSIDE_NAME}, got {status}: {body}"
    );
    assert!(
        !body.contains(OUTSIDE_NAME) && !body.contains(PREFIX_NAME),
        "in-root listing included a file from outside the log root"
    );

    let encoded_inside = files_uri("2026-12%2F1401");
    let (status, body) = get_uri(&encoded_inside).await;
    assert!(
        status.is_success() && body.contains(INSIDE_NAME),
        "a percent-encoded in-root date should still list {INSIDE_NAME} ({status})"
    );

    let outside_dir = fix
        .outside_file
        .parent()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let prefix_dir = fix.prefix_file.parent().unwrap().to_str().unwrap().to_string();
    let uris = [
        files_uri("../outside"),
        files_uri("../logroot-extra"),
        files_uri("2026-12/1401/../../../outside"),
        files_uri("jump"),
        files_uri(&outside_dir),
        files_uri(&prefix_dir),
        files_uri("..%2Foutside"),
    ];
    for uri in uris {
        let (status, body) = get_uri(&uri).await;
        assert!(
            !body.contains(OUTSIDE_NAME) && !body.contains(PREFIX_NAME),
            "{uri} listed a file outside the log root (status {status})"
        );
        fix.assert_outside_files_unchanged();
    }
}
