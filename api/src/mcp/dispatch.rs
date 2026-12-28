//! MCP Request Dispatch — tool routing and execution.

use serde_json::{json, Value};
use sea_orm::ConnectionTrait;
use chrono::Utc;
use uuid::Uuid;
use tracing::{info, error};
use std::collections::HashMap;

use crate::mcp::tools::TOOLS;
use crate::mcp::storage::*;
use crate::mcp::range_tables;
use crate::mcp::server::{mcp_log, server_name, track_current_device, uptime_secs, SERVER_VERSION, PROTOCOL_VERSION};
use crate::haystack::auto_tagging_service as ats;
use crate::haystack::tags_service as ts;
use crate::t3_device::services::T3DeviceService;
use crate::t3_device::trendlog_data_service::{T3TrendlogDataService, TrendlogHistoryRequest, SpecificPoint};

// Helpers (request handling, nav tables, action-17 parsing, modbus lookups, 鈥?
// live in `dispatch/helpers.rs`; only the tool dispatch table stays here.
mod helpers;
pub use helpers::*;

pub async fn execute_tool(
    name: &str,
    args: &Value,
    db: &sea_orm::DatabaseConnection,
) -> Result<String, String> {
    // The dispatch table below is keyed on the `t3_*` tool ids. The legacy
    // `t3000_*` spelling a prompt or session written for an older build may
    // carry is mapped onto the same id.
    let canonical = crate::mcp::wire::canonical_name(name);
    let name: &str = canonical.as_str();

    // (routes.rs logs tool calls with args)
    mcp_log(&format!("-> {} {}", name, serde_json::to_string(args).unwrap_or_default()));

    // Track the device the user is working with for device_current
    track_current_device(args).await;

    let result = match name {
        "t3_haystack_list_tags" => {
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

        "t3_haystack_get_point_tags" => {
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

        "t3_haystack_search_points" => {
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

        "t3_haystack_auto_tag" => {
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

        "t3_haystack_preview_tags" => {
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

        "t3_haystack_list_rules" => {
            let rules = ats::list_rules(db)
                .await
                .map_err(|e| format!("Failed to list rules: {}", e))?;
            serde_json::to_string_pretty(&json!({
                "rules": rules,
                "total": rules.len()
            }))
            .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3_haystack_get_brick_class" => {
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

        "t3_ping" => {
            let deep = args.get("deep").and_then(|v| v.as_bool()).unwrap_or(false);
            let now = Utc::now().to_rfc3339();

            if !deep {
                Ok(json!({
                    "status": "ok",
                    "timestamp": now,
                    "server": server_name()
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
                    "server": server_name(),
                    "deep": true,
                    "database": if db_ok { "ok" } else { "unavailable" },
                    "device_count": device_count,
                    "uptime_secs": uptime_secs()
                }).to_string())
            }
        }

        "t3_get_version" => {
            Ok(json!({
                "name": server_name(),
                "version": SERVER_VERSION,
                "protocolVersion": PROTOCOL_VERSION,
                "toolCount": TOOLS.len()
            }).to_string())
        }

        "t3_describe_tool" => {
            let tool_name = args.get("tool_name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let canonical = crate::mcp::wire::canonical_name(&tool_name);

            if tool_name.is_empty() {
                Err(format!("tool_name is required (for example \"{}\"). Call tools/list to see every tool.", "t3_device_list"))
            } else {
                match TOOLS.iter().find(|t| t.name == canonical) {
                    Some(tool) => {
                        serde_json::to_string_pretty(&json!({
                            "name": tool.name,
                            "title": crate::app_config::brand_text(tool.title),
                            "description": crate::mcp::wire::rewrite_tool_refs(&crate::app_config::brand_text(tool.description)),
                            "inputSchema": crate::mcp::wire::rewrite_value(&tool.input_schema),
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

        "t3_scan_network" => {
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

        "t3_scan_all" => {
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

        "t3_device_list" => {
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

        "t3_device_get_points" => {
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

        "t3_point_get_metadata" => {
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

        "t3_metadata_search" => {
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
            // t3_point_read.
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

        "t3_point_search" => {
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
                        // so the hit can be passed straight to t3_point_read.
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
                // Same contract as t3_metadata_search: total = all matches
                // before the limit, returned = rows actually included.
                "results": results,
                "total": total,
                "returned": results.len()
            }))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        // ═══ v4: Operational ═══ 

        "t3_point_read" => {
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
                    "No {} {} stored for device {} (run t3_device_refresh to load it from the device)",
                    point_type, one_based_index, serial
                ))
            }
        }

        "t3_point_write" => {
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

        "t3_point_read_batch" => {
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
                                "error": format!("No {} {} stored for device {} (run t3_device_refresh to load it from the device)", pt, one_based_index, sn) }));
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

        "t3_point_write_batch" => {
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

        "t3_point_batch_metadata" => {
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
                                "error": format!("No {} {} stored for device {} (run t3_device_refresh to load it from the device)", pt_str, one_based_index, sn) }));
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

        "t3_haystack_validate" => {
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

        "t3_haystack_export" => {
            let serials: Vec<i32> = args
                .get("serial_numbers")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect())
                .unwrap_or_default();
            let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("haystack-json");

            if serials.is_empty() {
                return Err("serial_numbers is required — pass at least one device serial (see t3_device_list)".to_string());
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
                    "Unknown device serial(s): {}. Use t3_device_list to see the available serials.",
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
                    // The namespace is the running build's slug (`t22222:`), not the shipped one.
                    let ns = crate::app_config::app_slug();
                    let mut ttl = format!("@prefix {}: <urn:{}:> .\n", ns, ns);
                    ttl.push_str("@prefix brick: <https://brickschema.org/schema/Brick#> .\n");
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
                        ttl.push_str(&format!("{}:{} a brick:{} ;\n", ns, entity_id, bc));
                        ttl.push_str(&format!("    rdfs:label \"{}\" .\n\n", bc.replace('_', " ")));
                    }

                    Ok(json!({
                        "format": "brick-ttl",
                        "content": ttl,
                        "entity_count": brick_classes.len(),
                        "warning": if brick_classes.is_empty() && !rows.is_empty() {
                            Value::String("No Brick classes are assigned for these devices, so the TTL body is empty. Assign classes with t3_haystack_auto_tag or a category='brick' rule.".to_string())
                        } else {
                            Value::Null
                        },
                    }).to_string())
                }

                "brick-jsonld" => {
                    let ns = crate::app_config::app_slug();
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
                        let entity_id = format!("{}:{}", ns, bc.to_lowercase().replace('_', "-"));
                        graph.push(json!({
                            "@id": entity_id,
                            "@type": format!("brick:{}", bc),
                            "rdfs:label": bc.replace('_', " "),
                        }));
                    }

                    let mut context = serde_json::Map::new();
                    context.insert("brick".to_string(), json!("https://brickschema.org/schema/Brick#"));
                    context.insert("rdf".to_string(), json!("http://www.w3.org/1999/02/22-rdf-syntax-ns#"));
                    context.insert("rdfs".to_string(), json!("http://www.w3.org/2000/01/rdf-schema#"));
                    context.insert(ns.clone(), json!(format!("urn:{}:", ns)));

                    serde_json::to_string_pretty(&json!({
                        "format": "brick-jsonld",
                        "@context": Value::Object(context),
                        "@graph": graph,
                        "entity_count": brick_classes.len(),
                        "warning": if brick_classes.is_empty() && !rows.is_empty() {
                            Value::String("No Brick classes are assigned for these devices, so @graph is empty. Assign classes with t3_haystack_auto_tag or a category='brick' rule.".to_string())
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
                        // Emit the human text (as t3_point_read does) next to the raw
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

        "t3_rule_toggle" => {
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

        "t3_rule_create" => {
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
                    "Duplicate rule_name: a rule named '{}' already exists (id {}). Use t3_rule_toggle to change its state, or pick another name.",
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

        "t3_alarm_list" => {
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

        "t3_alarm_acknowledge" => {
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
                    "Alarm '{}' not found on device {}. Use t3_alarm_list to see the current alarms.",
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

        "t3_trendlog_query" => {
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
                    "No trendlog is logging {} {} on device {}. Use t3_trendlog_list to see the trendlogs, or t3_trendlog_query on a logged point.",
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

        "t3_trendlog_list" => {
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

        "t3_trendlog_export" => {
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

        "t3_device_refresh" => {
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

        "t3_schedule_list" => {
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

        "t3_settings_read" => {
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
                        "No settings have been synced for device {} yet. Refresh the device in T3000 (or use t3_device_refresh) to populate them.",
                        serial
                    )));
            }

            serde_json::to_string_pretty(&result)
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3_settings_write" => {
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
                    "Device with serial_number {} not found. Use t3_device_list to see the devices.",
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

        "t3_device_get" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let devices = T3DeviceService::get_all_devices_with_stats(db)
                .await
                .map_err(|e| format!("Failed to query device: {}", e))?;

            match devices.iter().find(|d| d.device.serial_number == serial) {
                Some(device) => {
                    // `device` mirrors a t3_device_list entry exactly; `raw`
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

        "t3_device_delete" => {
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

        "t3_device_control" => {
            use crate::t3_device::action17_refresh_helper::live_panel_for;
            use crate::t3_device::ffi_api_service::T3000FfiApiService;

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
                    "Device with serial_number {} not found. Use t3_device_list to see the devices.",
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

        "t3_program_list" => {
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

        "t3_program_read" => {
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
        "t3_modbus_register_list" => {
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
        "t3_device_compare" => {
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

        "t3_alarm_settings_read" => {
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

        "t3_users_list" => {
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

        "t3_graphics_list" => {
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

        "t3_doc_list" => {
            let sections: Vec<Value> = vec![
                ("Getting Started", &[("Overview", "standard/getting-started/overview"), ("Installation", "standard/getting-started/installation"), ("Configuration", "standard/getting-started/configuration")][..]),
                ("Devices", &[("Connecting Devices", "standard/devices/connecting-devices"), ("Device Configuration", "standard/devices/configuration"), ("Device Monitoring", "standard/devices/monitoring"), ("Device Troubleshooting", "standard/devices/troubleshooting")][..]),
                ("Data Points", &[("Inputs", "standard/data-points/inputs"), ("Outputs", "standard/data-points/outputs"), ("Variables", "standard/data-points/variables"), ("Programs", "standard/data-points/programs"), ("PID Loops", "standard/data-points/pid-loops")][..]),
                ("Screens", &[("Graphics", "standard/screens/graphics"), ("Schedules", "standard/screens/schedules"), ("Holidays", "standard/screens/holidays"), ("Trend Logs", "standard/screens/trendlogs"), ("Alarms", "standard/screens/alarms")][..]),
                ("Displays", &[("Tstat LCD: Overview", "standard/displays/tstat-lcd/index"), ("Tstat LCD: System Overview", "standard/displays/tstat-lcd/system-overview"), ("Tstat LCD: Screen Designer", "standard/displays/tstat-lcd/edit-mode"), ("Tstat LCD: Widget Types", "standard/displays/tstat-lcd/widget-types"), ("EEZ Studio: Overview", "standard/displays/eez-studio/01-overview"), ("EEZ Studio: Creating a Project", "standard/displays/eez-studio/02-creating-projects"), ("EEZ Studio: Designing Screens", "standard/displays/eez-studio/03-editing-screens"), ("EEZ Studio: Adding Logic", "standard/displays/eez-studio/04-eez-flow"), ("EEZ Studio: Preview & Deploy", "standard/displays/eez-studio/05-preview-and-deploy"), ("EEZ Studio: Reference & FAQ", "standard/displays/eez-studio/06-reference-and-faq")][..]),
                ("Shared Database", &[("Shared Database Overview", "standard/shared-database/overview"), ("SQL Server Setup", "standard/shared-database/sql-server-setup"), ("Center DB Configuration", "standard/shared-database/center-db-configuration")][..]),
                ("Guides", &[("Best Practices", "standard/guides/best-practices"), ("Performance Tuning", "standard/guides/performance-tuning"), ("FAQ", "standard/guides/faq"), ("Troubleshooting", "standard/guides/troubleshooting")][..]),
                ("Releases", &[("What's New (Beta)", "standard/releases/beta-web-ui-announcement"), ("Changelog 2026-10-11", "standard/releases/changelog/2026-10-11")][..]),
                ("Quick Start", &[("Overview", "developer/quick-start/overview"), ("Installation", "developer/quick-start/installation"), ("Configuration", "developer/quick-start/configuration")][..]),
                ("API Reference", &[("API Reference Overview", "developer/api-reference/overview"), ("Control & Automation API", "developer/api-reference/control-automation"), ("Data Points API", "developer/api-reference/data-points"), ("REST API", "developer/api-reference/rest-api"), ("Database Management API", "developer/api-reference/database-management"), ("WebSocket API", "developer/api-reference/websocket-api"), ("Device Management API", "developer/api-reference/device-management"), ("Developer Tools API", "developer/api-reference/developer-tools"), ("Events", "developer/api-reference/events"), ("Generic Tables API", "developer/api-reference/generic-tables"), ("Modbus Protocol", "developer/api-reference/modbus-protocol"), ("System & Utilities API", "developer/api-reference/system-utilities"), ("Trend Logging API", "developer/api-reference/trendlogs")][..]),
                ("Building Platform", &[("Building Platform Overview", "developer/building-platform/overview"), ("BACnet Commands", "developer/building-platform/bacnet-commands"), ("BACnet Protocol", "developer/building-platform/bacnet-protocol"), ("Data Structures", "developer/building-platform/data-structures"), ("Device Settings", "developer/building-platform/device-settings-structure"), ("Settings Field Mapping", "developer/building-platform/settings-field-mapping")][..]),
                ("Control Messages", &[("Control Messages Index", "developer/control-messages/message-index"), ("Message 5: GETPanelRangeInfo", "developer/control-messages/message-5-get-panel-range-info"), ("Message 8: OpenEntryEditWindow", "developer/control-messages/message-8-open-entry-edit-window"), ("Message 9: SAVEIMAGE", "developer/control-messages/message-9-save-image"), ("Message 10: SaveLibraryData", "developer/control-messages/message-10-save-library-data"), ("Message 11: DELETEIMAGE", "developer/control-messages/message-11-delete-image"), ("Message 12: GETSelectedDeviceInfo", "developer/control-messages/message-12-get-selected-device-info"), ("Message 13: BINDDEVICE", "developer/control-messages/message-13-bind-device"), ("Message 14: SaveNEWLibraryData", "developer/control-messages/message-14-save-new-library-data"), ("Message 15: LOGGINGDATA", "developer/control-messages/message-15-logging-data"), ("Message 17: GETWebviewList", "developer/control-messages/message-17"), ("Message 23: APPCONFIG", "developer/control-messages/message-23-app-config"), ("Message: GETENTRIES", "developer/control-messages/message-get-entries"), ("Message: GETInitialData", "developer/control-messages/message-get-initial-data"), ("Message: GETPanelData", "developer/control-messages/message-get-panel-data"), ("Message: GETPanelsList", "developer/control-messages/message-get-panels-list"), ("Message: SaveGraphicData", "developer/control-messages/message-save-graphic-data"), ("Message: UPDATEENTRY", "developer/control-messages/message-update-entry"), ("Message: UpdateWebviewList", "developer/control-messages/message-update-webview-list")][..]),
                ("Actions", &[("Action 17: GETWebviewList", "developer/actions/action-17-refresh"), ("Action 3 vs Action 16", "developer/actions/action-3-vs-16"), ("Action 3 Limitations", "developer/actions/action-3-limitations"), ("Point Update APIs", "developer/actions/point-update-apis"), ("Point Update Summary", "developer/actions/point-update-summary"), ("Action 16 Field Mapping", "developer/actions/action-16-field-mapping")][..]),
                ("Design Studio API", &[("Design Studio API Overview", "developer/design-studio-api/index"), ("Design Studio API Endpoints", "developer/design-studio-api/endpoints"), ("Screen JSON Format", "developer/design-studio-api/screen-json"), ("Screen JSON Schema", "developer/design-studio-api/json-schema")][..]),
                ("MCP", &[("Haystack & Semantic Layer", "developer/mcp/index"), ("MCP API Examples", "developer/mcp/api-examples"), ("Claude Desktop MCP Setup", "developer/mcp/claude-desktop"), ("VS Code Copilot MCP Setup", "developer/mcp/vscode-copilot")][..]),
                ("Devices", &[("Device Configuration", "developer/devices/configuration"), ("LAN Scanner", "developer/devices/lan-scanner"), ("FFI Device Tree", "developer/devices/ffi-device-tree")][..]),
                ("Architecture", &[("System Architecture", "developer/architecture/system-overview"), ("Device Panel Loading", "developer/architecture/device-loading"), ("Shared Database", "developer/architecture/shared-database"), ("Status Bar", "developer/architecture/status-bar")][..]),
                ("Design Hub", &[("Design Hub", "developer/design-hub/index")][..]),
                ("Guides", &[("Best Practices", "developer/guides/best-practices"), ("Performance Tuning", "developer/guides/performance-tuning"), ("FAQ", "developer/guides/faq"), ("Troubleshooting", "developer/guides/troubleshooting")][..]),
                ].into_iter().map(|(title, items)| {
                let items: Vec<Value> = items.iter().map(|(t, p)| json!({"title": t, "path": p})).collect();
                json!({"section": title, "items": items, "count": items.len()})
            }).collect();

            serde_json::to_string_pretty(&json!({"sections": sections, "total_sections": sections.len()}))
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3_doc_read" => {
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
            let page_url = crate::support::docs_index::github_url(&safe_path);

            // Try local filesystem first (dev mode)
            let docs_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("docs");
            let content = if let Some(local_path) = crate::support::docs_index::resolve_inside(&docs_dir, &md_filename) {
                std::fs::read_to_string(&local_path)
                    .map_err(|e| format!("Failed to read {}: {}", local_path.display(), e))?
            } else {
                // Fallback: GitHub raw
                let github_url = format!(
                    "https://raw.githubusercontent.com/temcocontrols/T3000Webview/main/docs/{}",
                    md_filename
                );
                let client = reqwest::Client::new();
                let resp = client.get(&github_url)
                    .header("User-Agent", format!("{}-MCP/1.0", crate::app_config::app_slug()))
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
            // Say the running build's name instead of the shipped "T3000" wording.
            let content = crate::app_config::brand_text(&content);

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

        "t3_pid_list" => {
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

        "t3_holiday_list" => {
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

        "t3_building_summary" => {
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

        "t3_task_create" => {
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

        "t3_task_list" => {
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

        "t3_task_update" => {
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

        "t3_task_delete" => {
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

        "t3_memory_save" => {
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

        "t3_memory_list" => {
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

        "t3_memory_delete" => {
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

        "t3_fdd_rules_list" => {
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

        "t3_fdd_analyze" => {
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

        "t3_fdd_rule_create" => {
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
                        "Duplicate rule_id: an FDD rule '{}' already exists. Use t3_fdd_rule_update to change it, or pick another id.",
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

        "t3_fdd_rule_update" => {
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

        "t3_fdd_rule_toggle" => {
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

        "t3_fdd_rule_export" => {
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

        "t3_fdd_rule_import" => {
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

        "t3_fdd_faults" => {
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

        "t3_device_diagnostics" => {
            let serial: i32 = args.get("serial_number")
                .and_then(|v| v.as_i64()).map(|n| n as i32)
                .ok_or_else(|| "serial_number required".to_string())?;

            let diag = run_device_diagnostics(db, serial).await?;
            serde_json::to_string_pretty(&diag)
                .map_err(|e| format!("Serialize error: {}", e))
        }

        "t3_device_diagnostics_batch" => {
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

        "t3_nav_list" => {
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

        "t3_nav_search" => {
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

        "t3_nav_redirect" => {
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

        "t3_page_info" => {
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

        "t3_device_current" => {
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

        "t3_set_chat_device" => {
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
                        "Device with serial_number {} not found. Use t3_device_list to see the devices.",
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

        "t3_report_self_check" => {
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

        "t3_report_docs_search" => {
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
                    "No documentation is available on disk (looked for a 'docs' folder with a 'standard' subfolder, starting at {}). Set T3000_DOCS_ROOT to point at the markdown source.",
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

        "t3_report_docs_page" => {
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
