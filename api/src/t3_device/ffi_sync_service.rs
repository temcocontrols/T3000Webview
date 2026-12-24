// T3000 Main Service - Primary T3000 Building Automation Integration
// This is the main service that handles all T3000 functionality:
// - FFI calls to T3000 C++ functions (T3000_GetLoggingData)
// - Real-time data synchronization
// - Device discovery and management
// - WebSocket broadcasting for live updates
// - Database synchronization to webview_t3_device.db

use crate::db_connection::{establish_t3_device_connection, establish_device_conn_for_sync};
use crate::entity::t3_device::{
    devices, input_points, output_points, trendlog_data_detail, trendlog_data_sync_metadata,
    variable_points,
};
use crate::server_db::data_sync_service::{DataSyncMetadataService, InsertSyncMetadataRequest};
use crate::server_db::mssql_queries;
use crate::error::AppError;
use crate::logging::logger::ServiceLogger;
use crate::t3_device::trendlog_parent_cache::{ParentKey, TrendlogParentCache};
use once_cell::sync::OnceCell;
use sea_orm::*;
use sea_orm::sea_query::Expr;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::ffi::CString;
use std::os::raw::c_char;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::time::sleep;
use tracing::{debug, error, info, warn};
use winapi::shared::minwindef::HINSTANCE;
use winapi::um::libloaderapi::GetProcAddress;

// Runtime function pointer type for BacnetWebView_HandleWebViewMsg
type BacnetWebViewHandleWebViewMsgFn =
    unsafe extern "C" fn(action: i32, msg: *mut c_char, len: i32) -> i32;

// New FFI function types for accessing Device_Basic_Setting data
type GetDeviceBasicSettingsFn =
    unsafe extern "C" fn(panel_id: i32, buffer: *mut c_char, buffer_size: i32) -> i32;
type GetDeviceNetworkConfigFn =
    unsafe extern "C" fn(panel_id: i32, buffer: *mut c_char, buffer_size: i32) -> i32;

/// WebView message type enum matching C++ WEBVIEW_MESSAGE_TYPE
/// These numeric values MUST match the C++ enum exactly
#[repr(i32)]
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
#[allow(non_camel_case_types)]
pub enum WebViewMessageType {
    GET_PANEL_DATA = 0,
    GET_INITIAL_DATA = 1,
    SAVE_GRAPHIC_DATA = 2,
    UPDATE_ENTRY = 3,
    GET_PANELS_LIST = 4, // Used for lightweight device list
    GET_PANEL_RANGE_INFO = 5,
    GET_ENTRIES = 6,
    LOAD_GRAPHIC_ENTRY = 7,
    OPEN_ENTRY_EDIT_WINDOW = 8,
    SAVE_IMAGE = 9,
    SAVE_LIBRAY_DATA = 10,
    DELETE_IMAGE = 11,
    GET_SELECTED_DEVICE_INFO = 12,
    BIND_DEVICE = 13,
    SAVE_NEW_LIBRARY_DATA = 14,
    LOGGING_DATA = 15, // Used for full device data sync
    UPDATE_WEBVIEW_LIST = 16, // Used for updating full records (inputs/outputs/variables)
    GET_WEBVIEW_LIST = 17, // Used for refreshing data from device (inputs/outputs/variables)
    BACK_TO_DESKTOP = 18, // WEBVIEW button: restore + resize the T3000 window, close the browser we opened
}

// Global function pointers - will be loaded from T3000.exe at runtime
pub static mut BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN: Option<BacnetWebViewHandleWebViewMsgFn> = None;
static mut GET_DEVICE_BASIC_SETTINGS_FN: Option<GetDeviceBasicSettingsFn> = None;
static mut GET_DEVICE_NETWORK_CONFIG_FN: Option<GetDeviceNetworkConfigFn> = None;
static mut T3000_LOADED: bool = false;
static FFI_STARTUP_AT: OnceCell<Instant> = OnceCell::new();
const FFI_MIN_STARTUP_DELAY_SECS: u64 = 30;
/// Guards one-time T3000.exe load result write to Activity Log
static T3000_LOAD_LOGGED: AtomicBool = AtomicBool::new(false);

