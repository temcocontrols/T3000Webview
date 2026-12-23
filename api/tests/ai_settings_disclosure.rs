//! Stored AI provider secrets and external tool-server tokens must not be
//! readable by a caller who does not present credentials, and a settings
//! update must not copy the provider secret into the service log.
//!
//! Requests are sent with no `Authorization` header. A non-secret marker
//! proves a successful read returned the stored record. The secret values
//! below are placeholders, not real credentials.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::response::Response;
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::Layer;

use t3_webview_api::ai::create_ai_routes;
use t3_webview_api::ai::session_store::{self, load_ai_settings, save_ai_settings};
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::constants::get_ai_sessions_path;

const PROVIDER_SECRET: &str = "ai-provider-secret-placeholder";
const PROVIDER_MARKER: &str = "disclosure-probe-model";
const MCP_TOKEN: &str = "mcp-server-token-placeholder";
const MCP_SERVER_ID: &str = "disclosure-probe-server";
const LOG_SECRET: &str = "ai-provider-log-placeholder";
const LOG_CANARY: &str = "settings-log-canary";

/// Settings path, tool-server file, and the process-wide client manager.
static ENV_LOCK: Mutex<()> = Mutex::new(());

struct LogCapture {
    lines: Arc<Mutex<String>>,
}

struct LineVisitor<'a> {
    out: &'a mut String,
}

impl Visit for LineVisitor<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write;
        let _ = write!(self.out, "{}={:?} ", field.name(), value);
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.out.push_str(field.name());
        self.out.push('=');
        self.out.push_str(value);
        self.out.push(' ');
    }
}

impl<S> Layer<S> for LogCapture
where
    S: tracing::Subscriber,
{
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let mut line = String::new();
        event.record(&mut LineVisitor { out: &mut line });
        let mut buf = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        buf.push_str(&line);
        buf.push('\n');
    }
}

