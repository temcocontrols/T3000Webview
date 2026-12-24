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
fn fallback_config() -> Value {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_leaves_branding_empty_and_names_the_running_exe() {
        let cfg = fallback_config();
        assert_eq!(cfg["action"], "APP_CONFIG_RES");
        // Empty fields = "the web UI keeps its own default".
        assert_eq!(cfg["AppTitleString"], "");
        assert_eq!(cfg["AppConfigName"], "");
        let exe = cfg["AppExeOutputName"].as_str().unwrap_or("");
        if !host::app_name().is_empty() {
            assert!(exe.ends_with(".exe"), "exe name should be <stem>.exe, got {exe:?}");
        }
    }

    #[test]
    fn host_values_win_and_empty_values_fall_back() {
        let full = Resolved {
            source: "ffi",
            config: json!({
                "AppTitleString": "T1111 Building Automation System",
                "AppExeOutputName": "T1111.exe",
                "Version": "2019.3.8.0",
                "Locale": 1033
            }),
        };
        assert_eq!(full.title(), "T1111 Building Automation System");
        assert_eq!(full.exe_name(), "T1111.exe");
        assert_eq!(full.str_field("Version"), Some("2019.3.8.0"));

        let empty = Resolved { source: "fallback", config: json!({}) };
        assert_eq!(empty.title(), host::app_name());
        assert_eq!(empty.exe_name(), format!("{}.exe", host::app_name()));
    }

    #[test]
    fn resolved_serialises_as_source_plus_config() {
        let v = serde_json::to_value(Resolved { source: "ffi", config: json!({"AppTitleString": "X"}) }).unwrap();
        assert_eq!(v["source"], "ffi");
        assert_eq!(v["config"]["AppTitleString"], "X");
    }
}