// Load the BacnetWebView_HandleWebViewMsg function from the current executable (T3000.exe)
pub unsafe fn load_t3000_function() -> bool {
    // Global startup guard for all FFI callers (not only sync service).
    // Runtime logs showed Action 4 (GET_PANELS_LIST) can be called before the sync service delay,
    // which can still hit C++ vector bounds assertions during T3000 startup.
    let startup_at = FFI_STARTUP_AT.get_or_init(Instant::now);
    let elapsed = startup_at.elapsed();
    if elapsed < Duration::from_secs(FFI_MIN_STARTUP_DELAY_SECS) {
        let wait = Duration::from_secs(FFI_MIN_STARTUP_DELAY_SECS) - elapsed;

        use crate::logging::logger::ServiceLogger;
        let mut init_logger = ServiceLogger::initialize()
            .unwrap_or_else(|_| ServiceLogger::new("fallback_init").unwrap());
        init_logger.warn(&format!(
            "? FFI startup guard active: waiting {} ms before first C++ call",
            wait.as_millis()
        ));

        std::thread::sleep(wait);
    }

    if T3000_LOADED {
        return std::ptr::addr_of!(BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN)
            .read()
            .is_some();
    }

    // Create logger for initialization operations
    use crate::logging::logger::ServiceLogger;
    let mut init_logger = ServiceLogger::initialize()
        .unwrap_or_else(|_| ServiceLogger::new("fallback_init").unwrap());

    // The host is the exe that loaded this DLL. Its name is build-specific
    // (AppOutputName — T3000.exe, T1111.exe, …), so resolve the exports on the running
    // process module. Never LoadLibraryA("T3000.exe") here: inside a branded build that
    // maps a second copy of the app into this process, with its own globals and MFC/CRT
    // state, and the first FFI call dies inside it.
    if let Some(addr) = crate::host::host_export("BacnetWebView_HandleWebViewMsg") {
        init_logger.info(&format!(
            "? BacnetWebView_HandleWebViewMsg found in the host exe ({})",
            crate::host::app_name()
        ));
        BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN = Some(std::mem::transmute(addr));

        // Optional exports — may be missing in older app versions.
        if let Some(a) = crate::host::host_export("GetDeviceBasicSettings") {
            init_logger.info("? Found GetDeviceBasicSettings in the host exe");
            GET_DEVICE_BASIC_SETTINGS_FN = Some(std::mem::transmute(a));
        } else {
            init_logger.warn("?? GetDeviceBasicSettings function not found - using fallback method");
        }
        if let Some(a) = crate::host::host_export("GetDeviceNetworkConfig") {
            init_logger.info("? Found GetDeviceNetworkConfig in the host exe");
            GET_DEVICE_NETWORK_CONFIG_FN = Some(std::mem::transmute(a));
        } else {
            init_logger.warn("?? GetDeviceNetworkConfig function not found - using fallback method");
        }

        T3000_LOADED = true;
        return true;
    }

    // Standalone / dev server (not hosted by the app): load a sibling exe that exports
    // the entry — found by content, not by file name.
    if let Some((sibling_module, addr)) =
        crate::host::load_host_export_from_sibling("BacnetWebView_HandleWebViewMsg")
    {
        init_logger.info("? BacnetWebView_HandleWebViewMsg loaded from a sibling exe");
        BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN = Some(std::mem::transmute(addr));

        let sibling = sibling_module as HINSTANCE;
        if let Ok(n) = CString::new("GetDeviceBasicSettings") {
            let p = GetProcAddress(sibling, n.as_ptr());
            if !p.is_null() {
                GET_DEVICE_BASIC_SETTINGS_FN = Some(std::mem::transmute(p));
            }
        }
        if let Ok(n) = CString::new("GetDeviceNetworkConfig") {
            let p = GetProcAddress(sibling, n.as_ptr());
            if !p.is_null() {
                GET_DEVICE_NETWORK_CONFIG_FN = Some(std::mem::transmute(p));
            }
        }

        T3000_LOADED = true;
        return true;
    }

    init_logger.error("? BacnetWebView_HandleWebViewMsg function not loaded: not hosted by the app and no sibling exe exports it");

    T3000_LOADED = true;
    false
}

