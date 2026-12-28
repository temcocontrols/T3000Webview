//! Mock BACnet/ESP32 device API — full REST surface for testing.
//!
//! Simulates the ESP32 REST API at `/api/eez-device/screens` so the EEZ Studio
//! frontend can do full load→edit→push round-trips without real hardware.
//!
//! ## Endpoints (mirror ESP32's `GET/PUT/PATCH /api/v1/screens`)
//!   GET    /api/eez-device/screens                        — load all screens
//!   PUT    /api/eez-device/screens                        — deploy all screens
//!   GET    /api/eez-device/screens/:name                  — load single screen
//!   PUT    /api/eez-device/screens/:name                  — deploy single screen
//!   PATCH  /api/eez-device/screens/:name                  — delta update
//!   PATCH  /api/eez-device/screens/:name/widgets/:widgetId — widget delta
//!   GET    /api/eez-device/devices                        — list mock devices
//!   POST   /api/eez-device/images/push                    — upload image
//!   GET    /api/eez-device/images/pull/:name              — download image
//!   DELETE /api/eez-device/images/:name                   — delete image
//!
//! ## BACnet-style (used by DeviceRestClient BACnet fallback)
//!   POST /api/eez-device/screens/push/:panelId            — store screens
//!   POST /api/eez-device/screens/pull/:panelId            — retrieve screens
//!
//! ## Switching to real device: change USE_MOCK in device-rest-client.ts
//!
//! Screens are seeded from the firmware repo's
//! `components/temco_dynamic_display/DefaultScreens/*.json` — the exact files the
//! device embeds into SPIFFS (see the firmware's root `CMakeLists.txt`) — so the
//! mock serves the same widget trees a real device does. If that folder is not
//! present (older firmware checkout), the mock falls back to parsing the
//! generated `main/TemcoScreen/ui_*.c` files.

use axum::{
    extract::{Path, Query},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use tracing::{error, info, warn};

// ═══════════════════════════════════════════════════════════════════
// Store
// ═══════════════════════════════════════════════════════════════════

/// Per-device key: (panel_id, serial_number)
type DeviceKey = (i32, i32);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DeviceStore {
    screens: Vec<StoredScreen>,
    meta: DeviceMeta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredScreen {
    name: String,
    json: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceMeta {
    panel_name: String,
    serial_number: i32,
}

lazy_static::lazy_static! {
    static ref STORE: Mutex<HashMap<DeviceKey, DeviceStore>> = Mutex::new(HashMap::new());
}

fn key(panel_id: i32, serial: i32) -> DeviceKey { (panel_id, serial) }

/// Resolve the ESP32 firmware TemcoScreen directory relative to CWD.
/// From the runtime dir (T3000 Output\Debug), firmware is at:
///   ..\..\..\T3-programmable-controller-on-ESP32\main\TemcoScreen
/// Locate the ESP32 firmware checkout's `main/TemcoScreen` directory.
///
/// The firmware repo sits next to this one (`../T3-programmable-controller-on-ESP32`),
/// but the server can be started from several places: `api/`, the repo root, or
/// `api/target/debug`. So instead of a fixed `../../../` hop, walk up from the
/// cwd and take the first ancestor that has the firmware checkout beside it.
/// `T3_FIRMWARE_DIR` wins when set (full path to `main/TemcoScreen`).
fn resolve_firmware_dir() -> Option<std::path::PathBuf> {
    if let Ok(dir) = std::env::var("T3_FIRMWARE_DIR") {
        let path = std::path::PathBuf::from(dir);
        if path.join("ui.c").exists() {
            return Some(path);
        }
    }

    let cwd = std::env::current_dir().ok()?;
    for ancestor in cwd.ancestors() {
        let path = ancestor
            .join("T3-programmable-controller-on-ESP32")
            .join("main")
            .join("TemcoScreen");
        if path.join("ui.c").exists() {
            return Some(path);
        }
    }

    None
}

/// Dynamically parse the ESP32 firmware C files into StoredScreen list.
/// Called on every read request — no caching, always reflects latest firmware edits.
/// Screens are sorted by `ui_init()` order (the natural device page sequence).
///
/// The firmware also ships the *canonical* default screens as JSON
/// (`components/temco_dynamic_display/DefaultScreens/*.json`) — the exact bytes
/// the device serves from its SPIFFS. When those exist they are used verbatim,
/// so the mock mirrors the device pixel-for-pixel; otherwise we fall back to
/// parsing the generated SquareLine C files.
fn parse_firmware_screens() -> Result<Vec<StoredScreen>, String> {
    let dir = resolve_firmware_dir()
        .ok_or_else(|| "firmware TemcoScreen directory not found".to_string())?;

    if let Some(screens) = load_canonical_screen_jsons(&dir) {
        if !screens.is_empty() {
            info!("parse_firmware_screens: {} canonical screen JSON(s) from the firmware defaults", screens.len());
            return Ok(screens);
        }
    }

    let mut parsed = crate::eez_studio::parse_squareline::parse_screens(&dir)?;

    // Sort by ui_init() order from ui.c
    let init_order = read_init_order(&dir);
    parsed.sort_by_key(|s| {
        init_order.iter().position(|n| n == &s.name).unwrap_or(usize::MAX)
    });

    Ok(parsed.iter().map(|s| {
        let mut json = serde_json::json!({
            "fonts": s.fonts.iter().map(|(name, size)| {
                serde_json::json!({"name": name, "size": size})
            }).collect::<Vec<_>>(),
            "bitmaps": &s.bitmaps,
            "widgets": &s.widgets_map,
        });
        if let Some(ref bg) = s.bg_color {
            json["bg_color"] = serde_json::json!(bg);
        }
        StoredScreen {
            name: s.name.clone(),
            json,
        }
    }).collect())
}

/// Load `components/temco_dynamic_display/DefaultScreens/*.json` — the firmware's
/// own default screen set, i.e. exactly what a factory-fresh device serves.
///
/// `temco_screen_dir` is `<repo>/main/TemcoScreen`, so the repo root is two
/// levels up. Returns `None` when the folder is absent (older firmware
/// checkouts), letting the caller fall back to C parsing.
fn load_canonical_screen_jsons(temco_screen_dir: &std::path::Path) -> Option<Vec<StoredScreen>> {
    let repo_root = temco_screen_dir.parent()?.parent()?;
    let json_dir = repo_root.join("components").join("temco_dynamic_display").join("DefaultScreens");
    if !json_dir.is_dir() {
        return None;
    }

    let mut screens: Vec<StoredScreen> = Vec::new();
    for entry in std::fs::read_dir(&json_dir).ok()? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else {
            continue;
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                warn!("canonical screen {} is unreadable: {}", name, e);
                continue;
            }
        };
        let json: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                warn!("canonical screen {} is not valid JSON: {}", name, e);
                continue;
            }
        };
        screens.push(StoredScreen { name, json });
    }

    // Device page order comes from ui.c's `ui_<Screen>_screen_init()` calls.
    let order = read_init_order(temco_screen_dir);
    screens.sort_by_key(|s| {
        order
            .iter()
            .position(|n| n == &s.name)
            .unwrap_or(usize::MAX)
    });
    Some(screens)
}

