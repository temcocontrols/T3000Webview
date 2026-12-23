//! MCP Request Dispatch — tool routing and execution.

use serde_json::{json, Value};
use sea_orm::ConnectionTrait;
use chrono::Utc;
use uuid::Uuid;
use tracing::{info, error};
use std::collections::HashMap;

use crate::mcp::types::{JsonRpcRequest, JsonRpcResponse, JsonRpcError, ToolDef};
use crate::mcp::tools::TOOLS;
use crate::mcp::storage::*;
use crate::mcp::range_tables;
use crate::mcp::server::{mcp_log, track_current_device, uptime_secs, SERVER_NAME, SERVER_VERSION, PROTOCOL_VERSION};
use crate::haystack::auto_tagging_service as ats;
use crate::haystack::tags_service as ts;
use crate::t3_device::services::T3DeviceService;
use crate::t3_device::trendlog_data_service::{T3TrendlogDataService, TrendlogHistoryRequest, SpecificPoint};

/// `Auto_Manual` is stored as the string "0"/"1" in every point table, and the
/// device's constants are the opposite of what the numbers suggest:
/// **`BAC_AUTO = 0`, `BAC_MANUAL = 1`** (`T3000\global_define.h:380-381`), which
/// is what `BacnetVariable.cpp:294-300` prints as "Auto" / "Manual". A point the
/// program maintains is therefore `0`; one left in Manual (`1`) never updates.
fn parse_auto_manual_mode(value: &str) -> Option<&'static str> {
    // One parser for the whole crate: it also understands the words, because the
    // program and schedule tables are stored with them.
    match crate::t3_device::write_guard::is_auto_mode(Some(value)) {
        Some(true) => Some("auto"),
        Some(false) => Some("manual"),
        None => None,
    }
}

/// Accept the Auto/Manual field written either as the raw device code or as a
/// word, so a caller cannot silently pick the wrong polarity.
///
/// `0` is Auto, not Off — the numbers are easy to invert, which is why the words
/// are the safe form: `"auto"` → `0`, `"manual"` → `1`. Booleans are rejected
/// rather than guessed: `true` does not say which side of the pair it means.
pub fn normalize_auto_manual(value: &str) -> Result<String, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "0" | "auto" => Ok("0".to_string()),
        "1" | "manual" => Ok("1".to_string()),
        other => Err(format!(
            "auto_manual must be 0/\"auto\" (the program may write the point) or 1/\"manual\" (it may not), got '{}'",
            other
        )),
    }
}

// ── Modbus register catalog ──
//
// The register catalog lives in `webview_database.db` while the device, its
// product id and all point data live in `webview_t3_device.db`. They are two
// different SQLite files, so the device → product → register-profile walk cannot
// be a single JOIN: the product id is read from one connection and the catalog
// from the other.

/// Read one nullable integer column (aliased `value`) from a single-row query.
async fn scalar_i64(conn: &sea_orm::DatabaseConnection, sql: String) -> Option<i64> {
    conn.query_all(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        sql,
    ))
    .await
    .ok()?
    .first()
    .and_then(|row| row.try_get::<i64>("", "value").ok())
}

/// Read one nullable text column (aliased `value`) from a single-row query.
async fn scalar_text(conn: &sea_orm::DatabaseConnection, sql: String) -> Option<String> {
    conn.query_all(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        sql,
    ))
    .await
    .ok()?
    .first()
    .and_then(|row| row.try_get::<String>("", "value").ok())
}

/// The register profile a device's product maps to:
/// `(profile id, profile name, how it was matched)`.
///
/// T3000 links them in `modbus_register_product_device_mapping`
/// (`product_id` → register profile `device_id`); the product name is the last
/// resort for controllers whose product id is not in that table.
async fn modbus_profile_for(
    conn: &sea_orm::DatabaseConnection,
    product_id: Option<i64>,
    product_class_id: Option<i64>,
    product_name: Option<&str>,
) -> Result<Option<(i64, String, &'static str)>, String> {
    let mut candidates: Vec<(i64, &'static str)> = Vec::new();
    if let Some(id) = product_id {
        candidates.push((id, "product_id"));
    }
    if let Some(id) = product_class_id {
        candidates.push((id, "product_class_id"));
    }

    for (product, matched_by) in candidates {
        let sql = format!(
            "SELECT d.id AS value, d.name AS label \
             FROM modbus_register_product_device_mapping m \
             JOIN modbus_register_devices d ON d.id = m.device_id \
             WHERE m.product_id = {} ORDER BY d.id LIMIT 1",
            product
        );
        let rows = conn
            .query_all(sea_orm::Statement::from_string(
                sea_orm::DatabaseBackend::Sqlite,
                sql,
            ))
            .await
            .map_err(|e| format!("Modbus register catalog query failed: {}", e))?;
        if let Some(row) = rows.first() {
            if let Some(id) = row.try_get::<i64>("", "value").ok() {
                return Ok(Some((
                    id,
                    row.try_get::<String>("", "label").ok().unwrap_or_default(),
                    matched_by,
                )));
            }
        }
    }

    if let Some(name) = product_name.map(str::trim).filter(|n| !n.is_empty() && *n != "(Unknown)") {
        let sql = format!(
            "SELECT id AS value, name AS label FROM modbus_register_devices \
             WHERE lower(name) = lower('{}') ORDER BY id LIMIT 1",
            name.replace('\'', "''")
        );
        let rows = conn
            .query_all(sea_orm::Statement::from_string(
                sea_orm::DatabaseBackend::Sqlite,
                sql,
            ))
            .await
            .map_err(|e| format!("Modbus register catalog query failed: {}", e))?;
        if let Some(row) = rows.first() {
            if let Some(id) = row.try_get::<i64>("", "value").ok() {
                return Ok(Some((
                    id,
                    row.try_get::<String>("", "label").ok().unwrap_or_default(),
                    "product_name",
                )));
            }
        }
    }

    Ok(None)
}

/// Every register of one register profile, optionally filtered by a
/// case-insensitive substring of name, description or address.
async fn modbus_registers_for(
    conn: &sea_orm::DatabaseConnection,
    profile_id: i64,
    filter: Option<&str>,
) -> Result<Vec<Value>, String> {
    let sql = format!(
        "SELECT register_address, operation, register_length, register_name, \
                data_format, description, unit \
         FROM modbus_register WHERE device_id = {} ORDER BY register_address",
        profile_id
    );
    let rows = conn
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            sql,
        ))
        .await
        .map_err(|e| format!("Modbus register query failed: {}", e))?;

    let mut registers = Vec::new();
    for row in &rows {
        let address: Option<i64> = row.try_get("", "register_address").ok();
        let name: Option<String> = row.try_get("", "register_name").ok();
        let description: Option<String> = row.try_get("", "description").ok();

        if let Some(needle) = filter {
            let haystack = [
                name.clone().unwrap_or_default(),
                description.clone().unwrap_or_default(),
                address.map(|a| a.to_string()).unwrap_or_default(),
            ]
            .join(" ")
            .to_ascii_lowercase();
            if !haystack.contains(needle) {
                continue;
            }
        }

        registers.push(json!({
            "address": address,
            "operation": row.try_get::<String>("", "operation").ok(),
            "length": row.try_get::<i32>("", "register_length").ok(),
            "name": name,
            "data_format": row.try_get::<String>("", "data_format").ok(),
            "description": description,
            "unit": row.try_get::<String>("", "unit").ok(),
        }));
    }

    Ok(registers)
}

// ═══ Request Dispatch ═══ 

pub(crate) async fn handle_request(req: &JsonRpcRequest, db: &sea_orm::DatabaseConnection) -> JsonRpcResponse {
    match req.method.as_str() {
        "initialize" => handle_initialize(req),
        // Protocol-level keepalive (MCP spec: servers MUST answer `ping` with {}).
        "ping" => handle_ping(req),
        // Legacy alias kept for clients that used the tool name as a method.
        "t3000_ping" => handle_ping(req),
        "tools/list" => handle_tools_list(req),
        "tools/call" => handle_tools_call(req, db).await,
        _ => JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: req.id.clone(),
            result: None,
            error: Some(JsonRpcError {
                code: -32601,
                message: format!("Method not found: {}", req.method),
                data: None,
            }),
        },
    }
}

fn handle_initialize(req: &JsonRpcRequest) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: req.id.clone(),
        result: Some(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "serverInfo": {
                "name": SERVER_NAME,
                "version": SERVER_VERSION
            },
            "capabilities": {
                "tools": {
                    "listChanged": true
                }
            },
            "instructions": INITIALIZE_INSTRUCTIONS
        })),
        error: None,
    }
}

/// Shown to the client after `initialize` — models pick tools more reliably when
/// they know where to start and which calls need confirmation.
const INITIALIZE_INSTRUCTIONS: &str = "T3000 building automation server. Start with t3000_device_list to discover devices, then t3000_device_get_points or t3000_point_read with a serial_number. Writes (t3000_point_write, t3000_settings_write, t3000_device_control, deletes) require confirm: true. Haystack tagging lives under t3000_haystack_*; fault detection under t3000_fdd_*.";

/// MCP tool annotations (protocol 2025-03-26). Derived from the schema so it can
/// never drift: a tool that asks for `confirm` mutates state and is destructive.
fn tool_annotations(tool: &ToolDef) -> Value {
    let requires_confirm = tool
        .input_schema
        .get("properties")
        .and_then(|props| props.get("confirm"))
        .is_some();
    let mutating = requires_confirm || MUTATING_TOOLS.contains(&tool.name);
    let destructive = requires_confirm
        || tool.name.ends_with("_delete")
        || tool.name.ends_with("_save")
        || tool.name.ends_with("_import");

    json!({
        "readOnlyHint": !mutating,
        "destructiveHint": destructive,
        "idempotentHint": !mutating,
        "openWorldHint": false
    })
}

/// Tools that change state but do not take a `confirm` flag.
const MUTATING_TOOLS: &[&str] = &[
    "t3000_rule_create",
    "t3000_rule_toggle",
    "t3000_task_create",
    "t3000_task_update",
    "t3000_task_delete",
    "t3000_memory_save",
    "t3000_memory_delete",
    "t3000_alarm_acknowledge",
    "t3000_set_chat_device",
    "t3000_scan_network",
    "t3000_scan_all",
    "t3000_device_refresh",
    "t3000_haystack_auto_tag",
];

/// Closest real tool names for a misspelled/unknown one — LLMs guess names often,
/// and suggesting the right ones avoids a pointless retry loop.
fn suggest_tool_names(query: &str, limit: usize) -> Vec<&'static str> {
    let query = query.trim().trim_start_matches("t3000_").to_ascii_lowercase();
    if query.is_empty() {
        return Vec::new();
    }

    let mut scored: Vec<(usize, &'static str)> = TOOLS
        .iter()
        .filter_map(|tool| {
            let name = tool.name.trim_start_matches("t3000_").to_ascii_lowercase();
            let score = if name == query {
                0
            } else if name.contains(&query) || query.contains(&name) {
                1 + name.len().abs_diff(query.len())
            } else {
                let distance = levenshtein(&name, &query);
                if distance > 3 { return None; }
                10 + distance
            };
            Some((score, tool.name))
        })
        .collect();

    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    scored.into_iter().take(limit).map(|(_, name)| name).collect()
}

/// Small capped Levenshtein distance (only used for name suggestions).
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() { return b.len(); }
    if b.is_empty() { return a.len(); }

    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];

    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }

    previous[b.len()]
}

fn handle_ping(req: &JsonRpcRequest) -> JsonRpcResponse {
    // Protocol-level ping (different from the "ping" tool)
    JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: req.id.clone(),
        result: Some(json!({})),
        error: None,
    }
}

fn handle_tools_list(req: &JsonRpcRequest) -> JsonRpcResponse {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.description,
                "inputSchema": t.input_schema,
                "annotations": tool_annotations(t)
            })
        })
        .collect();

    JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: req.id.clone(),
        result: Some(json!({ "tools": tools })),
        error: None,
    }
}

async fn handle_tools_call(req: &JsonRpcRequest, db: &sea_orm::DatabaseConnection) -> JsonRpcResponse {
    let params = match &req.params {
        Some(Value::Object(obj)) => obj.clone(),
        _ => {
            return JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: req.id.clone(),
                result: None,
                error: Some(JsonRpcError { code: -32602, message: "Invalid params".into(), data: None }),
            };
        }
    };

    let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);

    let result = execute_tool(tool_name, &arguments, db).await;

    match result {
        Ok(content) => JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: req.id.clone(),
            result: Some(json!({
                "content": [
                    {
                        "type": "text",
                        "text": content
                    }
                ]
            })),
            error: None,
        },
        // Tool execution errors → isError: true (LLM can see friendly message)
        Err(e) => JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: req.id.clone(),
            result: Some(json!({
                "content": [
                    {
                        "type": "text",
                        "text": e
                    }
                ],
                "isError": true
            })),
            error: None,
        },
    }
}

// ═══ Point Write via FFI (Action 16) ═══ 

/// Every point tool names its types the same way, but clients type "variable",
/// "vars" or "INPUTS". Normalise once so a spelling variant is never a hard error.
fn normalize_point_type(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_uppercase().as_str() {
        "INPUT" | "INPUTS" | "IN" => Some("INPUT"),
        "OUTPUT" | "OUTPUTS" | "OUT" => Some("OUTPUT"),
        "VARIABLE" | "VARIABLES" | "VAR" | "VARS" => Some("VARIABLE"),
        _ => None,
    }
}

async fn point_write_ffi(
    db: &sea_orm::DatabaseConnection,
    serial: i32,
    point_type: &str,
    point_index: i32,
    target_field: &str,
    new_value_str: &str,
) -> Result<String, String> {
    use crate::t3_device::t3_ffi_api_service::T3000FfiApiService;

    let point_type = normalize_point_type(point_type).ok_or_else(|| {
        format!("Invalid point_type: {}. Use INPUT, OUTPUT or VARIABLE", point_type)
    })?;

    let (table, idx_col) = match point_type {
        "INPUT" => ("INPUTS", "Input_Index"),
        "OUTPUT" => ("OUTPUTS", "Output_Index"),
        "VARIABLE" => ("VARIABLES", "Variable_Index"),
        _ => return Err(format!("Invalid point_type: {}", point_type)),
    };
    let entry_type: i32 = match point_type {
        "INPUT" => 1, "OUTPUT" => 0, "VARIABLE" => 2, _ => unreachable!(),
    };

    // Step 1: Query current row from DB
    let sql = format!(
        "SELECT Label, Full_Label, fValue, Range_Field, Auto_Manual, Filter_Field, \
                Digital_Analog, Calibration_Sign, Calibration_H, Calibration_L, Control, Panel \
         FROM {} WHERE SerialNumber = {} AND {} = '{}'",
        table, serial, idx_col, point_index
    );
    info!("[MCP] point_write_ffi: reading row from {} SerialNumber={} {}={}", table, serial, idx_col, point_index);
    let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
        .map_err(|e| format!("Read current row failed: {}", e))?;
    let row = rows.first()
        .ok_or_else(|| format!("Point not found: {} index {} on device {}", point_type, point_index, serial))?;

    let cur_label: String = row.try_get::<String>("", "Label").unwrap_or_default();
    let cur_full_label: String = row.try_get::<String>("", "Full_Label").unwrap_or_default();
    let cur_fvalue: String = row.try_get::<String>("", "fValue").unwrap_or_else(|_| "0".into());
    let cur_range: String = row.try_get::<String>("", "Range_Field").unwrap_or_else(|_| "0".into());
    let cur_auto_manual: String = row.try_get::<String>("", "Auto_Manual").unwrap_or_else(|_| "0".into());
    let cur_filter: String = row.try_get::<String>("", "Filter_Field").unwrap_or_else(|_| "0".into());
    let cur_digital_analog: String = row.try_get::<String>("", "Digital_Analog").unwrap_or_else(|_| "0".into());
    let cur_cal_sign: String = row.try_get::<String>("", "Calibration_Sign").unwrap_or_else(|_| "0".into());
    let cur_cal_h: String = row.try_get::<String>("", "Calibration_H").unwrap_or_else(|_| "0".into());
    let cur_cal_l: String = row.try_get::<String>("", "Calibration_L").unwrap_or_else(|_| "0".into());
    let cur_control: String = row.try_get::<String>("", "Control").unwrap_or_else(|_| "0".into());
    let cur_panel: String = row.try_get::<String>("", "Panel").unwrap_or_default();

    // Step 2: the panel the C++ itself holds. A stale DB panel id is worse than
    // useless here: UPDATE_WEBVIEW_LIST writes into `g_*_data[panel]` *before* it
    // checks the serial, so a wrong panel corrupts T3000's cache and the write is
    // rejected. Ask T3000 first, then fall back to the stored value.
    let stored_panel: Option<i32> = if !cur_panel.trim().is_empty() {
        cur_panel.trim().parse::<i32>().ok()
    } else {
        None
    };
    let panel_id = match crate::t3_device::action17_refresh_helper::live_panel_for(serial).await {
        Some((panel, _)) => panel,
        None => match stored_panel {
            Some(panel) if (1..254).contains(&panel) => panel,
            _ => {
                let dev_sql = format!("SELECT Panel_Number FROM DEVICES WHERE SerialNumber = {}", serial);
                let dev_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &dev_sql)).await
                    .map_err(|e| format!("Device lookup failed: {}", e))?;
                match dev_rows.first().and_then(|r| r.try_get::<i32>("", "Panel_Number").ok()) {
                    Some(panel) if (1..254).contains(&panel) => panel,
                    _ => return Err(format!(
                        "Cannot write to device {}: no usable panel id (device is not in T3000's live panel list)",
                        serial
                    )),
                }
            }
        },
    };
    info!("[MCP] point_write_ffi: panel_id={}, merging field='{}' val='{}'", panel_id, target_field, new_value_str);

    // Step 3: Merge — DB stores fValue as raw integer (×1000), FFI expects display value (/1000)
    let pf32 = |s: &str| s.parse::<f32>().unwrap_or(0.0);
    let pi32 = |s: &str| s.parse::<i32>().unwrap_or(0);

    // A code that does not exist in this point type's table (analog vs digital)
    // silently turns into a wrong label — a variable wrote as "ºF" showing
    // "Heat/Cool" is code 9 (Couple/Heat) landing in the digital table. Refuse it
    // instead, and say which table the value belongs to.
    let cur_digital = cur_digital_analog.trim() == "0";
    match target_field {
        "range" => {
            let code = new_value_str.trim().parse::<i64>().map_err(|_| {
                format!("range must be a numeric code, got '{}'", new_value_str)
            })?;
            if !crate::mcp::range_tables::is_valid_range_code(point_type, code, cur_digital) {
                let table = if cur_digital { "digital" } else { "analog" };
                return Err(format!(
                    "Range code {} is not a valid {} {} code. Use t3000_point_read to see the current range/units, or pick a code from the {} table.",
                    code,
                    point_type,
                    table,
                    table
                ));
            }
        }
        "digital_analog" => {
            let mode = new_value_str.trim();
            if mode != "0" && mode != "1" {
                return Err(format!("digital_analog must be 0 (digital) or 1 (analog), got '{}'", mode));
            }
            let as_digital = mode == "0";
            let current_range = pi32(&cur_range) as i64;
            if !crate::mcp::range_tables::is_valid_range_code(point_type, current_range, as_digital) {
                return Err(format!(
                    "Range code {} is not valid as a {} point, so switching to {} would show a wrong label. Write a valid range for that mode first (e.g. 1 = Off/On for digital).",
                    current_range,
                    if as_digital { "digital" } else { "analog" },
                    if as_digital { "digital_analog=0" } else { "digital_analog=1" }
                ));
            }
        }
        _ => {}
    }
    let cur_fvalue_display = pf32(&cur_fvalue) / 1000.0; // DB raw → display (e.g., 72500 → 72.5)
    let (ffi_value, ffi_label, ffi_description, ffi_range, ffi_auto_manual, ffi_digital_analog) = match target_field {
        "label" => (cur_fvalue_display, new_value_str.to_string(), cur_full_label, pi32(&cur_range), pi32(&cur_auto_manual), pi32(&cur_digital_analog)),
        "description" => (cur_fvalue_display, cur_label, new_value_str.to_string(), pi32(&cur_range), pi32(&cur_auto_manual), pi32(&cur_digital_analog)),
        "range" => (cur_fvalue_display, cur_label, cur_full_label, pi32(new_value_str), pi32(&cur_auto_manual), pi32(&cur_digital_analog)),
        "auto_manual" => (cur_fvalue_display, cur_label, cur_full_label, pi32(&cur_range), pi32(new_value_str), pi32(&cur_digital_analog)),
        "digital_analog" => (cur_fvalue_display, cur_label, cur_full_label, pi32(&cur_range), pi32(&cur_auto_manual), pi32(new_value_str)),
        _ => (pf32(new_value_str), cur_label, cur_full_label, pi32(&cur_range), pi32(&cur_auto_manual), pi32(&cur_digital_analog)),
    };

    // Step 4: Build Action 16 JSON
    let ffi_json = json!({
        "action": 16, "panelId": panel_id, "serialNumber": serial,
        "entryType": entry_type, "entryIndex": point_index,
        "control": pi32(&cur_control), "value": ffi_value,
        "description": ffi_description, "label": ffi_label, "range": ffi_range,
        "auto_manual": ffi_auto_manual, "filter": pi32(&cur_filter),
        "digital_analog": ffi_digital_analog, "calibration_sign": pi32(&cur_cal_sign),
        "calibration_h": pi32(&cur_cal_h), "calibration_l": pi32(&cur_cal_l), "decom": 0,
    });
    let ffi_str = ffi_json.to_string();
    mcp_log(&format!("FFI Action 16: {}", ffi_str));
    info!("[MCP] point_write_ffi: calling C++ FFI Action 16...");

    // Step 5: Call FFI and honour what the device said. A rejected write must not
    // be reported as success, and the DB must not claim a value the device kept.
    // The call is bounded: an unreachable device makes the C++ block for minutes
    // and holds the shared FFI lock, which would stall every other tool.
    const WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
    let ffi_service = T3000FfiApiService::new();
    let response = tokio::time::timeout(WRITE_TIMEOUT, ffi_service.call_ffi(&ffi_str))
        .await
        .map_err(|_| format!(
            "Device write did not answer within {}s — the device may be offline or unreachable",
            WRITE_TIMEOUT.as_secs()
        ))?
        .map_err(|e| format!("Device write failed (FFI error): {}", e))?;
    if let Some(error) = ffi_response_error(&response) {
        return Err(format!(
            "Device rejected the write to {} {}: {}",
            point_type,
            point_index + 1,
            error
        ));
    }

    // Step 6: Update DB — fValue is stored as raw int (×1000), other fields as-is
    let (db_col, db_val) = match target_field {
        "label" => ("Label", new_value_str.to_string()),
        "description" => ("Full_Label", new_value_str.to_string()),
        "range" => ("Range_Field", new_value_str.to_string()),
        "auto_manual" => ("Auto_Manual", new_value_str.to_string()),
        "digital_analog" => ("Digital_Analog", new_value_str.to_string()),
        _ => ("fValue", (pf32(new_value_str) * 1000.0).to_string()), // scale: display → DB raw
    };
    // Parameterised: a label with an apostrophe must not break the statement.
    let update_sql = format!(
        "UPDATE {} SET {} = ? WHERE SerialNumber = ? AND {} = ?",
        table, db_col, idx_col
    );
    db.execute(sea_orm::Statement::from_sql_and_values(
        sea_orm::DatabaseBackend::Sqlite,
        &update_sql,
        vec![
            db_val.into(),
            serial.into(),
            point_index.to_string().into(),
        ],
    )).await
    .map_err(|e| format!("DB update failed (device was updated): {}", e))?;

    info!("[MCP] point_write OK: dev={} {}[{}] field={} val={}", serial, point_type, point_index, target_field, new_value_str);
    mcp_log(&format!("OK: dev={} {}[{}] field={} val={}", serial, point_type, point_index, target_field, new_value_str));
    Ok(json!({"success": true, "written_field": target_field, "written_value": new_value_str, "timestamp": Utc::now().to_rfc3339()}).to_string())
}

// ═══ Diagnostics Helper ═══ 