/// Maximum time to wait for the FFI global lock before giving up.
const FFI_LOCK_TIMEOUT_SECS: u64 = 60;

// Re-export the timeout-based lock from t3_ffi_api_service for sync service use.
use crate::t3_device::ffi_api_service::ffi_call_lock_timeout as try_acquire_ffi_lock;

// Safe wrapper to call BacnetWebView_HandleWebViewMsg
fn call_handle_webview_msg(action: i32, buffer: &mut [u8]) -> Result<i32, String> {
    // Acquire the global FFI serialization lock with TIMEOUT.
    // Previously used .lock() which blocks forever - if a prior spawn_blocking
    // FFI call hangs, all subsequent calls deadlock waiting for the lock.
    let _guard = try_acquire_ffi_lock(FFI_LOCK_TIMEOUT_SECS)
        .ok_or_else(|| "FFI lock acquisition timed out - prior C++ FFI call may be stuck".to_string())?;
    unsafe {
        if !load_t3000_function() {
            return Err(
                "BacnetWebView_HandleWebViewMsg function not found in T3000.exe".to_string(),
            );
        }

        if let Some(func) = BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN {
            let result = func(
                action,
                buffer.as_mut_ptr() as *mut c_char,
                buffer.len() as i32,
            );
            Ok(result)
        } else {
            Err("BacnetWebView_HandleWebViewMsg function not loaded".to_string())
        }
    }
}

// Safe wrapper to call GetDeviceBasicSettings (new function)
fn call_get_device_basic_settings(panel_id: i32, buffer: &mut [u8]) -> Result<i32, String> {
    let _guard = try_acquire_ffi_lock(FFI_LOCK_TIMEOUT_SECS)
        .ok_or_else(|| "FFI lock acquisition timed out".to_string())?;
    unsafe {
        if !load_t3000_function() {
            return Err("T3000 functions not loaded".to_string());
        }

        if let Some(func) = GET_DEVICE_BASIC_SETTINGS_FN {
            let result = func(
                panel_id,
                buffer.as_mut_ptr() as *mut c_char,
                buffer.len() as i32,
            );
            Ok(result)
        } else {
            // Fallback: not an error, just means function not available in this T3000 version
            Ok(-1) // Signal that function is not available
        }
    }
}

// Safe wrapper to call GetDeviceNetworkConfig (new function)
fn call_get_device_network_config(panel_id: i32, buffer: &mut [u8]) -> Result<i32, String> {
    let _guard = try_acquire_ffi_lock(FFI_LOCK_TIMEOUT_SECS)
        .ok_or_else(|| "FFI lock acquisition timed out".to_string())?;
    unsafe {
        if !load_t3000_function() {
            return Err("T3000 functions not loaded".to_string());
        }

        if let Some(func) = GET_DEVICE_NETWORK_CONFIG_FN {
            let result = func(
                panel_id,
                buffer.as_mut_ptr() as *mut c_char,
                buffer.len() as i32,
            );
            Ok(result)
        } else {
            // Fallback: not an error, just means function not available in this T3000 version
            Ok(-1) // Signal that function is not available
        }
    }
}

/// Global main service instance
static MAIN_SERVICE: OnceCell<Arc<T3000MainService>> = OnceCell::new();

/// Global parent cache for trendlog split-table optimization
static TRENDLOG_PARENT_CACHE: OnceCell<TrendlogParentCache> = OnceCell::new();

/// Get or initialize the trendlog parent cache
fn get_trendlog_cache() -> &'static TrendlogParentCache {
    TRENDLOG_PARENT_CACHE.get_or_init(|| TrendlogParentCache::new(1000))
}

// ══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════
// TWO-TIER SYNC STATE MANAGEMENT
// ══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════
use chrono::{DateTime, Utc};
use tokio::sync::RwLock;

lazy_static::lazy_static! {
    /// Cached device list from last GET_PANELS_LIST call
    /// Used for quick sync cycles to avoid unnecessary GET_PANELS_LIST calls
    static ref CACHED_DEVICE_LIST: Arc<RwLock<Option<Vec<PanelInfo>>>> =
        Arc::new(RwLock::new(None));

    /// Timestamp of last GET_PANELS_LIST rediscovery
    /// Used to determine when to refresh device list
    static ref LAST_REDISCOVER_TIME: Arc<RwLock<Option<DateTime<Utc>>>> =
        Arc::new(RwLock::new(None));

    /// Rediscovery interval in seconds (loaded from DATABASE_CONFIG)
    /// Default: 3600 (1 hour)
    static ref REDISCOVER_INTERVAL_SECS: Arc<RwLock<u64>> =
        Arc::new(RwLock::new(3600));
}

