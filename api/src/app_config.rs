//! Build identity for the running exe: title, exe/control-DLL/log names, version, locale.
//!
//! The values come from `AppConfig.props`, compiled into the host exe as `MY_*` macros, and are
//! handed over by the C++ side through control message **action 23** (`APP_CONFIG` →
//! `APP_CONFIG_RES`). Nothing is hard-coded here: when the host does not answer (unit tests,
//! `cargo run`, an older exe) we return an object whose fields are empty — per the C++ contract
//! an empty property means "the web UI keeps its own default" — and tag the answer with
//! `source: "fallback"` so the caller can tell the two apart.
//!
//! HTTP surface:
//!   * `GET  /api/app-config`         — cached answer (`source: "ffi"` once the host replied)
//!   * `POST /api/app-config/refresh` — re-read from the host now

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::routing::{get, post};
use axum::{Json, Router};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::app_state::T3AppState;
use crate::host;
use crate::t3_device::ffi_api_service::T3000FfiApiService;

/// Control message that asks the C++ side for its build identity.
const APP_CONFIG_ACTION: i32 = 23;
/// How long a single FFI read may take before we give up and answer with the fallback.
const FFI_TIMEOUT: Duration = Duration::from_secs(3);
/// Minimum gap between two failed FFI attempts, so a UI that polls cannot hammer the FFI lock.
const RETRY_AFTER: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
struct Cached {
    config: Value,
    source: &'static str,
    at: Instant,
}

static CACHE: OnceLock<RwLock<Option<Cached>>> = OnceLock::new();

fn cache() -> &'static RwLock<Option<Cached>> {
    CACHE.get_or_init(|| RwLock::new(None))
}

/// Result of a lookup: the `APP_CONFIG_RES` object plus where it came from.
#[derive(Debug, Clone, Serialize)]
pub struct Resolved {
    /// `ffi` = answered by the host, `fallback` = host did not answer (fields are empty).
    pub source: &'static str,
    /// The `APP_CONFIG_RES` object as sent by C++ (keys are PascalCase, e.g. `AppTitleString`).
    pub config: Value,
}

impl Resolved {
    /// A string field of the config (`Some("")` when the host sent no value).
    pub fn str_field(&self, key: &str) -> Option<&str> {
        self.config.get(key).and_then(|v| v.as_str())
    }

    /// Display title for this build: `AppTitleString`, else the running exe's stem.
    pub fn title(&self) -> String {
        match self.str_field("AppTitleString") {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => host::app_name(),
        }
    }

    /// `T3000.exe` / `T1111.exe` — `AppExeOutputName`, else the running exe's file name.
    pub fn exe_name(&self) -> String {
        match self.str_field("AppExeOutputName") {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => format!("{}.exe", host::app_name()),
        }
    }
}

/// The answer used when the host cannot be asked. Empty fields tell the web UI to keep its own
/// defaults; the exe name still comes from the running process so it is never wrong.
pub fn fallback_config() -> Value {
    let stem = host::app_name();
    json!({
        "action": "APP_CONFIG_RES",
        "AppOutputName": stem,
        "AppOutputString": stem,
        "AppExeOutputName": if stem.is_empty() { String::new() } else { format!("{}.exe", stem) },
        "AppControlDllNameString": "",
        "AppLogNameString": "",
        "AppTitleString": "",
        "AppConfigName": "",
        "AppUpdateString": "",
        "Version": "",
        "Locale": 0,
    })
}

/// Ask the host for its build identity (control message 23). `None` when it cannot be reached or
/// answers with anything else than `APP_CONFIG_RES`.
async fn fetch_from_host() -> Option<Value> {
    let service = T3000FfiApiService::new();
    let request = format!("{{\"action\":{}}}", APP_CONFIG_ACTION);
    let response = match tokio::time::timeout(FFI_TIMEOUT, service.call_ffi(&request)).await {
        Ok(Ok(text)) => text,
        Ok(Err(e)) => {
            tracing::debug!("[app_config] action 23 not answered by host: {}", e);
            return None;
        }
        Err(_) => {
            tracing::debug!("[app_config] action 23 timed out after {:?}", FFI_TIMEOUT);
            return None;
        }
    };

    let value: Value = match serde_json::from_str(response.trim()) {
        Ok(v) => v,
        Err(e) => {
            tracing::debug!("[app_config] action 23 reply is not JSON: {}", e);
            return None;
        }
    };
    if value.get("action").and_then(|a| a.as_str()) != Some("APP_CONFIG_RES") {
        tracing::debug!("[app_config] unexpected action-23 reply: {}", value);
        return None;
    }
    Some(value)
}