async fn run_device_diagnostics(db: &sea_orm::DatabaseConnection, serial: i32) -> Result<Value, String> {
    let now = Utc::now().to_rfc3339();

    // 1. Basic device info
    let dev_sql = format!(
        "SELECT Product_Name FROM DEVICES WHERE SerialNumber = {}", serial
    );
    let dev_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &dev_sql)).await
        .map_err(|e| format!("Device query failed: {}", e))?;
    let dev = dev_rows.first()
        .ok_or_else(|| format!("Device {} not found", serial))?;

    let name: String = dev.try_get("", "Product_Name").unwrap_or_default();

    // Firmware + hardware from HARDWARE_INFO
    let hw_sql = format!(
        "SELECT Hardware_Rev, Firmware0_Rev_Main, Firmware0_Rev_Sub
         FROM HARDWARE_INFO WHERE SerialNumber = {}", serial
    );
    let (hw, fw_hi, fw_lo) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &hw_sql)).await
        .ok().and_then(|r| r.first().map(|rr| (
            rr.try_get::<i32>("", "Hardware_Rev").unwrap_or(0),
            rr.try_get::<i32>("", "Firmware0_Rev_Main").unwrap_or(0),
            rr.try_get::<i32>("", "Firmware0_Rev_Sub").unwrap_or(0),
        ))).unwrap_or((0, 0, 0));

    // 2. Point counts
    let count_sql = format!(
        "SELECT 'inputs' as kind, COUNT(*) as cnt FROM INPUTS WHERE SerialNumber = {0}
         UNION ALL SELECT 'outputs', COUNT(*) FROM OUTPUTS WHERE SerialNumber = {0}
         UNION ALL SELECT 'variables', COUNT(*) FROM VARIABLES WHERE SerialNumber = {0}", serial
    );
    let mut input_count = 0i64; let mut output_count = 0i64; let mut var_count = 0i64;
    if let Ok(rows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &count_sql)).await {
        for row in &rows {
            let kind: String = row.try_get("", "kind").unwrap_or_default();
            let cnt: i64 = row.try_get("", "cnt").unwrap_or(0);
            match kind.as_str() { "inputs" => { input_count = cnt; } "outputs" => { output_count = cnt; } "variables" => { var_count = cnt; } _ => {} }
        }
    }

    // 3. Active alarms
    let alarm_sql = format!("SELECT COUNT(*) as cnt FROM ALARMS WHERE SerialNumber = {} AND (Acknowledged IS NULL OR Acknowledged = '' OR Acknowledged = '0')", serial);
    let active_alarms: i64 = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &alarm_sql)).await
        .ok().and_then(|r| r.first().and_then(|rr| rr.try_get::<i64>("", "cnt").ok())).unwrap_or(0);

    // 4. Trendlogs
    let tl_sql = format!("SELECT COUNT(*) as cnt FROM TRENDLOGS WHERE SerialNumber = {}", serial);
    let trendlog_count: i64 = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &tl_sql)).await
        .ok().and_then(|r| r.first().and_then(|rr| rr.try_get::<i64>("", "cnt").ok())).unwrap_or(0);

    // 5. Programs
    let prog_sql = format!("SELECT COUNT(*) as cnt, SUM(CASE WHEN Program_Status = '1' THEN 1 ELSE 0 END) as running FROM PROGRAMS WHERE SerialNumber = {}", serial);
    let (prog_count, prog_running) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &prog_sql)).await
        .ok().and_then(|r| r.first().map(|rr| (
            rr.try_get::<i64>("", "cnt").unwrap_or(0),
            rr.try_get::<i64>("", "running").unwrap_or(0),
        ))).unwrap_or((0, 0));

    // 6. Schedules
    let sch_sql = format!("SELECT COUNT(*) as cnt FROM SCHEDULES WHERE SerialNumber = {}", serial);
    let schedule_count: i64 = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sch_sql)).await
        .ok().and_then(|r| r.first().and_then(|rr| rr.try_get::<i64>("", "cnt").ok())).unwrap_or(0);

    // 7. PID loops
    let pid_sql = format!("SELECT COUNT(*) as cnt, SUM(CASE WHEN Auto_Manual = '1' THEN 1 ELSE 0 END) as auto FROM PID_TABLE WHERE SerialNumber = {}", serial);
    let (pid_count, pid_auto) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &pid_sql)).await
        .ok().and_then(|r| r.first().map(|rr| (
            rr.try_get::<i64>("", "cnt").unwrap_or(0),
            rr.try_get::<i64>("", "auto").unwrap_or(0),
        ))).unwrap_or((0, 0));

    // 8. Network settings
    let net_sql = format!("SELECT IP_Address, TCP_Type FROM NETWORK_SETTINGS WHERE SerialNumber = {}", serial);
    let (ip, tcp_type) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &net_sql)).await
        .ok().and_then(|r| r.first().map(|rr| (
            rr.try_get::<String>("", "IP_Address").unwrap_or_default(),
            rr.try_get::<String>("", "TCP_Type").unwrap_or_default(),
        ))).unwrap_or_default();

    let issues: Vec<&str> = {
        let mut i = Vec::new();
        if active_alarms > 0 { i.push("active_alarms"); }
        if prog_count == 0 { i.push("no_programs"); }
        if pid_count == 0 { i.push("no_pid_loops"); }
        if ip.is_empty() { i.push("no_ip"); }
        i
    };
    let health = if issues.is_empty() { "good" }
        else if issues.len() <= 2 { "warning" }
        else { "needs_attention" };

    Ok(json!({
        "serial": serial,
        "name": name,
        "firmware": format!("{}.{}", fw_hi, fw_lo),
        "hardware_rev": hw,
        "ip_address": ip,
        "tcp_type": tcp_type,
        "points": { "inputs": input_count, "outputs": output_count, "variables": var_count, "total": input_count + output_count + var_count },
        "active_alarms": active_alarms,
        "trendlogs": trendlog_count,
        "programs": { "total": prog_count, "running": prog_running },
        "schedules": schedule_count,
        "pid_loops": { "total": pid_count, "in_auto": pid_auto },
        "health": health,
        "issues": issues,
        "timestamp": now,
    }))
}

// ═══ Navigation Data (static page registry) ═══ 

struct NavPage {
    title: &'static str,
    path: &'static str,
    shortcut: &'static str,
    requires_device: bool,
    section: &'static str,
    description: &'static str,
    features: &'static [&'static str],
    related_tools: &'static [&'static str],
}

fn get_nav_pages() -> Vec<NavPage> {
    vec![
        // ── Points ──
        NavPage { title: "Dashboard", path: "/t3000/dashboard", shortcut: "", requires_device: false, section: "points",
            description: "Overview of all devices with online/offline status, alarm counts, and quick stats.",
            features: &["Device cards with status", "Online/offline indicators", "Alarm count badges", "Quick navigation to device pages"],
            related_tools: &["device_list", "building_summary", "device_diagnostics_batch"] },
        NavPage { title: "Inputs", path: "/t3000/inputs", shortcut: "Alt+I", requires_device: true, section: "points",
            description: "View and configure input points (analog sensors, digital inputs). Shows labels, values, engineering units, range, and digital/analog type.",
            features: &["Search/filter by label", "Edit labels and descriptions", "Batch edit mode", "Column visibility toggles", "Auto-tagging integration", "Value display with units"],
            related_tools: &["point_read", "point_write", "point_read_batch", "device_get_points", "haystack_auto_tag"] },
        NavPage { title: "Outputs", path: "/t3000/outputs", shortcut: "Alt+O", requires_device: true, section: "points",
            description: "View and control output points. Override values, toggle auto/manual mode, configure ranges and labels.",
            features: &["Search/filter by label", "Override output values", "Auto/manual mode toggle", "Batch edit mode", "Column visibility toggles", "Auto-tagging integration"],
            related_tools: &["point_read", "point_write", "point_write_batch", "device_get_points"] },
        NavPage { title: "Variables", path: "/t3000/variables", shortcut: "Alt+V", requires_device: true, section: "points",
            description: "View and edit variable points used in control logic, setpoints, and calculations.",
            features: &["Search/filter by label", "Edit values and labels", "Batch edit mode", "Column visibility toggles"],
            related_tools: &["point_read", "point_write", "point_read_batch"] },
        // ── Control ──
        NavPage { title: "Programs", path: "/t3000/programs", shortcut: "Alt+P", requires_device: true, section: "control",
            description: "PLC program editor. View and edit PLC/BASIC control programs. Shows program status (running/stopped), size, and source code.",
            features: &["Program list with status", "Source code viewer/editor", "Run/stop programs", "Auto/manual mode", "Program size display"],
            related_tools: &["program_list", "program_read"] },
        NavPage { title: "PID Loops", path: "/t3000/pidloops", shortcut: "Alt+L", requires_device: true, section: "control",
            description: "Configure PID control loops. Set setpoint, proportional/reset/rate parameters, action type, and auto/manual mode.",
            features: &["PID loop list", "Setpoint adjustment", "P/I/D parameter tuning", "Auto/manual mode toggle", "Input/output value display"],
            related_tools: &["pid_list"] },
        NavPage { title: "Schedules", path: "/t3000/schedules", shortcut: "Alt+S", requires_device: true, section: "control",
            description: "Weekly schedule editor. Configure time-based ON/OFF events for each day of the week.",
            features: &["Daily time settings", "Output/variable assignment", "Interval settings", "Holiday overrides"],
            related_tools: &["schedule_list"] },
        NavPage { title: "Holidays", path: "/t3000/holidays", shortcut: "Alt+H", requires_device: true, section: "control",
            description: "Holiday exception schedules. Define dates that override normal weekly schedules.",
            features: &["Date-based exceptions", "Month/day/year fields", "Holiday value settings", "Auto/manual mode"],
            related_tools: &["holiday_list"] },
        // ── Monitoring ──
        NavPage { title: "Alarms", path: "/t3000/alarms", shortcut: "Alt+A", requires_device: true, section: "monitoring",
            description: "Active alarm log. View and acknowledge alarms with priority levels, timestamps, and descriptions.",
            features: &["Active alarm list", "Acknowledge alarms", "Priority indicators", "Alarm type and source", "Timestamp display"],
            related_tools: &["alarm_list", "alarm_acknowledge", "alarm_settings_read"] },
        NavPage { title: "Trend Logs", path: "/t3000/trendlogs", shortcut: "Alt+T", requires_device: true, section: "monitoring",
            description: "Monitor and analyze trend log data. View historical values for points with trend logging enabled.",
            features: &["Trend log list", "Data point configuration", "Interval settings", "Historical data viewer"],
            related_tools: &["trendlog_list", "trendlog_query", "trendlog_export"] },
        NavPage { title: "Trend Chart", path: "/t3000/trends/chart", shortcut: "", requires_device: false, section: "monitoring",
            description: "Visual trend chart. Plot historical data over time with zoom and pan.",
            features: &["Time-series chart", "Multi-point overlay", "Zoom and pan", "Time range selection"],
            related_tools: &["trendlog_query", "trendlog_export"] },
        NavPage { title: "Graphics", path: "/t3000/graphics", shortcut: "Alt+G", requires_device: true, section: "monitoring",
            description: "HMI graphic screens. View and edit visual representations of equipment with live point bindings.",
            features: &["Graphic screen list", "Live point values", "Picture file display", "Switch node navigation"],
            related_tools: &["graphics_list"] },
        // ── Config ──
        NavPage { title: "Settings", path: "/t3000/settings", shortcut: "Alt+E", requires_device: true, section: "config",
            description: "Device configuration. Network (IP/subnet/gateway), communication (COM ports/baud rates), time (timezone/NTP), and email alarm settings.",
            features: &["Network settings", "Communication settings", "Time/NTP settings", "Protocol settings", "Email alarm settings", "DynDNS settings"],
            related_tools: &["settings_read", "settings_write"] },
        NavPage { title: "Users", path: "/t3000/users", shortcut: "", requires_device: false, section: "config",
            description: "User account management. Configure user names, access levels, rights, and default panels.",
            features: &["User list", "Access level configuration", "Rights management", "Default panel assignment"],
            related_tools: &["users_list"] },
        NavPage { title: "Custom Units", path: "/t3000/custom-units", shortcut: "", requires_device: true, section: "config",
            description: "Custom engineering units. Define unit conversion tables for specialized sensors.",
            features: &["Unit table editor", "Conversion formulas", "Unit assignment to points"],
            related_tools: &[] },
        NavPage { title: "Haystack Tags", path: "/t3000/haystack-tags", shortcut: "Alt+Y", requires_device: false, section: "config",
            description: "Haystack semantic tagging. Browse and manage Haystack v4 tags across all devices.",
            features: &["Tag list with categories", "Point-tag mappings", "Tag documentation"],
            related_tools: &["haystack_list_tags", "haystack_get_point_tags", "haystack_search_points"] },
        NavPage { title: "Auto-Tagging", path: "/t3000/auto-tagging", shortcut: "", requires_device: false, section: "config",
            description: "Auto-tagging rules. Create regex rules to automatically apply Haystack tags and Brick classes.",
            features: &["Auto-tagging rule editor", "Rule preview"],
            related_tools: &["haystack_auto_tag", "haystack_preview_tags", "haystack_list_rules", "rule_create", "rule_toggle"] },
        NavPage { title: "MCP Server", path: "/t3000/ai-assistant/mcp", shortcut: "", requires_device: false, section: "config",
            description: "Model Context Protocol (MCP) server integration. Connect LLM agents (Claude Desktop, VS Code Copilot, Cursor, Cline) to the T3000 API on port 9103.",
            features: &["Client connection configs", "Available tools reference", "Natural-language prompt examples"],
            related_tools: &["ping", "get_version", "describe_tool", "doc_list", "doc_read"] },
        // ── System ──
        NavPage { title: "Discover Devices", path: "/t3000/discover", shortcut: "", requires_device: false, section: "system",
            description: "Device discovery. Scan the network for T3000 controllers using BACnet/MSTP or Modbus.",
            features: &["Network scan", "Device list", "Add discovered devices", "Connection testing"],
            related_tools: &["device_list"] },
        NavPage { title: "Buildings", path: "/t3000/buildings", shortcut: "", requires_device: false, section: "system",
            description: "Building hierarchy. Organize devices into buildings, floors, and rooms.",
            features: &["Building/floor/room tree", "Device assignment", "Hierarchy navigation"],
            related_tools: &["device_list"] },
        NavPage { title: "Network Points", path: "/t3000/network", shortcut: "Alt+N", requires_device: true, section: "system",
            description: "Network point configuration. Set up remote I/O points shared across devices.",
            features: &["Remote point table", "Point mapping", "Network binding"],
            related_tools: &[] },
        NavPage { title: "Array", path: "/t3000/array", shortcut: "", requires_device: true, section: "system",
            description: "Array editor. Configure array data structures for batch point operations.",
            features: &["Array list", "Element editor", "Batch operations"],
            related_tools: &[] },
        NavPage { title: "Tables", path: "/t3000/tables", shortcut: "", requires_device: true, section: "system",
            description: "Generic data tables. View and edit custom table data stored on devices.",
            features: &["Table browser", "Row editor", "Import/export"],
            related_tools: &[] },
        // ── Develop ──
        NavPage { title: "File Browser", path: "/t3000/develop/files", shortcut: "", requires_device: false, section: "develop",
            description: "Browse project files and upload/download device configurations.",
            features: &["File tree", "Upload/download", "File operations"],
            related_tools: &[] },
        NavPage { title: "Database Viewer", path: "/t3000/develop/database", shortcut: "", requires_device: false, section: "develop",
            description: "Direct database viewer. Inspect SQLite tables and run queries.",
            features: &["Table browser", "SQL query editor", "Data export"],
            related_tools: &["point_read", "device_list"] },
        NavPage { title: "Transport Tester", path: "/t3000/develop/transport", shortcut: "", requires_device: false, section: "develop",
            description: "Network transport testing. Send raw commands to devices for debugging.",
            features: &["Command sender", "Response viewer", "Protocol debug"],
            related_tools: &[] },
        NavPage { title: "T3000 Logs", path: "/t3000/develop/logs", shortcut: "", requires_device: false, section: "develop",
            description: "Application and FFI logs. View debug output from the T3000 backend.",
            features: &["Log viewer", "Filter by level", "Search", "Export"],
            related_tools: &[] },
        NavPage { title: "Database Config", path: "/t3000/database/config", shortcut: "", requires_device: false, section: "develop",
            description: "Database connection settings. Configure SQL Server or SQLite backend.",
            features: &["Connection string editor", "Test connection", "Migration tools"],
            related_tools: &[] },
        NavPage { title: "Documentation", path: "/t3000/documentation", shortcut: "", requires_device: false, section: "develop",
            description: "Product documentation. Browse user guides, API references, and tutorials.",
            features: &["Doc browser", "Search", "Section navigation"],
            related_tools: &["doc_list", "doc_read"] },
    ]
}

/// RAW `device_data` rows of an FFI Action 17 (GET_WEBVIEW_LIST) response,
/// flattened over the two shapes the C++ has been seen to send:
/// `{ data: { device_data: [...] } }` and `{ data: [ { device_data: [...] }, ... ] }`.
fn action17_rows(response: &str) -> Vec<Value> {
    let Ok(value) = serde_json::from_str::<Value>(response) else {
        return Vec::new();
    };
    match value.get("data") {
        Some(Value::Object(_)) => value
            .get("data")
            .and_then(|d| d.get("device_data"))
            .and_then(|dd| dd.as_array())
            .cloned()
            .unwrap_or_default(),
        Some(Value::Array(panels)) => panels
            .iter()
            .flat_map(|p| {
                p.get("device_data")
                    .and_then(|dd| dd.as_array())
                    .cloned()
                    .unwrap_or_default()
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Points of an FFI Action 17 response. Indices are echoed 1-based (like every
/// other point tool) and `value` is scaled the way the UI shows it, because the
/// device reports `value × 1000`.
pub fn action17_points(response: &str) -> Vec<Value> {
    action17_rows(response)
        .iter()
        .map(|p| {
            let raw_value = json_scalar_text(p.get("value"));
            json!({
                "index": p.get("index").and_then(|v| v.as_i64()).map(|i| i + 1),
                "id": p.get("id").cloned().unwrap_or(Value::Null),
                "type": p.get("type").cloned().unwrap_or(Value::Null),
                "label": p
                    .get("label")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .unwrap_or_default(),
                "value": scaled_value(raw_value.as_deref()),
                "raw_value": raw_value,
            })
        })
        .collect()
}

/// Count the points in an FFI Action 17 response.
pub fn count_action17_points(response: &str) -> usize {
    action17_points(response).len()
}

/// JSON number/string/bool as the TEXT the device tables store.
fn json_scalar_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "1" } else { "0" }.to_string()),
        _ => None,
    }
}

/// Write the points an Action 17 response returned into the device table, the
/// same way T3000's UI refresh does, then flag a UI_REFRESH sync so open pages
/// reload. Fields the device did not report keep their stored value.
pub async fn persist_action17_points(
    db: &sea_orm::DatabaseConnection,
    serial: i32,
    point_type: &str,
    response: &str,
) -> Result<usize, String> {
    let rows = action17_rows(response);
    let updated = crate::t3_device::action17_refresh_helper::save_action17_rows(
        db, serial, point_type, &rows,
    )
    .await?;

    if updated > 0 {
        use crate::server_db::data_sync_service::{DataSyncMetadataService, InsertSyncMetadataRequest};
        let data_type = match point_type {
            "INPUT" => "INPUTS",
            "OUTPUT" => "OUTPUTS",
            _ => "VARIABLES",
        };
        // "UI_REFRESH" is the method the pages already react to, and it is what a
        // manual refresh from the UI records — the MCP refresh is the same thing.
        let request = InsertSyncMetadataRequest {
            data_type: data_type.to_string(),
            serial_number: serial.to_string(),
            panel_id: None,
            records_synced: updated as i32,
            sync_method: "UI_REFRESH".to_string(),
            success: true,
            error_message: None,
        };
        if let Err(e) = DataSyncMetadataService::insert_sync_metadata(db, request).await {
            tracing::warn!("[MCP] device_refresh: {} sync metadata failed: {}", point_type, e);
        }
    }

    Ok(updated)
}
/// C++ reports failures as `{ "error": "..." }` (see `WrapErrorMessage`), and
/// leaves the payload empty — without this check a rejected request looks
/// exactly like a call that found nothing.
fn ffi_response_error(response: &str) -> Option<String> {
    let value = serde_json::from_str::<Value>(response).ok()?;
    if let Some(err) = value.get("error").and_then(|v| v.as_str()) {
        if !err.trim().is_empty() {
            return Some(err.trim().to_string());
        }
    }
    let success = value.get("success").and_then(|v| v.as_bool());
    if success == Some(false) {
        return Some(
            value
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("the device rejected the request")
                .to_string(),
        );
    }
    None
}

/// The C++ refuses Action 17 during the first seconds after load and answers
/// with `code: T3000_WARMUP` — a retry, not an error.
fn action17_warmup(response: &str) -> bool {
    serde_json::from_str::<Value>(response)
        .map(|v| v.get("code").and_then(|c| c.as_str()) == Some("T3000_WARMUP"))
        .unwrap_or(false)
}

/// Resolve the identity a point has inside the trendlog history store.
///
/// `TRENDLOG_INPUTS` lists the configured points with a **0-based**
/// `Point_Index`, while `TRENDLOG_DATA` — the parent of every
/// `TRENDLOG_DATA_DETAIL` sample — holds the canonical `PointId` (`IN1`,
/// `OUT12`, `VAR3`) with a **1-based** `PointIndex`. `get_trendlog_history`
/// filters on `PointId` + `PointType`, so a synthesised `dev<serial>.in<idx>`
/// never matches and the history comes back empty.
///
/// Returns `(point_id, point_index, panel_id)`.
async fn trendlog_point_identity(
    db: &sea_orm::DatabaseConnection,
    serial: i32,
    point_type: &str,
    point_index_1based: i32,
) -> Option<(String, i32, i32)> {
    let sql = format!(
        "SELECT PointId, CAST(PointIndex AS INTEGER) AS idx, PanelId
         FROM TRENDLOG_DATA
         WHERE SerialNumber = {} AND PointType = '{}' AND CAST(PointIndex AS INTEGER) = {}
         LIMIT 1",
        serial,
        point_type.replace('\'', "''"),
        point_index_1based
    );
    let rows = db
        .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql))
        .await
        .ok()?;
    let row = rows.first()?;
    Some((
        row.try_get::<String>("", "PointId").ok()?,
        row.try_get::<i32>("", "idx").unwrap_or(point_index_1based),
        row.try_get::<i32>("", "PanelId").unwrap_or(0),
    ))
}

/// Call Action 17 (GET_WEBVIEW_LIST), transparently retrying the C++ warm-up
/// guard, and return the raw response.
///
/// The C++ read blocks for as long as the device takes, and an unreachable
/// device makes it block for minutes (64 points × per-block timeouts), so the
/// call is bounded — a caller must get an answer it can act on.
async fn call_action17(
    panel_id: i32,
    serial: i32,
    object_instance: i32,
    entry_type: i32,
) -> Result<String, String> {
    use crate::t3_device::t3_ffi_api_service::T3000FfiApiService;

    const ACTION17_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

    // Inputs are BAC_INPUT_ITEM_COUNT = 128 (indices 0-127); outputs and variables
    // are 64 (0-63). The C++ clamps to the real item count, so asking for the
    // larger bound is safe and keeps IN65+ from staying stale.
    let entry_index_end = if entry_type == 1 { 127 } else { 63 };

    let request = json!({
        "action": 17,
        "panelId": panel_id,
        "serialNumber": serial,
        "objectinstance": object_instance,
        "entryType": entry_type,
        "entryIndexStart": 0,
        "entryIndexEnd": entry_index_end,
    })
    .to_string();

    let service = T3000FfiApiService::new();
    for attempt in 0..3 {
        let response = tokio::time::timeout(ACTION17_TIMEOUT, service.call_ffi(&request))
            .await
            .map_err(|_| {
                format!(
                    "Action 17 did not answer within {}s — the device may be offline or unreachable",
                    ACTION17_TIMEOUT.as_secs()
                )
            })?
            .map_err(|e| format!("Action 17 FFI call failed: {}", e))?;
        if action17_warmup(&response) && attempt < 2 {
            info!("[MCP] device_refresh: waiting for the T3000 warm-up guard (attempt {})", attempt + 1);
            tokio::time::sleep(std::time::Duration::from_millis(2000)).await;
            continue;
        }
        return Ok(response);
    }
    Err("T3000 is still initialising, please retry shortly".to_string())
}

/// Compact device record shared by `t3000_device_list` and `t3000_device_get`
/// so both return an identical snake_case shape (`serial`, `name`, `is_online`).
fn device_summary(
    device: &crate::t3_device::services::DeviceWithStats,
    refreshed: bool,
) -> Value {
    json!({
        "serial": device.device.serial_number,
        "name": device.device.product_name,
        "device_type": device.device.product_id,
        "input_count": device.input_count,
        "output_count": device.output_count,
        "variable_count": device.variable_count,
        "total_points": device.total_points,
        "building": device.device.building_name,
        "floor": device.device.floor_name,
        "room": device.device.room_name,
        "is_online": device.device.is_online,
        "last_checked": device.device.last_checked,
        "refreshed": refreshed,
    })
}

// ═══ Point value / unit normalisation ═══
//
// T3000 stores analog values ×1000 and keeps unit/range as numeric codes (the
// UI shows `fValue / 1000` and maps the codes to text). Tables ported from
// src/t3-react/features/inputs/data/rangeData.ts — keep the two in sync.

/// The device stores fValue as value × 1000.
const VALUE_SCALE: f64 = 1000.0;

/// Stored `fValue` ("23900") -> engineering value (23.9), rounded to 2 decimals.
fn scaled_value(raw: Option<&str>) -> Option<f64> {
    raw.and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| (v / VALUE_SCALE * 100.0).round() / 100.0)
        // An unused point stores -1, which rounds to -0.0; report plain 0.0.
        .map(|v| if v == 0.0 { 0.0 } else { v })
}

