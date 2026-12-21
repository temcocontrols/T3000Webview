//! The AI assistant may only dial the endpoint the operator saved through the
//! (host-only) settings page, and choosing where the server connects must be
//! refused for callers that are not on the host machine.
//!
//! No `ConnectInfo` is attached here, which is what a request from another
//! machine looks like to the host-only guard: the guarded routes must refuse
//! it, and a URL in a chat request must never be dialled.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tower::ServiceExt;

use t3_webview_api::ai::create_ai_routes;
use t3_webview_api::ai::session_store::save_ai_settings;
use t3_webview_api::app_state::T3AppState;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn lock_env() -> std::sync::MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn use_isolated_runtime(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "t3-ai-endpoint-{}-{}-{}",
        label,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp runtime dir");
    // SAFETY: every test in this file holds ENV_LOCK before calling this, and
    // the runtime path is process-global. No other test thread reads it.
    unsafe { std::env::set_var("TEMCO_T3000_PATH", &dir) };
    dir
}

async fn router() -> Router {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory database");
    let state = T3AppState {
        conn: Arc::new(tokio::sync::Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(tokio::sync::Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(tokio::sync::Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    create_ai_routes().with_state(state)
}

fn request(method: &str, uri: &str, body: Option<&Value>) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    let payload = if let Some(body) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    } else {
        Body::empty()
    };
    builder.body(payload).expect("request")
}

/// A loopback listener that only counts connections — stands in for any host
/// the assistant must not be pointed at.
async fn spy_listener() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((mut stream, _)) => {
                    counter.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.shutdown().await;
                }
                Err(_) => break,
            }
        }
    });
    (port, hits)
}

fn chat_body(provider: &str, endpoint: &str) -> Value {
    json!({
        "provider": provider,
        "model": "probe-model",
        "messages": [{ "role": "user", "content": "hi" }],
        "settings": { "endpoint": endpoint, "api_key": "" }
    })
}

#[tokio::test(flavor = "current_thread")]
async fn chat_never_dials_an_endpoint_from_the_request_body() {
    let _guard = lock_env();
    let runtime = use_isolated_runtime("request-url");
    // Settings configured for a different provider: the request below asks for
    // "local" with a URL of its own choosing — it must not be dialled.
    save_ai_settings(&json!({
        "provider": "anthropic",
        "model": "probe-model",
        "endpoint": "https://example.invalid/v1",
        "api_key": ""
    }))
    .expect("operator settings must be stored");

    let (port, hits) = spy_listener().await;
    let app = router().await;
    let body = chat_body("local", &format!("http://127.0.0.1:{port}/v1"));

    let response = app
        .clone()
        .oneshot(request("POST", "/api/ai/chat", Some(&body)))
        .await
        .expect("chat must answer");
    assert_eq!(response.status(), StatusCode::OK);

    let bytes = tokio::time::timeout(
        Duration::from_secs(10),
        axum::body::to_bytes(response.into_body(), 1024 * 1024),
    )
    .await
    .expect("the refused chat must close its stream")
    .expect("response body");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("not configured"),
        "unconfigured provider must be refused: {text}"
    );

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "the server dialled the URL supplied in the chat request"
    );

    let _ = std::fs::remove_dir_all(runtime);
}

#[tokio::test(flavor = "current_thread")]
async fn chat_dials_the_saved_endpoint() {
    let _guard = lock_env();
    let runtime = use_isolated_runtime("saved-url");
    let (port, hits) = spy_listener().await;
    let saved = format!("http://127.0.0.1:{port}/v1");
    save_ai_settings(&json!({
        "provider": "local",
        "model": "probe-model",
        "endpoint": saved,
        "api_key": ""
    }))
    .expect("operator settings must be stored");

    let app = router().await;
    // The request points somewhere else; the saved endpoint is what gets dialled.
    let body = chat_body("local", "http://127.0.0.1:1/elsewhere");
    let _response = app
        .clone()
        .oneshot(request("POST", "/api/ai/chat", Some(&body)))
        .await
        .expect("chat must answer");

    let mut reached = false;
    for _ in 0..50 {
        if hits.load(Ordering::SeqCst) > 0 {
            reached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        reached,
        "the saved endpoint was not dialled (the chat request must use the configured one)"
    );

    let _ = std::fs::remove_dir_all(runtime);
}

#[tokio::test(flavor = "current_thread")]
async fn url_choosing_routes_are_host_only() {
    let _guard = lock_env();
    let runtime = use_isolated_runtime("guarded");
    let (port, hits) = spy_listener().await;
    let app = router().await;
    let target = format!("http://127.0.0.1:{port}/mcp");

    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "POST",
            "/api/ai/mcp-servers/test",
            json!({ "url": target, "api_key": "probe-token" }),
        ),
        (
            "POST",
            "/api/ai/mcp-servers",
            json!({ "id": "probe", "name": "Probe", "url": target, "enabled": false }),
        ),
        (
            "PUT",
            "/api/ai/settings",
            json!({ "provider": "local", "model": "probe-model", "endpoint": target, "api_key": "" }),
        ),
        ("POST", "/api/ai/activate-mcp-server", json!({ "id": "probe" })),
    ];

    for (method, uri, body) in cases {
        let response = app
            .clone()
            .oneshot(request(method, uri, Some(&body)))
            .await
            .expect("router must respond");
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "{method} {uri} must be refused for a non-host caller"
        );
    }

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "a refused URL-choosing route contacted the target"
    );

    // Reading the settings is not gated — only choosing the URL is.
    let response = app
        .clone()
        .oneshot(request("GET", "/api/ai/settings", None))
        .await
        .expect("router must respond");
    assert_eq!(response.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(runtime);
}
