use super::*;

impl T3000MainService {
    /// Parse the complete LOGGING_DATA response from T3000 C++
    pub fn parse_logging_response(json_data: &str) -> Result<LoggingDataResponse, AppError> {
        info!("?? Starting JSON parsing - {} bytes", json_data.len());

        // Create sync logger for JSON parsing operations
        let mut sync_logger = match ServiceLogger::ffi() {
            Ok(logger) => logger,
            Err(e) => {
                error!("Failed to create sync logger: {}", e);
                return Err(AppError::LoggerError(format!(
                    "Failed to create sync logger: {}",
                    e
                )));
            }
        };

        // Log full JSON response for diagnostic purposes
        info!("?? JSON Content Preview (FULL): {}", json_data);

        let json_value: JsonValue = serde_json::from_str(json_data).map_err(|e| {
            error!("? JSON parse error: {}", e);
            sync_logger.error(&format!("? JSON parse error: {}", e));
            AppError::ParseError(format!("Failed to parse LOGGING_DATA JSON: {}", e))
        })?;

        info!("? JSON parsed successfully");

        let action = json_value
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("UNKNOWN")
            .to_string();

        info!("? Action: {}", action);

        // NEW STRUCTURE: Parse the updated JSON structure with device_data nested arrays
        // Expected structure:
        // {
        //   "action": "LOGGING_DATA_RES",
        //   "data": [
        //     {
        //       "panel_id": 1,
        //       "panel_name": "Device1",
        //       "panel_serial_number": 12345,
        //       "panel_ipaddress": "192.168.1.100",
        //       "input_logging_time": 123456,
        //       "output_logging_time": 123457,
        //       "variable_logging_time": 123458,
        //       "device_data": [ array of all points for this device ]
        //     },
        //     { ... next device }
        //   ]
        // }

        let mut all_devices = Vec::new();

        if let Some(data_array) = json_value.get("data").and_then(|v| v.as_array()) {
            info!("?? Found {} devices in data array", data_array.len());

            for (device_index, device_json) in data_array.iter().enumerate() {
                // Extract device information from each device object
                let panel_serial_number = device_json
                    .get("panel_serial_number")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32;

                let mut device_info = DeviceInfo {
                    panel_id: device_json
                        .get("panel_id")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0) as i32,
                    panel_name: clean_cpp_string(
                        device_json
                            .get("panel_name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Unknown"),
                        "Unknown"
                    ),
                    panel_serial_number,
                    panel_ipaddress: device_json
                        .get("panel_ipaddress")
                        .and_then(|v| v.as_str())
                        .unwrap_or("0.0.0.0")
                        .to_string(),
                    input_logging_time: device_json
                        .get("input_logging_time")
                        .and_then(|v| v.as_i64())
                        .map(|t| t.to_string())
                        .unwrap_or("".to_string()),
                    output_logging_time: device_json
                        .get("output_logging_time")
                        .and_then(|v| v.as_i64())
                        .map(|t| t.to_string())
                        .unwrap_or("".to_string()),
                    variable_logging_time: device_json
                        .get("variable_logging_time")
                        .and_then(|v| v.as_i64())
                        .map(|t| t.to_string())
                        .unwrap_or("".to_string()),

                    // Initialize extended fields to None
                    ip_address: None,
                    port: None,
                    bacnet_mstp_mac_id: None,
                    modbus_address: None,
                    pc_ip_address: None,
                    modbus_port: None,
                    bacnet_ip_port: None,
                    show_label_name: None,
                    connection_type: None,
                };

                info!(
                    "?? Device {} - Panel ID: {}, Serial: {}, Name: '{}', IP: {}",
                    device_index + 1,
                    device_info.panel_id,
                    device_info.panel_serial_number,
                    device_info.panel_name,
                    device_info.panel_ipaddress
                );

                // Try to get extended device configuration using new FFI functions
                Self::populate_extended_device_info(&mut device_info);

                // Parse point data from the "device_data" array for this device
                let mut input_points = Vec::new();
                let mut output_points = Vec::new();
                let mut variable_points = Vec::new();

                if let Some(device_data_array) =
                    device_json.get("device_data").and_then(|v| v.as_array())
                {
                    info!(
                        "?? Device {} has {} data points",
                        device_index + 1,
                        device_data_array.len()
                    );

                    for (point_index, point_json) in device_data_array.iter().enumerate() {
                        if let Some(point_type) = point_json.get("type").and_then(|v| v.as_str()) {
                            let point_index_value = point_json
                                .get("index")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            debug!(
                                "?? Device {} Point {}: type={}, index={}",
                                device_index + 1,
                                point_index,
                                point_type,
                                point_index_value
                            );

                            match Self::parse_point_data(point_json) {
                                Ok(point_data) => match point_type {
                                    "INPUT" => {
                                        input_points.push(point_data);
                                        debug!(
                                            "? Added INPUT point {} for device {}",
                                            point_index_value,
                                            device_index + 1
                                        );
                                    }
                                    "OUTPUT" => {
                                        output_points.push(point_data);
                                        debug!(
                                            "? Added OUTPUT point {} for device {}",
                                            point_index_value,
                                            device_index + 1
                                        );
                                    }
                                    "VARIABLE" => {
                                        variable_points.push(point_data);
                                        debug!(
                                            "? Added VARIABLE point {} for device {}",
                                            point_index_value,
                                            device_index + 1
                                        );
                                    }
                                    _ => warn!("??  Unknown point type: {}", point_type),
                                },
                                Err(e) => {
                                    warn!(
                                        "??  Failed to parse point {} for device {}: {}",
                                        point_index,
                                        device_index + 1,
                                        e
                                    );
                                }
                            }
                        } else {
                            warn!(
                                "??  Point {} for device {} missing 'type' field",
                                point_index,
                                device_index + 1
                            );
                        }
                    }
                } else {
                    warn!("??  Device {} has no 'device_data' array", device_index + 1);
                }

                info!(
                    "?? Device {} Points Summary - INPUT: {}, OUTPUT: {}, VARIABLE: {}",
                    device_index + 1,
                    input_points.len(),
                    output_points.len(),
                    variable_points.len()
                );

                let device_with_points = DeviceWithPoints {
                    device_info,
                    input_points,
                    output_points,
                    variable_points,
                };

                all_devices.push(device_with_points);
            }
        } else {
            warn!("??  No 'data' array found in response - trying legacy single device format");

            sync_logger.warn("??  No 'data' array found - attempting legacy single device parsing");

            // Fallback to legacy single device format for backwards compatibility
            let mut device_info = DeviceInfo {
                panel_id: json_value
                    .get("panel_id")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32,
                panel_name: json_value
                    .get("panel_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .to_string(),
                panel_serial_number: json_value
                    .get("panel_serial_number")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32,
                panel_ipaddress: json_value
                    .get("panel_ipaddress")
                    .and_then(|v| v.as_str())
                    .unwrap_or("0.0.0.0")
                    .to_string(),
                input_logging_time: json_value
                    .get("input_logging_time")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                output_logging_time: json_value
                    .get("output_logging_time")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                variable_logging_time: json_value
                    .get("variable_logging_time")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),

                ip_address: None,
                port: None,
                bacnet_mstp_mac_id: None,
                modbus_address: None,
                pc_ip_address: None,
                modbus_port: None,
                bacnet_ip_port: None,
                show_label_name: None,
                connection_type: None,
            };

            Self::populate_extended_device_info(&mut device_info);

            let device_with_points = DeviceWithPoints {
                device_info,
                input_points: Vec::new(),
                output_points: Vec::new(),
                variable_points: Vec::new(),
            };

            all_devices.push(device_with_points);
        }