/// Delay between devices during one backend sync cycle.
/// Kept configurable in code for easy tuning during diagnostics.
const PER_DEVICE_SLEEP_SECS: u64 = 5;

/// Configuration for the main T3000 service
#[derive(Debug, Clone)]
pub struct T3000MainConfig {
    pub sync_interval_secs: u64, // Default: 300 (5 minutes)
    pub timeout_seconds: u64,    // FFI call timeout: 30 seconds
    pub retry_attempts: u32,     // Retry failed FFI calls: 3 times
    pub auto_start: bool,        // Start sync service on creation: true
}

impl Default for T3000MainConfig {
    fn default() -> Self {
        Self {
            sync_interval_secs: 300, // Unified default: 5 minutes (matching config_api.rs)
            timeout_seconds: 30,     // 30 seconds FFI timeout
            retry_attempts: 3,
            auto_start: true,
        }
    }
}

/// PanelInfo structure for lightweight device list from GET_PANELS_LIST
/// Used to get list of available devices before loading full LOGGING_DATA
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PanelInfo {
    panel_number: i32,
    serial_number: i32,
    panel_name: String,
    pid: Option<i32>,              // Product ID from GET_PANELS_LIST
    object_instance: Option<i32>,  // BACnet object instance (used for MSTP MAC ID)
    online_time: Option<i64>,      // Last online timestamp
}

/// Device information structure from T3000 LOGGING_DATA JSON
/// Extended with complete network configuration fields
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    // Original LOGGING_DATA fields
    pub panel_id: i32,
    pub panel_name: String,
    pub panel_serial_number: i32,
    pub panel_ipaddress: String,
    pub input_logging_time: String,
    pub output_logging_time: String,
    pub variable_logging_time: String,

    // Extended network configuration fields from Device_Basic_Setting
    pub ip_address: Option<String>,      // from reg.ip_addr[4]
    pub port: Option<i32>,               // from reg.panel_number or modbus_port
    pub bacnet_mstp_mac_id: Option<i32>, // from reg.mstp_id or object_instance
    pub modbus_address: Option<i32>,     // from reg.modbus_id
    pub pc_ip_address: Option<String>,   // from network configuration
    pub modbus_port: Option<i32>,        // from reg.modbus_port
    pub bacnet_ip_port: Option<i32>,     // from BACnet IP configuration
    pub show_label_name: Option<String>, // from panel settings
    pub connection_type: Option<String>, // from communication type
}

/// Clean C++ buffer garbage: remove null bytes, control characters, and everything after
fn clean_cpp_string(input: &str, fallback: &str) -> String {
    let cleaned = input
        .split('\0')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| {
            // Keep only printable ASCII and common whitespace
            c.is_ascii_graphic() || *c == ' ' || *c == '\t'
        })
        .collect::<String>()
        .trim()
        .to_string();

    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

/// Point data structure from T3000 LOGGING_DATA JSON
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointData {
    pub index: u32,
    pub panel: i32,
    pub full_label: String,
    pub auto_manual: i32,
    pub value: f64,
    pub pid: i32,
    pub units: String,
    pub range: i32,
    pub calibration: f64,
    pub sign: i32,
    pub status: i32,
    pub timestamp: String,     // ISO 8601 timestamp from T3000
    pub label: Option<String>, // Direct label field from JSON

    // INPUT specific fields
    pub decom: Option<String>,
    pub sub_product: Option<i32>,
    pub sub_id: Option<i32>,
    pub sub_panel: Option<i32>,
    pub network_number: Option<i32>,
    pub description: Option<String>,
    pub digital_analog: Option<i32>,
    pub filter: Option<i32>,
    pub control: Option<i32>,
    pub command: Option<String>,
    pub id: Option<String>,
    pub calibration_l: Option<i32>,
    pub calibration_h: Option<i32>,

    // OUTPUT specific fields
    pub low_voltage: Option<f64>,
    pub high_voltage: Option<f64>,
    pub hw_switch_status: Option<i32>,

    // VARIABLE specific fields
    pub unused: Option<i32>,
}