pub async fn execute_tool(
    name: &str,
    args: &Value,
    db: &sea_orm::DatabaseConnection,
) -> Result<String, String> {
    // (routes.rs logs tool calls with args)
    mcp_log(&format!("-> {} {}", name, serde_json::to_string(args).unwrap_or_default()));

    // Track the device the user is working with for device_current
    track_current_device(args).await;

    let result = match name {
        "t3000_haystack_list_tags" => {
            let filter = args.get("filter")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty());
            let tags = ts::list_tags(db, filter)
                .await
                .map_err(|e| format!("Failed to list tags: {}", e))?;
            serde_json::to_string_pretty(&json!({
                "tags": tags,
                "total": tags.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_haystack_get_point_tags" => {
            let serial_numbers: Vec<i32> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect())
                .unwrap_or_default();
            // Empty used to mean "every device", which is the opposite of what a
            // caller who forgot the argument expects.
            if serial_numbers.is_empty() {
                return Err("serial_numbers is required — pass at least one device serial".to_string());
            }
            let point_type = args.get("point_type").and_then(|v| v.as_str()).and_then(normalize_point_type);

            let entries = ts::get_point_tags(db, &serial_numbers, point_type)
                .await
                .map_err(|e| format!("Failed to get point tags: {}", e))?;

            serde_json::to_string_pretty(&json!({
                "entries": entries,
                "total": entries.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_haystack_search_points" => {
            let tags: Vec<String> = args
                .get("tags")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            // An empty filter used to match every tagged point instead of failing.
            if tags.is_empty() {
                return Err("tags is required — pass at least one tag name, e.g. [\"sensor\"]".to_string());
            }
            let device_serials: Option<Vec<i32>> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect());
            let point_types: Option<Vec<String>> = args
                .get("point_types")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect());

            let req = ts::SearchPointsRequest {
                device_serials,
                point_types,
                tag_filter: Some(tags),
                label_filter: None,
                units_filter: None,
            };
            let entries = ts::search_points(db, &req)
                .await
                .map_err(|e| format!("Failed to search: {}", e))?;

            serde_json::to_string_pretty(&json!({
                "entries": entries,
                "total": entries.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_haystack_auto_tag" => {
            let serial_numbers: Vec<i32> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect())
                .unwrap_or_default();

            if serial_numbers.is_empty() {
                return Err("serial_numbers is required — pass at least one device serial".to_string());
            }

            let (count, _matches) = ats::run_auto_tagging(db, &serial_numbers, None).await?;
            Ok(json!({
                "success": true,
                "message": "Auto-tagging completed",
                "points_tagged": count
            })
            .to_string())
        }

        "t3000_haystack_preview_tags" => {
            let serial_numbers: Vec<i32> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect())
                .unwrap_or_default();

            if serial_numbers.is_empty() {
                return Ok(json!({"error": "No serial numbers provided"}).to_string());
            }

            let matches = ats::preview_auto_tagging(db, &serial_numbers).await?;
            serde_json::to_string_pretty(&json!({
                "matches": matches,
                "total": matches.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_haystack_list_rules" => {
            let rules = ats::list_rules(db)
                .await
                .map_err(|e| format!("Failed to list rules: {}", e))?;
            serde_json::to_string_pretty(&json!({
                "rules": rules,
                "total": rules.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_haystack_get_brick_class" => {
            let serial_numbers: Vec<i32> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect())
                .unwrap_or_default();
            if serial_numbers.is_empty() {
                return Err("serial_numbers is required — pass at least one device serial".to_string());
            }

            // Query brick_class marker rows
            let sn_list = serial_numbers
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(",");

            let sql = format!(
                "SELECT serial_number, point_type, point_index, brick_class
                 FROM HAYSTACK_POINT_BRICK_CLASS
                 WHERE serial_number IN ({})",
                sn_list
            );

            let rows = db
                .query_all(sea_orm::Statement::from_string(
                    sea_orm::DatabaseBackend::Sqlite,
                    &sql,
                ))
                .await
                .map_err(|e| format!("Query failed: {}", e))?;

            let results: Vec<Value> = rows
                .iter()
                .filter_map(|r| {
                    let sn = r.try_get::<i32>("", "serial_number").ok()?;
                    let pt: String = r.try_get("", "point_type").ok()?;
                    let idx: i32 = r.try_get("", "point_index").ok()?;
                    let bc: String = r.try_get("", "brick_class").ok()?;
                    let point_id = format!("dev{}.{}{}",
                        sn,
                        match pt.as_str() { "INPUT" => "in", "OUTPUT" => "out", _ => "var" },
                        idx
                    );
                    Some(json!({
                        "serial_number": sn,
                        "point_type": pt,
                        "point_index": idx,
                        "point_id": point_id,
                        "brick_class": bc,
                    }))
                })
                .collect();

            serde_json::to_string_pretty(&json!({
                "points": results,
                "total": results.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Core / Generic ═══ 

        "t3000_ping" => {
            let deep = args.get("deep").and_then(|v| v.as_bool()).unwrap_or(false);
            let now = Utc::now().to_rfc3339();

            if !deep {
                Ok(json!({
                    "status": "ok",
                    "timestamp": now,
                    "server": SERVER_NAME
                }).to_string())
            } else {
                let db_ok = db
                    .query_one(sea_orm::Statement::from_string(
                        sea_orm::DatabaseBackend::Sqlite,
                        "SELECT 1 AS ok".to_string(),
                    ))
                    .await
                    .is_ok();

                let device_count = if db_ok {
                    db.query_one(sea_orm::Statement::from_string(
                        sea_orm::DatabaseBackend::Sqlite,
                        "SELECT COUNT(*) AS c FROM DEVICES".to_string(),
                    ))
                    .await
                    .ok()
                    .flatten()
                    .and_then(|row| row.try_get::<i64>("", "c").ok())
                } else {
                    None
                };

                Ok(json!({
                    "status": if db_ok { "ok" } else { "degraded" },
                    "timestamp": now,
                    "server": SERVER_NAME,
                    "deep": true,
                    "database": if db_ok { "ok" } else { "unavailable" },
                    "device_count": device_count,
                    "uptime_secs": uptime_secs()
                }).to_string())
            }
        }

        "t3000_get_version" => {
            Ok(json!({
                "name": SERVER_NAME,
                "version": SERVER_VERSION,
                "protocolVersion": PROTOCOL_VERSION,
                "toolCount": TOOLS.len()
            }).to_string())
        }

        "t3000_describe_tool" => {
            let tool_name = args.get("tool_name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();

            if tool_name.is_empty() {
                Err("tool_name is required (for example \"t3000_device_list\"). Call tools/list to see every tool.".to_string())
            } else {
                match TOOLS.iter().find(|t| t.name == tool_name) {
                    Some(tool) => {
                        serde_json::to_string_pretty(&json!({
                            "name": tool.name,
                            "title": tool.title,
                            "description": tool.description,
                            "inputSchema": tool.input_schema,
                            "annotations": tool_annotations(tool)
                        }))
                        .map_err(|e| format!("Serialize error: {}", e))
                    }
                    None => {
                        let suggestions = suggest_tool_names(&tool_name, 3);
                        let hint = if suggestions.is_empty() {
                            String::new()
                        } else {
                            format!(". Did you mean: {}?", suggestions.join(", "))
                        };
                        Err(format!("Tool not found: {}{}", tool_name, hint))
                    }
                }
            }
        }

        // ═══ Network Discovery ═══

        "t3000_scan_network" => {
            let timeout_secs = args.get("timeout_seconds")
                .and_then(|v| v.as_u64())
                .unwrap_or(8)
                .clamp(3, 30);
            let result = crate::lan_scan::scanner::scan_network(timeout_secs).await;
            let mut notes: Vec<String> = Vec::new();
            if result.devices.is_empty() {
                notes.push(format!(
                    "no device answered the UDP broadcast or the unicast sweep from {} — confirm the PC and the devices share a subnet, and that inbound UDP 57619-57623 is allowed for T3000.exe in Windows Firewall",
                    if result.local_ips.is_empty() { "no local adapter".to_string() } else { result.local_ips.join(", ") }
                ));
            }
            serde_json::to_string_pretty(&json!({
                "devices": result.devices,
                "total": result.devices.len(),
                "adapters_scanned": result.adapters_scanned,
                "local_ips": result.local_ips,
                "warnings": result.warnings,
                "notes": notes,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_scan_all" => {
            let timeout_secs = args.get("timeout_seconds")
                .and_then(|v| v.as_u64())
                .unwrap_or(8)
                .clamp(3, 30);
            let result = crate::lan_scan::scanner::scan_all(timeout_secs).await;
            let mut notes: Vec<String> = Vec::new();
            if result.devices.is_empty() {
                notes.push("no device answered on UDP, serial COM ports, or TCP sub-ports — a serial device needs a free COM port (a port owned by another program reports 'Access is denied')".to_string());
            }
            serde_json::to_string_pretty(&json!({
                "devices": result.devices,
                "total": result.devices.len(),
                "udp_count": result.udp_count,
                "serial_count": result.serial_count,
                "tcp_sub_count": result.tcp_sub_count,
                "com_ports": result.com_ports,
                "adapters_scanned": result.adapters_scanned,
                "local_ips": result.local_ips,
                "warnings": result.warnings,
                "notes": notes,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Data & Metadata ═══ 

        "t3000_device_list" => {
            let filter_name = args.get("filter_name").and_then(|v| v.as_str()).map(String::from);
            let refresh = args.get("refresh").and_then(|v| v.as_bool()).unwrap_or(false);
            
            // If refresh is requested, perform a network scan first to update device list
            if refresh {
                tracing::info!("[mcp] Device list refresh requested, performing full scan");
                // Perform full scan (UDP + serial COM + TCP sub-port) to refresh device information
                let scan_result = crate::lan_scan::scanner::scan_all(8).await;
                let _ = scan_result;
                // The scan result is already stored in the database via FFI sync service
                // We don't need to process the results here, they're handled by the sync service
            }
            
            let devices = T3DeviceService::get_all_devices_with_stats(db)
                .await
                .map_err(|e| format!("Failed to list devices: {}", e))?;

            let results: Vec<Value> = devices
                .iter()
                .filter(|d| {
                    if let Some(ref name) = filter_name {
                        d.device.product_name.as_deref().unwrap_or("")
                            .to_lowercase()
                            .contains(&name.to_lowercase())
                    } else {
                        true
                    }
                })
                .map(|d| device_summary(d, refresh))
                .collect();

            serde_json::to_string_pretty(&json!({
                "devices": results,
                "total": results.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_device_get_points" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64())
                .map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let point_type_filter = args.get("point_type").and_then(|v| v.as_str()).and_then(normalize_point_type);

            let mut results: Vec<Value> = Vec::new();

            let sn_filter = vec![serial];
            let tag_entries = ts::get_point_tags(db, &sn_filter, point_type_filter)
                .await
                .map_err(|e| format!("Failed to get tags: {}", e))?;

            let bc_sql = format!(
                "SELECT serial_number, point_type, point_index, brick_class
                 FROM HAYSTACK_POINT_BRICK_CLASS WHERE serial_number = {}",
                serial
            );
            let bc_rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &bc_sql))
                .await
                .map_err(|e| format!("Brick query failed: {}", e))?;

            let brick_map: std::collections::HashMap<String, String> = bc_rows
                .iter()
                .filter_map(|r| {
                    let pt: String = r.try_get("", "point_type").ok()?;
                    let idx: i32 = r.try_get("", "point_index").ok()?;
                    let bc: String = r.try_get("", "brick_class").ok()?;
                    Some((format!("{}:{}", pt, idx), bc))
                })
                .collect();

            // ── Device point metadata (label, units, range, digital/analog, description, value) ──
            let meta_sql: String;
            if let Some(pt_filter) = point_type_filter {
                let (table, idx_col) = match pt_filter {
                    "INPUT" => ("INPUTS", "Input_Index"),
                    "OUTPUT" => ("OUTPUTS", "Output_Index"),
                    "VARIABLE" => ("VARIABLES", "Variable_Index"),
                    _ => ("INPUTS", "Input_Index"),
                };
                meta_sql = format!(
                    "SELECT '{}' as point_type, {} as point_index, Label, Units as engineering_units, \
                     Range_Field as range_field, Digital_Analog as digital_analog, Full_Label as description, \
                     fValue as current_value, Auto_Manual as auto_manual, Filter_Field as filter_field \
                     FROM {} WHERE SerialNumber = {}",
                    pt_filter, idx_col, table, serial
                );
            } else {
                meta_sql = format!(
                    "SELECT 'INPUT' as point_type, Input_Index as point_index, Label, Units as engineering_units, \
                     Range_Field as range_field, Digital_Analog as digital_analog, Full_Label as description, \
                     fValue as current_value, Auto_Manual as auto_manual, Filter_Field as filter_field \
                     FROM INPUTS WHERE SerialNumber = {0} \
                     UNION ALL SELECT 'OUTPUT', Output_Index, Label, Units, Range_Field, Digital_Analog, Full_Label, fValue, Auto_Manual, Filter_Field \
                     FROM OUTPUTS WHERE SerialNumber = {0} \
                     UNION ALL SELECT 'VARIABLE', Variable_Index, Label, Units, Range_Field, Digital_Analog, Full_Label, fValue, Auto_Manual, Filter_Field \
                     FROM VARIABLES WHERE SerialNumber = {0}",
                    serial
                );
            }

            let meta_rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &meta_sql))
                .await
                .map_err(|e| format!("Metadata query failed: {}", e))?;

            struct PointMeta {
                label: Option<String>,
                engineering_units: Option<String>,
                range_field: Option<String>,
                digital_analog: Option<String>,
                description: Option<String>,
                current_value: Option<String>,
                auto_manual: Option<String>,
                filter_field: Option<String>,
            }
            let mut meta_map: std::collections::HashMap<String, PointMeta> = std::collections::HashMap::new();
            for row in &meta_rows {
                let pt: String = row.try_get("", "point_type").unwrap_or_default();
                let idx_str: String = row.try_get("", "point_index").unwrap_or_default();
                if !idx_str.is_empty() {
                    let key = format!("{}:{}", pt, idx_str);
                    meta_map.insert(key, PointMeta {
                        label: row.try_get("", "Label").ok(),
                        engineering_units: row.try_get("", "engineering_units").ok(),
                        range_field: row.try_get("", "range_field").ok(),
                        digital_analog: row.try_get("", "digital_analog").ok(),
                        description: row.try_get("", "description").ok(),
                        current_value: row.try_get("", "current_value").ok(),
                        auto_manual: row.try_get("", "auto_manual").ok(),
                        filter_field: row.try_get("", "filter_field").ok(),
                    });
                }
            }

            let mut tag_map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
            for entry in &tag_entries {
                let key = format!("{}:{}", entry.point_type, entry.point_index);
                tag_map.entry(key).or_default().push(entry.tag_name.clone());
            }

            let mut seen = std::collections::HashSet::new();
            for entry in &tag_entries {
                let key = format!("{}:{}", entry.point_type, entry.point_index);
                if seen.insert(key.clone()) {
                    let tags = tag_map.get(&key).cloned().unwrap_or_default();
                    let brick_class = brick_map.get(&key).cloned();
                    let meta = meta_map.get(&key);
                    // Tag entries store the 0-based DB index; every tool reports
                    // 1-based indexes so results can be fed back into point_read.
                    let display_index = match entry.point_index.parse::<i32>() {
                        Ok(n) => json!(n + 1),
                        Err(_) => json!(entry.point_index),
                    };
                    let digital = meta.and_then(|m| m.digital_analog.as_deref())
                        .map(|v| v.trim() == "0")
                        .unwrap_or(false);
                    let mapped = range_tables::range_field(
                        &entry.point_type,
                        meta.and_then(|m| m.range_field.as_deref()).and_then(|v| v.trim().parse::<i64>().ok()),
                        digital,
                    );
                    results.push(json!({
                        "point_type": entry.point_type,
                        "point_index": display_index,
                        "point_id": entry.point_id,
                        "label": meta.and_then(|m| m.description.clone()).filter(|v| !v.is_empty())
                            .or_else(|| meta.and_then(|m| m.label.clone())),
                        "short_label": meta.and_then(|m| m.label.clone()),
                        "value": scaled_value(meta.and_then(|m| m.current_value.as_deref())),
                        "raw_value": meta.and_then(|m| m.current_value.clone()),
                        "units": mapped["units"],
                        "range": mapped["range"],
                        "units_code": meta.and_then(|m| m.engineering_units.clone()),
                        "range_code": meta.and_then(|m| m.range_field.clone()),
                        "digital": digital,
                        "digital_analog": meta.and_then(|m| m.digital_analog.clone()),
                        // "0" = Manual, "1" = Auto. A keypad variable left in Manual
                        // cannot be updated by the device program.
                        "auto_manual": meta.and_then(|m| m.auto_manual.clone()),
                        "auto_manual_mode": meta
                            .and_then(|m| m.auto_manual.as_deref())
                            .and_then(parse_auto_manual_mode),
                        "filter": meta.and_then(|m| m.filter_field.clone()),
                        "haystack_tags": tags,
                        "brick_class": brick_class,
                    }));
                }
            }

            serde_json::to_string_pretty(&json!({
                "points": results,
                "total": results.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_point_get_metadata" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let point_type = args.get("point_type").and_then(|v| v.as_str())
                .and_then(normalize_point_type)
                .ok_or_else(|| "point_type required (INPUT, OUTPUT or VARIABLE)".to_string())?;
            let point_index: i32 = args.get("point_index")
                .and_then(|v| v.as_i64()).map(|n| n as i32 - 1)
                .ok_or_else(|| "point_index required".to_string())?;

            // Validate point_type early — prevents SQL injection
            if point_type != "INPUT" && point_type != "OUTPUT" && point_type != "VARIABLE" {
                return Err(format!("Invalid point_type: {}. Must be INPUT, OUTPUT, or VARIABLE", point_type));
            }

            let sn_filter = vec![serial];
            let tag_entries = ts::get_point_tags(db, &sn_filter, Some(point_type))
                .await
                .map_err(|e| format!("Failed to get tags: {}", e))?;
            let tags: Vec<String> = tag_entries
                .iter()
                .filter(|e| {
                    let idx_str = e.point_index.parse::<i32>().ok();
                    idx_str == Some(point_index) || e.point_index == point_index.to_string()
                })
                .map(|e| e.tag_name.clone())
                .collect();

            let bc_sql = format!(
                "SELECT brick_class FROM HAYSTACK_POINT_BRICK_CLASS
                 WHERE serial_number = {} AND point_type = '{}' AND point_index = {}",
                serial, point_type, point_index
            );
            let bc_rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &bc_sql))
                .await
                .map_err(|e| format!("Brick query failed: {}", e))?;
            let brick_class = bc_rows.first().and_then(|r| r.try_get::<String>("", "brick_class").ok());

            let table_name = match point_type {
                "INPUT" => "INPUTS",
                "OUTPUT" => "OUTPUTS",
                "VARIABLE" => "VARIABLES",
                _ => unreachable!(), // validated above
            };
            let idx_col = match point_type {
                "INPUT" => "Input_Index", "OUTPUT" => "Output_Index", _ => "Variable_Index"
            };
            let pt_sql = format!(
                "SELECT Label, Units, Range_Field, Digital_Analog, Full_Label, fValue, \
                 Auto_Manual, Filter_Field
                 FROM {} WHERE SerialNumber = {} AND {} = '{}'",
                table_name, serial, idx_col, point_index
            );
            let pt_rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &pt_sql))
                .await
                .map_err(|e| format!("Point query failed: {}", e))?;

            let (label, units, range_field, digital_analog, description, current_value, auto_manual, filter_field) = if let Some(row) = pt_rows.first() {
                (
                    row.try_get::<String>("", "Label").ok(),
                    row.try_get::<String>("", "Units").ok(),
                    row.try_get::<String>("", "Range_Field").ok(),
                    row.try_get::<String>("", "Digital_Analog").ok(),
                    row.try_get::<String>("", "Full_Label").ok(),
                    row.try_get::<String>("", "fValue").ok(),
                    row.try_get::<String>("", "Auto_Manual").ok(),
                    row.try_get::<String>("", "Filter_Field").ok(),
                )
            } else {
                (None, None, None, None, None, None, None, None)
            };

            let point_id = format!("dev{}.{}{}",
                serial,
                match point_type { "INPUT" => "in", "OUTPUT" => "out", _ => "var" },
                point_index
            );

            // `point_index` arrives 1-based (UI convention) while the DB columns
            // are 0-based: echo the caller's value so responses can be fed back
            // into any point tool unchanged.
            let digital = digital_analog.as_deref().map(|v| v.trim() == "0").unwrap_or(false);
            let mapped = range_tables::range_field(
                point_type,
                range_field.as_deref().and_then(|v| v.trim().parse::<i64>().ok()),
                digital,
            );
            let value = scaled_value(current_value.as_deref());
            serde_json::to_string_pretty(&json!({
                "serial_number": serial,
                "point_type": point_type,
                "point_index": point_index + 1,
                "point_id": point_id,
                "label": description.clone().filter(|v| !v.is_empty()).or(label.clone()),
                "short_label": label,
                "full_label": description,
                "value": value,
                "current_value": current_value,
                "current_value_num": value,
                "units": mapped["units"],
                "range": mapped["range"],
                "units_code": units,
                "range_code": range_field,
                "digital": digital,
                "digital_analog": digital_analog,
                // "0" = Manual, "1" = Auto. A keypad variable left in Manual
                // cannot be updated by the device program.
                "auto_manual": auto_manual,
                "auto_manual_mode": auto_manual.as_deref().and_then(parse_auto_manual_mode),
                "filter": filter_field,
                "haystack_tags": tags,
                "brick_class": brick_class,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_metadata_search" => {
            let query = args.get("query").and_then(|v| v.as_str())
                .ok_or_else(|| "query required".to_string())?;
            let device_serials: Option<Vec<i32>> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect());
            let point_types: Option<Vec<String>> = args
                .get("point_types")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect());
            let limit: usize = args.get("limit")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(50);

            let req = ts::SearchPointsRequest {
                device_serials,
                point_types,
                tag_filter: None,
                label_filter: Some(query.to_string()),
                units_filter: None,
            };
            let entries = ts::search_points(db, &req)
                .await
                .map_err(|e| format!("Search failed: {}", e))?;

            // Tag entries carry the 0-based DB index as a string; expose 1-based
            // numbers like every other tool so a hit can be fed straight into
            // t3000_point_read.
            let results: Vec<Value> = entries
                .iter()
                .take(limit)
                .map(|entry| {
                    let mut value = serde_json::to_value(entry).unwrap_or(Value::Null);
                    if let Ok(index) = entry.point_index.parse::<i32>() {
                        value["point_index"] = json!(index + 1);
                    }
                    value
                })
                .collect();
            serde_json::to_string_pretty(&json!({
                // `total` = every match (before the limit), `returned` = rows below.
                "results": results,
                "total": entries.len(),
                "returned": results.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Semantic Search ═══ 

        "t3000_point_search" => {
            let query = args.get("query").and_then(|v| v.as_str())
                .ok_or_else(|| "query required".to_string())?;
            let serial_filter: Option<Vec<i32>> = args.get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect());
            let limit: usize = args.get("limit").and_then(|v| v.as_u64()).map(|n| n as usize).unwrap_or(10);

            let query_lower = query.to_lowercase();
            let query_words: Vec<&str> = query_lower.split_whitespace().collect();

            // Collect all points with their full metadata for scoring
            let all_serials: Vec<i32> = if let Some(ref sf) = serial_filter { sf.clone() } else {
                let dev_sql = "SELECT SerialNumber FROM DEVICES";
                db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, dev_sql)).await
                    .map_err(|e| format!("Device list failed: {}", e))?
                    .iter()
                    .filter_map(|r| r.try_get::<i32>("", "SerialNumber").ok())
                    .collect()
            };

            let mut scored: Vec<(i32, Value)> = Vec::new();
            for sn in &all_serials {
                let sn_filter = vec![*sn];
                let tag_entries = ts::get_point_tags(db, &sn_filter, None).await.unwrap_or_default();
                if tag_entries.is_empty() { continue; }

                let pt_sql = format!(
                    "SELECT 'INPUT' as point_type, Input_Index as point_index, Label, Units, Full_Label, fValue, Range_Field, Digital_Analog \
                     FROM INPUTS WHERE SerialNumber = {0} \
                     UNION ALL SELECT 'OUTPUT', Output_Index, Label, Units, Full_Label, fValue, Range_Field, Digital_Analog \
                     FROM OUTPUTS WHERE SerialNumber = {0} \
                     UNION ALL SELECT 'VARIABLE', Variable_Index, Label, Units, Full_Label, fValue, Range_Field, Digital_Analog \
                     FROM VARIABLES WHERE SerialNumber = {0}", sn
                );
                let pt_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &pt_sql)).await.unwrap_or_default();

                let mut tag_map: HashMap<String, Vec<String>> = HashMap::new();
                for e in &tag_entries {
                    tag_map.entry(format!("{}:{}", e.point_type, e.point_index)).or_default().push(e.tag_name.clone());
                }

                for row in &pt_rows {
                    let pt: String = row.try_get("", "point_type").unwrap_or_default();
                    let idx: String = row.try_get("", "point_index").unwrap_or_default();
                    let label: String = row.try_get("", "Label").unwrap_or_default();
                    let units: String = row.try_get("", "Units").unwrap_or_default();
                    let desc: String = row.try_get("", "Full_Label").unwrap_or_default();
                    let fval: String = row.try_get("", "fValue").unwrap_or_default();
                    let range_code: String = row.try_get("", "Range_Field").unwrap_or_default();
                    let digital: bool = row.try_get::<String>("", "Digital_Analog")
                        .map(|v| v.trim() == "0")
                        .unwrap_or(false);

                    let key = format!("{}:{}", pt, idx);
                    let tags = tag_map.get(&key).cloned().unwrap_or_default();
                    let label_lower = label.to_lowercase();
                    let desc_lower = desc.to_lowercase();
                    let pt_lower = pt.to_lowercase();
                    let units_lower = units.to_lowercase();

                    // Score: word matches in label (×3), description (×2), tags (×2), point_type, units
                    let mut score: i32 = 0;
                    for w in &query_words {
                        if label_lower.contains(w) { score += 3; }
                        if desc_lower.contains(w) { score += 2; }
                        if pt_lower.contains(w) { score += 1; }
                        if units_lower.contains(w) { score += 1; }
                        for t in &tags { if t.to_lowercase().contains(w) { score += 2; } }
                    }
                    if score > 0 {
                        let mapped = range_tables::range_field(
                            &pt,
                            range_code.trim().parse::<i64>().ok(),
                            digital,
                        );
                        let display_val = scaled_value(Some(fval.as_str()));
                        // `idx` is the 0-based DB index (string); report 1-based
                        // so the hit can be passed straight to t3000_point_read.
                        let display_index = match idx.parse::<i32>() {
                            Ok(n) => json!(n + 1),
                            Err(_) => json!(idx.clone()),
                        };
                        scored.push((score, json!({
                            "serial_number": sn, "point_type": pt, "point_index": display_index,
                            "label": if desc.is_empty() { label.clone() } else { desc },
                            "short_label": label,
                            "units": mapped["units"],
                            "range": mapped["range"],
                            "units_code": units,
                            "range_code": range_code,
                            "current_value": display_val,
                            "haystack_tags": tags,
                            "score": score
                        })));
                    }
                }
            }
            scored.sort_by(|a, b| b.0.cmp(&a.0));
            let total = scored.len();
            let results: Vec<Value> = scored.into_iter().take(limit).map(|(_, v)| v).collect();
            serde_json::to_string_pretty(&json!({
                // Same contract as t3000_metadata_search: total = all matches
                // before the limit, returned = rows actually included.
                "results": results,
                "total": total,
                "returned": results.len()
            }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Operational ═══ 

        "t3000_point_read" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let point_type = args.get("point_type").and_then(|v| v.as_str())
                .and_then(normalize_point_type)
                .ok_or_else(|| "point_type required (INPUT, OUTPUT or VARIABLE)".to_string())?;
            let one_based_index: i32 = args.get("point_index")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "point_index required".to_string())?;
            if !(1..=64).contains(&one_based_index) {
                return Err(format!(
                    "point_index is 1-based (1..64, matching the UI: IN1 = 1); got {}",
                    one_based_index
                ));
            }
            let point_index = one_based_index - 1;

            let (table, idx_col) = match point_type {
                "INPUT" => ("INPUTS", "Input_Index"),
                "OUTPUT" => ("OUTPUTS", "Output_Index"),
                "VARIABLE" => ("VARIABLES", "Variable_Index"),
                _ => return Err(format!("Invalid point_type: {}", point_type)),
            };

            let sql = format!(
                "SELECT Label, Full_Label, fValue, Units, Range_Field, Digital_Analog \
                 FROM {} WHERE SerialNumber = {} AND {} = '{}'",
                table, serial, idx_col, point_index
            );
            let rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql))
                .await
                .map_err(|e| format!("Query failed: {}", e))?;

            if let Some(row) = rows.first() {
                let label: Option<String> = row.try_get("", "Label").ok();
                let full_label: Option<String> = row.try_get("", "Full_Label").ok();
                let fvalue: Option<String> = row.try_get("", "fValue").ok();
                let units_code: Option<String> = row.try_get("", "Units").ok();
                let range_code: Option<String> = row.try_get("", "Range_Field").ok();
                let digital: bool = row.try_get::<String>("", "Digital_Analog")
                    .map(|v| v.trim() == "0")
                    .unwrap_or(false);

                let mapped = range_tables::range_field(
                    point_type,
                    range_code.as_deref().and_then(|v| v.trim().parse::<i64>().ok()),
                    digital,
                );

                Ok(json!({
                    "serial_number": serial,
                    "point_type": point_type,
                    "point_index": one_based_index,
                    "label": full_label.clone().filter(|v| !v.is_empty()).or(label.clone()),
                    "short_label": label,
                    "value": scaled_value(fvalue.as_deref()),
                    "raw_value": fvalue,
                    "units": mapped["units"],
                    "range": mapped["range"],
                    "units_code": units_code,
                    "range_code": range_code,
                    "digital": digital,
                    "timestamp": Utc::now().to_rfc3339(),
                }).to_string())
            } else {
                // An error, not a payload: a caller must not mistake a missing
                // point for a successful read.
                Err(format!(
                    "No {} {} stored for device {} (run t3000_device_refresh to load it from the device)",
                    point_type, one_based_index, serial
                ))
            }
        }

        "t3000_point_write" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let point_type = args.get("point_type").and_then(|v| v.as_str())
                .and_then(normalize_point_type)
                .ok_or_else(|| "point_type required (INPUT, OUTPUT or VARIABLE)".to_string())?;
            let one_based_index: i32 = args.get("point_index")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "point_index required".to_string())?;
            if !(1..=64).contains(&one_based_index) {
                return Err(format!(
                    "point_index is 1-based (1..64, matching the UI: IN1 = 1); got {}",
                    one_based_index
                ));
            }
            let point_index = one_based_index - 1;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
            let field = args.get("field").and_then(|v| v.as_str()).unwrap_or("value");

            let valid_fields = ["value", "label", "description", "range", "auto_manual", "digital_analog"];
            if field == "units" {
                return Err(
                    "T3000 derives units from the range code — write field 'range' instead of 'units'".to_string(),
                );
            }
            if !valid_fields.contains(&field) {
                return Err(format!("Invalid field '{}'. Valid fields: {}", field, valid_fields.join(", ")));
            }

            if point_type != "INPUT" && !confirm {
                return Err(format!(
                    "Write to {} point requires confirm: true for safety",
                    point_type
                ));
            }

            let raw_value = args.get("value").cloned().unwrap_or(Value::Null);
            let value_str = match &raw_value {
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => (if *b { "1" } else { "0" }).to_string(),
                Value::String(s) => s.clone(),
                _ => return Err("value must be number, boolean, or string".to_string()),
            };
            let value_str = if field == "auto_manual" {
                normalize_auto_manual(&value_str)?
            } else {
                value_str
            };

            info!("[MCP] point_write: serial={} type={} idx={} field={} val={}",
                serial, point_type, point_index, field, value_str);
            let write_result = point_write_ffi(db, serial, point_type, point_index, field, &value_str).await?;

            // Optional read-back: report the stored row after the write, for **any**
            // field. It used to run only for `field == "value"`, and it never
            // reported the Auto/Manual mode — so a write of the wrong mode was
            // invisible. That is exactly what happened on 2026-11-30: the customer
            // asked for Manual, the call sent `auto_manual: 1` (= Auto), and nothing
            // in the response could show it.
            let readback = args.get("readback").and_then(|v| v.as_bool()).unwrap_or(false);
            if readback {
                let (table, idx_col, val_col, label_col, units_col) = match point_type {
                    "INPUT" => ("INPUTS", "Input_Index", "fValue", "Label", "Units"),
                    "OUTPUT" => ("OUTPUTS", "Output_Index", "fValue", "Label", "Units"),
                    _ => ("VARIABLES", "Variable_Index", "fValue", "Label", "Units"),
                };
                let sql = format!(
                    "SELECT {}, {}, {}, Full_Label, Auto_Manual FROM {} WHERE SerialNumber = {} AND {} = '{}'",
                    val_col, label_col, units_col, table, serial, idx_col, point_index
                );
                if let Ok(rows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await {
                    if let Some(row) = rows.first() {
                        let readback_val: Option<String> = row.try_get("", val_col).ok();
                        let readback_label: Option<String> = row.try_get("", label_col).ok();
                        let readback_units: Option<String> = row.try_get("", units_col).ok();
                        let readback_full: Option<String> = row.try_get("", "Full_Label").ok();
                        let readback_mode: Option<String> = row.try_get("", "Auto_Manual").ok();
                        let parsed = readback_val.as_ref().and_then(|v| v.parse::<f64>().ok());
                        let display = if point_type == "INPUT" { parsed.map(|x| x / 1000.0) } else { parsed };
                        return Ok(json!({
                            "success": true,
                            "written_field": field,
                            "written_value": value_str,
                            "readback": {
                                "label": readback_label,
                                "full_label": readback_full,
                                "value": display,
                                "units": readback_units,
                                // "1" = Auto (the program may write it), "0" = Manual
                                "auto_manual": readback_mode,
                                "auto_manual_mode": readback_mode.as_deref().and_then(parse_auto_manual_mode),
                            },
                            "timestamp": Utc::now().to_rfc3339(),
                        }).to_string());
                    }
                }
            }

            Ok(write_result)
        }

        "t3000_point_read_batch" => {
            let points: Vec<Value> = args.get("points")
                .and_then(|v| v.as_array())
                .map(|a| a.to_vec())
                .unwrap_or_default();

            let mut results: Vec<Value> = Vec::new();
            let mut errors: Vec<Value> = Vec::new();
            for point in &points {
                let sn = point.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32);
                let pt_raw = point.get("point_type").and_then(|v| v.as_str());
                let pt = pt_raw.and_then(normalize_point_type);
                let one_based_index = point.get("point_index").and_then(|v| v.as_i64()).map(|n| n as i32);

                // One bad entry must not sink the batch, but it must be reported
                // instead of silently shrinking `results`.
                let (Some(sn), Some(one_based_index)) = (sn, one_based_index) else {
                    errors.push(json!({ "point": point, "error": "serial_number and point_index are required" }));
                    continue;
                };
                let Some(pt) = pt else {
                    // A misspelt type must say so instead of claiming it is missing.
                    let error = match pt_raw {
                        Some(raw) => format!("Invalid point_type: {} (use INPUT, OUTPUT or VARIABLE)", raw),
                        None => "point_type is required".to_string(),
                    };
                    errors.push(json!({ "serial_number": sn, "point_index": one_based_index, "error": error }));
                    continue;
                };
                if !matches!(pt, "INPUT" | "OUTPUT" | "VARIABLE") {
                    errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                        "error": format!("Invalid point_type: {}", pt) }));
                    continue;
                }
                if !(1..=64).contains(&one_based_index) {
                    errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                        "error": "point_index is 1-based (1..64, matching the UI: IN1 = 1)" }));
                    continue;
                }
                let idx = one_based_index - 1;
                {
                    let (table, label_col, value_col, units_col) = match pt {
                        "INPUT" => ("INPUTS", "Label", "fValue", "Units"),
                        "OUTPUT" => ("OUTPUTS", "Label", "fValue", "Units"),
                        _ => ("VARIABLES", "Label", "fValue", "Units"),
                    };
                    let idx_col = match pt {
                        "INPUT" => "Input_Index", "OUTPUT" => "Output_Index", _ => "Variable_Index"
                    };
                    let sql = format!(
                        "SELECT {}, {}, {}, Full_Label, Range_Field, Digital_Analog, Auto_Manual FROM {} \
                         WHERE SerialNumber = {} AND {} = '{}'",
                        label_col, value_col, units_col, table, sn, idx_col, idx
                    );
                    if let Ok(rows) = db
                        .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql))
                        .await
                    {
                        if let Some(row) = rows.first() {
                            let label: Option<String> = row.try_get("", label_col).ok();
                            let full_label: Option<String> = row.try_get("", "Full_Label").ok();
                            let fvalue: Option<String> = row.try_get("", value_col).ok();
                            let units: Option<String> = row.try_get("", units_col).ok();
                            let range_code: Option<String> = row.try_get("", "Range_Field").ok();
                            let digital = row.try_get::<String>("", "Digital_Analog")
                                .map(|v| v.trim() == "0")
                                .unwrap_or(false);
                            let mapped = range_tables::range_field(
                                pt,
                                range_code.as_deref().and_then(|v| v.trim().parse::<i64>().ok()),
                                digital,
                            );
                            let val = scaled_value(fvalue.as_deref());
                            let auto_manual: Option<String> = row.try_get("", "Auto_Manual").ok();
                            results.push(json!({
                                "serial_number": sn,
                                "point_type": pt,
                                "point_index": one_based_index,
                                "label": full_label.clone().filter(|v| !v.is_empty()).or(label.clone()),
                                "short_label": label,
                                "full_label": full_label,
                                "value": val,
                                "raw_value": fvalue,
                                "units": mapped["units"],
                                "range": mapped["range"],
                                "units_code": units,
                                "range_code": range_code,
                                "digital": digital,
                                // "0" = Manual (the program cannot write it), "1" = Auto
                                "auto_manual": auto_manual,
                                "auto_manual_mode": auto_manual.as_deref().and_then(parse_auto_manual_mode),
                            }));
                        } else {
                            errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                                "error": format!("No {} {} stored for device {} (run t3000_device_refresh to load it from the device)", pt, one_based_index, sn) }));
                        }
                    } else {
                        errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                            "error": "Query failed" }));
                    }
                }
            }

            Ok(json!({
                "results": results,
                "errors": errors,
                "requested": points.len(),
                "returned": results.len(),
                "timestamp": Utc::now().to_rfc3339(),
            }).to_string())
        }

        "t3000_point_write_batch" => {
            let points: Vec<Value> = args.get("points")
                .and_then(|v| v.as_array())
                .map(|a| a.to_vec())
                .unwrap_or_default();
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);

            if !confirm {
                return Err("Batch write requires confirm: true for safety".to_string());
            }

            let mut updated = 0;
            let mut errors: Vec<Value> = Vec::new();
            for point in &points {
                let sn = point.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32);
                let pt_raw = point.get("point_type").and_then(|v| v.as_str());
                let pt = pt_raw.and_then(normalize_point_type);
                let one_based_index = point.get("point_index").and_then(|v| v.as_i64()).map(|n| n as i32);
                let val = point.get("value");
                let field = point.get("field").and_then(|v| v.as_str()).unwrap_or("value");

                // A bad entry must be explained, not silently skipped.
                let (Some(sn), Some(one_based_index), Some(val)) = (sn, one_based_index, val) else {
                    errors.push(json!({ "point": point, "error": "serial_number, point_index and value are required" }));
                    continue;
                };
                let Some(pt) = pt else {
                    let error = match pt_raw {
                        Some(raw) => format!("Invalid point_type: {} (use INPUT, OUTPUT or VARIABLE)", raw),
                        None => "point_type is required".to_string(),
                    };
                    errors.push(json!({ "serial_number": sn, "point_index": one_based_index, "error": error }));
                    continue;
                };
                if !matches!(pt, "INPUT" | "OUTPUT" | "VARIABLE") {
                    errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                        "error": format!("Invalid point_type: {}", pt) }));
                    continue;
                }
                if !(1..=64).contains(&one_based_index) {
                    errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                        "error": "point_index is 1-based (1..64, matching the UI: IN1 = 1)" }));
                    continue;
                }
                let value_str = match val {
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => (if *b { "1" } else { "0" }).to_string(),
                    Value::String(s) => s.clone(),
                    _ => {
                        errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                            "error": "value must be number, boolean, or string" }));
                        continue;
                    }
                };
                let value_str = if field == "auto_manual" {
                    match normalize_auto_manual(&value_str) {
                        Ok(normalized) => normalized,
                        Err(error) => {
                            errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                                "field": field, "error": error }));
                            continue;
                        }
                    }
                } else {
                    value_str
                };
                match point_write_ffi(db, sn, pt, one_based_index - 1, field, &value_str).await {
                    Ok(_) => updated += 1,
                    Err(e) => errors.push(json!({ "serial_number": sn, "point_type": pt, "point_index": one_based_index,
                        "field": field, "error": e })),
                }
            }

            let result = json!({
                "success": errors.is_empty(),
                "count": updated,
                "errors": errors,
                "timestamp": Utc::now().to_rfc3339(),
            });
            Ok(result.to_string())
        }

        "t3000_point_batch_metadata" => {
            let points: Vec<Value> = args.get("points")
                .and_then(|v| v.as_array())
                .map(|a| a.to_vec())
                .unwrap_or_default();

            let mut results: Vec<Value> = Vec::new();
            let mut errors: Vec<Value> = Vec::new();
            for point in &points {
                let sn = point.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32);
                let pt_raw = point.get("point_type").and_then(|v| v.as_str());
                let pt = pt_raw.and_then(normalize_point_type);
                let one_based_index = point.get("point_index").and_then(|v| v.as_i64()).map(|n| n as i32);
                let (Some(sn), Some(one_based_index)) = (sn, one_based_index) else {
                    errors.push(json!({ "point": point, "error": "serial_number and point_index are required" }));
                    continue;
                };
                let Some(pt_str) = pt else {
                    let error = match pt_raw {
                        Some(raw) => format!("Invalid point_type: {} (use INPUT, OUTPUT or VARIABLE)", raw),
                        None => "point_type is required".to_string(),
                    };
                    errors.push(json!({ "serial_number": sn, "point_index": one_based_index, "error": error }));
                    continue;
                };
                if !matches!(pt_str, "INPUT" | "OUTPUT" | "VARIABLE") {
                    errors.push(json!({ "serial_number": sn, "point_type": pt_str, "point_index": one_based_index,
                        "error": format!("Invalid point_type: {}", pt_str) }));
                    continue;
                }
                if !(1..=64).contains(&one_based_index) {
                    errors.push(json!({ "serial_number": sn, "point_type": pt_str, "point_index": one_based_index,
                        "error": "point_index is 1-based (1..64, matching the UI: IN1 = 1)" }));
                    continue;
                }
                let idx = one_based_index - 1;
                {
                    let (table, idx_col) = match pt_str {
                        "INPUT" => ("INPUTS", "Input_Index"),
                        "OUTPUT" => ("OUTPUTS", "Output_Index"),
                        _ => ("VARIABLES", "Variable_Index"),
                    };
                    let sql = format!(
                        "SELECT Label, Units, Range_Field, Digital_Analog, Full_Label, fValue
                         FROM {} WHERE SerialNumber = {} AND {} = '{}'",
                        table, sn, idx_col, idx
                    );
                    if let Ok(rows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await {
                        if let Some(row) = rows.first() {
                            let label: Option<String> = row.try_get("", "Label").ok();
                            let units: Option<String> = row.try_get("", "Units").ok();
                            let range: Option<String> = row.try_get("", "Range_Field").ok();
                            let da: Option<String> = row.try_get("", "Digital_Analog").ok();
                            let desc: Option<String> = row.try_get("", "Full_Label").ok();
                            let fval: Option<String> = row.try_get("", "fValue").ok();
                            let display_val = scaled_value(fval.as_deref());

                            // Get tags
                            let sn_filter = vec![sn];
                            let tag_entries = ts::get_point_tags(db, &sn_filter, Some(pt_str)).await.unwrap_or_default();
                            let tags: Vec<String> = tag_entries.iter()
                                .filter(|e| e.point_index == idx.to_string())
                                .map(|e| e.tag_name.clone())
                                .collect();

                            // Get brick class
                            let bc_sql = format!(
                                "SELECT brick_class FROM HAYSTACK_POINT_BRICK_CLASS
                                 WHERE serial_number = {} AND point_type = '{}' AND point_index = {}",
                                sn, pt_str, idx
                            );
                            let bc = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &bc_sql)).await
                                .ok().and_then(|r| r.first().and_then(|r2| r2.try_get::<String>("", "brick_class").ok()));

                            let digital = da.as_deref().map(|v| v.trim() == "0").unwrap_or(false);
                            let mapped = range_tables::range_field(
                                pt_str,
                                range.as_deref().and_then(|v| v.trim().parse::<i64>().ok()),
                                digital,
                            );
                            results.push(json!({
                                "serial_number": sn, "point_type": pt_str, "point_index": one_based_index,
                                "label": desc.clone().filter(|d| !d.is_empty()).or_else(|| label.clone()),
                                "short_label": label,
                                "value": display_val, "raw_value": fval,
                                "units": mapped["units"], "range": mapped["range"],
                                "units_code": units, "range_code": range,
                                "digital": digital, "digital_analog": da,
                                "haystack_tags": tags, "brick_class": bc,
                            }));
                        } else {
                            errors.push(json!({ "serial_number": sn, "point_type": pt_str, "point_index": one_based_index,
                                "error": format!("No {} {} stored for device {} (run t3000_device_refresh to load it from the device)", pt_str, one_based_index, sn) }));
                        }
                    } else {
                        errors.push(json!({ "serial_number": sn, "point_type": pt_str, "point_index": one_based_index,
                            "error": "Query failed" }));
                    }
                }
            }

            serde_json::to_string_pretty(&json!({
                "results": results, "errors": errors,
                "requested": points.len(), "returned": results.len(),
                "timestamp": Utc::now().to_rfc3339(),
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Analytics ═══ 

        "t3000_haystack_validate" => {
            let serials: Option<Vec<i32>> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect());

            let sn_filter = serials.as_ref().map(|sns| {
                sns.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",")
            });

            let mut warnings: Vec<Value> = Vec::new();
            let mut errors: Vec<Value> = Vec::new();

            // Rule 1: sensor tag must be INPUT
            let mut sql1 = String::from(
                "SELECT pt.serial_number, pt.point_type, pt.point_index, pt.point_id
                 FROM HAYSTACK_POINT_TAGS pt
                 WHERE pt.tag_name = 'sensor' AND pt.point_type != 'INPUT'"
            );
            if let Some(ref sf) = sn_filter {
                if !sf.is_empty() {
                    sql1.push_str(&format!(" AND pt.serial_number IN ({})", sf));
                }
            }
            if let Ok(rows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql1)).await {
                for row in &rows {
                    let pt: String = row.try_get("", "point_type").unwrap_or_default();
                    errors.push(json!({
                        "point_id": row.try_get::<String>("", "point_id").unwrap_or_default(),
                        "issue": format!("Tag 'sensor' assigned to {} point (should be INPUT)", pt)
                    }));
                }
            }

            // Rule 2: cmd tag must be OUTPUT
            let mut sql2 = String::from(
                "SELECT pt.serial_number, pt.point_type, pt.point_index, pt.point_id
                 FROM HAYSTACK_POINT_TAGS pt
                 WHERE pt.tag_name = 'cmd' AND pt.point_type != 'OUTPUT'"
            );
            if let Some(ref sf) = sn_filter {
                if !sf.is_empty() {
                    sql2.push_str(&format!(" AND pt.serial_number IN ({})", sf));
                }
            }
            if let Ok(rows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql2)).await {
                for row in &rows {
                    let pt: String = row.try_get("", "point_type").unwrap_or_default();
                    errors.push(json!({
                        "point_id": row.try_get::<String>("", "point_id").unwrap_or_default(),
                        "issue": format!("Tag 'cmd' assigned to {} point (should be OUTPUT)", pt)
                    }));
                }
            }

            // Rule 3: air tag without disambiguator
            let mut air_sql = String::from(
                "SELECT pt1.serial_number, pt1.point_type, pt1.point_index, pt1.point_id
                FROM HAYSTACK_POINT_TAGS pt1
                WHERE pt1.tag_name = 'air'
                AND NOT EXISTS (
                    SELECT 1 FROM HAYSTACK_POINT_TAGS pt2
                    WHERE pt2.serial_number = pt1.serial_number
                    AND pt2.point_type = pt1.point_type
                    AND pt2.point_index = pt1.point_index
                    AND pt2.tag_name IN ('temp', 'humidity', 'pressure', 'flow', 'quality')
                )"
            );
            // The serial filter has to apply here too, otherwise a single-device
            // validation reports warnings from every other device.
            if let Some(ref sf) = sn_filter {
                if !sf.is_empty() {
                    air_sql.push_str(&format!(" AND pt1.serial_number IN ({})", sf));
                }
            }
            if let Ok(rows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &air_sql)).await {
                for row in &rows {
                    warnings.push(json!({
                        "point_id": row.try_get::<String>("", "point_id").unwrap_or_default(),
                        "issue": "Tag 'air' present without temp/humidity/pressure/flow/quality - ambiguous sensor type"
                    }));
                }
            }

            let passed = errors.is_empty();

            Ok(json!({
                "passed": passed,
                "warnings": warnings,
                "errors": errors,
                "warning_count": warnings.len(),
                "error_count": errors.len(),
            }).to_string())
        }

        "t3000_haystack_export" => {
            let serials: Vec<i32> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect())
                .unwrap_or_default();
            let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("haystack-json");

            if serials.is_empty() {
                return Err("serial_numbers is required — pass at least one device serial (see t3000_device_list)".to_string());
            }

            let sn_list = serials.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",");

            // A wrong/unknown serial used to return an empty document, which reads as
            // "this device has no data" instead of "that device does not exist".
            let known_sql = format!(
                "SELECT SerialNumber FROM DEVICES WHERE SerialNumber IN ({})",
                sn_list
            );
            let known_rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &known_sql))
                .await
                .map_err(|e| format!("Device lookup failed: {}", e))?;
            let known: Vec<i32> = known_rows
                .iter()
                .filter_map(|r| r.try_get::<i32>("", "SerialNumber").ok())
                .collect();
            let unknown: Vec<String> = serials
                .iter()
                .filter(|s| !known.contains(s))
                .map(|s| s.to_string())
                .collect();
            if !unknown.is_empty() {
                return Err(format!(
                    "Unknown device serial(s): {}. Use t3000_device_list to see the available serials.",
                    unknown.join(", ")
                ));
            }

            let sql = format!(
                "SELECT pt.serial_number, pt.point_type, pt.point_index, pt.point_id, pt.tag_name,
                        bc.brick_class
                 FROM HAYSTACK_POINT_TAGS pt
                 LEFT JOIN HAYSTACK_POINT_BRICK_CLASS bc
                   ON pt.serial_number = bc.serial_number
                   AND pt.point_type = bc.point_type
                   AND CAST(pt.point_index AS INTEGER) = bc.point_index
                 WHERE pt.serial_number IN ({})
                 ORDER BY pt.serial_number, pt.point_type, pt.point_index",
                sn_list
            );

            let rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql))
                .await
                .map_err(|e| format!("Export query failed: {}", e))?;

            match format {
                "haystack-json" => {
                    let mut entities: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
                    for row in &rows {
                        let point_id: String = row.try_get("", "point_id").unwrap_or_default();
                        let tag: String = row.try_get("", "tag_name").unwrap_or_default();
                        let bc: Option<String> = row.try_get("", "brick_class").ok();
                        let sn: i32 = row.try_get("", "serial_number").unwrap_or(0);
                        let pt: String = row.try_get("", "point_type").unwrap_or_default();
                        let idx: String = row.try_get("", "point_index").unwrap_or_default();

                        let entry = entities.entry(point_id.clone()).or_insert_with(|| json!({
                            "id": format!("dev{}.{}{}",
                                sn,
                                match pt.as_str() { "INPUT" => "in", "OUTPUT" => "out", _ => "var" },
                                idx
                            ),
                            "dis": format!("{} point {}", pt, idx),
                            "tags": {},
                        }));
                        if let Some(obj) = entry.as_object_mut() {
                            if let Some(tags) = obj.get_mut("tags").and_then(|t| t.as_object_mut()) {
                                tags.insert(tag.clone(), json!("m:"));
                            }
                            if let Some(bc_val) = &bc {
                                obj.insert("brickClass".to_string(), json!(bc_val));
                            }
                        }
                    }
                    let items: Vec<Value> = entities.into_values().collect();
                    serde_json::to_string_pretty(&json!({
                        "format": "haystack-json",
                        "rows": items,
                        "total": items.len()
                    }))
                    .map_err(|e| format!("Serialize error: {}", e))
                }

                "brick-ttl" => {
                    let mut ttl = String::from("@prefix brick: <https://brickschema.org/schema/Brick#> .\n");
                    ttl.push_str("@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n");
                    ttl.push_str("@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\n");

                    let mut brick_classes: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
                    for row in &rows {
                        let point_id: String = row.try_get("", "point_id").unwrap_or_default();
                        let bc: Option<String> = row.try_get("", "brick_class").ok();
                        let tag: String = row.try_get("", "tag_name").unwrap_or_default();
                        if let Some(bc) = bc {
                            brick_classes.entry(bc).or_default().push(format!("{} [tag: {}]", point_id, tag));
                        }
                    }

                    for bc in brick_classes.keys() {
                        let entity_id = bc.to_lowercase().replace('_', "-");
                        ttl.push_str(&format!("t3000:{} a brick:{} ;\n", entity_id, bc));
                        ttl.push_str(&format!("    rdfs:label \"{}\" .\n\n", bc.replace('_', " ")));
                    }

                    Ok(json!({
                        "format": "brick-ttl",
                        "content": ttl,
                        "entity_count": brick_classes.len(),
                        "warning": if brick_classes.is_empty() && !rows.is_empty() {
                            Value::String("No Brick classes are assigned for these devices, so the TTL body is empty. Assign classes with t3000_haystack_auto_tag or a category='brick' rule.".to_string())
                        } else {
                            Value::Null
                        },
                    }).to_string())
                }

                "brick-jsonld" => {
                    let mut graph: Vec<Value> = Vec::new();
                    let mut brick_classes: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
                    for row in &rows {
                        let point_id: String = row.try_get("", "point_id").unwrap_or_default();
                        let bc: Option<String> = row.try_get("", "brick_class").ok();
                        let tag: String = row.try_get("", "tag_name").unwrap_or_default();
                        if let Some(bc) = bc {
                            brick_classes.entry(bc).or_default().push(format!("{} [tag: {}]", point_id, tag));
                        }
                    }

                    for bc in brick_classes.keys() {
                        let entity_id = format!("t3000:{}", bc.to_lowercase().replace('_', "-"));
                        graph.push(json!({
                            "@id": entity_id,
                            "@type": format!("brick:{}", bc),
                            "rdfs:label": bc.replace('_', " "),
                        }));
                    }

                    serde_json::to_string_pretty(&json!({
                        "format": "brick-jsonld",
                        "@context": {
                            "brick": "https://brickschema.org/schema/Brick#",
                            "rdf": "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
                            "rdfs": "http://www.w3.org/2000/01/rdf-schema#",
                            "t3000": "urn:t3000:"
                        },
                        "@graph": graph,
                        "entity_count": brick_classes.len(),
                        "warning": if brick_classes.is_empty() && !rows.is_empty() {
                            Value::String("No Brick classes are assigned for these devices, so @graph is empty. Assign classes with t3000_haystack_auto_tag or a category='brick' rule.".to_string())
                        } else {
                            Value::Null
                        },
                    }))
                    .map_err(|e| format!("Serialize error: {}", e))
                }

                "csv-flat" => {
                    // Flat CSV: every point as a row with label, type, index, value, units, tags, brick class
                    let sn_list2 = serials.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",");
                    let pts_sql = format!(
                        "SELECT pt.serial_number, pt.point_type, pt.point_index, pt.point_id,
                                pt.tag_name, bc.brick_class
                         FROM HAYSTACK_POINT_TAGS pt
                         LEFT JOIN HAYSTACK_POINT_BRICK_CLASS bc
                           ON pt.serial_number = bc.serial_number
                           AND pt.point_type = bc.point_type
                           AND CAST(pt.point_index AS INTEGER) = bc.point_index
                         WHERE pt.serial_number IN ({})
                         ORDER BY pt.serial_number, pt.point_type, pt.point_index",
                        sn_list2
                    );
                    let tag_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &pts_sql))
                        .await.unwrap_or_default();

                    // Build per-point tag/brick maps
                    let mut point_tags: HashMap<String, Vec<String>> = HashMap::new();
                    let mut point_brick: HashMap<String, String> = HashMap::new();
                    for r in &tag_rows {
                        let key = format!("{}:{}:{}",
                            r.try_get::<i32>("", "serial_number").unwrap_or(0),
                            r.try_get::<String>("", "point_type").unwrap_or_default(),
                            r.try_get::<String>("", "point_index").unwrap_or_default());
                        if let Ok(t) = r.try_get::<String>("", "tag_name") { point_tags.entry(key.clone()).or_default().push(t); }
                        if let Ok(bc) = r.try_get::<String>("", "brick_class") { point_brick.entry(key).or_insert(bc); }
                    }

                    // Collect all points from INPUTS/OUTPUTS/VARIABLES
                    struct FlatRow { sn: i32, pt: String, idx: String, label: String, desc: String, units: String, fval: String, da: String, range: String }
                    let mut all_rows: Vec<FlatRow> = Vec::new();
                    for sn in &serials {
                        let sq = format!(
                            "SELECT 'INPUT' as pt, Input_Index as idx, Label, Full_Label, Units, fValue, Digital_Analog, Range_Field as range_field FROM INPUTS WHERE SerialNumber={0}
                             UNION ALL SELECT 'OUTPUT', Output_Index, Label, Full_Label, Units, fValue, Digital_Analog, Range_Field as range_field FROM OUTPUTS WHERE SerialNumber={0}
                             UNION ALL SELECT 'VARIABLE', Variable_Index, Label, Full_Label, Units, fValue, Digital_Analog, Range_Field as range_field FROM VARIABLES WHERE SerialNumber={0}", sn
                        );
                        if let Ok(rows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sq)).await {
                            for r in &rows {
                                all_rows.push(FlatRow {
                                    sn: *sn,
                                    pt: r.try_get("", "pt").unwrap_or_default(),
                                    idx: r.try_get("", "idx").unwrap_or_default(),
                                    label: r.try_get("", "Label").unwrap_or_default(),
                                    desc: r.try_get("", "Full_Label").unwrap_or_default(),
                                    units: r.try_get("", "Units").unwrap_or_default(),
                                    fval: r.try_get("", "fValue").unwrap_or_default(),
                                    da: r.try_get("", "Digital_Analog").unwrap_or_default(),
                                    range: r.try_get("", "range_field").unwrap_or_default(),
                                });
                            }
                        }
                    }

                    let mut csv = String::from("serial_number,point_type,point_index,label,description,value,units,range,digital_analog,tags,brick_class,range_code,units_code\n");
                    for row in &all_rows {
                        let key = format!("{}:{}:{}", row.sn, row.pt, row.idx);
                        let tags = point_tags.get(&key).map(|t| t.join("; ")).unwrap_or_default();
                        let bc = point_brick.get(&key).map(|s| s.as_str()).unwrap_or("");
                        // fValue is stored x1000 for every point type — dividing only
                        // the INPUT rows mixed two scales in one column.
                        let display_val: String = row.fval
                            .parse::<f64>()
                            .map(|v| format!("{:.3}", v / 1000.0))
                            .unwrap_or_else(|_| row.fval.clone());
                        let digital = row.da.trim() == "0";
                        let range_code: Option<i64> = row.range.trim().parse().ok();
                        let units_code: Option<i64> = row.units.trim().parse().ok();
                        // Emit the human text (as t3000_point_read does) next to the raw
                        // codes — a bare code in a column called "units" is not a unit.
                        let range_text = range_code
                            .and_then(|c| range_tables::range_text(&row.pt, c, digital))
                            .map(|(range, _)| range)
                            .unwrap_or("");
                        let units_text = units_code
                            .and_then(|c| range_tables::range_text(&row.pt, c, digital))
                            .map(|(_, units)| units)
                            .unwrap_or("");
                        let escaped_label = row.label.replace('"', "\"\"");
                        let escaped_desc = row.desc.replace('"', "\"\"");
                        csv.push_str(&format!("{},{},{},\"{}\",\"{}\",{},\"{}\",\"{}\",{},{},{},{},{}\n",
                            row.sn, row.pt, row.idx, escaped_label, escaped_desc, display_val,
                            units_text, range_text, row.da, tags, bc, row.range, row.units));
                    }

                    Ok(json!({
                        "format": "csv-flat",
                        "content": csv,
                        "total": all_rows.len(),
                    }).to_string())
                }

                _ => Err(format!("Unknown export format: {}. Use haystack-json, brick-ttl, brick-jsonld, or csv-flat", format))
            }
        }

        // ═══ v4: Rules Management ═══ 

        "t3000_rule_toggle" => {
            let rule_id: i64 = args.get("rule_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| "rule_id required".to_string())?;
            // `enabled` is required and must be honoured as a value: flipping the
            // stored flag would re-enable a rule when the client disables it twice.
            let enabled = args.get("enabled")
                .and_then(|v| v.as_bool())
                .ok_or_else(|| "enabled required: true to enable, false to disable".to_string())?;

            let result = ats::set_rule_enabled(db, rule_id, enabled).await?;

            Ok(json!({
                "rule_id": rule_id,
                "enabled": result,
            }).to_string())
        }

        "t3000_rule_create" => {
            let rule_name = args.get("rule_name")
                .and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
                .ok_or_else(|| "rule_name required".to_string())?;
            let pattern = args.get("pattern")
                .and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
                .ok_or_else(|| "pattern required".to_string())?;
            let category = args.get("category")
                .and_then(|v| v.as_str()).map(str::trim).map(String::from)
                .ok_or_else(|| "category required".to_string())?;

            // The table has CHECK(category IN ('haystack','brick','range')).
            if !matches!(category.as_str(), "haystack" | "brick" | "range") {
                return Err(format!(
                    "Invalid category '{}'. Use 'haystack' (assign tags), 'brick' (assign a Brick class) or 'range'.",
                    category
                ));
            }
            // An invalid regex would be stored and then break auto-tagging later.
            if let Err(e) = regex::Regex::new(&pattern) {
                return Err(format!("Invalid regex pattern '{}': {}", pattern, e));
            }

            let haystack_tags = args.get("haystack_tags").and_then(|v| v.as_str()).map(String::from);
            let brick_class = args.get("brick_class").and_then(|v| v.as_str()).map(String::from);
            let units = args.get("units").and_then(|v| v.as_str()).map(String::from);
            let object_types = args.get("object_types").and_then(|v| v.as_str()).map(String::from);
            let priority = args.get("priority").and_then(|v| v.as_i64()).map(|p| p as i32);

            // A rule that assigns nothing can never do anything — reject it early.
            let has_tags = haystack_tags.as_deref().map(|t| !t.trim().is_empty()).unwrap_or(false);
            let has_brick = brick_class.as_deref().map(|b| !b.trim().is_empty()).unwrap_or(false);
            if category == "haystack" && !has_tags {
                return Err("haystack rules need haystack_tags, e.g. 'temp, sensor, point'".to_string());
            }
            if category == "brick" && !has_brick {
                return Err("brick rules need brick_class, e.g. 'Temperature_Sensor'".to_string());
            }
            if !has_tags && !has_brick {
                return Err("Provide haystack_tags and/or brick_class — the rule would assign nothing".to_string());
            }

            // rule_name is UNIQUE in the table; report it in words instead of
            // leaking "UNIQUE constraint failed".
            let dup_sql = format!(
                "SELECT id FROM HAYSTACK_AUTO_TAGGING_RULES WHERE rule_name = '{}'",
                rule_name.replace('\'', "''")
            );
            let existing = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &dup_sql))
                .await
                .map_err(|e| format!("Rule name lookup failed: {}", e))?;
            if let Some(row) = existing.first() {
                let id: i64 = row.try_get("", "id").unwrap_or(0);
                return Err(format!(
                    "Duplicate rule_name: a rule named '{}' already exists (id {}). Use t3000_rule_toggle to change its state, or pick another name.",
                    rule_name, id
                ));
            }

            let req = ats::CreateRuleRequest {
                rule_name,
                category,
                pattern,
                units,
                object_types,
                haystack_tags,
                brick_class,
                haystack_kind: None,
                haystack_unit: None,
                priority,
            };

            let rule_id = ats::create_rule(db, &req).await?;

            Ok(json!({
                "rule_id": rule_id,
                "rule_name": req.rule_name,
                "pattern": req.pattern,
                "category": req.category,
                "priority": req.priority.unwrap_or(0),
                "enabled": true,
            }).to_string())
        }

        // ═══ v4: Alarms & Trends ═══ 

        "t3000_alarm_list" => {
            let serials: Option<Vec<i32>> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect());
            let active_only = args.get("active_only").and_then(|v| v.as_bool()).unwrap_or(false);

            let mut sql = String::from(
                "SELECT SerialNumber AS serial_number, Alarm_ID AS alarm_id, Panel AS panel,
                        Message AS message, Priority AS priority, AlarmState AS alarm_state,
                        AlarmType AS alarm_type, Source AS source, Acknowledged AS acknowledged,
                        TimeStamp AS time_stamp, Description AS description
                 FROM ALARMS WHERE 1=1"
            );

            if let Some(ref sns) = serials {
                if !sns.is_empty() {
                    sql.push_str(&format!(
                        " AND SerialNumber IN ({})",
                        sns.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",")
                    ));
                }
            }

            if active_only {
                sql.push_str(" AND (Acknowledged IS NULL OR Acknowledged = '' OR Acknowledged = '0')");
            }

            sql.push_str(" ORDER BY SerialNumber, time_stamp DESC");

            let rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql))
                .await
                .map_err(|e| format!("Alarm query failed: {}", e))?;

            let results: Vec<Value> = rows
                .iter()
                .map(|r| {
                    json!({
                        "serial_number": r.try_get::<i32>("", "serial_number").unwrap_or(0),
                        "alarm_id": r.try_get::<String>("", "alarm_id").ok(),
                        "panel": r.try_get::<String>("", "panel").ok(),
                        "message": r.try_get::<String>("", "message").ok(),
                        "priority": r.try_get::<String>("", "priority").ok(),
                        "alarm_state": r.try_get::<String>("", "alarm_state").ok(),
                        "alarm_type": r.try_get::<String>("", "alarm_type").ok(),
                        "source": r.try_get::<String>("", "source").ok(),
                        "acknowledged": r.try_get::<String>("", "acknowledged").ok(),
                        "time_stamp": r.try_get::<String>("", "time_stamp").ok(),
                        "description": r.try_get::<String>("", "description").ok(),
                    })
                })
                .collect();

            serde_json::to_string_pretty(&json!({
                "alarms": results,
                "total": results.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_alarm_acknowledge" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let alarm_id = args.get("alarm_id").and_then(|v| v.as_str())
                .ok_or_else(|| "alarm_id required".to_string())?;

            let now = Utc::now().to_rfc3339();
            // Alarm_ID comes from the caller, so it must be bound rather than
            // interpolated: `X' OR '1'='1` would acknowledge every alarm.
            let result = db
                .execute(sea_orm::Statement::from_sql_and_values(
                    sea_orm::DatabaseBackend::Sqlite,
                    "UPDATE ALARMS SET Acknowledged = '1' WHERE SerialNumber = ? AND Alarm_ID = ?",
                    vec![serial.into(), alarm_id.into()],
                ))
                .await
                .map_err(|e| format!("Acknowledge failed: {}", e))?;

            if result.rows_affected() == 0 {
                return Err(format!(
                    "Alarm '{}' not found on device {}. Use t3000_alarm_list to see the current alarms.",
                    alarm_id, serial
                ));
            }

            Ok(json!({
                "success": true,
                "alarm_id": alarm_id,
                "acknowledged": true,
                "acknowledged_at": now,
            }).to_string())
        }

        "t3000_trendlog_query" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            // Trendlogs can cover types outside the three point tables, so an
            // unknown value is passed through (and simply finds no data).
            let point_type = args.get("point_type").and_then(|v| v.as_str())
                .map(|raw| normalize_point_type(raw).unwrap_or(raw))
                .ok_or_else(|| "point_type required (INPUT, OUTPUT or VARIABLE)".to_string())?;
            let point_index_1based: i32 = args.get("point_index")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "point_index required".to_string())?;
            if !(1..=64).contains(&point_index_1based) {
                return Err(format!(
                    "point_index is 1-based (1..64), got {}",
                    point_index_1based
                ));
            }
            // TRENDLOG_INPUTS stores point indexes 0-based.
            let point_index = point_index_1based - 1;
            let start = args.get("start").and_then(|v| v.as_str()).map(String::from)
                .ok_or_else(|| "start time required".to_string())?;
            let end = args.get("end").and_then(|v| v.as_str()).map(String::from);
            let limit: u64 = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(1000);

            // Query TRENDLOG_INPUTS to find which trendlog this point belongs to
            let tl_sql = format!(
                "SELECT Trendlog_ID, PanelId FROM TRENDLOG_INPUTS
                 WHERE SerialNumber = {} AND Point_Type = '{}' AND Point_Index = '{}' LIMIT 1",
                serial, point_type, point_index
            );
            let tl_rows = db
                .query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &tl_sql))
                .await
                .map_err(|e| format!("Trendlog lookup failed: {}", e))?;

            if tl_rows.is_empty() {
                return Err(format!(
                    "No trendlog is logging {} {} on device {}. Use t3000_trendlog_list to see the trendlogs, or t3000_trendlog_query on a logged point.",
                    point_type, point_index_1based, serial
                ));
            }

            let trendlog_id: String = tl_rows[0].try_get("", "Trendlog_ID").unwrap_or_default();
            let panel_id: i32 = tl_rows[0].try_get::<i32>("", "PanelId").unwrap_or(0);

            // Only the requested point may come back: without this filter the
            // service returns every point in the trendlog.
            let specific_points = match trendlog_point_identity(db, serial, point_type, point_index_1based).await {
                Some((point_id, idx, panel)) => Some(vec![SpecificPoint {
                    point_id,
                    point_type: point_type.to_string(),
                    point_index: idx,
                    panel_id: panel,
                }]),
                None => {
                    return Err(format!(
                        "No trendlog history is recorded for {} {} on device {} (nothing in TRENDLOG_DATA).",
                        point_type, point_index_1based, serial
                    ))
                }
            };

            let request = TrendlogHistoryRequest {
                serial_number: serial,
                panel_id,
                trendlog_id,
                start_time: Some(start),
                end_time: end,
                limit: Some(limit),
                point_types: None,
                specific_points,
            };

            let result = T3TrendlogDataService::get_trendlog_history(db, request)
                .await
                .map_err(|e| format!("Trendlog query failed: {:?}", e))?;

            serde_json::to_string_pretty(&result)
                .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Device Operations ═══ 

        "t3000_trendlog_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT tl.Trendlog_ID, tl.Trendlog_Label, tl.Interval_Seconds, tl.Buffer_Size, tl.Auto_Manual, tl.Status,
                        COUNT(ti.id) as point_count
                 FROM TRENDLOGS tl
                 LEFT JOIN TRENDLOG_INPUTS ti ON tl.SerialNumber = ti.SerialNumber AND tl.Trendlog_ID = ti.Trendlog_ID
                 WHERE tl.SerialNumber = {}
                 GROUP BY tl.Trendlog_ID
                 ORDER BY tl.Trendlog_ID",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Trendlog list failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "trendlog_id": r.try_get::<String>("", "Trendlog_ID").unwrap_or_default(),
                "label": r.try_get::<String>("", "Trendlog_Label").ok(),
                "interval_seconds": r.try_get::<i32>("", "Interval_Seconds").ok(),
                "buffer_size": r.try_get::<i32>("", "Buffer_Size").ok(),
                "auto_manual": r.try_get::<String>("", "Auto_Manual").ok(),
                "status": r.try_get::<String>("", "Status").ok(),
                "point_count": r.try_get::<i32>("", "point_count").unwrap_or(0),
            })).collect();

            serde_json::to_string_pretty(&json!({ "trendlogs": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_trendlog_export" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let trendlog_id = args.get("trendlog_id").and_then(|v| v.as_str())
                .ok_or_else(|| "trendlog_id required".to_string())?;
            let start = args.get("start").and_then(|v| v.as_str()).map(String::from)
                .ok_or_else(|| "start time required".to_string())?;
            let end = args.get("end").and_then(|v| v.as_str()).map(String::from);
            let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("csv");
            let limit: u64 = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(10000);

            // Step 1: Look up trendlog to get panel_id
            let tl_sql = format!(
                "SELECT PanelId FROM TRENDLOGS WHERE SerialNumber = {} AND Trendlog_ID = '{}'",
                serial, trendlog_id
            );
            let tl_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &tl_sql)).await
                .map_err(|e| format!("Trendlog lookup failed: {}", e))?;
            let panel_id: i32 = tl_rows.first()
                .and_then(|r| r.try_get::<i32>("", "PanelId").ok())
                .ok_or_else(|| format!("Trendlog '{}' not found on device {}", trendlog_id, serial))?;

            // Step 2: Look up all points in this trendlog
            let pts_sql = format!(
                "SELECT Point_Type, Point_Index FROM TRENDLOG_INPUTS
                 WHERE SerialNumber = {} AND Trendlog_ID = '{}'",
                serial, trendlog_id
            );
            let pt_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &pts_sql)).await
                .map_err(|e| format!("Point lookup failed: {}", e))?;

            let specific_points: Vec<SpecificPoint> = {
                let mut points = Vec::new();
                let mut without_history = 0usize;
                for r in &pt_rows {
                    let pt: String = r.try_get("", "Point_Type").unwrap_or_default();
                    let idx0: i32 = r.try_get("", "Point_Index").unwrap_or(0);
                    // TRENDLOG_INPUTS is 0-based; TRENDLOG_DATA.PointIndex is 1-based.
                    match trendlog_point_identity(db, serial, &pt, idx0 + 1).await {
                        Some((point_id, idx, panel)) => points.push(SpecificPoint {
                            point_id,
                            point_type: pt,
                            point_index: idx,
                            panel_id: panel,
                        }),
                        None => without_history += 1,
                    }
                }
                if without_history > 0 {
                    info!(
                        "[MCP] trendlog_export: {} of the configured points have no recorded history yet",
                        without_history
                    );
                }
                points
            };

            if specific_points.is_empty() {
                return Err(format!(
                    "Trendlog '{}' on device {} has no recorded history yet ({} configured point(s) have nothing in TRENDLOG_DATA).",
                    trendlog_id,
                    serial,
                    pt_rows.len()
                ));
            }

            let point_count = specific_points.len();

            // Step 3: Query history for all points via specific_points
            let request = TrendlogHistoryRequest {
                serial_number: serial,
                panel_id,
                trendlog_id: trendlog_id.to_string(),
                start_time: Some(start),
                end_time: end,
                limit: Some(limit),
                point_types: None,
                specific_points: Some(specific_points),
            };

            let result = T3TrendlogDataService::get_trendlog_history(db, request)
                .await
                .map_err(|e| format!("Trendlog export failed: {:?}", e))?;

            // Step 4: Format output
            match format {
                "csv" => {
                    let data = result.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
                    let mut csv = String::from("timestamp,point_type,point_index,point_id,value,units,range,digital_analog\n");
                    for row in &data {
                        // History rows carry `time`/`timestamp` and a numeric `value`;
                        // reading only `logging_time_fmt` + a string `value` produced
                        // rows with an empty timestamp and an empty value column.
                        let ts = row.get("time").or_else(|| row.get("timestamp"))
                            .or_else(|| row.get("logging_time_fmt"))
                            .and_then(|v| v.as_str()).unwrap_or("");
                        let pt = row.get("point_type").and_then(|v| v.as_str()).unwrap_or("");
                        let idx = row.get("point_index").and_then(|v| v.as_i64()).map(|n| n.to_string()).unwrap_or_default();
                        let pid = row.get("point_id").and_then(|v| v.as_str()).unwrap_or("");
                        let val = match row.get("value") {
                            Some(Value::Number(n)) => n.to_string(),
                            Some(Value::String(s)) => s.clone(),
                            _ => row.get("raw_value").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        };
                        let units = row.get("units").and_then(|v| v.as_str()).unwrap_or("");
                        let range = row.get("range").or_else(|| row.get("range_field"))
                            .and_then(|v| v.as_str()).unwrap_or("");
                        let da = row.get("digital_analog").and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .or_else(|| row.get("is_analog").and_then(|v| v.as_bool())
                                .map(|analog| if analog { "1".to_string() } else { "0".to_string() }))
                            .unwrap_or_default();
                        csv.push_str(&format!("{},{},{},{},\"{}\",\"{}\",\"{}\",{}\n",
                            ts, pt, idx, pid, val, units, range, da));
                    }
                    Ok(json!({
                        "format": "csv",
                        "content": csv,
                        "total_rows": data.len(),
                        "total_points": point_count,
                    }).to_string())
                }
                "json" => {
                    // Same shape as the csv branch so a client can read
                    // `total_rows`/`total_points` without knowing the format.
                    let row_count = result
                        .get("data")
                        .and_then(|d| d.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    serde_json::to_string_pretty(&json!({
                        "format": "json",
                        "data": result,
                        "total_rows": row_count,
                        "total_points": point_count,
                    }))
                    .map_err(|e| format!("Serialize error: {}", e))
                }
                _ => Err(format!("Unknown export format: {}. Use csv or json", format)),
            }
        }

        "t3000_device_refresh" => {
            use crate::t3_device::action17_refresh_helper::{live_panel_for, lookup_action17_target};

            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let point_type_filter = args.get("point_type").and_then(|v| v.as_str());

            // Accept lower case too; an unknown value must not silently mean "all".
            // Validated before the DB lookup so a typo is never reported as a
            // device/protocol-settings problem.
            let point_types: Vec<&str> = match point_type_filter.map(|s| s.trim().to_ascii_uppercase()) {
                None => vec!["INPUT", "OUTPUT", "VARIABLE"],
                Some(t) => match t.as_str() {
                    "INPUT" => vec!["INPUT"],
                    "OUTPUT" => vec!["OUTPUT"],
                    "VARIABLE" => vec!["VARIABLE"],
                    other => return Err(format!(
                        "Invalid point_type '{}'. Use INPUT, OUTPUT or VARIABLE (omit for all three).",
                        other
                    )),
                },
            };

            // The DB may hold a panel id the C++ cannot use (see `live_panel_for`);
            // when that happens — or when the C++ itself disagrees — fall back to
            // the live panel list.
            let mut notes: Vec<String> = Vec::new();
            let mut resolved_live = false;
            let (mut panel_id, mut object_instance) = match lookup_action17_target(db, serial).await {
                Ok(target) => target,
                Err(e) => match live_panel_for(serial).await {
                    Some((panel, object_instance)) => {
                        resolved_live = true;
                        notes.push(format!("panel id taken from T3000's live panel list: {}", panel));
                        (panel, object_instance.unwrap_or(0))
                    }
                    None => {
                        return Err(format!(
                            "Cannot refresh device {}: {}. This may be expected for devices without BACnet/MSTP protocol settings configured.",
                            serial, e.1
                        ))
                    }
                },
            };
            if !resolved_live && !(1..254).contains(&panel_id) {
                match live_panel_for(serial).await {
                    Some((panel, live_instance)) => {
                        resolved_live = true;
                        notes.push(format!(
                            "panel id {} is not a T3000 panel index; using {} from the live panel list",
                            panel_id, panel
                        ));
                        panel_id = panel;
                        if let Some(instance) = live_instance {
                            object_instance = instance;
                        }
                    }
                    None => {
                        return Err(format!(
                            "Cannot refresh device {}: the stored panel id {} is not a T3000 panel index and the device is not in T3000's live panel list — open the device in T3000 once, then retry",
                            serial, panel_id
                        ))
                    }
                }
            }

            let mut refreshed = 0usize;
            let mut persisted = 0usize;
            let mut points_by_type = serde_json::Map::new();
            let mut points = serde_json::Map::new();
            let mut errors: Vec<String> = Vec::new();

            for pt in &point_types {
                let entry_type: i32 = match *pt {
                    "INPUT" => 1, "OUTPUT" => 0, _ => 2,
                };
                info!("[MCP] device_refresh: Action 17 for {} (entryType={}, panel={}, oi={})",
                    pt, entry_type, panel_id, object_instance);
                mcp_log(&format!("Action 17 refresh: serial={} type={}", serial, pt));

                let mut response = match call_action17(panel_id, serial, object_instance, entry_type).await {
                    Ok(response) => response,
                    Err(e) => {
                        error!("[MCP] device_refresh: {} refresh failed: {}", pt, e);
                        points_by_type.insert(pt.to_lowercase(), json!(0));
                        errors.push(format!("{}: {}", pt, e));
                        continue;
                    }
                };

                // "The serial number/objectinstance does not match the panel" means
                // the DB panel id points at a different panel in the C++, so take
                // the panel from the live list and retry once.
                if let Some(err) = ffi_response_error(&response) {
                    if !resolved_live && err.contains("does not match the panel") {
                        if let Some((panel, live_instance)) = live_panel_for(serial).await {
                            resolved_live = true;
                            notes.push(format!(
                                "panel id {} was rejected ({}); retried with panel {} and object instance {} from the live panel list",
                                panel_id, err, panel, live_instance.unwrap_or(object_instance)
                            ));
                            panel_id = panel;
                            if let Some(instance) = live_instance {
                                object_instance = instance;
                            }
                            response = match call_action17(panel_id, serial, object_instance, entry_type).await {
                                Ok(response) => response,
                                Err(e) => {
                                    errors.push(format!("{}: {}", pt, e));
                                    points_by_type.insert(pt.to_lowercase(), json!(0));
                                    continue;
                                }
                            };
                        }
                    }
                }

                if let Some(err) = ffi_response_error(&response) {
                    error!("[MCP] device_refresh: {} rejected: {}", pt, err);
                    points_by_type.insert(pt.to_lowercase(), json!(0));
                    errors.push(format!("{}: {}", pt, err));
                    continue;
                }

                let rows = action17_points(&response);
                points_by_type.insert(pt.to_lowercase(), json!(rows.len()));
                refreshed += rows.len();
                if rows.is_empty() {
                    notes.push(format!("{}: device returned no points", pt));
                }
                match persist_action17_points(db, serial, pt, &response).await {
                    Ok(saved) => persisted += saved,
                    Err(e) => {
                        error!("[MCP] device_refresh: {} save failed: {}", pt, e);
                        errors.push(format!("{}: {} (values were read but not saved)", pt, e));
                    }
                }
                points.insert(pt.to_lowercase(), json!(rows));
            }

            let refreshed_ok = errors.is_empty() && refreshed > 0;
            if errors.is_empty() && refreshed == 0 {
                notes.push(format!(
                    "device {} answered Action 17 but returned no points — confirm it is online and that panel {} / object instance {} are correct",
                    serial, panel_id, object_instance
                ));
            }

            Ok(json!({
                "refreshed": refreshed_ok,
                "points_updated": refreshed,
                "points_saved": persisted,
                "points_by_type": points_by_type,
                "points": points,
                "panel_id": panel_id,
                "object_instance": object_instance,
                "errors": errors,
                "notes": notes,
                "timestamp": Utc::now().to_rfc3339(),
            })
            .to_string())
        }

        "t3000_schedule_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT Schedule_ID, Auto_Manual, Output_Field, Variable_Field, Interval_Field, Schedule_Time,
                        Monday_Time, Tuesday_Time, Wednesday_Time, Thursday_Time, Friday_Time,
                        Holiday1, Status1, Holiday2, Status2
                 FROM SCHEDULES WHERE SerialNumber = {} ORDER BY Schedule_ID",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Schedule list failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "schedule_id": r.try_get::<String>("", "Schedule_ID").unwrap_or_default(),
                "auto_manual": r.try_get::<String>("", "Auto_Manual").ok(),
                "output_field": r.try_get::<String>("", "Output_Field").ok(),
                "variable_field": r.try_get::<String>("", "Variable_Field").ok(),
                "interval": r.try_get::<String>("", "Interval_Field").ok(),
                "schedule_time": r.try_get::<String>("", "Schedule_Time").ok(),
                "monday": r.try_get::<String>("", "Monday_Time").ok(),
                "tuesday": r.try_get::<String>("", "Tuesday_Time").ok(),
                "wednesday": r.try_get::<String>("", "Wednesday_Time").ok(),
                "thursday": r.try_get::<String>("", "Thursday_Time").ok(),
                "friday": r.try_get::<String>("", "Friday_Time").ok(),
                "holiday1": r.try_get::<String>("", "Holiday1").ok(),
                "status1": r.try_get::<String>("", "Status1").ok(),
                "holiday2": r.try_get::<String>("", "Holiday2").ok(),
                "status2": r.try_get::<String>("", "Status2").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({ "schedules": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Settings ═══ 

        "t3000_settings_read" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let category = args.get("category").and_then(|v| v.as_str());

            let mut result = json!({ "serial_number": serial });

            // Query a single table, return first row as JSON or null
            async fn read_table(db: &sea_orm::DatabaseConnection, serial: i32, table: &str, columns: &[&str]) -> Result<Value, String> {
                let cols = columns.join(", ");
                let sql = format!("SELECT {} FROM {} WHERE SerialNumber = {}", cols, table, serial);
                let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                    .map_err(|e| format!("Query {} failed: {}", table, e))?;
                if rows.is_empty() {
                    return Ok(json!(null));
                }
                let row = &rows[0];
                let mut obj = serde_json::Map::new();
                for col in columns {
                    // Settings columns mix TEXT and INTEGER; reading everything as a
                    // string silently dropped the numeric ones.
                    let value = if let Ok(v) = row.try_get::<String>("", col) {
                        json!(v)
                    } else if let Ok(v) = row.try_get::<i64>("", col) {
                        json!(v)
                    } else if let Ok(v) = row.try_get::<f64>("", col) {
                        json!(v)
                    } else {
                        Value::Null
                    };
                    obj.insert(col.to_string(), value);
                }
                Ok(json!(obj))
            }

            let cats: Vec<(&str, &str, &[&str])> = vec![
                ("network", "NETWORK_SETTINGS", &["IP_Address", "Subnet", "Gateway", "MAC_Address", "TCP_Type"][..]),
                ("communication", "COMMUNICATION_SETTINGS", &["COM0_Config", "COM1_Config", "COM2_Config", "COM_Baudrate0", "COM_Baudrate1", "COM_Baudrate2", "UART_Parity0", "UART_Parity1", "UART_Parity2", "UART_Stopbit0", "UART_Stopbit1", "UART_Stopbit2", "Fix_COM_Config"]),
                ("time", "TIME_SETTINGS", &["Time_Zone", "Time_Zone_Summer_Daytime", "Enable_SNTP", "SNTP_Server", "Flag_Time_Sync_PC", "Time_Sync_Auto_Manual", "Sync_Time_Results", "Start_Month", "Start_Day", "End_Month", "End_Day"]),
                ("protocol", "PROTOCOL_SETTINGS", &["Modbus_ID", "Modbus_Port", "MSTP_ID", "MSTP_Network_Number", "Max_Master", "Object_Instance", "BBMD_Enable", "Network_Number", "Network_Number_Hi"]),
                ("dyndns", "DYNDNS_SETTINGS", &["Enable_DynDNS", "DynDNS_Provider", "DynDNS_User", "DynDNS_Pass", "DynDNS_Domain", "DynDNS_Update_Time", "Update_DynDNS_Time"]),
                ("hardware", "HARDWARE_INFO", &["Hardware_Rev", "Firmware0_Rev_Main", "Firmware0_Rev_Sub", "Firmware1_Rev", "Firmware2_Rev", "Firmware3_Rev", "Bootloader_Rev", "Mini_Type", "Panel_Type", "USB_Mode", "SD_Exist", "Zigbee_Exist", "Max_Var", "Max_In", "Max_Out"]),
                ("features", "FEATURE_FLAGS", &["User_Name_Enable", "Customer_Unite_Enable", "Enable_Panel_Name", "LCD_Display", "LCD_Display_Type", "LCD_Point_Type", "LCD_Point_Number", "LCD_BACnet_Instance", "Enable_Plug_N_Play", "Refresh_Flash_Timer", "Reset_Default", "Debug", "Webview_JSON_Flash", "Write_Flash", "LCD_Mode", "LCD_Delay_Seconds"]),
                ("email", "EMAIL_ALARMS", &["SMTP_Type", "SMTP_IP", "SMTP_Domain", "SMTP_Port", "Email_Address", "User_Name", "Password", "Secure_Connection_Type", "To1_Addr", "To2_Addr", "Error_Code", "Status"]),
            ];

            if let Some(cat) = category {
                if let Some((key, table, cols)) = cats.iter().find(|(k, _, _)| *k == cat) {
                    let data = read_table(db, serial, table, cols).await?;
                    result.as_object_mut().unwrap().insert(key.to_string(), data);
                } else {
                    return Err(format!("Unknown category: {}. Valid: network, communication, time, protocol, dyndns, hardware, features, email", cat));
                }
            } else {
                for (key, table, cols) in &cats {
                    let data = read_table(db, serial, table, cols).await?;
                    result.as_object_mut().unwrap().insert(key.to_string(), data);
                }
            }

            // Every category null means nothing has been synced for this device yet —
            // say so instead of leaving the caller to guess.
            let any_data = result
                .as_object()
                .map(|o| o.iter().any(|(k, v)| k != "serial_number" && !v.is_null()))
                .unwrap_or(false);
            if !any_data {
                result
                    .as_object_mut()
                    .unwrap()
                    .insert("note".to_string(), json!(format!(
                        "No settings have been synced for device {} yet. Refresh the device in T3000 (or use t3000_device_refresh) to populate them.",
                        serial
                    )));
            }

            serde_json::to_string_pretty(&result)
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_settings_write" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let category = args.get("category").and_then(|v| v.as_str())
                .ok_or_else(|| "category required".to_string())?;
            let fields = args.get("fields").and_then(|v| v.as_object())
                .ok_or_else(|| "fields object required".to_string())?;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);

            if !confirm {
                return Err("settings_write requires confirm: true for safety".to_string());
            }

            let (table, allowed_fields): (&str, &[&str]) = match category {
                "network" => ("NETWORK_SETTINGS", &["IP_Address", "Subnet", "Gateway", "MAC_Address", "TCP_Type"]),
                "communication" => ("COMMUNICATION_SETTINGS", &["COM0_Config", "COM1_Config", "COM2_Config", "COM_Baudrate0", "COM_Baudrate1", "COM_Baudrate2", "UART_Parity0", "UART_Parity1", "UART_Parity2", "UART_Stopbit0", "UART_Stopbit1", "UART_Stopbit2", "Fix_COM_Config"]),
                "time" => ("TIME_SETTINGS", &["Time_Zone", "Time_Zone_Summer_Daytime", "Enable_SNTP", "SNTP_Server", "Flag_Time_Sync_PC", "Time_Sync_Auto_Manual", "Start_Month", "Start_Day", "End_Month", "End_Day"]),
                "email" => ("EMAIL_ALARMS", &["SMTP_Type", "SMTP_IP", "SMTP_Domain", "SMTP_Port", "Email_Address", "User_Name", "Password", "Secure_Connection_Type", "To1_Addr", "To2_Addr"]),
                _ => return Err(format!("Unknown category: {}. Valid: network, communication, time, email", category)),
            };

            // Writing settings for a serial that does not exist would create orphan
            // rows no device will ever read.
            let known = db
                .query_all(sea_orm::Statement::from_string(
                    sea_orm::DatabaseBackend::Sqlite,
                    format!("SELECT SerialNumber FROM DEVICES WHERE SerialNumber = {}", serial),
                ))
                .await
                .map_err(|e| format!("Device lookup failed: {}", e))?;
            if known.is_empty() {
                return Err(format!(
                    "Device with serial_number {} not found. Use t3000_device_list to see the devices.",
                    serial
                ));
            }

            // Check record exists
            let check_sql = format!("SELECT SerialNumber FROM {} WHERE SerialNumber = {}", table, serial);
            let check = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &check_sql)).await
                .map_err(|e| format!("Check failed: {}", e))?;

            let now = chrono::Utc::now().to_rfc3339();
            let mut set_clauses: Vec<String> = Vec::new();
            for (key, val) in fields {
                let db_col = key.as_str();
                if !allowed_fields.contains(&db_col) {
                    return Err(format!("Field '{}' not allowed for category '{}'. Allowed: {}", db_col, category, allowed_fields.join(", ")));
                }
                let val_str = match val {
                    Value::String(s) => format!("'{}'", s.replace('\'', "''")),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => (if *b { "1" } else { "0" }).to_string(),
                    Value::Null => "NULL".to_string(),
                    _ => return Err(format!("Invalid value type for field '{}'", db_col)),
                };
                set_clauses.push(format!("{} = {}", db_col, val_str));
            }
            set_clauses.push(format!("updated_at = '{}'", now));

            if check.is_empty() {
                // Insert
                let cols = set_clauses.iter().map(|c| c.split(" = ").next().unwrap()).collect::<Vec<_>>().join(", ");
                let vals = set_clauses.iter().map(|c| c.split(" = ").nth(1).unwrap()).collect::<Vec<_>>().join(", ");
                let insert_sql = format!("INSERT INTO {} (SerialNumber, {}, created_at) VALUES ({}, {}, '{}')",
                    table, cols, serial, vals, now);
                db.execute(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &insert_sql)).await
                    .map_err(|e| format!("Insert failed: {}", e))?;
            } else {
                // Update
                let update_sql = format!("UPDATE {} SET {} WHERE SerialNumber = {}",
                    table, set_clauses.join(", "), serial);
                db.execute(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &update_sql)).await
                    .map_err(|e| format!("Update failed: {}", e))?;
            }

            info!("[MCP] settings_write: dev={} category={} fields={:?}", serial, category, fields);
            mcp_log(&format!("settings_write OK: dev={} category={}", serial, category));
            Ok(json!({"success": true, "category": category, "updated_fields": fields.len(), "timestamp": now}).to_string())
        }

        "t3000_device_get" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let devices = T3DeviceService::get_all_devices_with_stats(db)
                .await
                .map_err(|e| format!("Failed to query device: {}", e))?;

            match devices.iter().find(|d| d.device.serial_number == serial) {
                Some(device) => {
                    // `device` mirrors a t3000_device_list entry exactly; `raw`
                    // keeps the full SeaORM record (camelCase) for callers that
                    // need fields the summary does not expose.
                    let raw = serde_json::to_value(&device.device)
                        .unwrap_or(Value::Null);
                    Ok(json!({
                        "found": true,
                        "device": device_summary(device, false),
                        "raw": raw
                    }).to_string())
                }
                None => Err(format!("Device with serial_number {} not found", serial)),
            }
        }

        "t3000_device_delete" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
            if !confirm {
                return Err("device_delete requires confirm: true for safety".to_string());
            }

            match T3DeviceService::delete_device(db, serial).await {
                Ok(true) => Ok(json!({
                    "success": true,
                    "serial_number": serial,
                    "message": "Device deleted successfully",
                    "timestamp": Utc::now().to_rfc3339()
                }).to_string()),
                Ok(false) => Err(format!("Device with serial_number {} not found", serial)),
                Err(e) => Err(format!("Failed to delete device: {}", e)),
            }
        }

        "t3000_device_control" => {
            use crate::t3_device::action17_refresh_helper::live_panel_for;
            use crate::t3_device::t3_ffi_api_service::T3000FfiApiService;

            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let command = args.get("command").and_then(|v| v.as_str())
                .ok_or_else(|| "command required (reboot or reset_defaults)".to_string())?;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);

            if !confirm {
                return Err("device_control requires confirm: true for safety".to_string());
            }

            // The value written selects the action (99 = reboot, 88 = factory reset).
            let reset_value = match command {
                "reboot" => 99.0,
                "reset_defaults" => 88.0,
                _ => return Err(format!("Unknown command: {}. Valid: reboot, reset_defaults", command)),
            };

            let known = db
                .query_all(sea_orm::Statement::from_string(
                    sea_orm::DatabaseBackend::Sqlite,
                    format!("SELECT SerialNumber FROM DEVICES WHERE SerialNumber = {}", serial),
                ))
                .await
                .map_err(|e| format!("Device lookup failed: {}", e))?;
            if known.is_empty() {
                return Err(format!(
                    "Device with serial_number {} not found. Use t3000_device_list to see the devices.",
                    serial
                ));
            }

            // Action 16 writes into g_*_data[panel] *before* it validates the serial,
            // so a wrong panel corrupts T3000's cache — resolve the live panel.
            let panel_id = live_panel_for(serial).await.map(|(panel, _)| panel).unwrap_or(1);

            let ffi_json = json!({
                "action": 16,
                "panelId": panel_id,
                "serialNumber": serial,
                "entryType": 198,
                "entryIndex": 43, // reset_default offset
                "value": reset_value,
                "label": "", "description": "", "range": 0,
                "auto_manual": 0, "filter": 0, "digital_analog": 0,
                "calibration_sign": 0, "calibration_h": 0, "calibration_l": 0,
                "control": 0, "decom": 0,
            });
            info!("[MCP] device_control: {} serial={} panel={}", command, serial, panel_id);
            mcp_log(&format!("device_control: {} serial={} panel={}", command, serial, panel_id));

            let ffi_service = T3000FfiApiService::new();
            let response = ffi_service.call_ffi(&ffi_json.to_string()).await
                .map_err(|e| format!("{} failed: {}", command, e))?;

            // A rejected command used to be reported as success.
            if let Some(error) = ffi_response_error(&response) {
                return Err(format!("Device {} did not accept '{}': {}", serial, command, error));
            }

            Ok(json!({
                "success": true,
                "command": command,
                "serial_number": serial,
                "panel_id": panel_id,
                "timestamp": Utc::now().to_rfc3339()
            }).to_string())
        }

        // ═══ v4: Control Logic ═══ 

        "t3000_program_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT Program_ID, Program_Label, Program_Status, Auto_Manual, Program_Size, Switch_Node, Program_Pointer
                 FROM PROGRAMS WHERE SerialNumber = {} ORDER BY Program_ID",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Program list failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "program_id": r.try_get::<String>("", "Program_ID").unwrap_or_default(),
                "label": r.try_get::<String>("", "Program_Label").ok(),
                "status": r.try_get::<String>("", "Program_Status").ok(),
                "auto_manual": r.try_get::<String>("", "Auto_Manual").ok(),
                "size": r.try_get::<String>("", "Program_Size").ok(),
                "switch_node": r.try_get::<String>("", "Switch_Node").ok(),
                "pointer": r.try_get::<String>("", "Program_Pointer").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({ "programs": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_program_read" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let prog_id = args.get("program_id").and_then(|v| v.as_str())
                .ok_or_else(|| "program_id required".to_string())?;

            let sql = format!(
                "SELECT Program_ID, Program_Label, Program_List, Program_Status, Auto_Manual,
                        Program_Size, Switch_Node, Program_Pointer
                 FROM PROGRAMS WHERE SerialNumber = {} AND Program_ID = '{}'",
                serial, prog_id.replace('\'', "''")
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Program read failed: {}", e))?;

            let row = rows.first()
                .ok_or_else(|| format!("Program '{}' not found on device {}", prog_id, serial))?;

            let source: String = row.try_get("", "Program_List").unwrap_or_default();
            let full_source = args.get("full_source").and_then(|v| v.as_bool()).unwrap_or(false);
            let truncated = if !full_source && source.len() > 2000 {
                format!("{}... (truncated, {} chars total - pass full_source:true for the rest)", &source[..2000], source.len())
            } else { source.clone() };

            serde_json::to_string_pretty(&json!({
                "program_id": row.try_get::<String>("", "Program_ID").unwrap_or_default(),
                "label": row.try_get::<String>("", "Program_Label").ok(),
                "source": truncated,
                "source_length": source.len(),
                "status": row.try_get::<String>("", "Program_Status").ok(),
                "auto_manual": row.try_get::<String>("", "Auto_Manual").ok(),
                "size": row.try_get::<String>("", "Program_Size").ok(),
                "switch_node": row.try_get::<String>("", "Switch_Node").ok(),
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ── v5: Modbus register map ──
        //
        // The register catalog already exists (`modbus_register`, one row per
        // register, grouped into a `modbus_register_devices` profile and linked to
        // a product by `modbus_register_product_device_mapping`). Without this tool
        // the agent had to be shown a screenshot of T3000's Register Viewer before
        // it could validate a calculation against what the device sees.
        "t3000_modbus_register_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let query = args.get("query")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());

            // Which register profile does this device use? The product id is in
            // the device database, the catalog in the configuration database.
            let device_db = db.clone();
            let product_id = scalar_i64(
                &device_db,
                format!(
                    "SELECT Product_ID AS value FROM DEVICES WHERE SerialNumber = {}",
                    serial
                ),
            )
            .await;
            let product_class_id = scalar_i64(
                &device_db,
                format!(
                    "SELECT Product_Class_ID AS value FROM DEVICES WHERE SerialNumber = {}",
                    serial
                ),
            )
            .await;
            let product_name = scalar_text(
                &device_db,
                format!(
                    "SELECT Product_Name AS value FROM DEVICES WHERE SerialNumber = {}",
                    serial
                ),
            )
            .await;

            // Prefer the connection we were handed (tests and single-file
            // deployments keep the catalog next to the device tables); fall back
            // to webview_database.db, where `Migrator` creates it.
            let mut catalog_conn: Option<sea_orm::DatabaseConnection> = None;
            let mut profile = modbus_profile_for(
                &device_db,
                product_id,
                product_class_id,
                product_name.as_deref(),
            )
            .await;
            if profile.is_err() {
                if let Ok(conn) = crate::db_connection::config_connection().await {
                    let retry = modbus_profile_for(
                        &conn,
                        product_id,
                        product_class_id,
                        product_name.as_deref(),
                    )
                    .await;
                    if retry.is_ok() {
                        catalog_conn = Some(conn);
                        profile = retry;
                    }
                }
            }
            let profile = profile.map_err(|_| {
                "The Modbus register catalog is not available in this installation \
                 (webview_database.db is missing or unreadable)."
                    .to_string()
            })?;
            let catalog: &sea_orm::DatabaseConnection =
                catalog_conn.as_ref().unwrap_or(&device_db);

            let mut profile_json = Value::Null;
            let mut registers: Vec<Value> = Vec::new();
            let mut note: Option<String> = None;

            match profile {
                Some((profile_id, profile_name, matched_by)) => {
                    profile_json = json!({
                        "device_id": profile_id,
                        "name": profile_name,
                        "matched_by": matched_by,
                    });
                    registers = modbus_registers_for(catalog, profile_id, query.as_deref()).await?;
                    if registers.is_empty() {
                        note = Some(match &query {
                            Some(needle) => format!(
                                "No register in the '{}' profile matches '{}'.",
                                profile_name, needle
                            ),
                            None => format!(
                                "The '{}' register profile contains no registers.",
                                profile_name
                            ),
                        });
                    }
                }
                None => {
                    note = Some(format!(
                        "No Modbus register profile is mapped to this device \
                         (Product_ID = {}, Product_Class_ID = {}, Product_Name = {}).",
                        product_id
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "-".to_string()),
                        product_class_id
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "-".to_string()),
                        product_name.clone().unwrap_or_else(|| "-".to_string()),
                    ));
                }
            }

            let total = registers.len();
            serde_json::to_string_pretty(&json!({
                "serial_number": serial,
                "product": {
                    "product_id": product_id,
                    "product_class_id": product_class_id,
                    "name": product_name,
                },
                "profile": profile_json,
                "catalog": if catalog_conn.is_some() { "webview_database.db" } else { "device database" },
                "query": query,
                "registers": registers,
                "total": total,
                "note": note,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ── v5: Virtual-vs-real verification ──
        //
        // The customer's most valued workflow was writing to a virtual duplicate
        // and comparing it with the real controller by eye. This turns it into one
        // call: same point set, field by field.
        "t3000_device_compare" => {
            let serial_a: i32 = args.get("serial_number_a")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number_a required".to_string())?;
            let serial_b: i32 = args.get("serial_number_b")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number_b required".to_string())?;
            if serial_a == serial_b {
                return Err("serial_number_a and serial_number_b must be different devices".to_string());
            }

            let point_types: Vec<&str> = match args.get("point_types").and_then(|v| v.as_array()) {
                None => vec!["INPUT", "OUTPUT", "VARIABLE"],
                Some(list) => {
                    let mut out = Vec::new();
                    for item in list {
                        match item.as_str().map(|s| s.trim().to_ascii_uppercase()).as_deref() {
                            Some("INPUT") => out.push("INPUT"),
                            Some("OUTPUT") => out.push("OUTPUT"),
                            Some("VARIABLE") => out.push("VARIABLE"),
                            Some(other) => return Err(format!(
                                "Invalid point type '{}'. Use INPUT, OUTPUT or VARIABLE.",
                                other
                            )),
                            None => {}
                        }
                    }
                    if out.is_empty() { vec!["INPUT", "OUTPUT", "VARIABLE"] } else { out }
                }
            };

            const MAX_LISTED: usize = 100;

            #[derive(Clone)]
            struct PointRow {
                label: Option<String>,
                full_label: Option<String>,
                units: Option<String>,
                range: Option<String>,
                digital_analog: Option<String>,
                auto_manual: Option<String>,
                value: Option<String>,
            }

            let mut report = serde_json::Map::new();
            let mut total_added = 0usize;
            let mut total_removed = 0usize;
            let mut total_changed = 0usize;
            let mut matched_total = 0usize;

            for point_type in point_types {
                let (table, idx_col) = match point_type {
                    "INPUT" => ("INPUTS", "Input_Index"),
                    "OUTPUT" => ("OUTPUTS", "Output_Index"),
                    _ => ("VARIABLES", "Variable_Index"),
                };
                let sql = format!(
                    "SELECT {} AS idx, Label, Full_Label, Units, Range_Field, Digital_Analog, Auto_Manual, fValue \
                     FROM {} WHERE SerialNumber = ",
                    idx_col, table
                );

                let mut sides: Vec<std::collections::BTreeMap<i64, PointRow>> = Vec::new();
                for serial in [serial_a, serial_b] {
                    let full_sql = format!("{}{}", sql, serial);
                    let rows = db
                        .query_all(sea_orm::Statement::from_string(
                            sea_orm::DatabaseBackend::Sqlite,
                            &full_sql,
                        ))
                        .await
                        .map_err(|e| format!("Compare query failed for {}: {}", table, e))?;
                    let mut map = std::collections::BTreeMap::new();
                    for r in &rows {
                        // The *_Index columns are TEXT in this schema (they hold the
                        // device's own numbering), so try the numeric form first and
                        // fall back to parsing the string.
                        let idx = r
                            .try_get::<i64>("", "idx")
                            .ok()
                            .or_else(|| {
                                r.try_get::<String>("", "idx")
                                    .ok()
                                    .and_then(|s| s.trim().parse::<i64>().ok())
                            });
                        let Some(idx) = idx else { continue };
                        map.insert(idx, PointRow {
                            label: r.try_get("", "Label").ok(),
                            full_label: r.try_get("", "Full_Label").ok(),
                            units: r.try_get("", "Units").ok(),
                            range: r.try_get("", "Range_Field").ok(),
                            digital_analog: r.try_get("", "Digital_Analog").ok(),
                            auto_manual: r.try_get("", "Auto_Manual").ok(),
                            value: r.try_get("", "fValue").ok(),
                        });
                    }
                    sides.push(map);
                }
                let (a_map, b_map) = (sides[0].clone(), sides[1].clone());

                let mut only_in_a = Vec::new();
                let mut only_in_b = Vec::new();
                let mut changed = Vec::new();
                let mut matched = 0usize;

                for (idx, a) in &a_map {
                    match b_map.get(idx) {
                        None => {
                            if only_in_a.len() < MAX_LISTED {
                                only_in_a.push(json!({
                                    "index": idx + 1,
                                    "label": a.label,
                                    "full_label": a.full_label,
                                }));
                            }
                        }
                        Some(b) => {
                            let mut fields = serde_json::Map::new();
                            let pairs = [
                                ("label", &a.label, &b.label),
                                ("full_label", &a.full_label, &b.full_label),
                                ("units", &a.units, &b.units),
                                ("range", &a.range, &b.range),
                                ("digital_analog", &a.digital_analog, &b.digital_analog),
                                ("auto_manual", &a.auto_manual, &b.auto_manual),
                                ("value", &a.value, &b.value),
                            ];
                            for (name, left, right) in pairs {
                                if left != right {
                                    fields.insert(
                                        name.to_string(),
                                        json!({ "a": left, "b": right }),
                                    );
                                }
                            }
                            if fields.is_empty() {
                                matched += 1;
                            } else if changed.len() < MAX_LISTED {
                                changed.push(json!({
                                    "index": idx + 1,
                                    "label": a.label,
                                    "fields": Value::Object(fields),
                                }));
                            }
                        }
                    }
                }
                for (idx, b) in &b_map {
                    if a_map.contains_key(idx) {
                        continue;
                    }
                    if only_in_b.len() < MAX_LISTED {
                        only_in_b.push(json!({
                            "index": idx + 1,
                            "label": b.label,
                            "full_label": b.full_label,
                        }));
                    }
                }

                total_added += only_in_a.len();
                total_removed += only_in_b.len();
                total_changed += changed.len();
                matched_total += matched;

                report.insert(
                    point_type.to_string(),
                    json!({
                        "points_in_a": a_map.len(),
                        "points_in_b": b_map.len(),
                        // "a" = only in serial_number_a, "b" = only in serial_number_b
                        "only_in_a": only_in_a,
                        "only_in_b": only_in_b,
                        "changed": changed,
                        "matched": matched,
                    }),
                );
            }

            serde_json::to_string_pretty(&json!({
                "serial_number_a": serial_a,
                "serial_number_b": serial_b,
                "point_types": report,
                "summary": {
                    "only_in_a": total_added,
                    "only_in_b": total_removed,
                    "changed": total_changed,
                    "matched": matched_total,
                },
                "note": "Lists are capped at 100 entries per category; check the counts when they hit the cap.",
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Diagnostics ═══ 

        "t3000_alarm_settings_read" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT Alarm_Setting_ID, Point_Number, Point_Type, Point_Panel, Point1_Number, Point1_Type, Point1_Panel,
                        Condition, Way_Low, Low, Normal, High, Way_High, Time_Field, Count_Field, Message_Count
                 FROM ALARM_SETTINGS WHERE SerialNumber = {} ORDER BY Alarm_Setting_ID",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Alarm settings read failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "alarm_setting_id": r.try_get::<String>("", "Alarm_Setting_ID").ok(),
                "point_number": r.try_get::<i32>("", "Point_Number").ok(),
                "point_type": r.try_get::<i32>("", "Point_Type").ok(),
                "point_panel": r.try_get::<i32>("", "Point_Panel").ok(),
                "point1_number": r.try_get::<i32>("", "Point1_Number").ok(),
                "point1_type": r.try_get::<i32>("", "Point1_Type").ok(),
                "point1_panel": r.try_get::<i32>("", "Point1_Panel").ok(),
                "condition": r.try_get::<i32>("", "Condition").ok(),
                "way_low": r.try_get::<i32>("", "Way_Low").ok(),
                "low": r.try_get::<i32>("", "Low").ok(),
                "normal": r.try_get::<i32>("", "Normal").ok(),
                "high": r.try_get::<i32>("", "High").ok(),
                "way_high": r.try_get::<i32>("", "Way_High").ok(),
                "time_field": r.try_get::<i32>("", "Time_Field").ok(),
                "count_field": r.try_get::<i32>("", "Count_Field").ok(),
                "message_count": r.try_get::<i32>("", "Message_Count").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({ "alarm_settings": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_users_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT User_ID, User_Index, Name, Access_Level, Rights_Access, Default_Panel, Default_Group, Status
                 FROM USERS WHERE SerialNumber = {} ORDER BY User_ID",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Users list failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "user_id": r.try_get::<String>("", "User_ID").unwrap_or_default(),
                "user_index": r.try_get::<String>("", "User_Index").ok(),
                "name": r.try_get::<String>("", "Name").ok(),
                "access_level": r.try_get::<i32>("", "Access_Level").ok(),
                "rights_access": r.try_get::<i32>("", "Rights_Access").ok(),
                "default_panel": r.try_get::<i32>("", "Default_Panel").ok(),
                "default_group": r.try_get::<i32>("", "Default_Group").ok(),
                "status": r.try_get::<String>("", "Status").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({ "users": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_graphics_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT Graphic_ID, Graphic_Label, Graphic_Full_Label, Graphic_Picture_File, Graphic_Total_Point, Switch_Node
                 FROM GRAPHICS WHERE SerialNumber = {} ORDER BY Graphic_ID",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Graphics list failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "graphic_id": r.try_get::<String>("", "Graphic_ID").unwrap_or_default(),
                "label": r.try_get::<String>("", "Graphic_Label").ok(),
                "full_label": r.try_get::<String>("", "Graphic_Full_Label").ok(),
                "picture_file": r.try_get::<String>("", "Graphic_Picture_File").ok(),
                "total_point": r.try_get::<String>("", "Graphic_Total_Point").ok(),
                "switch_node": r.try_get::<String>("", "Switch_Node").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({ "graphics": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Documentation ═══ 

        "t3000_doc_list" => {
            let sections: Vec<Value> = vec![
                ("Quick Start", &[("Overview", "quick-start/overview"), ("Installation", "quick-start/installation"), ("Configuration", "quick-start/configuration")][..]),
                ("Shared DB", &[("Shared Center DB Summary", "shared-db/shared-center-db-summary"), ("SQL Server Express Setup", "shared-db/sql-server-express-setup"), ("T3000 Center DB Config", "shared-db/t3000-center-db-config")]),
                ("Architecture", &[("System Overview", "architecture/system-overview"), ("Device Loading", "architecture/device-loading")]),
                ("Device Management", &[("Connecting Devices", "device-management/connecting-devices"), ("Device Configuration", "device-management/device-configuration"), ("Device Monitoring", "device-management/device-monitoring"), ("Troubleshooting", "device-management/device-troubleshooting")]),
                ("Data Points", &[("Inputs", "data-points/inputs"), ("Outputs", "data-points/outputs"), ("Variables", "data-points/variables"), ("Programs", "data-points/programs"), ("PID Loops", "data-points/pid-loops")]),
                ("Features", &[("Schedules", "features/schedules"), ("Holidays", "features/holidays"), ("Graphics", "features/graphics"), ("Trend Logs", "features/trendlogs"), ("Alarms", "features/alarms")]),
                ("API Reference", &[("Overview", "api-reference/overview"), ("Device Management", "api-reference/device-management"), ("Data Points", "api-reference/data-points"), ("Control & Automation", "api-reference/control-automation"), ("Trend Logging", "api-reference/trendlogs"), ("Generic Tables", "api-reference/generic-tables"), ("Database Management", "api-reference/database-management"), ("Developer Tools", "api-reference/developer-tools"), ("System & Utilities", "api-reference/system-utilities")]),
                ("Guides", &[("Best Practices", "guides/best-practices"), ("Troubleshooting", "guides/troubleshooting"), ("Performance Tuning", "guides/performance-tuning"), ("FAQ", "guides/faq")]),
                ("Building Platform", &[("Overview", "building-platform/overview"), ("Control Messages", "building-platform/control-messages/message-index"), ("BACnet Commands", "building-platform/bacnet-commands"), ("Data Structures", "building-platform/data-structures"), ("Device Settings Structure", "building-platform/device-settings-structure")]),
                ("Haystack & MCP", &[("Claude Desktop Setup", "haystack/mcp-claude-desktop"), ("VS Code Copilot Setup", "haystack/mcp-vscode-copilot"), ("MCP API Examples", "haystack/mcp-api-examples")]),
                ("Design Studio (Tstat11)", &[("Getting Started", "t3-eez-studio/README"), ("Overview", "t3-eez-studio/manual/01-overview"), ("Creating a Project", "t3-eez-studio/manual/02-creating-projects"), ("Designing Screens", "t3-eez-studio/manual/03-editing-screens"), ("EEZ Flow", "t3-eez-studio/manual/04-eez-flow"), ("Preview, Bind & Deploy", "t3-eez-studio/manual/05-preview-and-deploy"), ("Reference & FAQ", "t3-eez-studio/manual/06-reference-and-faq")]),
                ("Design Studio (Tstat11) API", &[("Overview", "bacnet-api/README"), ("Screen JSON Format", "bacnet-api/screen-json"), ("Endpoints", "bacnet-api/commands")]),
            ].into_iter().map(|(title, items)| {
                let items: Vec<Value> = items.iter().map(|(t, p)| json!({"title": t, "path": p})).collect();
                json!({"section": title, "items": items, "count": items.len()})
            }).collect();

            serde_json::to_string_pretty(&json!({"sections": sections, "total_sections": sections.len()}))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_doc_read" => {
            /// Removes an optional leading YAML front matter block (`---` ... `---`).
            /// It is metadata for the help-file build, not page content.
            fn strip_front_matter(text: &str) -> String {
                let t = text.trim_start_matches('\u{feff}');
                let first_end = match t.find('\n') {
                    Some(i) => i + 1,
                    None => return text.to_string(),
                };
                if t[..first_end].trim_end() != "---" {
                    return text.to_string();
                }
                let rest = &t[first_end..];
                let mut offset = 0usize;
                for line in rest.split_inclusive('\n') {
                    if line.trim_end() == "---" {
                        return rest[offset + line.len()..].to_string();
                    }
                    offset += line.len();
                }
                text.to_string()
            }

            let doc_path = args.get("path").and_then(|v| v.as_str())
                .ok_or_else(|| "path required".to_string())?;
            // The id must stay inside the docs folder: no `..`, no absolute path, no drive letter.
            let safe_path = crate::support::docs_index::relative_page_id(doc_path.trim_matches('/'))
                .ok_or_else(|| format!("Invalid doc path: {}", doc_path))?;
            let md_filename = format!("{}.md", safe_path);
            let page_url = crate::support::docs_index::github_url(&format!("t3000/{}", safe_path));

            // Try local filesystem first (dev mode)
            let docs_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("docs").join("t3000");
            let content = if let Some(local_path) = crate::support::docs_index::resolve_inside(&docs_dir, &md_filename) {
                std::fs::read_to_string(&local_path)
                    .map_err(|e| format!("Failed to read {}: {}", local_path.display(), e))?
            } else {
                // Fallback: GitHub raw
                let github_url = format!(
                    "https://raw.githubusercontent.com/temcocontrols/T3000Webview/main/docs/t3000/{}",
                    md_filename
                );
                let client = reqwest::Client::new();
                let resp = client.get(&github_url)
                    .header("User-Agent", "T3000-MCP/1.0")
                    .send().await
                    .map_err(|e| format!("Failed to fetch doc: {}", e))?;
                if !resp.status().is_success() {
                    return Err(format!(
                        "Doc not found: {} (HTTP {}) - view it at {}",
                        doc_path,
                        resp.status().as_u16(),
                        page_url.clone().unwrap_or_default()
                    ));
                }
                resp.text().await
                    .map_err(|e| format!("Failed to read response: {}", e))?
            };
            let content = strip_front_matter(&content);

            // Extract title from the first markdown heading (any level: #, ##, ...)
            let title = content.lines()
                .find(|l| l.trim_start().starts_with('#'))
                .map(|l| l.trim().trim_start_matches('#').trim().to_string())
                .unwrap_or_else(|| doc_path.to_string());

            serde_json::to_string_pretty(&json!({
                "path": doc_path,
                "title": title,
                "url": page_url,
                "content": content,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_pid_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT Loop_Field, Input_Field, Input_Value, Output_Field, Output_Value, Set_Value,
                        Proportional, Reset_Field, Rate, Bias, Auto_Manual, Status, Units,
                        Action_Field, Type_Field, Setpoint_High, Setpoint_Low, Switch_Node
                 FROM PID_TABLE WHERE SerialNumber = {} ORDER BY Loop_Field",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("PID list failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "loop_field": r.try_get::<String>("", "Loop_Field").ok(),
                "input_field": r.try_get::<String>("", "Input_Field").ok(),
                "input_value": r.try_get::<String>("", "Input_Value").ok(),
                "output_field": r.try_get::<String>("", "Output_Field").ok(),
                "output_value": r.try_get::<String>("", "Output_Value").ok(),
                "set_value": r.try_get::<String>("", "Set_Value").ok(),
                "proportional": r.try_get::<String>("", "Proportional").ok(),
                "reset_field": r.try_get::<String>("", "Reset_Field").ok(),
                "rate": r.try_get::<String>("", "Rate").ok(),
                "bias": r.try_get::<String>("", "Bias").ok(),
                "auto_manual": r.try_get::<String>("", "Auto_Manual").ok(),
                "status": r.try_get::<String>("", "Status").ok(),
                "units": r.try_get::<String>("", "Units").ok(),
                "action": r.try_get::<String>("", "Action_Field").ok(),
                "type_field": r.try_get::<String>("", "Type_Field").ok(),
                "setpoint_high": r.try_get::<String>("", "Setpoint_High").ok(),
                "setpoint_low": r.try_get::<String>("", "Setpoint_Low").ok(),
                "switch_node": r.try_get::<String>("", "Switch_Node").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({ "pid_loops": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_holiday_list" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let sql = format!(
                "SELECT Holiday_ID, Month_Field, Day_Field, Year_Field, Holiday_Value, Auto_Manual, Status
                 FROM HOLIDAYS WHERE SerialNumber = {} ORDER BY Holiday_ID",
                serial
            );
            let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                .map_err(|e| format!("Holiday list failed: {}", e))?;

            let results: Vec<Value> = rows.iter().map(|r| json!({
                "holiday_id": r.try_get::<String>("", "Holiday_ID").unwrap_or_default(),
                "month": r.try_get::<String>("", "Month_Field").ok(),
                "day": r.try_get::<String>("", "Day_Field").ok(),
                "year": r.try_get::<String>("", "Year_Field").ok(),
                "value": r.try_get::<String>("", "Holiday_Value").ok(),
                "auto_manual": r.try_get::<String>("", "Auto_Manual").ok(),
                "status": r.try_get::<String>("", "Status").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({ "holidays": results, "total": results.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_building_summary" => {
            // Total devices
            let dev_sql = "SELECT COUNT(*) as cnt FROM DEVICES";
            let dev_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, dev_sql)).await
                .map_err(|e| format!("Device count failed: {}", e))?;
            let device_count: i64 = dev_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            // Online / offline counts (is_online is maintained by the UDP LAN scan)
            let online_sql = "SELECT COUNT(*) as cnt FROM DEVICES WHERE is_online = 1";
            let online_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, online_sql)).await.unwrap_or_default();
            let online_count: i64 = online_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            let offline_sql = "SELECT COUNT(*) as cnt FROM DEVICES WHERE is_online IS NULL OR is_online = 0";
            let offline_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, offline_sql)).await.unwrap_or_default();
            let offline_count: i64 = offline_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            // Active alarms
            let alarm_sql = "SELECT COUNT(*) as cnt FROM ALARMS WHERE (Acknowledged IS NULL OR Acknowledged = '' OR Acknowledged = '0')";
            let alarm_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, alarm_sql)).await.unwrap_or_default();
            let active_alarms: i64 = alarm_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            // Trendlogs
            let tl_sql = "SELECT COUNT(*) as cnt FROM TRENDLOGS";
            let tl_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, tl_sql)).await.unwrap_or_default();
            let total_trendlogs: i64 = tl_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            // Schedules
            let sch_sql = "SELECT COUNT(*) as cnt FROM SCHEDULES";
            let sch_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, sch_sql)).await.unwrap_or_default();
            let total_schedules: i64 = sch_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            // Programs
            let prog_sql = "SELECT COUNT(*) as cnt FROM PROGRAMS";
            let prog_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, prog_sql)).await.unwrap_or_default();
            let total_programs: i64 = prog_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            // PID loops
            let pid_sql = "SELECT COUNT(*) as cnt FROM PID_TABLE";
            let pid_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, pid_sql)).await.unwrap_or_default();
            let total_pid_loops: i64 = pid_rows.first().and_then(|r| r.try_get::<i64>("", "cnt").ok()).unwrap_or(0);

            // Device list with names and online status
            let dev_list_sql = "SELECT SerialNumber, Product_Name, is_online FROM DEVICES ORDER BY SerialNumber";
            let dev_list_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, dev_list_sql)).await.unwrap_or_default();
            let devices: Vec<Value> = dev_list_rows.iter().map(|r| json!({
                "serial": r.try_get::<i32>("", "SerialNumber").unwrap_or(0),
                "name": r.try_get::<String>("", "Product_Name").ok(),
                "is_online": r.try_get::<i32>("", "is_online").ok(),
            })).collect();

            serde_json::to_string_pretty(&json!({
                "device_count": device_count,
                "online_devices": online_count,
                "offline_devices": offline_count,
                "devices": devices,
                "active_alarms": active_alarms,
                "total_trendlogs": total_trendlogs,
                "total_schedules": total_schedules,
                "total_programs": total_programs,
                "total_pid_loops": total_pid_loops,
                "health": if active_alarms == 0 { "good" } else if active_alarms < 5 { "warning" } else { "critical" },
                "timestamp": Utc::now().to_rfc3339(),
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v5: Task Management ═══ 

        "t3000_task_create" => {
            let title = args.get("title").and_then(|v| v.as_str()).map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| "title required (must not be empty)".to_string())?;
            let description = args.get("description").and_then(|v| v.as_str()).unwrap_or("");
            let sn = args.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32);
            // The schema documents low|normal|high|critical; anything else used to be
            // stored verbatim and echoed back to the caller.
            let priority = args.get("priority").and_then(|v| v.as_str())
                .unwrap_or("normal")
                .trim()
                .to_ascii_lowercase();
            if !matches!(priority.as_str(), "low" | "normal" | "high" | "critical") {
                return Err(format!(
                    "Invalid priority '{}'. Use low, normal, high or critical",
                    priority
                ));
            }

            let task_id = Uuid::new_v4().to_string();
            let now = Utc::now().to_rfc3339();

            let task_id_out = update_tasks(|tasks| {
                tasks.push(json!({
                    "id": task_id,
                    "title": title,
                    "description": description,
                    "status": "pending",
                    "priority": priority,
                    "serial_number": sn,
                    "created_at": now,
                    "updated_at": now,
                }));
                Ok(task_id.clone())
            })
            .await?;

            serde_json::to_string_pretty(&json!({
                "task_id": task_id_out,
                "title": title,
                "status": "pending",
                "priority": priority,
                "serial_number": sn,
                "created_at": now,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_task_list" => {
            let status_filter = args.get("status").and_then(|v| v.as_str());
            let sn_filter = args.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32);

            let tasks = load_tasks().await?;
            let filtered: Vec<&Value> = tasks.iter()
                .filter(|t| {
                    if let Some(s) = status_filter {
                        if t.get("status").and_then(|v| v.as_str()) != Some(s) { return false; }
                    }
                    if let Some(sn) = sn_filter {
                        if t.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32) != Some(sn) { return false; }
                    }
                    true
                })
                .collect();

            let results: Vec<Value> = filtered.iter().map(|t| (*t).clone()).collect();
            serde_json::to_string_pretty(&json!({
                "tasks": results,
                "total": results.len(),
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_task_update" => {
            let task_id = args.get("task_id").and_then(|v| v.as_str())
                .ok_or_else(|| "task_id required".to_string())?;
            let new_status = args.get("status").and_then(|v| v.as_str());
            let new_title = args.get("title").and_then(|v| v.as_str());
            let new_desc = args.get("description").and_then(|v| v.as_str());
            let new_priority = args.get("priority").and_then(|v| v.as_str());

            let now = Utc::now().to_rfc3339();

            let updated = update_tasks(|tasks| {
                for task in tasks.iter_mut() {
                    if task.get("id").and_then(|v| v.as_str()) == Some(task_id) {
                        if let Some(s) = new_status {
                            let valid = ["pending", "in_progress", "completed"];
                            if !valid.contains(&s) {
                                return Err(format!("Invalid status: {}. Must be: {}", s, valid.join(", ")));
                            }
                            task["status"] = json!(s);
                        }
                        if let Some(t) = new_title { task["title"] = json!(t); }
                        if let Some(d) = new_desc { task["description"] = json!(d); }
                        if let Some(p) = new_priority {
                            let p = p.trim().to_ascii_lowercase();
                            if !matches!(p.as_str(), "low" | "normal" | "high" | "critical") {
                                return Err(format!(
                                    "Invalid priority: {}. Must be: low, normal, high, critical",
                                    p
                                ));
                            }
                            task["priority"] = json!(p);
                        }
                        task["updated_at"] = json!(now);
                        return Ok(task.clone());
                    }
                }
                Err(format!("Task not found: {}", task_id))
            })
            .await?;

            serde_json::to_string_pretty(&json!({
                "task": updated,
                "updated_at": now,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_task_delete" => {
            let task_id = args.get("task_id").and_then(|v| v.as_str())
                .ok_or_else(|| "task_id required".to_string())?;

            update_tasks(|tasks| {
                let len_before = tasks.len();
                tasks.retain(|t| t.get("id").and_then(|v| v.as_str()) != Some(task_id));
                if tasks.len() == len_before {
                    return Err(format!("Task not found: {}", task_id));
                }
                Ok(())
            })
            .await?;

            Ok(json!({
                "deleted": true,
                "task_id": task_id,
                "timestamp": Utc::now().to_rfc3339(),
            }).to_string())
        }

        // ═══ v5: Site Memory ═══ 

        "t3000_memory_save" => {
            let key = args.get("key").and_then(|v| v.as_str())
                .ok_or_else(|| "key required".to_string())?;
            let content = args.get("content").and_then(|v| v.as_str())
                .ok_or_else(|| "content required".to_string())?;
            let category = args.get("category").and_then(|v| v.as_str()).unwrap_or("general");

            let now = Utc::now().to_rfc3339();

            // Upsert inside the lock: a read-modify-write here would drop a
            // concurrent save (same failure mode as the device context file).
            let total = update_memories(|memories| {
                memories.retain(|m| m.get("key").and_then(|v| v.as_str()) != Some(key));
                memories.push(json!({
                    "key": key,
                    "content": content,
                    "category": category,
                    "created_at": now,
                    "updated_at": now,
                }));
                Ok(memories.len())
            })
            .await?;

            serde_json::to_string_pretty(&json!({
                "saved": true,
                "key": key,
                "category": category,
                "timestamp": now,
                "total_memories": total,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_memory_list" => {
            let category_filter = args.get("category").and_then(|v| v.as_str());
            let search = args.get("search").and_then(|v| v.as_str()).map(|s| s.to_lowercase());

            let memories = load_memories().await?;
            let filtered: Vec<&Value> = memories.iter()
                .filter(|m| {
                    if let Some(cat) = category_filter {
                        if m.get("category").and_then(|v| v.as_str()) != Some(cat) { return false; }
                    }
                    if let Some(ref q) = search {
                        let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                        let key = m.get("key").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                        if !content.contains(q) && !key.contains(q) { return false; }
                    }
                    true
                })
                .collect();

            let results: Vec<Value> = filtered.iter().map(|m| (*m).clone()).collect();
            serde_json::to_string_pretty(&json!({
                "memories": results,
                "total": results.len(),
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_memory_delete" => {
            let key = args.get("key").and_then(|v| v.as_str())
                .ok_or_else(|| "key required".to_string())?;

            update_memories(|memories| {
                let len_before = memories.len();
                memories.retain(|m| m.get("key").and_then(|v| v.as_str()) != Some(key));
                if memories.len() == len_before {
                    return Err(format!("Memory not found: {}", key));
                }
                Ok(())
            })
            .await?;

            Ok(json!({
                "deleted": true,
                "key": key,
                "timestamp": Utc::now().to_rfc3339(),
            }).to_string())
        }

        // ═══ v5: Device Diagnostics ═══ 

        "t3000_fdd_rules_list" => {
            // Ensure the table exists + seed defaults (idempotent).
            crate::fdd::ensure_schema(db).await.map_err(|e| format!("FDD init failed: {}", e))?;
            let category = args.get("category").and_then(|v| v.as_str());
            let rules = crate::fdd::rules::list_rules(db, category)
                .await
                .map_err(|e| format!("FDD rules list failed: {}", e))?;
            let items: Vec<Value> = rules
                .iter()
                .map(|r| {
                    json!({
                        "rule_id": r.rule_id,
                        "rule_name": r.rule_name,
                        "category": r.category,
                        "description": r.description,
                        "rule_kind": r.rule_kind,
                        "required_roles": r.required_roles,
                        "params": r.params,
                        "severity": r.severity,
                        "enabled": r.enabled,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&json!({ "rules": items, "total": items.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_fdd_analyze" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;
            let equipment = args
                .get("equipment")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let range_hours: u64 = args
                .get("range_hours")
                .and_then(|v| v.as_u64())
                .unwrap_or(24);
            let rule_ids: Vec<String> = args
                .get("rules")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();

            let result = crate::fdd::analyze(db, serial, &equipment, range_hours, &rule_ids)
                .await
                .map_err(|e| format!("FDD analyze failed: {}", e))?;
            serde_json::to_string_pretty(&result)
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_fdd_rule_create" => {
            crate::fdd::ensure_schema(db).await.map_err(|e| format!("FDD init failed: {}", e))?;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
            if !confirm {
                return Err("confirm:true is required to create an FDD rule".to_string());
            }
            let rule_id = args.get("rule_id").and_then(|v| v.as_str())
                .ok_or_else(|| "rule_id required".to_string())?.to_string();
            // rule_id is UNIQUE; say so instead of surfacing the raw SQLite error.
            if let Ok(existing) = db
                .query_all(sea_orm::Statement::from_sql_and_values(
                    sea_orm::DatabaseBackend::Sqlite,
                    "SELECT rule_id FROM FDD_RULES WHERE rule_id = ?",
                    vec![rule_id.clone().into()],
                ))
                .await
            {
                if !existing.is_empty() {
                    return Err(format!(
                        "Duplicate rule_id: an FDD rule '{}' already exists. Use t3000_fdd_rule_update to change it, or pick another id.",
                        rule_id
                    ));
                }
            }
            let rule = crate::fdd::rules::Rule {
                rule_id: rule_id.clone(),
                rule_name: args.get("rule_name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                category: args.get("category").and_then(|v| v.as_str()).unwrap_or("custom").to_string(),
                description: args.get("description").and_then(|v| v.as_str()).map(String::from),
                rule_kind: args.get("rule_kind").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                required_roles: args.get("required_roles").and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default(),
                params: args.get("params").cloned().unwrap_or_else(|| json!({})),
                severity: args.get("severity").and_then(|v| v.as_str()).unwrap_or("warning").to_string(),
                enabled: args.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
            };
            crate::fdd::rules::create_rule(db, &rule)
                .await
                .map_err(|e| format!("FDD rule create failed: {}", e))?;
            serde_json::to_string_pretty(&json!({ "created": true, "rule_id": rule_id }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_fdd_rule_update" => {
            crate::fdd::ensure_schema(db).await.map_err(|e| format!("FDD init failed: {}", e))?;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
            if !confirm {
                return Err("confirm:true is required to update an FDD rule".to_string());
            }
            let rule_id = args.get("rule_id").and_then(|v| v.as_str())
                .ok_or_else(|| "rule_id required".to_string())?.to_string();
            let changes = args.clone();
            let updated = crate::fdd::rules::update_rule(db, &rule_id, &changes)
                .await
                .map_err(|e| format!("FDD rule update failed: {}", e))?;
            match updated {
                Some(r) => serde_json::to_string_pretty(&json!({
                    "updated": true,
                    "rule_id": r.rule_id,
                    "rule_name": r.rule_name,
                    "severity": r.severity,
                    "enabled": r.enabled,
                    "params": r.params,
                }))
                .map_err(|e| format!("Serialize error: {}", e)),
                None => Err(format!("FDD rule '{}' not found", rule_id)),
            }
        }

        "t3000_fdd_rule_toggle" => {
            crate::fdd::ensure_schema(db).await.map_err(|e| format!("FDD init failed: {}", e))?;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
            if !confirm {
                return Err("confirm:true is required to toggle an FDD rule".to_string());
            }
            let rule_id = args.get("rule_id").and_then(|v| v.as_str())
                .ok_or_else(|| "rule_id required".to_string())?.to_string();
            let enabled = args.get("enabled").and_then(|v| v.as_bool())
                .ok_or_else(|| "enabled required".to_string())?;
            let updated = crate::fdd::rules::toggle_rule(db, &rule_id, enabled)
                .await
                .map_err(|e| format!("FDD rule toggle failed: {}", e))?;
            match updated {
                Some(r) => serde_json::to_string_pretty(&json!({
                    "updated": true,
                    "rule_id": r.rule_id,
                    "enabled": r.enabled,
                }))
                .map_err(|e| format!("Serialize error: {}", e)),
                None => Err(format!("FDD rule '{}' not found", rule_id)),
            }
        }

        "t3000_fdd_rule_export" => {
            crate::fdd::ensure_schema(db).await.map_err(|e| format!("FDD init failed: {}", e))?;
            let category = args.get("category").and_then(|v| v.as_str());
            let rules = crate::fdd::rules::list_rules(db, category)
                .await
                .map_err(|e| format!("FDD rules list failed: {}", e))?;
            let items: Vec<Value> = rules
                .iter()
                .map(|r| {
                    json!({
                        "rule_id": r.rule_id,
                        "rule_name": r.rule_name,
                        "category": r.category,
                        "description": r.description,
                        "rule_kind": r.rule_kind,
                        "required_roles": r.required_roles,
                        "params": r.params,
                        "severity": r.severity,
                        "enabled": r.enabled,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&json!({ "rules": items, "total": items.len() }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_fdd_rule_import" => {
            crate::fdd::ensure_schema(db).await.map_err(|e| format!("FDD init failed: {}", e))?;
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
            if !confirm {
                return Err("confirm:true is required to import FDD rules".to_string());
            }
            let rules = args.get("rules").and_then(|v| v.as_array())
                .ok_or_else(|| "rules array required".to_string())?
                .clone();
            let n = crate::fdd::rules::import_rules(db, &rules)
                .await
                .map_err(|e| format!("FDD rule import failed: {}", e))?;
            serde_json::to_string_pretty(&json!({ "imported": n }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_fdd_faults" => {
            crate::fdd::ensure_schema(db).await.map_err(|e| format!("FDD init failed: {}", e))?;
            let serial = args.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32);
            let rule_id = args.get("rule_id").and_then(|v| v.as_str());
            let limit: u64 = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50);
            let result = crate::fdd::list_findings(db, serial, rule_id, limit)
                .await
                .map_err(|e| format!("FDD faults failed: {}", e))?;
            serde_json::to_string_pretty(&result)
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_device_diagnostics" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let diag = run_device_diagnostics(db, serial).await?;
            serde_json::to_string_pretty(&diag)
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_device_diagnostics_batch" => {
            let serials: Vec<i32> = args.get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect())
                .unwrap_or_default();

            let target_serials: Vec<i32> = if serials.is_empty() {
                // Diagnose all devices
                let all_sql = "SELECT SerialNumber FROM DEVICES ORDER BY SerialNumber";
                db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, all_sql)).await
                    .map_err(|e| format!("Device list failed: {}", e))?
                    .iter()
                    .filter_map(|r| r.try_get::<i32>("", "SerialNumber").ok())
                    .collect()
            } else {
                serials
            };

            let mut results: Vec<Value> = Vec::new();
            let mut good = 0i32;
            let mut warning = 0i32;
            let mut attention = 0i32;

            for serial in &target_serials {
                match run_device_diagnostics(db, *serial).await {
                    Ok(diag) => {
                        match diag.get("health").and_then(|v| v.as_str()).unwrap_or("unknown") {
                            "good" => good += 1,
                            "warning" => warning += 1,
                            _ => attention += 1,
                        }
                        results.push(diag);
                    }
                    Err(_) => {
                        attention += 1;
                        results.push(json!({
                            "serial": serial,
                            "name": "unknown",
                            "health": "offline",
                            "error": "Device not found or query failed",
                        }));
                    }
                }
            }

            let overall = if attention > 0 { "needs_attention" }
                else if warning > 0 { "warning" }
                else { "good" };

            serde_json::to_string_pretty(&json!({
                "overall_health": overall,
                "summary": { "good": good, "warning": warning, "attention": attention, "total": target_serials.len() },
                "devices": results,
                "timestamp": Utc::now().to_rfc3339(),
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v5: Navigation ═══ 

        "t3000_nav_list" => {
            let section = args.get("section").and_then(|v| v.as_str());
            let pages = get_nav_pages();
            let filtered: Vec<&NavPage> = if let Some(sec) = section {
                pages.iter().filter(|p| p.section == sec).collect()
            } else {
                pages.iter().collect()
            };
            let results: Vec<Value> = filtered.iter().map(|p| json!({
                "title": p.title,
                "path": p.path,
                "shortcut": p.shortcut,
                "requires_device": p.requires_device,
                "section": p.section,
            })).collect();
            serde_json::to_string_pretty(&json!({"pages": results, "total": results.len()}))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_nav_search" => {
            let query = args.get("query").and_then(|v| v.as_str())
                .ok_or_else(|| "query required".to_string())?;
            let query_lower = query.to_lowercase();
            let pages = get_nav_pages();
            let mut scored: Vec<(i32, &NavPage)> = pages.iter()
                .filter_map(|p| {
                    let title_lower = p.title.to_lowercase();
                    let desc_lower = p.description.to_lowercase();
                    let section_lower = p.section.to_lowercase();
                    let mut score = 0i32;
                    if title_lower.contains(&query_lower) { score += 10; }
                    for word in query_lower.split_whitespace() {
                        if title_lower.contains(word) { score += 5; }
                        if desc_lower.contains(word) { score += 2; }
                        if section_lower.contains(word) { score += 1; }
                    }
                    if score > 0 { Some((score, p)) } else { None }
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0));
            let results: Vec<Value> = scored.iter().map(|(s, p)| json!({
                "title": p.title, "path": p.path, "shortcut": p.shortcut,
                "section": p.section, "relevance": s,
            })).collect();
            serde_json::to_string_pretty(&json!({"results": results, "total": results.len()}))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_nav_redirect" => {
            let page = args.get("page").and_then(|v| v.as_str())
                .ok_or_else(|| "page required".to_string())?;
            let sn = args.get("serial_number").and_then(|v| v.as_i64()).map(|n| n as i32);
            let pages = get_nav_pages();
            let page_lower = page.to_lowercase();
            let found = pages.iter().find(|p| {
                p.title.to_lowercase().contains(&page_lower)
                    || p.path.to_lowercase().contains(&page_lower)
            });
            match found {
                Some(p) => {
                    let url = if let Some(s) = sn {
                        format!("{}?serial={}", p.path, s)
                    } else {
                        p.path.to_string()
                    };
                    serde_json::to_string_pretty(&json!({
                        "page": p.title, "url": format!("#{}", url),
                        "shortcut": p.shortcut, "requires_device": p.requires_device,
                    }))
                    .map_err(|e| format!("Serialize error: {}", e))
                }
                None => Err(format!("Page not found: {}. Use nav_list to see all pages.", page)),
            }
        }

        "t3000_page_info" => {
            let page = args.get("page").and_then(|v| v.as_str())
                .ok_or_else(|| "page required".to_string())?;
            let pages = get_nav_pages();
            let page_lower = page.to_lowercase();
            let found = pages.iter().find(|p| {
                p.title.to_lowercase().contains(&page_lower)
                    || p.path.to_lowercase().contains(&page_lower)
            });
            match found {
                Some(p) => {
                    serde_json::to_string_pretty(&json!({
                        "title": p.title, "path": p.path,
                        "shortcut": p.shortcut, "requires_device": p.requires_device,
                        "section": p.section,
                        "description": p.description,
                        "features": p.features,
                        "related_tools": p.related_tools,
                    }))
                    .map_err(|e| format!("Serialize error: {}", e))
                }
                None => Err(format!("Page not found: {}. Use nav_list to see all pages.", page)),
            }
        }

        "t3000_device_current" => {
            // Return the device the user selected in the UI tree (stored via POST /api/mcp/current-device).
            let state_file = current_device_file();
            let last_serial: Option<i32> = if state_file.exists() {
                if let Ok(content) = tokio::fs::read_to_string(&state_file).await {
                    serde_json::from_str::<Value>(&content).ok()
                        .and_then(|v| v.get("ui_device").and_then(|s| s.as_i64()).map(|n| n as i32))
                } else { None }
            } else { None };

            if let Some(serial) = last_serial {
                let sql = format!("SELECT Product_Name, Product_ID FROM DEVICES WHERE SerialNumber = {}", serial);
                let rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &sql)).await
                    .map_err(|e| format!("Device query failed: {}", e))?;
                if let Some(row) = rows.first() {
                    let name: String = row.try_get("", "Product_Name").unwrap_or_default();
                    let pid: i32 = row.try_get("", "Product_ID").unwrap_or(0);
                    let cnt_sql = format!("SELECT 'inputs' as k, COUNT(*) as c FROM INPUTS WHERE SerialNumber = {0}
                        UNION ALL SELECT 'outputs', COUNT(*) FROM OUTPUTS WHERE SerialNumber = {0}
                        UNION ALL SELECT 'variables', COUNT(*) FROM VARIABLES WHERE SerialNumber = {0}", serial);
                    let mut ic = 0i64; let mut oc = 0i64; let mut vc = 0i64;
                    if let Ok(crows) = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, &cnt_sql)).await {
                        for cr in &crows {
                            let k: String = cr.try_get("", "k").unwrap_or_default();
                            let c: i64 = cr.try_get("", "c").unwrap_or(0);
                            match k.as_str() { "inputs" => { ic = c; } "outputs" => { oc = c; } "variables" => { vc = c; } _ => {} }
                        }
                    }
                    return serde_json::to_string_pretty(&json!({
                        "serial": serial, "name": name, "device_type": pid,
                        "points": { "inputs": ic, "outputs": oc, "variables": vc, "total": ic + oc + vc },
                        "note": "This device is currently selected in the T3000 UI. It may or may not be the device the user wants to work with — ALWAYS confirm with the user before proceeding."
                    }))
                    .map_err(|e| format!("Serialize error: {}", e));
                }
            }

            // Fallback: return device list so the model can ask the user to pick
            let all_sql = "SELECT SerialNumber, Product_Name, Product_ID FROM DEVICES ORDER BY SerialNumber";
            let all_rows = db.query_all(sea_orm::Statement::from_string(sea_orm::DatabaseBackend::Sqlite, all_sql)).await.unwrap_or_default();
            let devices: Vec<Value> = all_rows.iter().map(|r| json!({
                "serial": r.try_get::<i32>("", "SerialNumber").unwrap_or(0),
                "name": r.try_get::<String>("", "Product_Name").unwrap_or_default(),
            })).collect();
            Ok(json!({
                "devices": devices,
                "total": devices.len(),
                "note": "No device has been used yet in this session. Ask the user which device they want to work with."
            }).to_string())
        }

        "t3000_set_chat_device" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            // Look up device name. An unknown serial used to be stored as the "chat
            // device" with a null name, so every later call failed confusingly.
            let dev_name = db
                .query_all(sea_orm::Statement::from_string(
                    sea_orm::DatabaseBackend::Sqlite,
                    format!("SELECT Product_Name FROM DEVICES WHERE SerialNumber = {}", serial),
                ))
                .await
                .map_err(|e| format!("Device lookup failed: {}", e))?
                .first()
                .and_then(|r| r.try_get::<String>("", "Product_Name").ok())
                .ok_or_else(|| {
                    format!(
                        "Device with serial_number {} not found. Use t3000_device_list to see the devices.",
                        serial
                    )
                })?;
            crate::mcp::storage::update_device_context(|existing| {
                existing["chat_device"] = json!(serial);
                existing["chat_device_name"] = json!(dev_name);
                existing["confirmed_at"] = json!(Utc::now().to_rfc3339());
                existing["updated_at"] = json!(Utc::now().to_rfc3339());
            })
            .await
            .map_err(|e| format!("Failed to save: {}", e))?;

            info!("[MCP] chat_device set to serial={} name={:?}", serial, dev_name);
            mcp_log(&format!("chat_device confirmed: serial={}", serial));
            Ok(json!({
                "ok": true,
                "chat_device": serial,
                "chat_device_name": dev_name,
                "note": "Chat device confirmed. All subsequent operations will use this device."
            }).to_string())
        }

        // ═══ Report an Issue: self-check + local docs ═══

        "t3000_report_self_check" => {
            let message = args.get("message")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "message required".to_string())?;
            let area = args.get("area").and_then(|v| v.as_str()).unwrap_or_default();
            let (suggestions, documents_searched) =
                crate::support::self_check::evaluate_message(message, area);
            serde_json::to_string_pretty(&json!({
                "matched": !suggestions.is_empty(),
                "suggestions": suggestions,
                "documents_searched": documents_searched,
                // `matched` only means "we have a suggestion"; it does not mean the
                // docs cover it. With no docs on disk the check is inconclusive.
                "documented": !suggestions.is_empty() && documents_searched > 0,
                "note": if documents_searched == 0 {
                    Value::String("No documentation was available to search, so this check only returns built-in suggestions.".to_string())
                } else {
                    Value::Null
                },
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_report_docs_search" => {
            let query = args.get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "query required".to_string())?;
            let limit = args.get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(5)
                .clamp(1, 25) as usize;
            let results = crate::support::docs_index::search(query, limit);
            let total_docs = crate::support::docs_index::count();
            // Zero documents means the markdown was not found next to the app, which
            // is different from "this is not documented" — say which one it is.
            let note = if total_docs == 0 {
                Value::String(format!(
                    "No documentation is available on disk (looked for a 'docs' folder with a 't3000' subfolder, starting at {}). Set T3000_DOCS_ROOT to point at the markdown source.",
                    std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_else(|_| "?".to_string())
                ))
            } else {
                Value::Null
            };
            serde_json::to_string_pretty(&json!({
                "query": query,
                "results": results,
                "total_docs": total_docs,
                "note": note,
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3000_report_docs_page" => {
            let id = args.get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "id required".to_string())?;
            let safe_id = crate::support::docs_index::relative_page_id(id)
                .ok_or_else(|| format!("Invalid doc id: {}", id))?;
            let url = crate::support::docs_index::github_url(&safe_id);
            match crate::support::docs_index::page(&safe_id) {
                Some((title, markdown)) => serde_json::to_string_pretty(&json!({
                    "id": id,
                    "title": title,
                    "markdown": markdown,
                    "url": url,
                }))
                .map_err(|e| format!("Serialize error: {}", e)),
                // Installed copies ship no docs folder: hand the link over so the user can still
                // open the page on GitHub.
                None => match url {
                    Some(url) => serde_json::to_string_pretty(&json!({
                        "id": id,
                        "url": url,
                        "note": "This page is not stored on this machine. Share the link so the user can read it on GitHub.",
                    }))
                    .map_err(|e| format!("Serialize error: {}", e)),
                    None => Err(format!("document not found: {}", id)),
                },
            }
        }

        _ => Err(format!("Unknown tool: {}", name)),
    };
    match &result {
        Ok(_) => { /* routes.rs logs tool results */ },
        Err(e) => { error!("[MCP] {} FAILED: {}", name, e); },
    }
    result
}
