//! Logging policy: level filtering, size-capped rotation, and one log path.
//!
//! The API log used to be unbounded append, the level was fixed at INFO (so the
//! `debug!` calls in the codebase could never be switched on), and three
//! different writers opened the bare file name — i.e. relative to whatever the
//! process working directory happened to be. These tests pin the three fixes.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use t3_webview_api::server::{build_env_filter, debug_log_path, rotate_log_file};
use tracing_subscriber::filter::LevelFilter;

/// `build_env_filter` reads RUST_LOG from the process environment, which is
/// global to the test binary; serialize the tests that depend on it.
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn with_rust_log<T>(value: Option<&str>, body: impl FnOnce() -> T) -> T {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let previous = std::env::var("RUST_LOG").ok();
    match value {
        Some(v) => std::env::set_var("RUST_LOG", v),
        None => std::env::remove_var("RUST_LOG"),
    }
    let result = body();
    match previous {
        Some(v) => std::env::set_var("RUST_LOG", v),
        None => std::env::remove_var("RUST_LOG"),
    }
    result
}

#[test]
fn debug_flag_selects_the_debug_level() {
    let level = with_rust_log(None, || build_env_filter(true).max_level_hint());
    assert_eq!(
        level,
        Some(LevelFilter::DEBUG),
        "debug_log=1 must let the debug! calls through"
    );
}

#[test]
fn production_defaults_to_info() {
    let level = with_rust_log(None, || build_env_filter(false).max_level_hint());
    assert_eq!(
        level,
        Some(LevelFilter::INFO),
        "without debug_log the log must stay at info"
    );
}

#[test]
fn rust_log_overrides_the_debug_flag() {
    let level = with_rust_log(Some("warn"), || {
        build_env_filter(true).max_level_hint()
    });
    assert_eq!(
        level,
        Some(LevelFilter::WARN),
        "RUST_LOG must win over debug_log=1"
    );
}

#[test]
fn malformed_rust_log_falls_back_to_the_debug_flag() {
    let level = with_rust_log(Some("not a filter!!"), || {
        build_env_filter(false).max_level_hint()
    });
    assert_eq!(
        level,
        Some(LevelFilter::INFO),
        "a bad RUST_LOG must not disable logging"
    );
}

#[test]
fn log_path_is_absolute_and_named_for_support() {
    let path = debug_log_path();
    assert!(
        path.is_absolute() || path.components().count() > 1,
        "the log path must be rooted, not a bare file name: {path:?}"
    );
    assert_eq!(
        path.file_name().and_then(|n| n.to_str()),
        Some("t3-webview-api-dll.log"),
        "support asks customers for this exact file name"
    );
}

fn write_and_size(dir: &Path, name: &str, bytes: usize) {
    fs::create_dir_all(dir).expect("temp dir");
    fs::write(dir.join(name), vec![b'x'; bytes]).expect("seed file");
}

#[test]
fn rotation_keeps_the_live_file_when_it_is_small() {
    let dir = std::env::temp_dir().join(format!("t3-log-small-{}", std::process::id()));
    let path = dir.join("api.log");
    write_and_size(&dir, "api.log", 16);

    rotate_log_file(&path, 1024, 3);

    assert!(path.exists(), "a small log must not be rotated");
    assert!(!dir.join("api.log.1").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rotation_shifts_rolls_and_keeps_only_the_configured_count() {
    let dir = std::env::temp_dir().join(format!("t3-log-rotate-{}", std::process::id()));
    let path = dir.join("api.log");
    write_and_size(&dir, "api.log", 4096);
    write_and_size(&dir, "api.log.1", 11); // previous roll
    write_and_size(&dir, "api.log.2", 22);
    write_and_size(&dir, "api.log.3", 33); // oldest kept roll

    rotate_log_file(&path, 1024, 3);

    assert!(!path.exists(), "the oversized live log is moved aside");
    assert_eq!(fs::read(dir.join("api.log.1")).unwrap().len(), 4096);
    assert_eq!(fs::read(dir.join("api.log.2")).unwrap().len(), 11);
    assert_eq!(fs::read(dir.join("api.log.3")).unwrap().len(), 22);
    assert!(
        !dir.join("api.log.4").exists(),
        "rolls beyond the keep count are dropped, not created"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rotation_is_a_no_op_when_the_file_is_missing() {
    let dir = std::env::temp_dir().join(format!("t3-log-missing-{}", std::process::id()));
    let path = dir.join("api.log");

    rotate_log_file(&path, 1024, 3);

    assert!(
        !dir.exists(),
        "rotating a log that does not exist must not create anything"
    );
}

/// Wire the real pieces the way `init_tracing` does and check that a `debug!`
/// event actually lands in the file — and that it does not when the filter is at
/// info. This is the behaviour the old fixed-INFO subscriber silently lacked.
fn capture_subscriber(debug: bool, path: &Path) -> (impl tracing::Subscriber, impl Drop) {
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open log file");
    let (non_blocking, guard) = tracing_appender::non_blocking(file);
    let filter = with_rust_log(None, || build_env_filter(debug));
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_env_filter(filter)
        .with_writer(non_blocking)
        .finish();
    (subscriber, guard)
}

#[test]
fn debug_events_reach_the_file_when_debug_log_is_on() {
    let dir = std::env::temp_dir().join(format!("t3-log-write-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("api.log");

    let (subscriber, guard) = capture_subscriber(true, &path);
    tracing::subscriber::with_default(subscriber, || {
        tracing::debug!("rotation probe {}", 42);
    });
    drop(guard); // flush the non-blocking writer

    let text = fs::read_to_string(&path).expect("log written");
    assert!(
        text.contains("rotation probe 42"),
        "debug! must reach the file with debug_log=1, got: {text:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn debug_events_are_dropped_at_info_level() {
    let dir = std::env::temp_dir().join(format!("t3-log-quiet-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("api.log");

    let (subscriber, guard) = capture_subscriber(false, &path);
    tracing::subscriber::with_default(subscriber, || {
        tracing::debug!("should not be written");
        tracing::info!("kept");
    });
    drop(guard);

    let text = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        !text.contains("should not be written"),
        "debug! must stay out of a production log"
    );
    assert!(text.contains("kept"), "info! must still be written");

    let _ = fs::remove_dir_all(&dir);
}