fn lock_env() -> std::sync::MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn use_isolated_runtime(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "t3-ai-disclosure-{}-{}-{}",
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
        conn: std::sync::Arc::new(tokio::sync::Mutex::new(db.clone())),
        t3_device_conn: Some(std::sync::Arc::new(tokio::sync::Mutex::new(db.clone()))),
        local_config_conn: Some(std::sync::Arc::new(tokio::sync::Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    create_ai_routes().with_state(state)
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response: Response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let header_text: String = response
        .headers()
        .iter()
        .filter_map(|(_, value)| value.to_str().ok())
        .collect::<Vec<_>>()
        .join(" ");
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body");
    let body = format!("{}\n{}", header_text, String::from_utf8_lossy(&bytes));
    (status, body)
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

fn denied(status: StatusCode) -> bool {
    status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN
}

fn assert_secret_hidden(status: StatusCode, body: &str, secret: &str, marker: &str, what: &str) {
    assert!(
        !body.contains(secret),
        "unauthenticated {what} disclosed the stored secret"
    );
    if denied(status) {
        return;
    }
    assert!(
        status.is_success(),
        "unauthenticated {what} returned {status} without the stored record"
    );
    assert!(
        body.contains(marker),
        "unauthenticated {what} did not return the stored record"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_settings_read_does_not_disclose_provider_secret() {
    let _guard = lock_env();
    let runtime = use_isolated_runtime("settings");
    let stored = json!({
        "provider": "anthropic",
        "model": PROVIDER_MARKER,
        "endpoint": "https://example.invalid/v1",
        "api_key": PROVIDER_SECRET
    });
    save_ai_settings(&stored).expect("operator settings must be stored");
    let loaded = load_ai_settings().expect("stored settings must load");
    assert_eq!(
        loaded.get("model").and_then(|v| v.as_str()),
        Some(PROVIDER_MARKER),
        "settings file was not the record under test"
    );

    let app = router().await;
    let (status, body) = send(&app, request("GET", "/api/ai/settings", None)).await;
    assert_secret_hidden(
        status,
        &body,
        PROVIDER_SECRET,
        PROVIDER_MARKER,
        "GET /api/ai/settings",
    );

    let _ = std::fs::remove_dir_all(runtime);
}

#[tokio::test(flavor = "current_thread")]
async fn unauthenticated_mcp_server_list_does_not_disclose_server_token() {
    let _guard = lock_env();
    let runtime = use_isolated_runtime("mcp");
    let app = router().await;

    let server = json!({
        "id": MCP_SERVER_ID,
        "name": "Tool server",
        "url": "http://127.0.0.1:9/mcp",
        "api_key": MCP_TOKEN,
        "enabled": false
    });
    let (post_status, post_body) =
        send(&app, request("POST", "/api/ai/mcp-servers", Some(&server))).await;
    assert!(
        !post_body.contains(MCP_TOKEN),
        "unauthenticated POST /api/ai/mcp-servers disclosed the tool-server token"
    );

    if post_status.is_success() {
        let saved = std::fs::read_to_string(get_ai_sessions_path().join("mcp-servers.json"))
            .expect("saving a tool server must retain it");
        assert!(
            saved.contains(MCP_SERVER_ID),
            "saving a tool server did not retain the server record"
        );
    } else {
        assert!(
            denied(post_status),
            "tool-server save returned {post_status}"
        );
        let path = get_ai_sessions_path().join("mcp-servers.json");
        if let Ok(saved) = std::fs::read_to_string(&path) {
            assert!(
                !saved.contains(MCP_TOKEN),
                "a refused tool-server save wrote the token"
            );
        }
        let config = t3_webview_api::ai::mcp_client::McpServerConfig {
            id: MCP_SERVER_ID.to_string(),
            name: "Tool server".to_string(),
            url: "http://127.0.0.1:9/mcp".to_string(),
            api_key: Some(MCP_TOKEN.to_string()),
            enabled: false,
        };
        session_store::save_mcp_servers(&[config]).expect("stored tool server");
    }

    let mut listed = None;
    for _ in 0..40 {
        let (status, body) = send(&app, request("GET", "/api/ai/mcp-servers", None)).await;
        if denied(status) || body.contains(MCP_SERVER_ID) || body.contains(MCP_TOKEN) {
            listed = Some((status, body));
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (status, body) = listed.expect("tool-server list never returned the stored server");
    assert_secret_hidden(
        status,
        &body,
        MCP_TOKEN,
        MCP_SERVER_ID,
        "GET /api/ai/mcp-servers",
    );

    let _ = std::fs::remove_dir_all(runtime);
}

#[tokio::test(flavor = "current_thread")]
async fn settings_update_does_not_record_provider_secret_in_the_log() {
    let _guard = lock_env();
    let runtime = use_isolated_runtime("log");
    let lines = Arc::new(Mutex::new(String::new()));
    let subscriber = tracing_subscriber::registry().with(LogCapture {
        lines: lines.clone(),
    });
    let _default = tracing::subscriber::set_default(subscriber);

    tracing::info!("{LOG_CANARY}");
    let settings = json!({
        "provider": "anthropic",
        "model": PROVIDER_MARKER,
        "endpoint": "https://example.invalid/v1",
        "api_key": LOG_SECRET
    });
    let app = router().await;
    let (status, body) = send(&app, request("PUT", "/api/ai/settings", Some(&settings))).await;
    assert!(
        !body.contains(LOG_SECRET),
        "unauthenticated PUT /api/ai/settings disclosed the provider secret"
    );
    if !status.is_success() {
        assert!(denied(status), "settings update returned {status}");
        if let Ok(saved) = std::fs::read_to_string(get_ai_sessions_path().join("settings.json")) {
            assert!(
                !saved.contains(LOG_SECRET),
                "a refused settings update wrote the provider secret"
            );
        }
    }

    let captured = lines.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert!(
        captured.contains(LOG_CANARY),
        "log capture did not record the canary event"
    );
    assert!(
        !captured.contains(LOG_SECRET),
        "settings update wrote the provider secret to the service log"
    );

    drop(_default);
    let _ = std::fs::remove_dir_all(runtime);
}