        info!(
            "? Logging response parsing completed successfully - {} devices processed",
            all_devices.len()
        );

        Ok(LoggingDataResponse {
            action,
            devices: all_devices,
            timestamp: chrono::Utc::now().to_rfc3339(),
        })
    }

    /// Helper: parse a JSON value as i64, handling both integer and string representations
    pub(crate) fn json_value_as_i64(val: &JsonValue) -> Option<i64> {
        val.as_i64()
            .or_else(|| val.as_u64().map(|v| v as i64))
            .or_else(|| val.as_f64().map(|v| v as i64))
            .or_else(|| val.as_str().and_then(|s| s.parse::<i64>().ok()))
    }

    /// Parse individual point data from C++ JSON structure
    pub(crate) fn parse_point_data(point_json: &JsonValue) -> Result<PointData, AppError> {
        // Parse calibration fields with robust type handling
        let cal_h_raw = point_json.get("calibration_h");
        let cal_l_raw = point_json.get("calibration_l");
        let cal_sign_raw = point_json.get("calibration_sign");
        let filter_raw = point_json.get("filter");
        let control_raw = point_json.get("control");

        let cal_h = cal_h_raw.and_then(Self::json_value_as_i64).unwrap_or(0);
        let cal_l = cal_l_raw.and_then(Self::json_value_as_i64).unwrap_or(0);
        let cal_sign = cal_sign_raw.and_then(Self::json_value_as_i64).unwrap_or(0);
        let filter_val = filter_raw.and_then(Self::json_value_as_i64);
        let control_val = control_raw.and_then(Self::json_value_as_i64);

        // Debug: log raw calibration JSON values for first point to help diagnose sync issues
        let point_type = point_json.get("type").and_then(|v| v.as_str()).unwrap_or("?");
        let point_idx = point_json.get("index").and_then(|v| v.as_u64()).unwrap_or(0);
        if point_idx == 0 {
            info!(
                "?? [{}] idx=0 raw JSON: cal_h={:?}, cal_l={:?}, cal_sign={:?}, filter={:?}, control={:?} → parsed: cal_h={}, cal_l={}, sign={}, filter={:?}, control={:?}",
                point_type, cal_h_raw, cal_l_raw, cal_sign_raw, filter_raw, control_raw,
                cal_h, cal_l, cal_sign, filter_val, control_val
            );
        }

        let point_data = PointData {
            index: point_json
                .get("index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            panel: point_json.get("pid").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            full_label: point_json
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            auto_manual: point_json
                .get("auto_manual")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32,
            value: point_json
                .get("value")
                .and_then(|v| v.as_f64())
                .ok_or_else(|| AppError::ValidationError(
                    "Point missing/invalid 'value' field - SKIPPING (fallback zero not written)".to_string()
                ))?,
            pid: point_json.get("pid").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            units: point_json
                .get("unit")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            range: point_json
                .get("range")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32,
            calibration: {
                // Legacy: compute combined display value from h+l bytes
                ((cal_h << 8) | cal_l) as f64 / 10.0
            },
            sign: cal_sign as i32,
            status: point_json
                .get("decom")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32,
            timestamp: chrono::Utc::now().to_rfc3339(),
            label: point_json
                .get("label")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),

            // INPUT specific fields
            decom: point_json
                .get("decom")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            sub_product: None,
            sub_id: None,
            sub_panel: None,
            network_number: None,
            description: point_json
                .get("description")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            digital_analog: point_json
                .get("digital_analog")
                .and_then(Self::json_value_as_i64)
                .map(|v| v as i32),
            filter: filter_val.map(|v| v as i32),
            control: control_val.map(|v| v as i32),
            command: point_json
                .get("command")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            id: point_json
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            calibration_l: cal_l_raw.and_then(Self::json_value_as_i64).map(|v| v as i32),
            calibration_h: cal_h_raw.and_then(Self::json_value_as_i64).map(|v| v as i32),

            // OUTPUT specific fields
            low_voltage: point_json.get("low_voltage").and_then(|v| v.as_f64()),
            high_voltage: point_json.get("high_voltage").and_then(|v| v.as_f64()),
            hw_switch_status: point_json
                .get("hw_switch_status")
                .and_then(Self::json_value_as_i64)
                .map(|v| v as i32),

            // VARIABLE specific fields
            unused: point_json
                .get("unused")
                .and_then(Self::json_value_as_i64)
                .map(|v| v as i32),
        };

        Ok(point_data)
    }

}
