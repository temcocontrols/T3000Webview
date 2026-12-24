//! MCP Request Dispatch — tool routing and execution.

use serde_json::{json, Value};
use sea_orm::ConnectionTrait;
use chrono::Utc;
use tracing::info;

use crate::mcp::types::{JsonRpcRequest, JsonRpcResponse, JsonRpcError, ToolDef};
use crate::mcp::tools::TOOLS;
use crate::mcp::wire;
use crate::mcp::server::{mcp_log, server_name, SERVER_VERSION, PROTOCOL_VERSION};

use super::*;

/// `Auto_Manual` is stored as the string "0"/"1" in every point table, and the
/// device's constants are the opposite of what the numbers suggest:
/// **`BAC_AUTO = 0`, `BAC_MANUAL = 1`** (`T3000\global_define.h:380-381`), which
/// is what `BacnetVariable.cpp:294-300` prints as "Auto" / "Manual". A point the
/// program maintains is therefore `0`; one left in Manual (`1`) never updates.
pub(crate) fn parse_auto_manual_mode(value: &str) -> Option<&'static str> {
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
pub(crate) async fn scalar_i64(conn: &sea_orm::DatabaseConnection, sql: String) -> Option<i64> {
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
pub(crate) async fn scalar_text(conn: &sea_orm::DatabaseConnection, sql: String) -> Option<String> {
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
pub(crate) async fn modbus_profile_for(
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
pub(crate) async fn modbus_registers_for(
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
        // Legacy alias kept for clients that used the tool name as a method —
        // the current id or the old `t3000_*` spelling.
        m if m == "t3_ping" || m == "t3000_ping" => handle_ping(req),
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

pub(crate) fn handle_initialize(req: &JsonRpcRequest) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: req.id.clone(),
        result: Some(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "serverInfo": {
                "name": server_name(),
                "version": SERVER_VERSION
            },
            "capabilities": {
                "tools": {
                    "listChanged": true
                }
            },
            "instructions": wire::rewrite_tool_refs(&initialize_instructions())
        })),
        error: None,
    }
}

/// Shown to the client after `initialize` — models pick tools more reliably when
/// they know where to start and which calls need confirmation. The leading
/// product name is the running build's (`AppOutputName`), not the shipped one.
pub(crate) fn initialize_instructions() -> String {
    format!(
        "{} building automation server. Start with t3_device_list to discover devices, then t3_device_get_points or t3_point_read with a serial_number. Writes (t3_point_write, t3_settings_write, t3_device_control, deletes) require confirm: true. Haystack tagging lives under t3_haystack_*; fault detection under t3_fdd_*.",
        crate::app_config::app_name()
    )
}

