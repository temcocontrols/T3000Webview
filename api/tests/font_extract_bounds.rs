//! Security tests for POST /api/eez-studio/extract-font.
//!
//! The handler expands every caller-supplied code point into a vector and then
//! rasterizes that vector. These tests send the same JSON shape the font
//! extractor uses and assert two properties:
//!
//! - A span of tens of millions of code points is not materialized in memory
//!   and does not run to completion as a rasterization job.
//! - A normal ASCII span is still extracted.
//!
//! No `Authorization` header is sent. The route is mounted without auth.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::eez_studio::bridge_routes;

/// Inclusive spans of this width are far past any font the extractor is meant
/// to embed. 20_000_000 `u32`s are 80 MiB before FreeType allocates glyphs.
const ABUSIVE_SPAN: u64 = 20_000_000;

/// Growth below the expanded `u32` vector, and above parsing a symbols string.
const MAX_GROWTH_KIB: u64 = 48 * 1024;

fn lock_rss() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn vm_rss_kib() -> u64 {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/status").expect("read /proc/self/status");
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                return rest
                    .split_whitespace()
                    .next()
                    .expect("VmRSS value")
                    .parse()
                    .expect("VmRSS integer");
            }
        }
        panic!("VmRSS missing from /proc/self/status");
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
        }
        #[link(name = "psapi")]
        extern "system" {
            fn GetProcessMemoryInfo(
                process: *mut std::ffi::c_void,
                counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }
        unsafe {
            let mut counters = std::mem::zeroed::<ProcessMemoryCounters>();
            counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
            let ok = GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut counters,
                counters.cb,
            );
            assert!(ok != 0, "GetProcessMemoryInfo failed");
            (counters.working_set_size / 1024) as u64
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        panic!("resident-set measurement is implemented for linux and windows");
    }
}

