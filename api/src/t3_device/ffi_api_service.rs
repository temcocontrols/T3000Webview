// T3000 FFI API Service - Simple middleware for HTTP to FFI calls
// This service provides simple HTTP endpoints that pass JSON messages to T3000 FFI
// - Minimal middleware: receives HTTP requests, calls FFI, returns response
// - All message formatting and response parsing handled in TypeScript layer
// - Simple pass-through architecture for easy WebSocket/FFI switching

use std::os::raw::c_char;
use std::collections::HashMap;
use axum::{
    extract::State,
    http::StatusCode,
    response::Json,
    routing::post,
    Router,
};
use serde_json::Value as JsonValue;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use once_cell::sync::Lazy;
use crate::error::Error;
use crate::logging::logger::ServiceLogger;
use crate::app_state::T3AppState;
use crate::logging::service::emit_app_log;

/* ------------------------------------------------------------------
   FFI reply decoding.

   The C++ side returns the reply through CT2A(), i.e. system-ANSI bytes
   (CP_ACP), while this buffer is read as UTF-8. Decoding it with
   from_utf8_lossy() collapsed every byte >= 0x80 to U+FFFD - that is where
   the U+FFFD characters in point descriptions/labels came from. The bytes are
   now converted explicitly, so device text survives (0xFF -> U+00FF).
   ------------------------------------------------------------------ */

/// CP1252 byte -> char (0x80..=0x9F has five undefined slots).
fn cp1252_char(b: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
        '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}',
        '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
        '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];

    match b {
        0x00..=0x7F => b as char,
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as char, // 0xA0..=0xFF are U+00A0..=U+00FF
    }
}

/// Decode the C++ FFI reply buffer into a String.
///
/// UTF-8 is expected once T3000 emits UTF-8 across the FFI boundary. Older
/// builds return ANSI, which must not be silently destroyed by a lossy UTF-8
/// decode - it is decoded as CP1252 instead (byte-lossless for this path).
fn decode_ffi_reply(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(error) => {
            if let Ok(mut logger) = ServiceLogger::api() {
                logger.info(&format!(
                    "FFI reply is not valid UTF-8 (first bad byte at {}); decoded as CP1252. \
                     Old T3000 build - see the UTF-8 FFI boundary fix in BacnetWebView_Exports.cpp",
                    error.valid_up_to()
                ));
            }
            bytes.iter().map(|&b| cp1252_char(b)).collect()
        }
    }
}

/* ------------------------------------------------------------------
   Device point strings.

   description/label are fixed-width device fields with no room for a
   terminator, and an unset field is 0xFF-filled (erased flash on the newer
   ESP32 products such as T3-LB-ESP) or 0x00-filled on older ones. After the
   CP1252 decode above a 0xFF byte shows up as U+00FF, so it can be treated
   as end-of-text: "yyyyy..." -> "" and "AHU-1yyyy..." -> "AHU-1".
   ------------------------------------------------------------------ */

/// True for characters that mean "the rest of this field is not text":
///
/// * `U+FFFD` - what a UTF-8 decoder (and the C++ JSON writer) substitutes for an
///   invalid byte, i.e. the device's `0xFF` "unset" fill;
/// * `U+00FF` - the same byte after the CP1252 fallback decode above;
/// * `U+E000..=U+F8FF` - Private Use Area, what the Chinese ANSI code page (936)
///   substitutes for `0xFF`. The native T3000 grids show those code points, but no
///   font has a glyph for them, which is why they look empty there.
fn is_text_terminator(c: char) -> bool {
    c == '\u{FF}' || c == '\u{FFFD}' || ('\u{E000}'..='\u{F8FF}').contains(&c)
}