/// Read the screen init order from `ui.c`'s `ui_init()` function.
/// Returns screen names in firmware page sequence (e.g. start_up_screen first, home_screen second).
fn read_init_order(dir: &std::path::Path) -> Vec<String> {
    let mut order = Vec::new();
    let ui_c = dir.join("ui.c");
    if let Ok(content) = std::fs::read_to_string(&ui_c) {
        for line in content.lines() {
            // Pattern: ui_StartUpScreen_screen_init();
            if let Some(start) = line.find("ui_") {
                if let Some(end) = line[start..].find("_screen_init") {
                    let raw = &line[start + 3..start + end]; // skip "ui_"
                    let name = crate::eez_studio::parse_squareline::canonical_screen_name(raw);
                    if !name.is_empty() {
                        order.push(name);
                    }
                }
            }
        }
    }
    order
}

// ═══════════════════════════════════════════════════════════════════
// Request / Response types
// ═══════════════════════════════════════════════════════════════════

#[derive(Debug, Deserialize)]
pub struct DeployAllBody {
    pub screens: Vec<DeployScreenBody>,
    #[serde(default)]
    pub serial_number: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct DeployScreenBody {
    pub name: String,
    pub json: Value,
}

#[derive(Debug, Deserialize)]
pub struct DeploySingleBody {
    pub json: Value,
    #[serde(default)]
    pub serial_number: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct PatchBody {
    pub changes: Vec<DeltaChange>,
    #[serde(default)]
    pub serial_number: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct DeltaChange {
    pub path: String,
    pub value: Value,
}

#[derive(Debug, Deserialize)]
pub struct ScreenQuery {
    #[serde(default)]
    pub serial_number: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct DeployAllResponse {
    pub deployed: usize,
    pub failed: usize,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<DeployError>>,
}

#[derive(Debug, Serialize)]
pub struct DeployError {
    pub screen: usize,
    pub name: String,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct DeploySingleResponse {
    pub name: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PatchResponse {
    pub applied: usize,
    pub rejected: usize,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<DeltaError>>,
}

#[derive(Debug, Serialize)]
pub struct DeltaError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct LoadAllResponse {
    pub screens: Vec<StoredScreen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<DeviceMeta>,
}

/// Response for GET /api/eez-device/device/info — lightweight summary
/// before fetching full screen data.
#[derive(Debug, Serialize)]
pub struct DeviceInfoResponse {
    pub panel_name: String,
    pub serial_number: i32,
    pub screen_size: ScreenSize,
    pub screen_count: usize,
    /// Screen names keyed by 1-based load index (screen1..screenN) — matches
    /// the real device /device/info shape (the frontend normalizes this to an
    /// ordered name list).
    pub screens: BTreeMap<String, String>,
    pub image_count: usize,
    /// Bitmap names present on the device.
    pub images: Vec<String>,
    pub font_count: usize,
    /// Font names present on the device.
    pub fonts: Vec<String>,
    pub firmware_version: String,
    /// LVGL version detected from firmware C files (e.g. "9.1.0")
    pub lvgl_version: String,
    /// Whether the firmware uses a dark theme (dark bg, light text)
    pub dark_theme: bool,
    /// Color format: "RGB" (16-bit RGB565) or "ARGB8888" (32-bit)
    pub color_format: String,
}

#[derive(Debug, Serialize)]
pub struct ScreenSize {
    pub width: u32,
    pub height: u32,
}

// ═══════════════════════════════════════════════════════════════════
// REST handlers (mirror ESP32 /api/v1/screens)
// ═══════════════════════════════════════════════════════════════════

/// GET /api/eez-device/screens — load all screens dynamically from firmware
///
/// Ignores serial_number — always parses the ESP32 firmware C files on-the-fly.
/// This mirrors the real device behavior: the device reads its internal screen
/// definitions and returns them. Here we read from the firmware source instead.
pub async fn get_screens(
    Query(q): Query<ScreenQuery>,
) -> Result<Json<LoadAllResponse>, StatusCode> {
    match parse_firmware_screens() {
        Ok(screens) => {
            let count = screens.len();
            info!("get_screens: dynamically parsed {} screens from firmware", count);
            Ok(Json(LoadAllResponse {
                screens,
                meta: Some(DeviceMeta {
                    panel_name: "T3-ESP32-Firmware".into(),
                    serial_number: q.serial_number.unwrap_or(0),
                }),
            }))
        }
        Err(e) => {
            error!("get_screens: failed to parse firmware: {}", e);
            Ok(Json(LoadAllResponse {
                screens: vec![],
                meta: Some(DeviceMeta {
                    panel_name: "T3-ESP32-Firmware".into(),
                    serial_number: q.serial_number.unwrap_or(0),
                }),
            }))
        }
    }
}

/// PUT /api/eez-device/screens
pub async fn put_screens(
    Query(q): Query<ScreenQuery>,
    Json(body): Json<DeployAllBody>,
) -> Result<Json<DeployAllResponse>, StatusCode> {
    let serial = body.serial_number.or(q.serial_number).unwrap_or(0);
    let k = key(0, serial);
    info!("put_screens: {} screens, serial={}", body.screens.len(), serial);

    let mut errors = Vec::new();
    let mut stored = Vec::new();
    for (i, s) in body.screens.iter().enumerate() {
        if s.name.is_empty() {
            errors.push(DeployError { screen: i, name: "".into(), message: "empty name".into() });
            continue;
        }
        stored.push(StoredScreen { name: s.name.clone(), json: s.json.clone() });
    }
    let deployed = stored.len();
    let failed = errors.len();

    STORE.lock().map_err(|e| { error!("put_screens: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?
        .insert(k, DeviceStore {
            screens: stored,
            meta: DeviceMeta { panel_name: "T3-ESP-Mock".into(), serial_number: serial },
        });

    Ok(Json(DeployAllResponse {
        deployed, failed,
        status: if failed == 0 && deployed > 0 { "ok".into() } else if deployed > 0 { "partial".into() } else { "error".into() },
        errors: if errors.is_empty() { None } else { Some(errors) },
    }))
}

/// GET /api/eez-device/screens/:name — load a single screen dynamically from firmware
pub async fn get_screen(
    Path(name): Path<String>,
    _q: Query<ScreenQuery>,
) -> Result<Json<Value>, StatusCode> {
    match parse_firmware_screens() {
        Ok(screens) => {
            match screens.iter().find(|s| s.name == name) {
                Some(s) => Ok(Json(serde_json::json!({ "name": s.name, "json": s.json }))),
                None => {
                    error!("get_screen: '{}' not found in firmware", name);
                    Err(StatusCode::NOT_FOUND)
                }
            }
        }
        Err(e) => {
            error!("get_screen: parse failed: {}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// GET /api/eez-device/device/info — lightweight summary before fetching screens
///
/// Returns device metadata (panel name, screen size, screen list, counts)
/// without the heavy widget JSON. The frontend calls this first to know
/// what screens are available, then fetches individual or all screens.
pub async fn get_device_info() -> Result<Json<DeviceInfoResponse>, StatusCode> {
    let dir = resolve_firmware_dir()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    // Use parse_firmware_screens() to get screens in ui_init() order
    let screens = parse_firmware_screens()
        .map_err(|e| {
            error!("get_device_info: parse failed: {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let screen_names: Vec<String> = screens.iter().map(|s| s.name.clone()).collect();

    // Collect per-screen bitmap/font names too — the real device lists them in
    // /device/info (not just counts).
    let mut image_names: BTreeSet<String> = BTreeSet::new();
    let mut font_names: BTreeSet<String> = BTreeSet::new();
    for s in &screens {
        if let Some(bitmaps) = s.json.get("bitmaps").and_then(|b| b.as_array()) {
            for v in bitmaps {
                if let Some(n) = v.as_str() {
                    image_names.insert(n.to_string());
                }
            }
        }
        if let Some(fonts) = s.json.get("fonts").and_then(|f| f.as_array()) {
            for v in fonts {
                // Font entry: [name, size] tuple or {name, size} object.
                if let Some(n) = v
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str())
                {
                    font_names.insert(n.to_string());
                } else if let Some(n) = v.get("name").and_then(|x| x.as_str()) {
                    font_names.insert(n.to_string());
                }
            }
        }
    }
    // screens: {screen1: name, screen2: name, ...} — matches the real device.
    let screens_map: BTreeMap<String, String> = screen_names
        .iter()
        .enumerate()
        .map(|(i, n)| (format!("screen{}", i + 1), n.clone()))
        .collect();

    let (image_count, font_count, display_width, display_height, lvgl_version, dark_theme, color_format) =
        scan_firmware_metadata(&dir);

    info!("get_device_info: {} screens, {} images, {} fonts, {}x{}, lvgl={}, dark={}, fmt={}",
        screen_names.len(), image_names.len(), font_names.len(), display_width, display_height,
        lvgl_version, dark_theme, color_format);

    Ok(Json(DeviceInfoResponse {
        panel_name: "T3-ESP32".into(),
        serial_number: 0,
        screen_size: ScreenSize { width: display_width, height: display_height },
        screen_count: screen_names.len(),
        screens: screens_map,
        image_count,
        images: image_names.into_iter().collect(),
        font_count,
        fonts: font_names.into_iter().collect(),
        firmware_version: "1.0.0".into(),
        lvgl_version,
        dark_theme,
        color_format,
    }))
}

/// Scan firmware directory for metadata: assets, display size, LVGL version, theme, color format.
fn scan_firmware_metadata(dir: &std::path::Path) -> (usize, usize, u32, u32, String, bool, String) {
    let mut images = 0usize;
    let mut fonts = 0usize;
    let mut width: u32 = 480;  // SquareLine Studio canvas (see project settings)
    let mut height: u32 = 320;
    let mut lvgl_version = String::from("9.5.0");
    let dark_theme = true;
    let mut color_format = String::from("RGB565");

    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("ui_img_") { images += 1; }
            if name.starts_with("ui_font_") { fonts += 1; }

            // Scan .c files for metadata comments
            if name.starts_with("ui_") && name.ends_with(".c")
                && !name.starts_with("ui_img_") && !name.starts_with("ui_font_")
            {
                if let Ok(content) = std::fs::read_to_string(entry.path()) {
                    for line in content.lines() {
                        // Extract LVGL version from SquareLine header: // LVGL version: 9.1.0
                        if line.starts_with("// LVGL version:") {
                            let ver = line.trim_start_matches("// LVGL version:").trim();
                            if !ver.is_empty() { lvgl_version = ver.to_string(); }
                        }
                        // Detect color depth from preprocessor: #if LV_COLOR_DEPTH != 16
                        if line.contains("LV_COLOR_DEPTH") {
                            if line.contains("32") {
                                color_format = "ARGB8888".into();
                            } else if line.contains("16") {
                                color_format = "RGB565".into();
                            }
                        }
                    }
                }
            }
        }
    }

    // Try to read display size from ui.c's lv_obj_set_size calls
    let ui_c = dir.join("ui.c");
    if let Ok(content) = std::fs::read_to_string(&ui_c) {
        for line in content.lines() {
            if line.contains("lv_obj_set_size") {
                if let Some(args) = line.split('(').nth(1).and_then(|s| s.split(')').next()) {
                    let nums: Vec<u32> = args.split(',')
                        .filter_map(|s| s.trim().parse().ok())
                        .collect();
                    if nums.len() >= 2 {
                        width = nums[nums.len() - 2];
                        height = nums[nums.len() - 1];
                    }
                }
                break;
            }
        }
    }

    (images, fonts, width, height, lvgl_version, dark_theme, color_format)
}

/// PUT /api/eez-device/screens/:name
pub async fn put_screen(
    Path(name): Path<String>,
    Query(q): Query<ScreenQuery>,
    Json(body): Json<DeploySingleBody>,
) -> Result<Json<DeploySingleResponse>, StatusCode> {
    let serial = body.serial_number.or(q.serial_number).unwrap_or(0);
    let k = key(0, serial);
    info!("put_screen: '{}' serial={}", name, serial);

    let mut store = STORE.lock().map_err(|e| { error!("put_screen: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
    let entry = store.entry(k).or_insert_with(|| DeviceStore {
        screens: vec![],
        meta: DeviceMeta { panel_name: "T3-ESP-Mock".into(), serial_number: serial },
    });
    if let Some(s) = entry.screens.iter_mut().find(|s| s.name == name) {
        s.json = body.json;
    } else {
        entry.screens.push(StoredScreen { name: name.clone(), json: body.json });
    }
    Ok(Json(DeploySingleResponse { name, status: "ok".into(), error: None }))
}

/// PATCH /api/eez-device/screens/:name
pub async fn patch_screen(
    Path(name): Path<String>,
    Query(q): Query<ScreenQuery>,
    Json(body): Json<PatchBody>,
) -> Result<Json<PatchResponse>, StatusCode> {
    let serial = body.serial_number.or(q.serial_number).unwrap_or(0);
    let k = key(0, serial);
    info!("patch_screen: '{}' {} changes", name, body.changes.len());

    let mut store = STORE.lock().map_err(|e| { error!("patch_screen: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
    let entry = match store.get_mut(&k) {
        Some(e) => e,
        None => return Ok(Json(PatchResponse {
            applied: 0, rejected: body.changes.len(), status: "error".into(),
            errors: Some(vec![DeltaError { path: "".into(), message: "device not found".into() }]),
        })),
    };
    let screen = match entry.screens.iter_mut().find(|s| s.name == name) {
        Some(s) => s,
        None => return Ok(Json(PatchResponse {
            applied: 0, rejected: body.changes.len(), status: "error".into(),
            errors: Some(vec![DeltaError { path: "".into(), message: format!("screen '{}' not found", name) }]),
        })),
    };

    let mut applied = 0usize;
    let mut rejected = 0usize;
    let mut errors = Vec::new();
    for c in &body.changes {
        match apply_delta(&mut screen.json, &c.path, &c.value) {
            Ok(_) => applied += 1,
            Err(m) => { rejected += 1; errors.push(DeltaError { path: c.path.clone(), message: m }); }
        }
    }
    Ok(Json(PatchResponse {
        applied, rejected,
        status: if rejected == 0 { "ok".into() } else if applied > 0 { "partial".into() } else { "error".into() },
        errors: if errors.is_empty() { None } else { Some(errors) },
    }))
}

/// PATCH /api/eez-device/screens/:name/widgets/:widgetId
pub async fn patch_widget(
    Path((name, widget_id)): Path<(String, String)>,
    Query(q): Query<ScreenQuery>,
    Json(body): Json<PatchBody>,
) -> Result<Json<PatchResponse>, StatusCode> {
    let serial = body.serial_number.or(q.serial_number).unwrap_or(0);
    let k = key(0, serial);
    info!("patch_widget: '{}/{}' {} changes", name, widget_id, body.changes.len());

    let mut store = STORE.lock().map_err(|e| { error!("patch_widget: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
    let entry = match store.get_mut(&k) {
        Some(e) => e,
        None => return Ok(Json(PatchResponse {
            applied: 0, rejected: body.changes.len(), status: "error".into(),
            errors: Some(vec![DeltaError { path: "".into(), message: "device not found".into() }]),
        })),
    };
    let screen = match entry.screens.iter_mut().find(|s| s.name == name) {
        Some(s) => s,
        None => return Ok(Json(PatchResponse {
            applied: 0, rejected: body.changes.len(), status: "error".into(),
            errors: Some(vec![DeltaError { path: "".into(), message: format!("screen '{}' not found", name) }]),
        })),
    };

    let mut applied = 0usize;
    let mut rejected = 0usize;
    let mut errors = Vec::new();
    for c in &body.changes {
        let full = format!("widgets.{}.{}", widget_id, c.path);
        match apply_delta(&mut screen.json, &full, &c.value) {
            Ok(_) => applied += 1,
            Err(m) => { rejected += 1; errors.push(DeltaError { path: c.path.clone(), message: m }); }
        }
    }
    Ok(Json(PatchResponse {
        applied, rejected,
        status: if rejected == 0 { "ok".into() } else if applied > 0 { "partial".into() } else { "error".into() },
        errors: if errors.is_empty() { None } else { Some(errors) },
    }))
}

// ═══════════════════════════════════════════════════════════════════
// BACnet-style handlers (DeviceRestClient BACnet fallback)
// ═══════════════════════════════════════════════════════════════════

#[derive(Debug, Deserialize)]
pub struct BacnetPushRequest {
    pub serial_number: i32,
    pub screens: Vec<DeployScreenBody>,
}

#[derive(Debug, Deserialize)]
pub struct BacnetPullRequest {
    pub serial_number: i32,
}

pub async fn push_screens_bacnet(
    Path(panel_id): Path<i32>,
    Json(req): Json<BacnetPushRequest>,
) -> Result<Json<DeployAllResponse>, StatusCode> {
    let k = key(panel_id, req.serial_number);
    info!("bacnet_push: panel={} serial={} screens={}", panel_id, req.serial_number, req.screens.len());
    let mut errors = Vec::new();
    let mut stored = Vec::new();
    for (i, s) in req.screens.iter().enumerate() {
        if s.name.is_empty() { errors.push(DeployError { screen: i, name: "".into(), message: "empty name".into() }); continue; }
        stored.push(StoredScreen { name: s.name.clone(), json: s.json.clone() });
    }
    let deployed = stored.len();
    let failed = errors.len();
    STORE.lock().map_err(|e| { error!("bacnet_push: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?
        .insert(k, DeviceStore {
            screens: stored,
            meta: DeviceMeta { panel_name: format!("T3-ESP-{}", panel_id), serial_number: req.serial_number },
        });
    Ok(Json(DeployAllResponse {
        deployed, failed,
        status: if failed == 0 && deployed > 0 { "ok".into() } else if deployed > 0 { "partial".into() } else { "error".into() },
        errors: if errors.is_empty() { None } else { Some(errors) },
    }))
}

pub async fn pull_screens_bacnet(
    Path(panel_id): Path<i32>,
    Json(req): Json<BacnetPullRequest>,
) -> Result<Json<LoadAllResponse>, StatusCode> {
    let k = key(panel_id, req.serial_number);
    let store = STORE.lock().map_err(|e| { error!("bacnet_pull: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
    match store.get(&k) {
        Some(d) => Ok(Json(LoadAllResponse { screens: d.screens.clone(), meta: Some(d.meta.clone()) })),
        None => Ok(Json(LoadAllResponse {
            screens: vec![],
            meta: Some(DeviceMeta { panel_name: format!("T3-ESP-{}", panel_id), serial_number: req.serial_number }),
        })),
    }
}

// ═══════════════════════════════════════════════════════════════════
// Image (bitmap) store — images transferred separately from screen JSON
// ═══════════════════════════════════════════════════════════════════

lazy_static::lazy_static! {
    /// image_name → base64-encoded image bytes (single-device API)
    static ref IMG_STORE: Mutex<HashMap<String, Vec<u8>>> = Mutex::new(HashMap::new());
}

#[derive(Debug, Deserialize)]
pub struct PushImageBody {
    pub name: String,
    /// Base64-encoded image binary (PNG, converted to LVGL format by lv_img_conv_v9)
    pub data_base64: String,
}

#[derive(Debug, Serialize)]
pub struct PushImageResponse {
    pub name: String,
    pub status: String,
}

#[derive(Debug, Serialize)]
pub struct PullImageResponse {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub color_format: String,
    pub png_base64: String,
    pub data_base64: String,
    pub image: String,
}

/// Parse PNG width/height from base64-encoded PNG (read the IHDR chunk).
fn png_dimensions_from_base64(b64: &str) -> (u32, u32) {
    use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
    if let Ok(bytes) = BASE64.decode(b64) {
        // 8-byte PNG signature + IHDR chunk: len(4) "IHDR"(4) width(4) height(4)
        if bytes.len() >= 24 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            return (w, h);
        }
    }
    (0, 0)
}

/// Build a PullImageResponse matching the real device bitmap JSON.
fn image_response(name: String, data_base64: String) -> Json<PullImageResponse> {
    let (w, h) = png_dimensions_from_base64(&data_base64);
    Json(PullImageResponse {
        name,
        width: w,
        height: h,
        color_format: "NATIVE_WITH_ALPHA".into(),
        png_base64: data_base64.clone(),
        data_base64: data_base64.clone(),
        image: format!("data:image/png;base64,{}", data_base64),
    })
}

/// POST /api/eez-device/images/push — upload a bitmap to mock device
pub async fn push_image(
    _rest: Option<Path<String>>,
    Json(body): Json<PushImageBody>,
) -> Result<Json<PushImageResponse>, StatusCode> {
    info!("push_image: name='{}' bytes={}", body.name, body.data_base64.len());
    if body.name.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut store = IMG_STORE.lock().map_err(|e| { error!("push_image: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
    store.insert(body.name.clone(), body.data_base64.into_bytes());
    Ok(Json(PushImageResponse { name: body.name, status: "ok".into() }))
}

/// GET /api/eez-device/images/pull/:name — download a bitmap from mock device.
/// Accepts `/pull/:name` or `/pull/:panelId/:name` (takes the last segment,
/// matching the real firmware). Tries in-memory store first, then falls back
/// to extracting from firmware .c files.
pub async fn pull_image(
    Path(rest): Path<String>,
) -> Result<Json<PullImageResponse>, StatusCode> {
    let name = rest.rsplit('/').next().unwrap_or(&rest).to_string();
    // Check in-memory store first
    {
        let store = IMG_STORE.lock().map_err(|e| { error!("pull_image: {}", e); StatusCode::INTERNAL_SERVER_ERROR })?;
        if let Some(data) = store.get(&name) {
            return Ok(image_response(name, String::from_utf8_lossy(data).to_string()));
        }
    }

    // Try extracting from firmware .c files — try multiple naming patterns
    if let Some(dir) = resolve_firmware_dir() {
        // Try: ui_img_<name>_png.c (descriptive), ui_img_<name>.c (numeric)
        let candidates = vec![
            dir.join(format!("ui_img_{}_png.c", name)),
            dir.join(format!("ui_img_{}.c", name)),
        ];
        for c_file in &candidates {
            if c_file.exists() {
                match crate::eez_studio::lvgl_img_extract::extract_image(c_file) {
                    Ok(img) => {
                        info!("pull_image: extracted '{}' from firmware ({}x{})", name, img.width, img.height);
                        return Ok(image_response(img.name, img.png_base64));
                    }
                    Err(e) => {
                        error!("pull_image: extraction failed for '{}': {}", name, e);
                    }
                }
            }
        }
    }

    error!("pull_image: '{}' not found", name);
    Err(StatusCode::NOT_FOUND)
}

/// DELETE /api/eez-device/images/:name — remove a bitmap from mock device
pub async fn delete_image(
    Path(rest): Path<String>,
) -> StatusCode {
    let name = rest.rsplit('/').next().unwrap_or(&rest).to_string();
    info!("delete_image: name='{}'", name);
    let mut store = IMG_STORE.lock().unwrap_or_else(|e| e.into_inner());
    store.remove(&name);
    StatusCode::OK
}

// ═══════════════════════════════════════════════════════════════════
// Device list (for "Import from Device" UI)
// ═══════════════════════════════════════════════════════════════════

#[derive(Debug, Serialize)]
pub struct MockDeviceInfo {
    pub serial_number: i32,
    pub panel_name: String,
    pub ip: String,
    pub panel_id: i32,
    pub connection_type: String,
    pub screen_count: usize,
}

/// GET /api/eez-device/devices — list available mock devices
///
/// Dynamically parses firmware to report screen count so the UI shows
/// accurate info (e.g. "12 screens found").
pub async fn list_devices() -> Json<Vec<MockDeviceInfo>> {
    let screen_count = parse_firmware_screens()
        .map(|s| s.len())
        .unwrap_or(0);

    let devices = vec![MockDeviceInfo {
        serial_number: 12345,
        panel_name: "T3-ESP32-Firmware".into(),
        ip: "192.168.1.100".into(),
        panel_id: 0,
        connection_type: "BACnet".into(),
        screen_count,
    }];

    info!("list_devices: 1 device, {} screens", screen_count);
    Json(devices)
}

// ═══════════════════════════════════════════════════════════════════
// Dot-path delta helper
// ═══════════════════════════════════════════════════════════════════

fn apply_delta(root: &mut Value, path: &str, new_value: &Value) -> Result<(), String> {
    let segs: Vec<&str> = path.split('.').collect();
    if segs.is_empty() { return Err("empty path".into()); }
    let mut cur = root;
    for (i, seg) in segs.iter().enumerate() {
        if i == segs.len() - 1 {
            cur[seg] = new_value.clone();
            return Ok(());
        }
        cur = cur.get_mut(seg).ok_or_else(|| format!("key '{}' not found", seg))?;
    }
    Ok(())
}


////////////////////////////////////////////////////////////////////////////////
// Screen deploy transactions
//
// Mirrors the firmware's `/api/eez-device/deploy/*` + `storage/capacity` +
// `device/status` surface (see docs/internal/features/eez-studio/screen-deploy-lifecycle-design.md)
// so the all-or-nothing deploy path can be exercised without hardware.
//
// The mock keeps three things the real device keeps:
//   ACTIVE    — the committed slot and revision (the atomic switch)
//   COMMITTED — the files in the active slot
//   TXN       — the staging area of the one open transaction
////////////////////////////////////////////////////////////////////////////////

const MOCK_TOTAL_BYTES: usize = 2 * 1024 * 1024;
const MOCK_RESERVED_BYTES: usize = 64 * 1024;
const MOCK_MAX_FILE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone)]
struct MockTxn {
    id: String,
    slot: char,
    revision: i32,
    start_screen: String,
    /// "<area>/<name>" -> parsed JSON body
    staged: BTreeMap<String, Value>,
    /// When the upload was opened, so an abandoned one cannot block the device.
    opened: std::time::Instant,
}

/// A client that never commits (crashed tab, dropped network) must not lock the
/// device out of deploying forever.
const MOCK_TXN_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(30 * 60);

lazy_static::lazy_static! {
    static ref ACTIVE: Mutex<(char, i32)> = Mutex::new(('A', 0));
    static ref COMMITTED: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());
    static ref TXN: Mutex<Option<MockTxn>> = Mutex::new(None);
    /// Tri-state UI switch (`/ui-mode`): `auto` | `json` | `compiled`.
    /// A fresh device boots in `auto`.
    static ref UI_MODE: Mutex<String> = Mutex::new("auto".to_string());
    /// Per-widget layout dump switch (`/ui-debug`).
    static ref LAYOUT_DUMP: Mutex<bool> = Mutex::new(false);
    /// Screen the renderer was last asked to show (`/ui-screen`).
    static ref CURRENT_SCREEN: Mutex<String> = Mutex::new(String::new());
}

type MockErr = (StatusCode, Json<Value>);

fn mock_err(status: StatusCode, code: &str) -> MockErr {
    (status, Json(serde_json::json!({ "error": code })))
}

fn other_slot(slot: char) -> char {
    if slot == 'A' { 'B' } else { 'A' }
}

fn staged_bytes(files: &BTreeMap<String, Value>) -> usize {
    files
        .iter()
        .map(|(k, v)| k.len() + serde_json::to_string(v).map(|s| s.len()).unwrap_or(0))
        .sum()
}

fn used_bytes() -> usize {
    let committed = COMMITTED.lock().unwrap_or_else(|e| e.into_inner());
    let staged = TXN
        .lock().unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|t| staged_bytes(&t.staged))
        .unwrap_or(0);
    staged_bytes(&committed) + staged
}

/// Stable 64-char stand-in for the device's SHA-256 of the staged body.
fn mock_digest(data: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h1 = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut h1);
    let mut h2 = std::collections::hash_map::DefaultHasher::new();
    (data.len(), data).hash(&mut h2);
    let (a, b) = (h1.finish(), h2.finish());
    format!("{:016x}{:016x}{:016x}{:016x}", a, b, !a, !b)
}

#[derive(Debug, Serialize)]
pub struct CapacityResponse {
    partition: &'static str,
    total: usize,
    used: usize,
    free: usize,
    slot_free: usize,
    reserved: usize,
    max_file: usize,
    active_slot: String,
    revision: i32,
}

/// `GET /api/eez-device/storage/capacity`
pub async fn get_capacity() -> Json<CapacityResponse> {
    let (active, revision) = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    let used = used_bytes();
    let free = MOCK_TOTAL_BYTES.saturating_sub(used);
    Json(CapacityResponse {
        partition: "screen_data",
        total: MOCK_TOTAL_BYTES,
        used,
        free,
        // the open transaction's slot is wiped before staging, so its bytes come back
        slot_free: free,
        reserved: MOCK_RESERVED_BYTES,
        max_file: MOCK_MAX_FILE_BYTES,
        active_slot: active.to_string(),
        revision,
    })
}

#[derive(Debug, Serialize)]
pub struct MockStorageSummary {
    total: usize,
    used: usize,
    free: usize,
    reserved: usize,
}

#[derive(Debug, Serialize)]
pub struct DeviceStatusResponse {
    ui_mode: &'static str,
    /// The switch as configured, so a client can tell "auto resolved to compiled"
    /// from "compiled was forced".
    mode: String,
    mode_failed: bool,
    tier: i32,
    slot: String,
    revision: i32,
    current_screen: String,
    build_ok: bool,
    last_error: String,
    storage: MockStorageSummary,
}

/// Resolve the tri-state switch to what the panel would actually draw.
/// Mirrors the firmware: `auto` is the compiled UI until a screen set has been
/// deployed, then the deployed screens.
fn resolve_ui_mode(mode: &str, revision: i32) -> &'static str {
    match mode {
        "json" => "json",
        "compiled" => "compiled",
        _ if revision > 0 => "json",
        _ => "compiled",
    }
}

/// `GET /api/eez-device/device/status`
pub async fn get_deploy_status() -> Json<DeviceStatusResponse> {
    let (active, revision) = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    let used = used_bytes();
    let mode = UI_MODE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let current_screen = CURRENT_SCREEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Json(DeviceStatusResponse {
        // The mock has no renderer, so `auto` resolves the way the firmware does
        // rather than reporting a state it cannot reach.
        ui_mode: resolve_ui_mode(&mode, revision),
        mode,
        mode_failed: false,
        tier: 0,
        slot: active.to_string(),
        revision,
        current_screen,
        build_ok: true,
        last_error: String::new(),
        storage: MockStorageSummary {
            total: MOCK_TOTAL_BYTES,
            used,
            free: MOCK_TOTAL_BYTES.saturating_sub(used),
            reserved: MOCK_RESERVED_BYTES,
        },
    })
}

#[derive(Debug, Serialize)]
pub struct UiModeStateResponse {
    ui_mode: &'static str,
    mode: String,
    mode_failed: bool,
    forced_compiled: bool,
}

#[derive(Debug, Serialize)]
pub struct UiModeSetResponse {
    ok: bool,
    ui_mode: &'static str,
    mode: String,
}

/// `GET /api/eez-device/ui-mode`
pub async fn get_ui_mode() -> Json<UiModeStateResponse> {
    let mode = UI_MODE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let (_, revision) = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    Json(UiModeStateResponse {
        ui_mode: resolve_ui_mode(&mode, revision),
        mode_failed: false,
        forced_compiled: mode == "compiled",
        mode,
    })
}

/// `POST /api/eez-device/ui-mode` — `{"mode":"auto"|"json"|"compiled"}`.
/// Also accepts the firmware's legacy `{"mode":true}` (= json).
pub async fn set_ui_mode(Json(body): Json<Value>) -> Result<Json<UiModeSetResponse>, MockErr> {
    let requested = match body.get("mode") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => {
            if *b {
                "json".to_string()
            } else {
                "compiled".to_string()
            }
        }
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "bad_mode",
                    "expect": ["auto", "json", "compiled"],
                })),
            ))
        }
    };
    if !matches!(requested.as_str(), "auto" | "json" | "compiled") {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "bad_mode",
                "expect": ["auto", "json", "compiled"],
            })),
        ));
    }
    *UI_MODE.lock().unwrap_or_else(|e| e.into_inner()) = requested.clone();
    let (_, revision) = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    Ok(Json(UiModeSetResponse {
        ok: true,
        ui_mode: resolve_ui_mode(&requested, revision),
        mode: requested,
    }))
}

/// `POST /api/eez-device/ui-screen` — `{"name":"parameters"}`.
/// The mock has no renderer, so it records the request instead of validating the
/// name against the deployed screens.
pub async fn goto_screen(Json(body): Json<Value>) -> Result<Json<Value>, MockErr> {
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() || name.len() >= 40 {
        return Err(mock_err(StatusCode::BAD_REQUEST, "bad_screen"));
    }
    *CURRENT_SCREEN.lock().unwrap_or_else(|e| e.into_inner()) = name.clone();
    Ok(Json(serde_json::json!({ "ok": true, "navigating": name })))
}

/// `GET /api/eez-device/ui-debug`
pub async fn get_ui_debug() -> Json<Value> {
    let on = *LAYOUT_DUMP.lock().unwrap_or_else(|e| e.into_inner());
    Json(serde_json::json!({ "ok": true, "layout_dump": on }))
}

/// `POST /api/eez-device/ui-debug` — `{"layout":true}`; omitting the field
/// reports the current state, like the firmware's GET.
pub async fn set_ui_debug(Json(body): Json<Value>) -> Result<Json<Value>, MockErr> {
    let layout = match body.get("layout") {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(_) => return Err(mock_err(StatusCode::BAD_REQUEST, "bad_layout")),
        None => *LAYOUT_DUMP.lock().unwrap_or_else(|e| e.into_inner()),
    };
    *LAYOUT_DUMP.lock().unwrap_or_else(|e| e.into_inner()) = layout;
    Ok(Json(serde_json::json!({ "ok": true, "layout_dump": layout })))
}

#[derive(Debug, Deserialize)]
pub struct BeginDeployBody {
    #[serde(default)]
    revision: i32,
    #[serde(default)]
    start_screen: String,
    /// Device-side payload schema; the firmware accepts only `1`.
    #[serde(default)]
    schema: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct BeginDeployResponse {
    deploy_id: String,
    slot: String,
    revision: i32,
    resume_from: Vec<String>,
}

/// `POST /api/eez-device/deploy/begin`
pub async fn begin_deploy(
    Json(body): Json<BeginDeployBody>,
) -> Result<Json<BeginDeployResponse>, MockErr> {
    let mut txn = TXN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(open) = txn.as_ref() {
        if open.opened.elapsed() < MOCK_TXN_MAX_AGE {
            return Err(mock_err(StatusCode::CONFLICT, "deploy_in_progress"));
        }
        info!("begin_deploy: abandoning stale transaction {}", open.id);
        *txn = None;
    }

    let (active, current_revision) = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if body.revision != 0 && body.revision <= current_revision {
        // Firmware answers 422 `revision_not_newer` and reports its own revision
        // so the client can re-read it instead of guessing.
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": "revision_not_newer",
                "device_revision": current_revision,
            })),
        ));
    }
    if let Some(schema) = body.schema {
        if schema != 1 {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({ "error": "schema_unsupported", "supported": [1] })),
            ));
        }
    }
    let revision = if body.revision > 0 { body.revision } else { current_revision + 1 };

    let id = format!(
        "{:016x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let slot = other_slot(active);
    info!("begin_deploy {} -> slot {} revision {}", id, slot, revision);

    *txn = Some(MockTxn {
        id: id.clone(),
        slot,
        revision,
        start_screen: body.start_screen.clone(),
        staged: BTreeMap::new(),
        opened: std::time::Instant::now(),
    });

    Ok(Json(BeginDeployResponse {
        deploy_id: id,
        slot: slot.to_string(),
        revision,
        resume_from: vec![],
    }))
}

#[derive(Debug, Deserialize)]
pub struct StageQuery {
    path: String,
}

#[derive(Debug, Serialize)]
pub struct StageResponse {
    path: String,
    bytes: usize,
    sha256: String,
    staged: bool,
}

/// `PUT /api/eez-device/deploy/<id>/file?path=<area>/<name>`
pub async fn stage_file(
    Path(id): Path<String>,
    Query(q): Query<StageQuery>,
    body: String,
) -> Result<Json<StageResponse>, MockErr> {
    if body.len() > MOCK_MAX_FILE_BYTES {
        return Err(mock_err(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large"));
    }
    let value: Value = serde_json::from_str(&body)
        .map_err(|_| mock_err(StatusCode::UNPROCESSABLE_ENTITY, "invalid_json"))?;

    let path = q.path.trim_start_matches('/').to_string();
    let (area, name) = path
        .split_once('/')
        .ok_or_else(|| mock_err(StatusCode::BAD_REQUEST, "bad_path"))?;
    if area != "screens" && area != "images" {
        return Err(mock_err(StatusCode::BAD_REQUEST, "bad_area"));
    }
    if name.is_empty() || name.contains('/') || name.contains("..") {
        return Err(mock_err(StatusCode::BAD_REQUEST, "bad_name"));
    }

    let mut guard = TXN.lock().unwrap_or_else(|e| e.into_inner());
    let txn = match guard.as_mut() {
        Some(t) if t.id == id => t,
        _ => return Err(mock_err(StatusCode::CONFLICT, "no_open_transaction")),
    };

    txn.staged.insert(path.clone(), value);
    Ok(Json(StageResponse {
        path,
        bytes: body.len(),
        sha256: mock_digest(&body),
        staged: true,
    }))
}

#[derive(Debug, Serialize)]
pub struct CommitDeployResponse {
    ok: bool,
    revision: i32,
    slot: String,
    active_slot: String,
    applied: bool,
    screens: usize,
    images: usize,
}

/// `POST /api/eez-device/deploy/<id>/commit`
pub async fn commit_deploy(
    Path(id): Path<String>,
) -> Result<Json<CommitDeployResponse>, MockErr> {
    let mut guard = TXN.lock().unwrap_or_else(|e| e.into_inner());
    let txn = match guard.take() {
        Some(t) if t.id == id => t,
        Some(other) => {
            *guard = Some(other);
            return Err(mock_err(StatusCode::CONFLICT, "no_open_transaction"));
        }
        None => return Err(mock_err(StatusCode::CONFLICT, "no_open_transaction")),
    };

    // Same validation the device applies before the atomic switch.
    let mut problems: Vec<Value> = Vec::new();
    let mut screens = 0usize;
    let mut images = 0usize;
    for (path, value) in &txn.staged {
        if path.starts_with("images/") {
            images += 1;
            continue;
        }
        screens += 1;
        if !value.is_object() {
            problems.push(serde_json::json!({ "path": path, "reason": "unparseable" }));
            continue;
        }
        if let Some(Value::Array(bitmaps)) = value.get("bitmaps") {
            for bm in bitmaps {
                if let Some(name) = bm.as_str() {
                    if !txn.staged.contains_key(&format!("images/{}", name)) {
                        problems.push(serde_json::json!({
                            "path": format!("images/{}", name),
                            "reason": "missing"
                        }));
                    }
                }
            }
        }
    }
    if screens == 0 {
        problems.push(serde_json::json!({ "path": "screens/*", "reason": "empty" }));
    }

    if !problems.is_empty() {
        warn!("commit {} rejected: {} problem(s)", id, problems.len());
        // keep the transaction open so the client can fix and re-stage
        *guard = Some(txn);
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "ok": false,
                "error": "validation_failed",
                "problems": problems
            })),
        ));
    }

    let (slot, revision) = (txn.slot, txn.revision);
    *COMMITTED.lock().unwrap_or_else(|e| e.into_inner()) = txn.staged.clone();
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = (slot, revision);
    *guard = None;
    info!(
        "commit {} -> slot {} revision {} ({} screens, {} images, start {:?})",
        id, slot, revision, screens, images, txn.start_screen
    );

    Ok(Json(CommitDeployResponse {
        ok: true,
        revision,
        slot: slot.to_string(),
        active_slot: slot.to_string(),
        applied: false,
        screens,
        images,
    }))
}

/// `POST /api/eez-device/deploy/<id>/abort`
pub async fn abort_deploy(Path(id): Path<String>) -> Json<Value> {
    let mut guard = TXN.lock().unwrap_or_else(|e| e.into_inner());
    let discarded = match guard.as_ref() {
        Some(t) if t.id == id => true,
        _ => false,
    };
    if discarded {
        *guard = None;
        warn!("abort {} — staging slot discarded", id);
    }
    let (_, revision) = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    // `revision` is what the firmware answers; `discarded` stays because the
    // deploy drawer already reads it.
    Json(serde_json::json!({ "ok": true, "revision": revision, "discarded": discarded }))
}

/// `POST /api/eez-device/reset-defaults` (also `set-default-screens` and
/// `load-default-screens`) — the device formats its storage and re-seeds the
/// screens embedded in its own firmware, so the revision goes back to 0.
pub async fn reset_defaults() -> Json<Value> {
    *TXN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *COMMITTED.lock().unwrap_or_else(|e| e.into_inner()) = BTreeMap::new();
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = ('A', 0);
    *CURRENT_SCREEN.lock().unwrap_or_else(|e| e.into_inner()) = String::new();

    let screens_restored = parse_firmware_screens().map(|s| s.len()).unwrap_or(0);
    info!("reset_defaults: revision back to 0, {} default screens", screens_restored);
    Json(serde_json::json!({ "status": "ok", "screens_restored": screens_restored }))
}

/// `POST /api/eez-device/reboot` — the firmware answers first, then restarts.
pub async fn reboot() -> Json<Value> {
    info!("reboot: restart requested (the mock keeps running)");
    Json(serde_json::json!({ "rebooting": true }))
}

/// `GET /api/eez-device/deploy/<id>`
pub async fn get_deploy(Path(id): Path<String>) -> Result<Json<Value>, MockErr> {
    let guard = TXN.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(t) if t.id == id => {
            let (active, revision) = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            Ok(Json(serde_json::json!({
                "deploy_id": t.id,
                "slot": t.slot.to_string(),
                "revision": t.revision,
                "active_slot": active.to_string(),
                "active_revision": revision,
                "staged": t.staged.keys().cloned().collect::<Vec<_>>(),
            })))
        }
        _ => Err(mock_err(StatusCode::NOT_FOUND, "unknown_deploy_id")),
    }
}
