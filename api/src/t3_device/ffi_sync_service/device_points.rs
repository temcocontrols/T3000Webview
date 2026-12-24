use super::*;

impl T3000MainService {
    /// UPSERT device basic info (INSERT or UPDATE based on existence)
    pub(crate) async fn sync_device_basic_info(
        txn: &impl ConnectionTrait,
        device_info: &DeviceInfo,
    ) -> Result<(), AppError> {
        let serial_number = device_info.panel_serial_number;

        // Create sync logger for device info operations
        let mut sync_logger = ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::noop());

        // Validate SerialNumber - skip devices with SerialNumber=0 (invalid devices)
        if serial_number == 0 {
            sync_logger.warn(&format!("?? SKIPPING device with invalid SerialNumber=0 - Name: '{}', IP: '{}', Panel ID: {}",
                device_info.panel_name, device_info.panel_ipaddress, device_info.panel_id));
            sync_logger.warn("?? This indicates missing or invalid panel_serial_number in JSON response - check C++ HandleWebViewMsg implementation");
            return Ok(()); // Skip this device - don't insert/update
        }

        info!(
            "?? Checking if device {} exists in database...",
            serial_number
        );

        // Check if device exists
        let existing = devices::Entity::find()
            .filter(devices::Column::SerialNumber.eq(serial_number))
            .one(txn)
            .await
            .map_err(|e| {
                let error_msg =
                    format!("Database query failed for device {}: {}", serial_number, e);
                sync_logger.error(&format!(
                    "? Device existence check failed - Serial: {}, Error: {}",
                    serial_number, e
                ));
                AppError::DatabaseError(error_msg)
            })?;

        let device_model = devices::ActiveModel {
            serial_number: Set(serial_number),
            panel_id: Set(Some(device_info.panel_id)),
            building_name: Set(Some(device_info.panel_name.clone())),
            product_name: Set(Some(device_info.panel_name.clone())), // Use actual panel name from C++
            address: Set(Some(device_info.panel_ipaddress.clone())),
            status: Set(Some("Online".to_string())),
            description: Set(None), // Don't generate fake descriptions - keep what C++ provides

            // Extended network configuration fields from Device_Basic_Setting
            ip_address: Set(device_info.ip_address.clone()),
            port: Set(device_info.port),
            bacnet_mstp_mac_id: Set(device_info.bacnet_mstp_mac_id),
            modbus_address: Set(device_info.modbus_address.map(|v| v as u8)), // Convert i32 to u8
            pc_ip_address: Set(device_info.pc_ip_address.clone()),
            modbus_port: Set(device_info.modbus_port.map(|v| v as u16)), // Convert i32 to u16
            bacnet_ip_port: Set(device_info.bacnet_ip_port.map(|v| v as u16)), // Convert i32 to u16
            show_label_name: Set(device_info.show_label_name.clone()),
            connection_type: Set(device_info.connection_type.clone()),

            ..Default::default()
        };

        if existing.is_some() {
            info!(
                "?? Device {} exists - performing UPDATE with latest info",
                serial_number
            );

            // UPDATE existing device
            let _update_result = devices::Entity::update(device_model)
                .filter(devices::Column::SerialNumber.eq(serial_number))
                .exec(txn)
                .await
                .map_err(|e| {
                    let error_msg = format!("Device UPDATE failed for {}: {}", serial_number, e);
                    sync_logger.error(&format!(
                        "? Device UPDATE failed - Serial: {}, Error: {}",
                        serial_number, e
                    ));
                    AppError::DatabaseError(error_msg)
                })?;

            info!("? Device {} info UPDATED successfully", serial_number);
        } else {
            info!(
                "? Device {} not found - performing INSERT as new device",
                serial_number
            );

            // INSERT new device
            let _insert_result = devices::Entity::insert(device_model)
                .exec(txn)
                .await
                .map_err(|e| {
                    let error_msg = format!("Device INSERT failed for {}: {}", serial_number, e);
                    sync_logger.error(&format!(
                        "? Device INSERT failed - Serial: {}, Error: {}",
                        serial_number, e
                    ));
                    AppError::DatabaseError(error_msg)
                })?;

            info!("? Device {} info INSERTED successfully", serial_number);
        }

