//! Fault analysis must not retain a device's full trend history for one request.
//!
//! `POST /api/fdd/analyze` and MCP `t3000_fdd_analyze` both pass a caller-supplied
//! `range_hours` into `fdd::analyze` → `series::load_series`. That loader selects
//! every `TRENDLOG_DATA_DETAIL` row at or after the window start and inserts each
//! one into an in-memory map. These tests fail while that working set grows with
//! the stored history, and pass once a single request is refused or bounded.
//!
//! A short series inside the default window must still come back whole, so a fix
//! cannot be "return nothing" or "reject every analysis".
//!
//! Not covered here: `POST /api/ai/chat` can reach the same MCP tool only after a
//! model round-trip, so the caller does not supply `range_hours` directly.
//! `TrendlogDataService::execute_history_query` is a different reader and already
//! applies its own row cap.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use chrono::{Duration, Utc};
use sea_orm::{ConnectionTrait, DatabaseConnection, Statement};
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::fdd;
use t3_webview_api::mcp::create_mcp_routes;

const SERIAL: i32 = 4242;
/// Absent on purpose: analysis still loads history before it filters rules.
const ABSENT_RULE: &str = "__no-such-fdd-rule__";

static DB_SEQ: AtomicU64 = AtomicU64::new(0);

#[tokio::test]
async fn short_history_inside_the_default_window_is_analyzed_in_full() {
    let rows = 96usize;
    let db = seed_history(rows, Duration::hours(23), Duration::minutes(1)).await;
    let kept = analyze_kept(&db, 48).await;
    assert_eq!(
        kept, rows,
        "a short trend history inside a normal window must be analyzed in full, got {kept} of {rows}"
    );
}

#[tokio::test]
async fn analyze_does_not_retain_a_history_sized_series() {
    // Attack path: a very large rangeHours covers years of stored samples.
    assert_growth_is_bounded("fdd::analyze", "multi-year history, oversized window", 400, 20_000).await;
    // Same loader, no LIMIT: a dense series that already sits inside the default
    // 24h window must not grow without a bound either.
    assert_growth_is_bounded("fdd::analyze", "dense history inside 24h", 0, 24).await;
}

#[tokio::test]
async fn unauthenticated_post_analyze_does_not_retain_a_history_sized_series() {
    assert_http_growth_is_bounded("multi-year history, oversized window", 400, 20_000).await;
    assert_http_growth_is_bounded("dense history inside 24h", 0, 24).await;
}

#[tokio::test]
async fn unauthenticated_mcp_analyze_does_not_retain_a_history_sized_series() {
    assert_mcp_growth_is_bounded("multi-year history, oversized window", 400, 20_000).await;
    assert_mcp_growth_is_bounded("dense history inside 24h", 0, 24).await;
}

/// Retained samples must not track added history.
///
/// `growth * 4 < added` means less than a quarter of the extra stored rows
/// showed up in the result. Loading the table (or a fixed fraction of a longer
/// and longer window) fails. A refusal, a row cap, or a window small enough
/// that the extra rows are outside it passes.
fn assert_retained_does_not_track_history(
    entry: &str,
    scenario: &str,
    small_stored: usize,
    small_kept: usize,
    large_stored: usize,
    large_kept: usize,
) {
    let added = large_stored - small_stored;
    let growth = large_kept.saturating_sub(small_kept);
    assert!(
        growth.saturating_mul(4) < added,
        "{entry} / {scenario}: samples retained grew by {growth} when stored trend rows grew by {added} \
         (retained {small_kept} of {small_stored}, then {large_kept} of {large_stored}). \
         One fault-analysis request must not keep a working set that tracks the device trend history"
    );
}

async fn assert_growth_is_bounded(entry: &str, scenario: &str, span_days: i64, range_hours: u64) {
    const SMALL: usize = 3_000;
    const LARGE: usize = 12_000;
    let oldest = if span_days == 0 {
        Duration::seconds(LARGE as i64 + 120)
    } else {
        Duration::days(span_days)
    };
    let newest = Duration::minutes(1);
    let small_db = seed_history(SMALL, oldest, newest).await;
    let large_db = seed_history(LARGE, oldest, newest).await;
    let small_kept = analyze_kept(&small_db, range_hours).await;
    let large_kept = analyze_kept(&large_db, range_hours).await;
    assert_retained_does_not_track_history(entry, scenario, SMALL, small_kept, LARGE, large_kept);
}