/// Complete logging data structure with device info and points
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoggingDataResponse {
    pub action: String,
    pub devices: Vec<DeviceWithPoints>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceWithPoints {
    pub device_info: DeviceInfo,
    pub input_points: Vec<PointData>,
    pub output_points: Vec<PointData>,
    pub variable_points: Vec<PointData>,
}

pub struct T3000MainService {
    #[allow(dead_code)]
    db: DatabaseConnection,
    config: T3000MainConfig,
    is_running: Arc<AtomicBool>,
    websocket_sender: Option<tokio::sync::broadcast::Sender<String>>,
}

// The `impl T3000MainService` blocks are split by responsibility into these
// submodules (all of them are `impl T3000MainService { … }` in this module's
// children, so the methods are unchanged and still share the private fields).
mod lifecycle;       // new / start / stop / sync_once / rediscover / panel list cache
mod config;          // trendlog config sync, extended device info, auto-resume
mod sync_main;       // sync_logging_data_static — the main per-cycle sync
mod device_points;   // device basic info, trendlog rows, action-17 list fetch
mod logging_data;    // LOGGING_DATA / GET_PANELS_LIST fetches
mod parsing;         // parse_logging_response, point parsing helpers
mod point_sync;      // input / output / variable point upserts
mod replication;     // trend log inserts + server/MSSQL replication

// `super::sync_writer::…` is used inside the methods above; when those methods
// live in a child module `super` is this module, so make the name resolve here.
use crate::t3_device::sync_writer;


/// Global service management
impl T3000MainService {
    /// Initialize the global T3000 main service
    pub async fn initialize(config: T3000MainConfig) -> Result<(), AppError> {
        let service = Arc::new(Self::new(config).await?);

        MAIN_SERVICE.set(service.clone()).map_err(|_| {
            AppError::InitializationError("T3000 main service already initialized".to_string())
        })?;

        // Auto-start if configured
        if service.config.auto_start {
            service.start_sync_service().await?;
        }

        info!("T3000 Main Service initialized successfully");
        Ok(())
    }

    /// Get the global T3000 main service instance
    pub fn get_service() -> Option<Arc<T3000MainService>> {
        MAIN_SERVICE.get().cloned()
    }

    /// Enhanced diagnostic logging placeholder - T3000 initialization functions not available in current export library
    #[allow(dead_code)]
    async fn check_t3000_system() -> Result<(), AppError> {
        // NOTE: T3000 initialization functions (T3000_Initialize, T3000_ScanForDevices, etc.)
        // are not available in the current T3000 export library.
        // The system will use T3000_GetLoggingData() directly, which should work
        // if the T3000 C++ system is already initialized by the main application.

        Ok(())
    }
}

/// Public functions for global service access
pub async fn initialize_logging_service(config: T3000MainConfig) -> Result<(), AppError> {
    T3000MainService::initialize(config).await
}

pub fn get_logging_service() -> Option<Arc<T3000MainService>> {
    T3000MainService::get_service()
}

pub async fn sync_logging_data_once() -> Result<(), AppError> {
    if let Some(service) = get_logging_service() {
        service.sync_once().await
    } else {
        Err(AppError::ServiceError(
            "T3000 main service not initialized".to_string(),
        ))
    }
}

pub async fn start_logging_sync() -> Result<(), AppError> {
    if let Some(service) = get_logging_service() {
        service.start_sync_service().await
    } else {
        Err(AppError::ServiceError(
            "T3000 main service not initialized".to_string(),
        ))
    }
}

pub fn stop_logging_sync() -> Result<(), AppError> {
    if let Some(service) = get_logging_service() {
        service.stop_sync_service();
        Ok(())
    } else {
        Err(AppError::ServiceError(
            "T3000 main service not initialized".to_string(),
        ))
    }
}

pub fn is_logging_service_running() -> bool {
    get_logging_service()
        .map(|service| service.is_running())
        .unwrap_or(false)
}