/// Re-read the identity from the host. Keeps a previously successful answer if the host stops
/// answering (the values cannot change while the process lives).
pub async fn refresh() -> Resolved {
    let fetched = fetch_from_host().await;

    let mut guard = cache().write().await;
    let previous = guard.clone();

    let resolved = match fetched {
        Some(config) => Resolved { source: "ffi", config },
        None => match previous {
            // Never downgrade a real answer to the fallback.
            Some(ref p) if p.source == "ffi" => Resolved { source: "ffi", config: p.config.clone() },
            _ => Resolved { source: "fallback", config: fallback_config() },
        },
    };

    *guard = Some(Cached { config: resolved.config.clone(), source: resolved.source, at: Instant::now() });
    resolved
}

/// Cached answer. A missing cache triggers a read; a failed read is retried at most every
/// [`RETRY_AFTER`] so the FFI lock is not hammered while the host is still starting up.
pub async fn current() -> Resolved {
    {
        let guard = cache().read().await;
        if let Some(ref c) = *guard {
            let fresh_enough = c.source == "ffi" || c.at.elapsed() < RETRY_AFTER;
            if fresh_enough {
                return Resolved { source: c.source, config: c.config.clone() };
            }
        }
    }
    refresh().await
}

/// Startup helper: keep asking the host until it answers (the FFI is not ready the instant the
/// DLL loads). Runs in the background — nothing blocks on it.
pub async fn prefetch() {
    for attempt in 0..10u32 {
        let resolved = refresh().await;
        if resolved.source == "ffi" {
            tracing::info!(
                "[app_config] build identity from host: title='{}' exe='{}' version='{}'",
                resolved.str_field("AppTitleString").unwrap_or("/"),
                resolved.str_field("AppExeOutputName").unwrap_or("/"),
                resolved.str_field("Version").unwrap_or("/"),
            );
            return;
        }
        tokio::time::sleep(Duration::from_millis(1500 * (attempt as u64 + 1).min(4))).await;
    }
    tracing::warn!("[app_config] host never answered action 23 — serving fallback identity");
}

/// Cached identity without calling the host (the start-up prefetch fills the cache). Never blocks.
pub fn snapshot() -> Resolved {
    match cache().try_read() {
        Ok(guard) => match *guard {
            Some(ref cached) => Resolved { source: cached.source, config: cached.config.clone() },
            None => Resolved { source: "fallback", config: fallback_config() },
        },
        Err(_) => Resolved { source: "fallback", config: fallback_config() },
    }
}

/// `(title, name, exe)` of this build, or `None` when the host never answered (or sent nothing),
/// in which case the shipped "T3000" wording stays.
fn brand_values(cfg: &Resolved) -> Option<(String, String, String)> {
    if cfg.source != "ffi" {
        return None;
    }
    let field = |key: &str| cfg.str_field(key).unwrap_or("").trim().to_string();
    let title = field("AppTitleString");
    let mut name = field("AppOutputName");
    if name.is_empty() {
        name = field("AppOutputString");
    }
    let exe = field("AppExeOutputName");
    if title.is_empty() && name.is_empty() && exe.is_empty() {
        return None;
    }
    Some((title, name, exe))
}

/// Product name of this build (`AppOutputName`, else `AppOutputString`), or the shipped
/// "T3000" when the host has not answered yet — for text that names the app itself rather
/// than quoting the shipped wording.
pub fn app_name() -> String {
    let cfg = snapshot();
    brand_values(&cfg)
        .map(|(_, name, _)| name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "T3000".to_string())
}

/// Slug of this build's product name (`t3000`, `t22222` …) — the namespace for exported
/// Brick/TTL/JSON-LD, the MCP client name and the HTTP user agents.
pub fn app_slug() -> String {
    let slug = slugify(&app_name());
    if slug.is_empty() {
        "t3000".to_string()
    } else {
        slug
    }
}