async fn assert_http_growth_is_bounded(scenario: &str, span_days: i64, range_hours: u64) {
    const SMALL: usize = 3_000;
    const LARGE: usize = 12_000;
    let oldest = if span_days == 0 {
        Duration::seconds(LARGE as i64 + 120)
    } else {
        Duration::days(span_days)
    };
    let newest = Duration::minutes(1);
    let small_kept = http_kept(SMALL, oldest, newest, range_hours).await;
    let large_kept = http_kept(LARGE, oldest, newest, range_hours).await;
    assert_retained_does_not_track_history(
        "POST /api/fdd/analyze",
        scenario,
        SMALL,
        small_kept,
        LARGE,
        large_kept,
    );
}

async fn assert_mcp_growth_is_bounded(scenario: &str, span_days: i64, range_hours: u64) {
    const SMALL: usize = 3_000;
    const LARGE: usize = 12_000;
    let oldest = if span_days == 0 {
        Duration::seconds(LARGE as i64 + 120)
    } else {
        Duration::days(span_days)
    };
    let newest = Duration::minutes(1);
    let small_kept = mcp_kept(SMALL, oldest, newest, range_hours).await;
    let large_kept = mcp_kept(LARGE, oldest, newest, range_hours).await;
    assert_retained_does_not_track_history(
        "MCP t3000_fdd_analyze",
        scenario,
        SMALL,
        small_kept,
        LARGE,
        large_kept,
    );
}

/// `Ok` → samples retained. A client error or an engine error is a refusal
/// (nothing from the history was returned). A 5xx is not a bound.
async fn analyze_kept(db: &DatabaseConnection, range_hours: u64) -> usize {
    match fdd::analyze(db, SERIAL, "AHU-1", range_hours, &[ABSENT_RULE.to_string()]).await {
        Ok(body) => sample_count(&body),
        Err(err) => {
            assert!(
                !err.to_lowercase().contains("no such table") && !err.to_lowercase().contains("syntax"),
                "analysis failed while preparing the trend history, not because the window was bounded: {err}"
            );
            0
        }
    }
}

async fn http_kept(rows: usize, oldest: Duration, newest: Duration, range_hours: u64) -> usize {
    let db = seed_history(rows, oldest, newest).await;
    let app = fdd_router(db);
    let request = Request::builder()
        .method("POST")
        .uri("/api/fdd/analyze")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "serialNumber": SERIAL,
                "equipment": "AHU-1",
                "rangeHours": range_hours,
                "ruleIds": [ABSENT_RULE],
            })
            .to_string(),
        ))
        .unwrap();
    let response = app.oneshot(request).await.expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .expect("body");
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if status.is_success() {
        return sample_count(&body);
    }
    assert!(
        status.is_client_error(),
        "POST /api/fdd/analyze returned {status} for {rows} stored rows: {body}"
    );
    let _ = status;
    0
}

async fn mcp_kept(rows: usize, oldest: Duration, newest: Duration, range_hours: u64) -> usize {
    let db = seed_history(rows, oldest, newest).await;
    let app = create_mcp_routes().with_state(app_state(db));
    let request = Request::builder()
        .method("POST")
        .uri("/api/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .body(Body::from(
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "t3000_fdd_analyze",
                    "arguments": {
                        "serial_number": SERIAL,
                        "equipment": "AHU-1",
                        "range_hours": range_hours,
                        "rules": [ABSENT_RULE],
                    }
                }
            })
            .to_string(),
        ))
        .unwrap();
    let response = app.oneshot(request).await.expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .expect("body");
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return 0;
    }
    assert!(
        status.is_success(),
        "POST /api/mcp tools/call returned {status}: {body}"
    );
    if body.pointer("/result/isError").and_then(|v| v.as_bool()) == Some(true) {
        let message = body
            .pointer("/result/content/0/text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(
            !message.to_lowercase().contains("no such table") && !message.to_lowercase().contains("syntax"),
            "MCP analyze failed while preparing the trend history: {message}"
        );
        return 0;
    }
    let text = body
        .pointer("/result/content/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let parsed: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    sample_count(&parsed)
}

fn sample_count(body: &Value) -> usize {
    body.get("sample_count")
        .and_then(|v| v.as_u64())
        .unwrap_or_else(|| panic!("analysis response missing sample_count: {body}")) as usize
}