        Ok(())
    }

    /// Format timestamp to "YYYY-MM-DD HH:MM:SS" format for LoggingTime_Fmt - using Local time
    #[allow(dead_code)]
    pub(crate) fn format_logging_time() -> String {
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
    }

    /// Convert Unix timestamp to formatted local time string for LoggingTime_Fmt
    /// Takes a Unix timestamp string and converts it to "YYYY-MM-DD HH:MM:SS" format in local timezone
    pub(crate) fn format_unix_timestamp_to_local(unix_timestamp_str: &str) -> String {
        // Parse the Unix timestamp (handle both string and numeric formats)
        if let Ok(unix_timestamp) = unix_timestamp_str.parse::<i64>() {
            // Convert Unix timestamp to DateTime
            if let Some(datetime) = chrono::DateTime::from_timestamp(unix_timestamp, 0) {
                // Get local timezone offset (this will use system timezone)
                let local_datetime = datetime.with_timezone(&chrono::Local);
                return local_datetime.format("%Y-%m-%d %H:%M:%S").to_string();
            }
        }

        // Fallback to current Local time if parsing fails
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
    }

    /// Derive units from range value for T3000 points
    /// Updated to match T3000 frontend variable range mappings from T3Data.ts
    pub(crate) fn derive_units_from_range(range: i32) -> String {
        match range {
            0 => "Unused".to_string(),
            1 => "Deg.C".to_string(),        // Temperature Celsius
            2 => "Deg.F".to_string(),        // Temperature Fahrenheit
            3 => "Feet per Min".to_string(), // Feet per minute (FPM)
            4 => "Pascals".to_string(),      // Pascals (corrected from %)
            5 => "KPascals".to_string(),     // Kilopascals
            6 => "lbs/sqr.inch".to_string(), // PSI
            7 => "inches of WC".to_string(), // Inches water column
            8 => "Watts".to_string(),        // Watts
            9 => "KWatts".to_string(),       // Kilowatts
            10 => "KWH".to_string(),         // Kilowatt hours
            11 => "Volts".to_string(),       // Volts
            12 => "KV".to_string(),          // Kilovolts
            13 => "Amps".to_string(),        // Amperes
            14 => "ma".to_string(),          // Milliamperes
            15 => "CFM".to_string(),         // Cubic feet per minute
            16 => "Seconds".to_string(),     // Seconds
            17 => "Minutes".to_string(),     // Minutes
            18 => "Hours".to_string(),       // Hours
            19 => "Days".to_string(),        // Days
            20 => "Time".to_string(),        // Time
            21 => "Ohms".to_string(),        // Ohms
            22 => "%".to_string(),           // Percent
            23 => "%RH".to_string(),         // Relative humidity percent
            24 => "p/min".to_string(),       // Pulses per minute (corrected from gal/min)
            25 => "Counts".to_string(),      // Counts
            26 => "%Open".to_string(),       // Percent open
            27 => "Kg".to_string(),          // Kilograms
            28 => "L/Hour".to_string(),      // Liters per hour
            29 => "GPH".to_string(),         // Gallons per hour
            30 => "GAL".to_string(),         // Gallons
            31 => "CF".to_string(),          // Cubic feet
            32 => "BTU".to_string(),         // BTU
            33 => "CMH".to_string(),         // Cubic meters per hour
            _ => "Unknown".to_string(),      // Unknown range
        }
    }

    /// INSERT trend log entries (ALWAYS INSERT for historical data)
    pub(crate) async fn insert_trend_logs(
        txn: &impl ConnectionTrait,
        serial_number: i32,
        device_data: &DeviceWithPoints,
        _sync_metadata_id: i32,
    ) -> Result<(), AppError> {
        // Create sync logger for trend log operations
        let mut sync_logger = ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::noop());

        // Insert trend logs for all input points
        if !device_data.input_points.is_empty() {
            info!(
                "?? Inserting {} INPUT point trend logs...",
                device_data.input_points.len()
            );
        }

        for point in &device_data.input_points {
            let units = Self::derive_units_from_range(point.range);

            // ?? VALIDATION: Skip points with zero value but invalid status (fallback zeros)
            if point.value == 0.0 && point.status == 0 {
                sync_logger.warn(&format!(
                    "?? SKIPPING INPUT fallback zero - Serial: {}, Index: {}, Status: {}",
                    serial_number, point.index, point.status
                ));
                continue; // Skip this point - don't write fallback zero to DB
            }

            // Step 1: Get or create parent record (with caching)
            let parent_key = ParentKey {
                serial_number,
                panel_id: device_data.device_info.panel_id,
                point_id: point
                    .id
                    .clone()
                    .unwrap_or_else(|| format!("IN{}", point.index)),
                point_index: point.index as i32,
                point_type: "INPUT".to_string(),
            };

            let parent_id = match get_trendlog_cache()
                .get_or_create_parent(
                    txn,
                    parent_key,
                    point.digital_analog.map(|da| da.to_string()),
                    Some(point.range.to_string()),
                    Some(units.clone()),
                )
                .await
            {
                Ok(id) => id,
                Err(e) => {
                    sync_logger.error(&format!(
                        "? Failed to get/create INPUT parent - Serial: {}, Index: {}, Error: {}",
                        serial_number, point.index, e
                    ));
                    return Err(AppError::DatabaseError(format!(
                        "Failed to get/create INPUT parent: {}",
                        e
                    )));
                }
            };

            // Step 2: Insert detail record only
            let logging_time_fmt =
                Self::format_unix_timestamp_to_local(&device_data.device_info.input_logging_time);

            let trend_detail = trendlog_data_detail::ActiveModel {
                parent_id: Set(parent_id),
                value: Set(point.value.to_string()),
                logging_time_fmt: Set(logging_time_fmt.clone()),
                ..Default::default()
            };

            if let Err(e) = trendlog_data_detail::Entity::insert(trend_detail)
                .exec(txn)
                .await
            {
                sync_logger.error(&format!(
                    "? INPUT trend detail insert failed - Serial: {}, Index: {}, Error: {}",
                    serial_number, point.index, e
                ));
                return Err(AppError::DatabaseError(format!(
                    "Failed to insert INPUT trend detail: {}",
                    e
                )));
            }
        }

        // Insert trend logs for all output points
        if !device_data.output_points.is_empty() {
            info!(
                "?? Inserting {} OUTPUT point trend logs...",
                device_data.output_points.len()
            );
        }

        for point in &device_data.output_points {
            let units = Self::derive_units_from_range(point.range);

            // ?? VALIDATION: Skip points with zero value but invalid status (fallback zeros)
            if point.value == 0.0 && point.status == 0 {
                sync_logger.warn(&format!(
                    "?? SKIPPING OUTPUT fallback zero - Serial: {}, Index: {}, Status: {}",
                    serial_number, point.index, point.status
                ));
                continue; // Skip this point - don't write fallback zero to DB
            }

            // Step 1: Get or create parent record (with caching)
            let parent_key = ParentKey {
                serial_number,
                panel_id: device_data.device_info.panel_id,
                point_id: point
                    .id
                    .clone()
                    .unwrap_or_else(|| format!("OUT{}", point.index)),
                point_index: point.index as i32,
                point_type: "OUTPUT".to_string(),
            };

            let parent_id = match get_trendlog_cache()
                .get_or_create_parent(
                    txn,
                    parent_key,
                    point.digital_analog.map(|da| da.to_string()),
                    Some(point.range.to_string()),
                    Some(units.clone()),
                )
                .await
            {
                Ok(id) => id,
                Err(e) => {
                    sync_logger.error(&format!(
                        "? Failed to get/create OUTPUT parent - Serial: {}, Index: {}, Error: {}",
                        serial_number, point.index, e
                    ));
                    return Err(AppError::DatabaseError(format!(
                        "Failed to get/create OUTPUT parent: {}",
                        e
                    )));
                }
            };

            // Step 2: Insert detail record only
            let logging_time_fmt =
                Self::format_unix_timestamp_to_local(&device_data.device_info.output_logging_time);

            let trend_detail = trendlog_data_detail::ActiveModel {
                parent_id: Set(parent_id),
                value: Set(point.value.to_string()),
                logging_time_fmt: Set(logging_time_fmt.clone()),
                ..Default::default()
            };

            if let Err(e) = trendlog_data_detail::Entity::insert(trend_detail)
                .exec(txn)
                .await
            {
                sync_logger.error(&format!(
                    "? OUTPUT trend detail insert failed - Serial: {}, Index: {}, Error: {}",
                    serial_number, point.index, e
                ));
                return Err(AppError::DatabaseError(format!(
                    "Failed to insert OUTPUT trend detail: {}",
                    e
                )));
            }
        }

        // Insert trend logs for all variable points
        if !device_data.variable_points.is_empty() {
            info!(
                "?? Inserting {} VARIABLE point trend logs...",
                device_data.variable_points.len()
            );
        }

        for point in &device_data.variable_points {
            let units = Self::derive_units_from_range(point.range);

            // ?? VALIDATION: Skip points with zero value but invalid status (fallback zeros)
            if point.value == 0.0 && point.status == 0 {
                sync_logger.warn(&format!(
                    "?? SKIPPING VARIABLE fallback zero - Serial: {}, Index: {}, Status: {}",
                    serial_number, point.index, point.status
                ));
                continue; // Skip this point - don't write fallback zero to DB
            }

            // Step 1: Get or create parent record (with caching)
            let parent_key = ParentKey {
                serial_number,
                panel_id: device_data.device_info.panel_id,
                point_id: point
                    .id
                    .clone()
                    .unwrap_or_else(|| format!("VAR{}", point.index)),
                point_index: point.index as i32,
                point_type: "VARIABLE".to_string(),
            };

            let parent_id = match get_trendlog_cache()
                .get_or_create_parent(
                    txn,
                    parent_key,
                    point.digital_analog.map(|da| da.to_string()),
                    Some(point.range.to_string()),
                    Some(units.clone()),
                )
                .await
            {
                Ok(id) => id,
                Err(e) => {
                    sync_logger.error(&format!("? Failed to get/create VARIABLE parent - Serial: {}, Index: {}, Error: {}",
                        serial_number, point.index, e));
                    return Err(AppError::DatabaseError(format!(
                        "Failed to get/create VARIABLE parent: {}",
                        e
                    )));
                }
            };

            // Step 2: Insert detail record only
            let logging_time_fmt = Self::format_unix_timestamp_to_local(
                &device_data.device_info.variable_logging_time,
            );

            let trend_detail = trendlog_data_detail::ActiveModel {
                parent_id: Set(parent_id),
                value: Set(point.value.to_string()),
                logging_time_fmt: Set(logging_time_fmt.clone()),
                ..Default::default()
            };

            if let Err(e) = trendlog_data_detail::Entity::insert(trend_detail)
                .exec(txn)
                .await
            {
                sync_logger.error(&format!(
                    "? VARIABLE trend detail insert failed - Serial: {}, Index: {}, Error: {}",
                    serial_number, point.index, e
                ));
                return Err(AppError::DatabaseError(format!(
                    "Failed to insert VARIABLE trend detail: {}",
                    e
                )));
            }
        }

        let total_inserted = device_data.input_points.len()
            + device_data.output_points.len()
            + device_data.variable_points.len();
        info!(
            "? Inserted {} total trend log entries for device {}",
            total_inserted, serial_number
        );
        Ok(())
    }

    /// Call T3000 C++ HandleWebViewMsg via FFI for GET_WEBVIEW_LIST (Action 17).
    /// Reads directly from device hardware → no FFI cache.
    /// Parameters match the action 17 JSON payload:
    ///   entry_type: 0=BAC_OUT/OUTPUT, 1=BAC_IN/INPUT, 2=BAC_VAR/VARIABLE
    ///   index_start / index_end: 0..63 for all 64 points of a type
    pub(crate) async fn get_webview_list_via_direct_ffi(
        config: &T3000MainConfig,
        panel_id: i32,
        serial_number: i32,
        object_instance: i32,
        entry_type: i32,
        index_start: i32,
        index_end: i32,
    ) -> Result<String, AppError> {
        info!("?? Starting DIRECT FFI call GET_WEBVIEW_LIST (Action 17) - Panel: {}, SN: {}, OI: {}, entryType: {}", panel_id, serial_number, object_instance, entry_type);

        for attempt in 1..=(config.retry_attempts + 1) {
            let panel_id_clone = panel_id;
            let serial_number_clone = serial_number;
            let object_instance_clone = object_instance;
            let entry_type_clone = entry_type;
            let index_start_clone = index_start;
            let index_end_clone = index_end;

            let spawn_result = tokio::time::timeout(
                Duration::from_secs(config.timeout_seconds),
                tokio::task::spawn_blocking(move || {
                    let input_json = serde_json::json!({
                        "action": WebViewMessageType::GET_WEBVIEW_LIST as i32,  // 17
                        "panelId": panel_id_clone,
                        "serialNumber": serial_number_clone,
                        "objectinstance": object_instance_clone,
                        "entryType": entry_type_clone,
                        "entryIndexStart": index_start_clone,
                        "entryIndexEnd": index_end_clone
                    });
                    let input_str = input_json.to_string();

                    info!("?? Sending JSON to C++ (action 17): {}", input_str);

                    // 2MB buffer is sufficient for 64 points of one type
                    const BUFFER_SIZE: usize = 2097152;
                    let mut buffer: Vec<u8> = vec![0; BUFFER_SIZE];

                    let input_bytes = input_str.as_bytes();
                    if input_bytes.len() < BUFFER_SIZE {
                        buffer[..input_bytes.len()].copy_from_slice(input_bytes);
                        buffer[input_bytes.len()] = 0;
                    } else {
                        return Err("Input JSON too large for buffer".to_string());
                    }

                    let result = match call_handle_webview_msg(WebViewMessageType::GET_WEBVIEW_LIST as i32, &mut buffer) {
                        Ok(code) => code,
                        Err(err) => {
                            error!("? Failed to call BacnetWebView_HandleWebViewMsg (action 17): {}", err);
                            return Err(format!("Failed to call BacnetWebView_HandleWebViewMsg: {}", err));
                        }
                    };

                    // Mirror HTTP endpoint semantics: codes >= 0 are success (0 = ok, 1 = partial/offline),
                    // only negative codes are hard errors. Treating code 1 as an error caused entire
                    // devices to be skipped during sync cycles, producing data gaps.
                    if result == -2 {
                        return Err("MFC application not initialized".to_string());
                    } else if result < 0 {
                        let null_pos = buffer.iter().position(|&x| x == 0).unwrap_or(buffer.len());
                        let error_response = String::from_utf8_lossy(&buffer[..null_pos]).to_string();
                        return Err(format!("BacnetWebView HandleWebViewMsg (action 17) returned error code: {} - Response: {}", result, error_response));
                    } else if result > 0 {
                        // Non-zero but non-negative: log as informational (e.g. device offline, partial data)
                        info!("??  GET_WEBVIEW_LIST action 17 returned code {} (non-fatal, treating as success)", result);
                    }

                    let null_pos = buffer.iter().position(|&x| x == 0).unwrap_or(buffer.len());
                    let result_str = String::from_utf8_lossy(&buffer[..null_pos]).to_string();

                    if result_str.is_empty() || result_str == "{}" {
                        if result > 0 {
                            // Code > 0 with no data = device offline / no points for this entry type.
                            // Return an empty JSON array so the caller saves zero points (not an error).
                            info!("??  GET_WEBVIEW_LIST action 17 code {} — empty buffer, returning empty list", result);
                            return Ok("[]".to_string());
                        }
                        return Err("HandleWebViewMsg (action 17) returned empty response".to_string());
                    }
                    if result_str.contains("\"error\"") {
                        return Err(format!("HandleWebViewMsg (action 17) returned error: {}", result_str));
                    }

                    info!("?? SUCCESS: GET_WEBVIEW_LIST action 17 returned data. Preview: {}",
                          if result_str.len() > 200 { &result_str[..200] } else { &result_str });

                    Ok(result_str)
                }),
            ).await;

            match spawn_result {
                Ok(join_result) => {
                    match join_result {
                        Ok(ffi_result) => {
                            match ffi_result {
                                Ok(data) => {
                                    return Ok(data);
                                }
                                Err(ffi_error) => {
                                    if ffi_error.contains("MFC application not initialized") && attempt < config.retry_attempts + 1 {
                                        warn!("?? MFC not ready on attempt {}, waiting before retry...", attempt);
                                        let delay_seconds = attempt as u64 * 2;
                                        tokio::time::sleep(Duration::from_secs(delay_seconds)).await;
                                        break;
                                    }
                                    error!("? GET_WEBVIEW_LIST action 17 FFI call failed: {}", ffi_error);
                                    return Err(AppError::FfiError(format!("GET_WEBVIEW_LIST action 17 FFI call failed: {}", ffi_error)));
                                }
                            }
                        }
                        Err(join_error) => {
                            error!("? GET_WEBVIEW_LIST action 17 task failed: {}", join_error);
                            return Err(AppError::FfiError(format!("GET_WEBVIEW_LIST action 17 task failed: {}", join_error)));
                        }
                    }
                }
                Err(timeout_error) => {
                    error!("? GET_WEBVIEW_LIST action 17 timed out: {}", timeout_error);
                    if attempt < config.retry_attempts + 1 {
                        break;
                    }
                    return Err(AppError::FfiError(format!("GET_WEBVIEW_LIST action 17 timed out: {}", timeout_error)));
                }
            }
        }

        Err(AppError::FfiError("GET_WEBVIEW_LIST action 17: All FFI attempts failed".to_string()))
    }

    /// Parse a GET_WEBVIEW_LIST (Action 17) JSON response into a Vec<PointData>.
    /// Response format: { "data": { "device_data": [ { pid, type, index, ... } ] } }
    pub(crate) fn parse_webview_list_response(json_data: &str) -> Result<Vec<PointData>, AppError> {
        let json_value: JsonValue = serde_json::from_str(json_data)
            .map_err(|e| AppError::ParseError(format!("Failed to parse GET_WEBVIEW_LIST JSON: {}", e)))?;

        let device_data = &json_value["data"]["device_data"];
        if device_data.is_null() || !device_data.is_array() {
            // Empty or unexpected shape → return empty (not an error; device may have no points of this type)
            return Ok(Vec::new());
        }

        let arr = device_data.as_array().unwrap();
        let mut points: Vec<PointData> = Vec::with_capacity(arr.len());
        for point_json in arr {
            match Self::parse_point_data(point_json) {
                Ok(pt) => points.push(pt),
                Err(e) => {
                    warn!("?? parse_webview_list_response: skipping point due to parse error: {}", e);
                }
            }
        }
        Ok(points)
    }

}