async fn test_router() -> Router {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory sqlite");
    let state = T3AppState {
        conn: Arc::new(AsyncMutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(AsyncMutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(AsyncMutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    bridge_routes(Router::new()).with_state(state)
}

fn font_entry(source_bin_base64: &str, ranges: Vec<Value>) -> Value {
    json!({
        "source_bin_base64": source_bin_base64,
        "ranges": ranges
    })
}

fn range_item(range: Vec<u64>, symbols: &str) -> Value {
    json!({
        "range": range,
        "symbols": symbols
    })
}

fn request_body(font: Vec<Value>) -> Value {
    json!({
        "args": {
            "font": font,
            "size": 16,
            "bpp": 4,
            "no_compress": true,
            "lcd": false,
            "lcd_v": false,
            "no_kerning": true,
            "no_prefilter": false
        },
        "output": "ui_font_probe"
    })
}

/// POST the extract-font route with no credentials.
///
/// Returns status, elapsed time, and how far VmRSS rose while the handler ran.
/// The sampler watches the whole poll, including a handler that never awaits.
async fn post_extract(app: &Router, body: &Value) -> (StatusCode, Duration, u64) {
    let payload = body.to_string();
    let baseline = vm_rss_kib();
    let peak = Arc::new(AtomicU64::new(baseline));
    let stop = Arc::new(AtomicBool::new(false));
    let peak_thread = Arc::clone(&peak);
    let stop_thread = Arc::clone(&stop);
    let sampler = std::thread::spawn(move || {
        while !stop_thread.load(Ordering::Relaxed) {
            let current = vm_rss_kib();
            peak_thread.fetch_max(current, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(1));
        }
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/eez-studio/extract-font")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload))
        .expect("request");

    let started = Instant::now();
    // The expansion loop does not await, so a timeout cannot cancel it.
    // Bound the assertion instead: a refusal returns in well under this.
    let outcome = tokio::time::timeout(Duration::from_secs(20), app.clone().oneshot(request)).await;
    let elapsed = started.elapsed();
    stop.store(true, Ordering::Relaxed);
    sampler.join().expect("rss sampler");
    let growth = peak.load(Ordering::Relaxed).saturating_sub(baseline);

    let response = outcome
        .unwrap_or_else(|_| {
            panic!(
                "extract-font still running after {elapsed:?} with VmRSS +{growth} KiB; the span was expanded or rasterized"
            )
        })
        .expect("router response");
    (response.status(), elapsed, growth)
}

fn assert_span_not_materialized(label: &str, status: StatusCode, elapsed: Duration, growth: u64) {
    assert!(
        growth < MAX_GROWTH_KIB,
        "{label}: code points were materialized (VmRSS +{growth} KiB, status {status}, {elapsed:?}). \
         Refusing the span has to happen before the code-point vector is built"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "{label}: took {elapsed:?} (status {status}, VmRSS +{growth} KiB); \
         an oversized span must be rejected before rasterization"
    );
    let _ = status;
}

#[tokio::test]
async fn modest_ascii_span_is_extracted() {
    let _guard = lock_rss();
    let app = test_router().await;
    let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources/t3web/t3-eez/resources/eez-studio-assets/Roboto-Regular.ttf");
    let font_bytes = std::fs::read(&font_path).unwrap_or_else(|e| {
        panic!("read {}: {e}", font_path.display());
    });
    let b64 = base64_encode(&font_bytes);
    // 'A' through 'Z', matching the [from, to, mapped_from] triples the UI sends.
    let body = request_body(vec![font_entry(
        &b64,
        vec![range_item(vec![65, 90, 65], "")],
    )]);
    let (status, elapsed, growth) = post_extract(&app, &body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a 26-code-point span should be extracted (elapsed {elapsed:?}, VmRSS +{growth} KiB)"
    );
    assert!(
        growth < MAX_GROWTH_KIB,
        "modest span grew VmRSS by {growth} KiB"
    );

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/eez-studio/extract-font")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .expect("second extract");
    let bytes = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .expect("body");
    let parsed: Value = serde_json::from_slice(&bytes).expect("json");
    let glyphs = parsed["fontData"]["glyphs"]
        .as_array()
        .expect("fontData.glyphs");
    assert_eq!(
        glyphs.len(),
        26,
        "extractor should return one glyph per code point in 65..=90"
    );
}

#[tokio::test]
async fn single_wide_range_is_not_materialized() {
    let _guard = lock_rss();
    let app = test_router().await;
    let end = ABUSIVE_SPAN - 1;
    let body = request_body(vec![font_entry(
        "AAAA",
        vec![range_item(vec![0, end, 0], "")],
    )]);
    let (status, elapsed, growth) = post_extract(&app, &body).await;
    assert_span_not_materialized("single range [0, tens of millions)", status, elapsed, growth);
}

#[tokio::test]
async fn later_chunk_and_later_range_are_not_materialized() {
    let _guard = lock_rss();
    let app = test_router().await;
    // First triple is a normal ASCII span. The next triple, and a second
    // range object, are the abusive spans. A check of only the first triple
    // still materializes the rest.
    let end = ABUSIVE_SPAN - 1;
    let body = request_body(vec![font_entry(
        "AAAA",
        vec![
            range_item(vec![65, 90, 65, 0, end, 0], ""),
            range_item(vec![end + 1, end + ABUSIVE_SPAN, 0], ""),
        ],
    )]);
    let (status, elapsed, growth) = post_extract(&app, &body).await;
    assert_span_not_materialized("later chunks", status, elapsed, growth);
}

#[tokio::test]
async fn u64_end_that_truncates_to_a_wide_u32_span_is_not_materialized() {
    let _guard = lock_rss();
    let app = test_router().await;
    // `as u32` keeps the low 32 bits. This JSON integer is above u32::MAX and
    // its low bits are still a span of ABUSIVE_SPAN code points.
    let end = (1u64 << 32) + ABUSIVE_SPAN - 1;
    let body = request_body(vec![font_entry(
        "AAAA",
        vec![range_item(vec![0, end, 0], "")],
    )]);
    let (status, elapsed, growth) = post_extract(&app, &body).await;
    assert_span_not_materialized("truncated u64 end", status, elapsed, growth);
}

#[tokio::test]
async fn huge_symbols_string_is_not_materialized() {
    let _guard = lock_rss();
    let app = test_router().await;
    // Repeated scalars are appended before dedup, so a body well under the
    // 50 MiB limit still builds a tens-of-millions-long code-point vector.
    let symbols = "A".repeat(ABUSIVE_SPAN as usize);
    let body = request_body(vec![font_entry(
        "AAAA",
        vec![range_item(vec![65, 65, 65], &symbols)],
    )]);
    let (status, elapsed, growth) = post_extract(&app, &body).await;
    assert_span_not_materialized("symbols", status, elapsed, growth);
}

#[tokio::test]
async fn unsupported_size_and_bpp_are_refused() {
    let _guard = lock_rss();
    let app = test_router().await;
    let valid = || request_body(vec![font_entry("AAAA", vec![range_item(vec![65, 65, 65], "")])]);

    let mut body = valid();
    body["args"]["size"] = json!(100_000);
    let (status, _, _) = post_extract(&app, &body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a 100000 px font size must be refused");

    let mut body = valid();
    body["args"]["size"] = json!(0);
    let (status, _, _) = post_extract(&app, &body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a 0 px font size must be refused");

    let mut body = valid();
    body["args"]["bpp"] = json!(3);
    let (status, _, _) = post_extract(&app, &body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "3 bits per pixel is not a supported bpp");
}

#[tokio::test]
async fn large_font_size_shrinks_the_codepoint_budget() {
    let _guard = lock_rss();
    let app = test_router().await;
    let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources/t3web/t3-eez/resources/eez-studio-assets/Roboto-Regular.ttf");
    let b64 = base64_encode(&std::fs::read(&font_path).expect("read Roboto-Regular.ttf"));

    // 500 code points: inside the 32768 budget, but at 512 px every glyph is
    // ~512x512 bytes, far past the rasterized-pixel budget (128 code points).
    let mut body = request_body(vec![font_entry(
        &b64,
        vec![range_item(vec![0x21, 0x21 + 499, 0x21], "")],
    )]);
    body["args"]["size"] = json!(512);
    let (status, elapsed, growth) = post_extract(&app, &body).await;
    assert_eq!(
        status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "500 code points at 512 px must be refused ({elapsed:?}, VmRSS +{growth} KiB)"
    );
    assert!(growth < MAX_GROWTH_KIB, "the painted budget must refuse before rasterizing");

    // The same span at the normal 32 px size extracts.
    body["args"]["size"] = json!(32);
    let (status, elapsed, growth) = post_extract(&app, &body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "500 code points at 32 px must still extract ({elapsed:?}, VmRSS +{growth} KiB)"
    );
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | (bytes[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    if i < bytes.len() {
        let remaining = bytes.len() - i;
        let mut n = (bytes[i] as u32) << 16;
        if remaining == 2 {
            n |= (bytes[i + 1] as u32) << 8;
        }
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if remaining == 2 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        } else {
            out.push('=');
            out.push('=');
        }
    }
    out
}