/// Device fixed-width string -> displayable text (empty when unset).
fn normalize_device_text(raw: &str) -> String {
    // Cut at the first "not text" marker, then drop control characters: the result is
    // what the native T3000 grid shows for the same record.
    let end = raw.find(is_text_terminator).unwrap_or(raw.len());

    raw[..end]
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

/// Apply `normalize_device_text` to the description/label of every point
/// record contained in a reply, whatever shape the reply has.
fn normalize_device_strings(value: &mut JsonValue) {
    match value {
        JsonValue::Object(map) => {
            if map.contains_key("description") || map.contains_key("label") {
                for field in ["description", "label"] {
                    if let Some(JsonValue::String(text)) = map.get_mut(field) {
                        *text = normalize_device_text(text.as_str());
                    }
                }
            }

            for child in map.values_mut() {
                normalize_device_strings(child);
            }
        }
        JsonValue::Array(items) => {
            for item in items.iter_mut() {
                normalize_device_strings(item);
            }
        }
        _ => {}
    }
}

/// Pending realtime trendlog flows awaiting their batch_save step.
/// action=15 (LOGGING_DATA) stores a TRENDLOG_POLL flow here when called via HTTP.
/// Keyed by (panel_id, serial_number). Entries older than 60 s are reaped on
/// the next insert so they don't stay stuck as "running" forever.
pub static PENDING_REALTIME_FLOWS: Lazy<tokio::sync::Mutex<HashMap<(i32, i32), (crate::logging::flow::FlowHandle, std::time::Instant)>>> =
    Lazy::new(|| tokio::sync::Mutex::new(HashMap::new()));

/// One captured action=17 GET_WEBVIEW_LIST call, waiting to be replayed as a
/// `ffi_poll_*` step in the next TRENDLOG_POLL flow for this serial_number.
/// `sendPeriodicBatchRequest` in TrendLogChart.vue fires up to 3 parallel
/// action=17 calls per interval (one per entry type: OUT / IN / VAR).
pub struct PendingFfiPollStep {
    pub step_name: String,   // "ffi_poll_out" | "ffi_poll_in" | "ffi_poll_var"
    pub elapsed_ms: i64,
    pub message: String,
    pub detail: String,      // full prettified request + response written to disk via step_ffi
    pub inserted_at: std::time::Instant,
}

/// Accumulated action=17 steps per poll_cycle_id, drained by
/// `save_realtime_trendlog_batch` when it builds the TRENDLOG_POLL flow.
pub static PENDING_ACTION17_STEPS: Lazy<tokio::sync::Mutex<HashMap<String, Vec<PendingFfiPollStep>>>> =
    Lazy::new(|| tokio::sync::Mutex::new(HashMap::new()));

// FFI function type
type BacnetWebViewHandleWebViewMsgFn = unsafe extern "C" fn(action: i32, msg: *mut c_char, len: i32) -> i32;

// Global function pointer
static mut BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN: Option<BacnetWebViewHandleWebViewMsgFn> = None;
static mut T3000_LOADED: bool = false;
static T3000_LOADED_AT: OnceLock<Instant> = OnceLock::new();

fn action17_warmup_active() -> bool {
    if let Some(loaded_at) = T3000_LOADED_AT.get() {
        return loaded_at.elapsed() < Duration::from_secs(4);
    }
    false
}

fn action4_warmup_active() -> bool {
    if let Some(loaded_at) = T3000_LOADED_AT.get() {
        return loaded_at.elapsed() < Duration::from_secs(3);
    }
    false
}

/// Global FFI serialization lock — shared across ALL FFI call sites (HTTP, sync service, trendlog refresh).
/// Uses std::sync::Mutex so it works in both async and spawn_blocking contexts.
pub fn ffi_call_lock() -> &'static Mutex<()> {
    static FFI_CALL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    FFI_CALL_LOCK.get_or_init(|| Mutex::new(()))
}

/// Try to acquire the FFI lock with a timeout (default 60s).
/// Prevents deadlock when a prior C++ FFI call in spawn_blocking hangs.
pub fn ffi_call_lock_timeout(timeout_secs: u64) -> Option<std::sync::MutexGuard<'static, ()>> {
    let lock = ffi_call_lock();
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match lock.try_lock() {
            Ok(guard) => return Some(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                if Instant::now() > deadline {
                    eprintln!("FFI lock acquisition timed out after {}s — prior C++ call may be stuck", timeout_secs);
                    return None;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(std::sync::TryLockError::Poisoned(p)) => {
                eprintln!("FFI lock was poisoned — recovering");
                return Some(p.into_inner());
            }
        }
    }
}