/// MCP tool annotations (protocol 2025-03-26). Derived from the schema so it can
/// never drift: a tool that asks for `confirm` mutates state and is destructive.
pub(crate) fn tool_annotations(tool: &ToolDef) -> Value {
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
pub(crate) const MUTATING_TOOLS: &[&str] = &[
    "t3_rule_create",
    "t3_rule_toggle",
    "t3_task_create",
    "t3_task_update",
    "t3_task_delete",
    "t3_memory_save",
    "t3_memory_delete",
    "t3_alarm_acknowledge",
    "t3_set_chat_device",
    "t3_scan_network",
    "t3_scan_all",
    "t3_device_refresh",
    "t3_haystack_auto_tag",
];

/// Closest real tool names for a misspelled/unknown one — LLMs guess names often,
/// and suggesting the right ones avoids a pointless retry loop.
pub(crate) fn suggest_tool_names(query: &str, limit: usize) -> Vec<String> {
    // Strip whatever prefix the caller used (`t3_` or the legacy `t3000_`).
    let query = query
        .trim()
        .trim_start_matches(wire::TOOL_PREFIX)
        .trim_start_matches(wire::LEGACY_PREFIX)
        .to_ascii_lowercase();
    if query.is_empty() {
        return Vec::new();
    }

    let mut scored: Vec<(usize, &'static str)> = TOOLS
        .iter()
        .filter_map(|tool| {
            let name = tool.name.trim_start_matches(wire::TOOL_PREFIX).to_ascii_lowercase();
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
    scored
        .into_iter()
        .take(limit)
        .map(|(_, name)| name.to_string())
        .collect()
}

/// Small capped Levenshtein distance (only used for name suggestions).
pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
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

pub(crate) fn handle_ping(req: &JsonRpcRequest) -> JsonRpcResponse {
    // Protocol-level ping (different from the "ping" tool)
    JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: req.id.clone(),
        result: Some(json!({})),
        error: None,
    }
}

pub(crate) fn handle_tools_list(req: &JsonRpcRequest) -> JsonRpcResponse {
    // The advertised name is the tool id itself (`t3_point_read`).
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": wire::rewrite_tool_refs(&crate::app_config::brand_text(t.title)),
                "description": wire::rewrite_tool_refs(&crate::app_config::brand_text(t.description)),
                "inputSchema": wire::rewrite_value(&t.input_schema),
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

pub(crate) async fn handle_tools_call(req: &JsonRpcRequest, db: &sea_orm::DatabaseConnection) -> JsonRpcResponse {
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
    // A client calls the tool id (`t3_point_read`) or, if it was configured
    // against an older build, the legacy `t3000_point_read` — both map to the
    // id the dispatch table is keyed on.
    let canonical = wire::canonical_name(tool_name);
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);

    let result = execute_tool(&canonical, &arguments, db).await;

    match result {
        Ok(content) => JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: req.id.clone(),
            result: Some(json!({
                "content": [
                    {
                        "type": "text",
                        "text": wire::rewrite_tool_refs(&crate::app_config::brand_text(&content))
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
                        "text": wire::rewrite_tool_refs(&crate::app_config::brand_text(&e))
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
pub(crate) fn normalize_point_type(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_uppercase().as_str() {
        "INPUT" | "INPUTS" | "IN" => Some("INPUT"),
        "OUTPUT" | "OUTPUTS" | "OUT" => Some("OUTPUT"),
        "VARIABLE" | "VARIABLES" | "VAR" | "VARS" => Some("VARIABLE"),
        _ => None,
    }
}

pub(crate) async fn point_write_ffi(
    db: &sea_orm::DatabaseConnection,
    serial: i32,
    point_type: &str,
    point_index: i32,
    target_field: &str,
    new_value_str: &str,
) -> Result<String, String> {
    use crate::t3_device::ffi_api_service::T3000FfiApiService;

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
                    "Range code {} is not a valid {} {} code. Use t3_point_read to see the current range/units, or pick a code from the {} table.",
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

pub(crate) async fn run_device_diagnostics(db: &sea_orm::DatabaseConnection, serial: i32) -> Result<Value, String> {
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

pub(crate) struct NavPage {
    pub(crate) title: &'static str,
    pub(crate) path: &'static str,
    pub(crate) shortcut: &'static str,
    pub(crate) requires_device: bool,
    pub(crate) section: &'static str,
    pub(crate) description: &'static str,
    pub(crate) features: &'static [&'static str],
    pub(crate) related_tools: &'static [&'static str],
}

pub(crate) fn get_nav_pages() -> Vec<NavPage> {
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
pub(crate) fn action17_rows(response: &str) -> Vec<Value> {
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
pub(crate) fn json_scalar_text(value: Option<&Value>) -> Option<String> {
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
pub(crate) fn ffi_response_error(response: &str) -> Option<String> {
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
pub(crate) fn action17_warmup(response: &str) -> bool {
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
pub(crate) async fn trendlog_point_identity(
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
pub(crate) async fn call_action17(
    panel_id: i32,
    serial: i32,
    object_instance: i32,
    entry_type: i32,
) -> Result<String, String> {
    use crate::t3_device::ffi_api_service::T3000FfiApiService;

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

/// Compact device record shared by `t3_device_list` and `t3_device_get`
/// so both return an identical snake_case shape (`serial`, `name`, `is_online`).
pub(crate) fn device_summary(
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
pub(crate) const VALUE_SCALE: f64 = 1000.0;

/// Stored `fValue` ("23900") -> engineering value (23.9), rounded to 2 decimals.
pub(crate) fn scaled_value(raw: Option<&str>) -> Option<f64> {
    raw.and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| (v / VALUE_SCALE * 100.0).round() / 100.0)
        // An unused point stores -1, which rounds to -0.0; report plain 0.0.
        .map(|v| if v == 0.0 { 0.0 } else { v })
}