fn fdd_router(db: DatabaseConnection) -> Router {
    t3_webview_api::fdd::routes::create_fdd_routes().with_state(app_state(db))
}

fn app_state(db: DatabaseConnection) -> T3AppState {
    let shared = Arc::new(Mutex::new(db));
    T3AppState {
        conn: shared.clone(),
        t3_device_conn: Some(shared.clone()),
        local_config_conn: Some(shared),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    }
}

async fn seed_history(rows: usize, oldest_age: Duration, newest_age: Duration) -> DatabaseConnection {
    assert!(rows >= 2, "need at least two samples");
    let db = open_db().await;
    exec(
        &db,
        "CREATE TABLE HAYSTACK_POINT_TAGS (
            serial_number INTEGER NOT NULL,
            point_type TEXT NOT NULL,
            point_index TEXT NOT NULL,
            point_id TEXT NOT NULL,
            tag_name TEXT NOT NULL
        )",
    )
    .await;
    exec(
        &db,
        "CREATE TABLE TRENDLOG_DATA (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            SerialNumber INTEGER NOT NULL,
            PanelId INTEGER NOT NULL,
            PointId TEXT NOT NULL,
            PointIndex INTEGER NOT NULL,
            PointType TEXT NOT NULL
        )",
    )
    .await;
    exec(
        &db,
        "CREATE TABLE TRENDLOG_DATA_DETAIL (
            ParentId INTEGER NOT NULL,
            Value TEXT NOT NULL,
            LoggingTime_Fmt TEXT NOT NULL
        )",
    )
    .await;
    exec(
        &db,
        &format!(
            "INSERT INTO HAYSTACK_POINT_TAGS (serial_number, point_type, point_index, point_id, tag_name)
             VALUES ({SERIAL}, 'INPUT', '1', 'IN1', 'supply'),
                    ({SERIAL}, 'INPUT', '1', 'IN1', 'temp')"
        ),
    )
    .await;
    exec(
        &db,
        &format!(
            "INSERT INTO TRENDLOG_DATA (SerialNumber, PanelId, PointId, PointIndex, PointType)
             VALUES ({SERIAL}, 1, 'IN1', 1, 'INPUT')"
        ),
    )
    .await;
    let parent_id = db
        .query_one(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            format!("SELECT id FROM TRENDLOG_DATA WHERE SerialNumber = {SERIAL} LIMIT 1"),
        ))
        .await
        .expect("parent id query")
        .expect("parent row")
        .try_get::<i64>("", "id")
        .expect("parent id");

    let stamps = timestamps(rows, oldest_age, newest_age);
    assert_eq!(stamps.len(), rows);
    exec(&db, "BEGIN").await;
    for chunk in stamps.chunks(400) {
        let values = chunk
            .iter()
            .map(|ts| format!("({parent_id}, '70.0', '{ts}')"))
            .collect::<Vec<_>>()
            .join(",");
        exec(
            &db,
            &format!("INSERT INTO TRENDLOG_DATA_DETAIL (ParentId, Value, LoggingTime_Fmt) VALUES {values}"),
        )
        .await;
    }
    exec(&db, "COMMIT").await;
    db
}

fn timestamps(rows: usize, oldest_age: Duration, newest_age: Duration) -> Vec<String> {
    let now = Utc::now();
    let newest = now - newest_age;
    let oldest = now - oldest_age;
    let span = (newest - oldest).num_seconds().max(1);
    let step = span / (rows as i64 - 1);
    assert!(
        step >= 1,
        "span of {span}s cannot give {rows} unique timestamps"
    );
    (0..rows)
        .map(|i| {
            let ts = oldest + Duration::seconds(step * i as i64);
            ts.format("%Y-%m-%d %H:%M:%S").to_string()
        })
        .collect()
}

async fn open_db() -> DatabaseConnection {
    let n = DB_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("fdd-trend-load-{}-{n}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let mut opt = sea_orm::ConnectOptions::new(url);
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    sea_orm::Database::connect(opt).await.expect("open sqlite")
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute(Statement::from_string(sea_orm::DatabaseBackend::Sqlite, sql.to_owned()))
        .await
        .unwrap_or_else(|err| panic!("SQL failed: {err}\n{sql}"));
}