/// One reusable FFI message buffer. Every call is serialized by `ffi_call_lock()`,
/// so a single buffer is safe — and it stops the DLL from allocating (and aborting
/// on) a fresh 10 MB block per call inside a 32-bit host.
fn ffi_buffer() -> &'static Mutex<Vec<u8>> {
    static FFI_BUFFER: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();
    FFI_BUFFER.get_or_init(|| Mutex::new(Vec::new()))
}

/// Caps how many FFI calls may hold a blocking thread at once. Each one keeps its
/// thread while it waits for the global FFI lock; uncapped, that queue grew to
/// hundreds of threads (2 MB of reserved stack each) inside the 32-bit T3000 host.
fn ffi_inflight() -> &'static tokio::sync::Semaphore {
    static FFI_INFLIGHT: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    FFI_INFLIGHT.get_or_init(|| tokio::sync::Semaphore::new(4))
}

/// Private bytes of the host process, in MB. T3000.exe is 32-bit: once the ~2 GB
/// address space is used up (or too fragmented for a 10 MB block) an allocation
/// failure aborts the whole application, so the number matters when diagnosing.
fn process_memory_mb() -> Option<u64> {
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

    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(handle: isize, counters: *mut ProcessMemoryCounters, cb: u32) -> i32;
    }

    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
    };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 {
        None
    } else {
        Some(counters.pagefile_usage as u64 / (1024 * 1024))
    }
}

/// Simple FFI API Service - middleware only
pub struct T3000FfiApiService {
    pub max_buffer_size: usize,
}

impl Default for T3000FfiApiService {
    fn default() -> Self {
        Self::new()
    }
}

impl T3000FfiApiService {
    pub fn new() -> Self {
        Self {
            max_buffer_size: 10485760, // 10MB buffer (increased from 8KB to handle large graphics data)
        }
    }

    /// Load T3000 FFI function
    fn load_t3000_function() -> bool {
        unsafe {
            if T3000_LOADED {
                return std::ptr::addr_of!(BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN)
                    .read()
                    .is_some();
            }

            let mut api_logger = ServiceLogger::api().unwrap_or_else(|_| ServiceLogger::new("fallback_api").unwrap());

            /* The host is the exe that loaded this DLL. Its name is build-specific
               (AppOutputName — T3000.exe, T1111.exe, …), so resolve the export on the
               running process module. Never open "T3000.exe" from disk here: inside a
               T1111.exe process that maps a second copy of the app as a module, with its
               own globals and MFC/CRT state, and the first FFI call dies inside it. */
            if let Some(addr) = crate::host::host_export("BacnetWebView_HandleWebViewMsg") {
                api_logger.info(&format!(
                    "API Service - BacnetWebView_HandleWebViewMsg found in the host exe ({})",
                    crate::host::app_name()
                ));
                BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN = Some(std::mem::transmute(addr));
                T3000_LOADED = true;
                let _ = T3000_LOADED_AT.set(Instant::now());
                return true;
            }

            // Standalone / dev server (not hosted by the app): load a sibling exe that
            // exports the entry — any *.exe in this folder, whatever it is called.
            if let Some((_module, addr)) =
                crate::host::load_host_export_from_sibling("BacnetWebView_HandleWebViewMsg")
            {
                api_logger.info("API Service - BacnetWebView_HandleWebViewMsg loaded from a sibling exe");
                BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN = Some(std::mem::transmute(addr));
                T3000_LOADED = true;
                let _ = T3000_LOADED_AT.set(Instant::now());
                return true;
            }

            api_logger.error("API Service - BacnetWebView_HandleWebViewMsg not found: not hosted by the app and no sibling exe exports it");
            T3000_LOADED = true;
            false
        }
    }