pub fn slugify(value: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
            pending_dash = false;
        } else {
            pending_dash = true;
        }
    }
    out
}

/// Whole-word `T3000` that is a product name — not `T3000_*`, `T3000x`, `T3000-x`, `T3000.db`.
fn replace_product_word(text: &str, name: &str) -> String {
    const NEEDLE: &str = "T3000";
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        if text[i..].starts_with(NEEDLE) {
            let before_ok = match text[..i].chars().next_back() {
                Some(ch) => !(ch.is_alphanumeric() || ch == '_' || ch == '-'),
                None => true,
            };
            let mut after = text[i + NEEDLE.len()..].chars();
            let after_ok = match after.next() {
                None => true,
                Some(ch) if ch.is_alphanumeric() || ch == '_' || ch == '-' => false,
                Some('.') => !matches!(after.next(), Some(c) if c.is_alphanumeric() || c == '_'),
                Some(_) => true,
            };
            if before_ok && after_ok {
                out.push_str(name);
                i += NEEDLE.len();
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn brand_prose(text: &str, title: &str, name: &str, exe: &str) -> String {
    let mut out = text.to_string();
    if !title.is_empty() {
        out = out.replace("T3000 Building Automation System", title);
    }
    if !exe.is_empty() {
        out = out.replace("T3000.exe", exe);
    }
    if !name.is_empty() {
        out = replace_product_word(&out, name);
        // Heading anchors: a branded heading has a new slug, keep `#t3000-…` links pointing at it.
        let slug = slugify(name);
        if !slug.is_empty() && slug != "t3000" {
            out = out.replace("#t3000-", &format!("#{}-", slug));
        }
    }
    out
}

/// The same word swap the in-app documentation page applies (`docBranding.ts`):
/// "T3000 Building Automation System" → `AppTitleString`, "T3000.exe" → `AppExeOutputName`,
/// whole-word "T3000" → `AppOutputName`, `#t3000-…` anchors → `#<slug>-…`.
///
/// Prose only: fenced code and inline code are untouched (inline code keeps everything except the
/// exe file name); `T3000.db`, `T3000_*`, `/api/t3000` and `t3000_*` stay literal. Returns the
/// text unchanged when the host has not answered, so the shipped docs keep their "T3000" wording.
pub fn brand_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let Some((title, name, exe)) = brand_values(&snapshot()) else {
        return text.to_string();
    };
    brand_text_with(text, &title, &name, &exe)
}

/// Pure part of [`brand_text`]: `title`/`name`/`exe` are the values of the running build.
pub fn brand_text_with(text: &str, title: &str, name: &str, exe: &str) -> String {
    if text.is_empty() {
        return String::new();
    }

    static CODE_SPAN: OnceLock<Regex> = OnceLock::new();
    let code_span = CODE_SPAN
        .get_or_init(|| Regex::new("(?s)```.*?```|`[^`\\n]*`").expect("code span regex"));
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for found in code_span.find_iter(text) {
        out.push_str(&brand_prose(&text[last..found.start()], title, name, exe));
        let segment = found.as_str();
        if segment.starts_with("```") || exe.is_empty() {
            out.push_str(segment);
        } else {
            out.push_str(&segment.replace("T3000.exe", exe));
        }
        last = found.end();
    }
    out.push_str(&brand_prose(&text[last..], title, name, exe));
    out
}

/// Search terms a user might type for this build, mapped to the wording the shipped docs use:
/// searching "t1111" should find the pages that say "T3000".
pub fn doc_query_aliases() -> Vec<(String, String)> {
    let Some((_, name, _)) = brand_values(&snapshot()) else {
        return Vec::new();
    };
    let alias = name.trim().to_lowercase();
    if alias.is_empty() || alias == "t3000" {
        return Vec::new();
    }
    vec![(alias, "t3000".to_string())]
}

async fn get_app_config() -> Json<Resolved> {
    Json(current().await)
}
async fn post_refresh_app_config() -> Json<Resolved> {
    Json(refresh().await)
}

/// `GET /api/app-config` + `POST /api/app-config/refresh`.
pub fn app_config_routes() -> Router<T3AppState> {
    Router::new()
        .route("/api/app-config", get(get_app_config))
        .route("/api/app-config/refresh", post(post_refresh_app_config))
}