    /// Simple FFI call - just pass the message to C++
    pub async fn call_ffi(&self, message: &str) -> Result<String, Error> {
        let mut api_logger = ServiceLogger::api().unwrap_or_else(|_| ServiceLogger::new("fallback_api").unwrap());

        // Parse the JSON to extract the action number
        api_logger.info(&format!("Parsing message JSON: {}", message));

        let action = match serde_json::from_str::<serde_json::Value>(message) {
            Ok(json) => {
                api_logger.info("JSON parsed successfully");

                // Log the full JSON structure
                api_logger.info(&format!("Full JSON: {}", serde_json::to_string_pretty(&json).unwrap_or_default()));

                // Support BOTH patterns:
                // 1. Top-level action: {"action": 0, "panelId": 123} (trendlog_webmsg_service)
                // 2. Nested action: {"header": {...}, "message": {"action": 4}} (TransportTesterPage)
                let action_field = json.get("action")  // Try top level first
                    .or_else(|| {
                        // If not found, try nested in "message" field
                        json.get("message").and_then(|m| m.get("action"))
                    });

                api_logger.info(&format!("action field found: {:?}", action_field));

                // Try to convert to i64
                let action_value = action_field.and_then(|a| a.as_i64()).unwrap_or(0) as i32;
                api_logger.info(&format!("action value extracted: {}", action_value));

                action_value
            }
            Err(e) => {
                api_logger.error(&format!("Failed to parse JSON: {}", e));
                0
            }
        };

        // tracing (not ServiceLogger: its info()/warn()/error() drop the future and
        // never write) so the number is actually in the log when a call fails.
        tracing::info!(
            "[FFI] action {} -> calling C++ (host private bytes: {} MB)",
            action,
            process_memory_mb().map(|m| m.to_string()).unwrap_or_else(|| "?".to_string())
        );
        let max_buffer_size = self.max_buffer_size;
        let message_owned = message.to_string();

        // Waiting for the FFI lock inside `spawn_blocking` parks a whole thread per
        // caller. Under normal UI load that piled up hundreds of threads, and in a
        // 32-bit host the reserved stacks alone exhausted the address space (thread
        // creation then failed with "Not enough memory resources"). Queue here
        // instead — an async semaphore wait costs no thread.
        let permit = match tokio::time::timeout(
            Duration::from_secs(120),
            ffi_inflight().acquire(),
        )
        .await
        {
            Ok(Ok(permit)) => permit,
            Ok(Err(_)) => {
                return Err(Error::ServerError("FFI queue is closed".to_string()));
            }
            Err(_) => {
                return Err(Error::ServerError(
                    "Timed out after 120s waiting for a free FFI slot — a device call is stuck"
                        .to_string(),
                ));
            }
        };

        // Run heavy FFI work on blocking pool so request handling threads stay responsive.
        let spawned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let _guard = ffi_call_lock_timeout(60)
                .ok_or_else(|| Error::ServerError("FFI lock timed out — prior C++ call may be stuck".to_string()))?;

            unsafe {
                if !Self::load_t3000_function() {
                    return Err(Error::ServerError("T3000 FFI functions not loaded".to_string()));
                }

                // Guard first-load startup window: C++ can assert on early Action 17 calls
                // right after DLL/reload. Fail fast so frontend retries instead of crashing T3000.exe.
                if action == 17 && action17_warmup_active() {
                    let warmup = serde_json::json!({
                        "error": "T3000 initialization in progress, please retry shortly",
                        "code": "T3000_WARMUP"
                    })
                    .to_string();
                    return Ok((-1, warmup.len(), warmup));
                }

                // Guard startup window: GET_PANELS_LIST has been observed to
                // hit vector assertions in T3000.exe when called too early.
                if action == 4 && action4_warmup_active() {
                    let warmup = serde_json::json!({
                        "error": "T3000 panel data still initializing, retry shortly",
                        "code": "T3000_PANELS_WARMUP"
                    })
                    .to_string();
                    return Ok((-1, warmup.len(), warmup));
                }

                if let Some(func) = BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN {
                    let input_bytes = message_owned.as_bytes();

                    if input_bytes.len() >= max_buffer_size {
                        return Err(Error::ServerError("Input message too large for buffer".to_string()));
                    }

                    // Reuse one buffer and grow it fallibly. `vec![0; 10 MB]` on every
                    // call fails hard when the 32-bit host is low on memory
                    // (handle_alloc_error → __fastfail → T3000.exe disappears with no
                    // error), so reserve first and report a tool error instead.
                    let shared = ffi_buffer();
                    let mut buf_guard = shared.lock().unwrap_or_else(|e| e.into_inner());
                    let buffer: &mut Vec<u8> = &mut buf_guard;
                    if buffer.len() < max_buffer_size {
                        if buffer.try_reserve_exact(max_buffer_size - buffer.len()).is_err() {
                            return Err(Error::ServerError(format!(
                                "Not enough memory for the {} MB FFI buffer (host private bytes: {} MB). \
                                 T3000.exe is a 32-bit process — restart T3000 and retry",
                                max_buffer_size / (1024 * 1024),
                                process_memory_mb().map(|m| m.to_string()).unwrap_or_else(|| "?".to_string())
                            )));
                        }
                        buffer.resize(max_buffer_size, 0);
                    }
                    // The reply is read as a C string, so the tail must stay zeroed
                    // (a reused buffer still holds the previous, longer reply).
                    buffer.fill(0);

                    // Copy input message into buffer
                    buffer[..input_bytes.len()].copy_from_slice(input_bytes);

                    // Call FFI - buffer contains input, will be modified to contain output
                    let result = func(
                        action,
                        buffer.as_mut_ptr() as *mut c_char,
                        buffer.len() as i32,
                    );

                    match result {
                        code if code >= 0 => {
                            // Non-negative codes (0, 1, 2, etc.) are success or "no data" states
                            // Extract response from buffer
                            let null_pos = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
                            let response = decode_ffi_reply(&buffer[..null_pos]);
                            Ok((code, null_pos, response))
                        }
                        -2 => Err(Error::ServerError("MFC application not initialized".to_string())),
                        -1 => {
                            // C++ returned -1, but buffer may contain error JSON (e.g., device offline)
                            let null_pos = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
                            let response = decode_ffi_reply(&buffer[..null_pos]);
                            if !response.is_empty() && (response.starts_with('{') || response.starts_with('[')) {
                                Ok((-1, null_pos, response))
                            } else {
                                Err(Error::ServerError("FFI call returned error code: -1".to_string()))
                            }
                        }
                        code => Err(Error::ServerError(format!("FFI call returned error code: {}", code))),
                    }
                } else {
                    Err(Error::ServerError("FFI function not loaded".to_string()))
                }
            }
            })
        }));

        // A failed thread spawn (32-bit address space exhausted) used to panic the
        // request task and close the connection with no answer at all.
        let handle = match spawned {
            Ok(handle) => handle,
            Err(_) => {
                return Err(Error::ServerError(
                    "Could not start a worker thread — T3000 is low on memory. Restart T3000 and retry"
                        .to_string(),
                ));
            }
        };
        let ffi_result = handle
            .await
            .map_err(|e| Error::ServerError(format!("FFI blocking task join error: {}", e)))?;

        let (code, null_pos, response) = ffi_result?;
        if code == 0 {
            api_logger.info(&format!("FFI Success - {} bytes", null_pos));
        } else if code > 0 {
            api_logger.info(&format!("FFI returned code {} (no new data/empty result) - {} bytes", code, null_pos));
        } else {
            api_logger.info(&format!("FFI returned -1 with JSON response: {}", response));
        }

        if let Ok(response_json) = serde_json::from_str::<serde_json::Value>(&response) {
            let response_action = response_json.get("action")
                .and_then(|a| a.as_str())
                .unwrap_or("UNKNOWN");
            api_logger.info(&format!("C++ Response Action: {}", response_action));

            if code == 0 {
                api_logger.info(&format!("C++ Response: {}", serde_json::to_string_pretty(&response_json).unwrap_or_default()));
            }
        }

        Ok(response)
    }
}

/// Create FFI API routes
pub fn create_ffi_api_routes() -> Router<T3AppState> {
    Router::new()
        .route("/api/t3000/ffi/call", post(handle_ffi_call))
}

/// Simple HTTP endpoint - receives JSON message, calls FFI, returns response
async fn handle_ffi_call(
    State(app_state): State<T3AppState>,
    Json(payload): Json<JsonValue>
) -> Result<Json<JsonValue>, (StatusCode, Json<JsonValue>)> {
    // Convert payload to string for FFI call
    let message = payload.to_string();

    // Extract action for logging - support both top-level and nested patterns
    let action = payload.get("action")  // Try top level first (old services)
        .or_else(|| payload.get("message").and_then(|m| m.get("action")))  // Then nested (new TransportTesterPage)
        .and_then(|a| a.as_i64())
        .unwrap_or(0);

    // Emit activity-log entry for this FFI call (DB/file per policy)
    {
        let db = app_state.conn.lock().await;
        emit_app_log(
            &db,
            "info",
            "API_REQ",
            Some("ffi_api_service"),
            None,
            &format!("FFI request action={}", action),
            Some(&message),
        ).await;

        emit_app_log(
            &db,
            "info",
            "FFI_CALL",
            Some("ffi_api_service"),
            None,
            &format!("FFI call action={}", action),
            Some(&message),
        ).await;
    }

    let t0 = std::time::Instant::now();
    let service = T3000FfiApiService::new();

    match service.call_ffi(&message).await {
        Ok(response) => {
            {
                let db = app_state.conn.lock().await;
                emit_app_log(
                    &db,
                    "info",
                    "API_REQ",
                    Some("ffi_api_service"),
                    None,
                    &format!("FFI response action={}", action),
                    Some(&response),
                ).await;
            }

            // Flow logging for action=15 (LOGGING_DATA — trendlog realtime poll)
            // Starts a 2-step TRENDLOG_POLL flow; step 1 (batch_save) is logged
            // from save_realtime_trendlog_batch when the frontend sends the data.
            if action == 15 {
                let panel_id = payload.get("panelId").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let sn       = payload.get("serialNumber").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                // Count points returned: response may use { data: { device_data: [...] } } or
                // { data: [...] } depending on the action=17 response shape.
                let item_count: usize = serde_json::from_str::<serde_json::Value>(&response)
                    .ok()
                    .map(|j| {
                        // Shape 1: { data: { device_data: [...] } }
                        j.get("data")
                            .and_then(|d| d.get("device_data"))
                            .and_then(|dd| dd.as_array())
                            .map(|a| a.len())
                            // Shape 2: { data: [...] } (array of panels each with device_data)
                            .or_else(|| j.get("data").and_then(|d| d.as_array()).map(|devs| {
                                devs.iter()
                                    .filter_map(|d| d.get("device_data").and_then(|dd| dd.as_array()).map(|a| a.len()))
                                    .sum::<usize>()
                            }))
                            .unwrap_or(0)
                    })
                    .unwrap_or(0);
                let elapsed = t0.elapsed().as_millis() as i64;
                if let Ok(db) = crate::db_connection::establish_t3_device_connection().await
                    .map_err(|e| e.to_string()) {
                    let response_pretty = serde_json::from_str::<serde_json::Value>(&response)
                        .ok()
                        .and_then(|v| serde_json::to_string_pretty(&v).ok())
                        .unwrap_or_else(|| response.clone());
                    let ffi_detail = format!(
                        "// request: {}\n// response ({} items):\n{}",
                        message, item_count, response_pretty,
                    );
                    let fh = crate::logging::flow::FlowHandle::start(
                        &db, "TRENDLOG_CHART", "realtime", 2,
                        Some(&format!("panel={} device={} items={}", panel_id, sn, item_count)),
                    ).await;
                    fh.step_ffi(&db, "ffi_poll", "info", "ffi", "ok", elapsed,
                        &format!("{} items fetched (action=17) — panel={} device={}", item_count, panel_id, sn),
                        Some(&ffi_detail)).await;
                    // Store for batch_save step; share the same PENDING_REALTIME_FLOWS map.
                    {
                        let mut map = PENDING_REALTIME_FLOWS.lock().await;
                        if let Some((old_fh, _)) = map.remove(&(panel_id, sn)) {
                            old_fh.done(&db, "superseded").await;
                        }
                        let timeout = std::time::Duration::from_secs(60);
                        let stale_keys: Vec<(i32, i32)> = map
                            .iter()
                            .filter(|(_, (_, t))| t.elapsed() > timeout)
                            .map(|(k, _)| *k)
                            .collect();
                        for key in stale_keys {
                            if let Some((stale_fh, _)) = map.remove(&key) {
                                stale_fh.done(&db, "timeout").await;
                            }
                        }
                        map.insert((panel_id, sn), (fh, std::time::Instant::now()));
                    }
                }
            }

            // Flow logging for action=17 (GET_WEBVIEW_LIST — TrendLogChart.vue realtime sampling)
            // sendPeriodicBatchRequest fires up to 3 parallel action=17 calls per interval
            // (one each for entry types OUT=0, IN=1, VAR=2).  Each call is captured here;
            // save_realtime_trendlog_batch drains them and builds a TRENDLOG_POLL flow with
            // one ffi_poll_* step per call + one batch_save step.
            if action == 17 {
                let panel_id  = payload.get("panelId").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let sn        = payload.get("serialNumber").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let entry_type = payload.get("entryType").and_then(|v| v.as_i64()).unwrap_or(-1);
                // poll_cycle_id is generated by sendPeriodicBatchRequest in TrendLogChart.vue
                // and passed with every action=17 call in the same interval batch.
                // Fall back to sn if absent (older frontend builds).
                let poll_cycle_id: String = payload.get("poll_cycle_id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| sn.to_string());
                let step_name = match entry_type {
                    0 => "ffi_poll_out",
                    1 => "ffi_poll_in",
                    2 => "ffi_poll_var",
                    _ => "ffi_poll",
                };
                // Count device_data items in response: { data: { device_data: [...] } }
                let item_count: usize = serde_json::from_str::<serde_json::Value>(&response)
                    .ok()
                    .and_then(|j| j.get("data").and_then(|d| d.get("device_data"))
                        .and_then(|dd| dd.as_array()).map(|a| a.len()))
                    .unwrap_or(0);
                let elapsed = t0.elapsed().as_millis() as i64;
                let response_pretty = serde_json::from_str::<serde_json::Value>(&response)
                    .ok()
                    .and_then(|v| serde_json::to_string_pretty(&v).ok())
                    .unwrap_or_else(|| response.clone());
                let detail = format!(
                    "// request: {}\n// response ({} items):\n{}",
                    message, item_count, response_pretty,
                );
                let step_msg = format!(
                    "{} items — panel={} device={} entryType={}",
                    item_count, panel_id, sn, entry_type,
                );
                let mut map = PENDING_ACTION17_STEPS.lock().await;
                let steps = map.entry(poll_cycle_id).or_insert_with(Vec::new);
                // Reap stale slots (> 60 s) from a prior interval that never got a batch.
                let now = std::time::Instant::now();
                steps.retain(|s| now.duration_since(s.inserted_at).as_secs() < 60);
                steps.push(PendingFfiPollStep {
                    step_name: step_name.to_string(),
                    elapsed_ms: elapsed,
                    message: step_msg,
                    detail,
                    inserted_at: std::time::Instant::now(),
                });
            }

            // Try to parse response as JSON, otherwise return as string
            match serde_json::from_str::<JsonValue>(&response) {
                Ok(mut json_response) => {
                    // Device field strings may still be 0xFF-filled (unset) - present them as empty
                    normalize_device_strings(&mut json_response);
                    Ok(Json(json_response))
                },
                Err(_) => Ok(Json(serde_json::json!({
                    "status": "success",
                    "data": response,
                    "timestamp": chrono::Utc::now().to_rfc3339()
                })))
            }
        }
        Err(e) => {
            // Errors always go to DB regardless of policy
            {
                let db = app_state.conn.lock().await;
                emit_app_log(
                    &db,
                    "error",
                    "FFI_CALL",
                    Some("ffi_api_service"),
                    None,
                    &format!("FFI call failed action={}: {}", action, e),
                    None,
                ).await;
            }
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "status": "error",
                    "error": e.to_string(),
                    "timestamp": chrono::Utc::now().to_rfc3339()
                }))
            ))
        }
    }
}
