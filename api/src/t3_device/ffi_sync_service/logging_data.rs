use super::*;

impl T3000MainService {
    /// Call T3000 C++ HandleWebViewMsg function directly via FFI for LOGGING_DATA
    /// Includes retry logic to wait for MFC application initialization
    pub(crate) async fn get_logging_data_via_direct_ffi(
        config: &T3000MainConfig,
        panel_id: i32,
        serial_number: i32,
    ) -> Result<String, AppError> {
        info!("?? Starting DIRECT FFI call to HandleWebViewMsg with LOGGING_DATA action - Panel: {}, Serial: {}", panel_id, serial_number);
        info!(
            "?? FFI Config - Timeout: {}s, Retry: {}",
            config.timeout_seconds, config.retry_attempts
        );

        // Try multiple times with increasing delays to wait for MFC initialization
        for attempt in 1..=(config.retry_attempts + 1) {
            info!("?? FFI attempt {}/{}", attempt, config.retry_attempts + 1);

            let panel_id_clone = panel_id;
            let serial_number_clone = serial_number;

            // Run FFI call in a blocking task with timeout
            let spawn_result = tokio::time::timeout(
                Duration::from_secs(config.timeout_seconds),
                tokio::task::spawn_blocking(move || {
                    info!("?? Calling HandleWebViewMsg(15) via direct FFI for Panel: {}, Serial: {}...", panel_id_clone, serial_number_clone);

                    // Prepare input JSON with panel_id and serial_number
                    let input_json = serde_json::json!({
                        "action": WebViewMessageType::LOGGING_DATA as i32,  // Use numeric enum value (15)
                        "panelId": panel_id_clone,
                        "serialNumber": serial_number_clone
                    });
                    let input_str = input_json.to_string();

                    // Log FFI call start WITH ACTUAL JSON BEING SENT
                    info!("?? About to call HandleWebViewMsg with LOGGING_DATA action - Panel: {}, Serial: {}", panel_id_clone, serial_number_clone);
                    info!("?? Sending JSON to C++: {}", input_str);

                    // Prepare buffer for response. This DLL is built for i686 (32-bit),
                    // so a 100MB allocation inside the ~2GB address space intermittently
                    // fails and aborts T3000.exe via std::alloc::rust_oom. Actual
                    // LOGGING_DATA responses are a few MB at most; the C++ bridge
                    // returns -1 ("buffer too small") if a response ever exceeds this.
                    // Allocate fallibly so a tight-memory failure returns an error
                    // instead of killing the whole process.
                    const BUFFER_SIZE: usize = 16 * 1024 * 1024; // 16MB
                    let mut buffer: Vec<u8> = Vec::new();
                    if buffer.try_reserve_exact(BUFFER_SIZE).is_err() {
                        error!("Out of memory allocating FFI response buffer ({} bytes)", BUFFER_SIZE);
                        return Err("Out of memory allocating FFI response buffer".to_string());
                    }
                    buffer.resize(BUFFER_SIZE, 0);

                    // Write input JSON to buffer
                    let input_bytes = input_str.as_bytes();
                    if input_bytes.len() < BUFFER_SIZE {
                        buffer[..input_bytes.len()].copy_from_slice(input_bytes);
                        buffer[input_bytes.len()] = 0; // Null terminator
                    } else {
                        error!("? Input JSON too large for buffer");
                        return Err("Input JSON too large".to_string());
                    }

                    // Call the T3000 HandleWebViewMsg function via runtime loading
                    // Action 15 = LOGGING_DATA case in BacnetWebView.cpp
                    let result = match call_handle_webview_msg(WebViewMessageType::LOGGING_DATA as i32, &mut buffer) {
                        Ok(code) => code,
                        Err(err) => {
                            error!("? Failed to call BacnetWebView_HandleWebViewMsg: {}", err);
                            if let Ok(mut sync_logger) = ServiceLogger::ffi() {
                                sync_logger.error(&format!("? Failed to call BacnetWebView_HandleWebViewMsg: {} - Function not found in T3000.exe", err));
                            }
                            return Err(format!("Failed to call BacnetWebView_HandleWebViewMsg: {}", err));
                        }
                    };

                    if result == -2 {
                        // MFC not ready - this is expected during startup
                        return Err("MFC application not initialized".to_string());
                    } else if result != 0 {
                        // Check if we got any error message in the buffer despite the error code
                        let null_pos = buffer.iter().position(|&x| x == 0).unwrap_or(buffer.len());
                        let error_response = String::from_utf8_lossy(&buffer[..null_pos]).to_string();

                        error!("? BacnetWebView_HandleWebViewMsg returned error code: {} with response: '{}'", result, error_response);
                        if let Ok(mut sync_logger) = ServiceLogger::ffi() {
                            sync_logger.error(&format!("? BacnetWebView HandleWebViewMsg returned error code {} - Response: '{}' - This may indicate C++ compilation issues or T3000.exe needs rebuild", result, error_response));
                        }
                        return Err(format!("BacnetWebView HandleWebViewMsg returned error code: {} - Response: {}", result, error_response));
                    }

                    // Find the null terminator to get the actual string length
                    let null_pos = buffer.iter().position(|&x| x == 0).unwrap_or(buffer.len());
                    let result_str = String::from_utf8_lossy(&buffer[..null_pos]).to_string();

                    if result_str.is_empty() || result_str == "{}" {
                        warn!("?? HandleWebViewMsg returned empty or minimal response - T3000 data might not be ready");
                        if let Ok(mut sync_logger) = ServiceLogger::ffi() {
                            sync_logger.warn("?? HandleWebViewMsg returned empty response - No device data available yet");
                        }
                        return Err("HandleWebViewMsg returned empty response - T3000 data not ready".to_string());
                    }

                    if result_str.contains("\"error\"") {
                        error!("? HandleWebViewMsg returned error response: {}", result_str);
                        return Err(format!("HandleWebViewMsg returned error: {}", result_str));
                    }

                    info!("?? SUCCESS: Received real device data from direct T3000 integration!");

                    info!("?? Direct Response Preview: {}",
                          if result_str.len() > 200 { &result_str[..200] } else { &result_str });

                    // Return the result string directly
                    Ok(result_str)
                }),
            ).await;

            // Handle the spawn result
            match spawn_result {
                Ok(join_result) => {
                    match join_result {
                        Ok(ffi_result) => {
                            match ffi_result {
                                Ok(data) => {
                                    info!(
                                        "? Direct FFI call completed successfully on attempt {}",
                                        attempt
                                    );
                                    return Ok(data);
                                }
                                Err(ffi_error) => {
                                    if ffi_error.contains("MFC application not initialized")
                                        && attempt < config.retry_attempts + 1
                                    {
                                        warn!("?? MFC not ready on attempt {}, waiting before retry...", attempt);
                                        if let Ok(mut warn_logger) = ServiceLogger::ffi() {
                                            warn_logger.warn(&format!("?? MFC not ready on attempt {}, will retry after delay", attempt));
                                        }

                                        // Progressive delay: 2s, 4s, 6s, etc.
                                        let delay_seconds = attempt as u64 * 2;
                                        tokio::time::sleep(Duration::from_secs(delay_seconds))
                                            .await;
                                        break; // Break to continue outer loop
                                    }

                                    error!("? Direct FFI call failed: {}", ffi_error);
                                    return Err(AppError::FfiError(format!(
                                        "Direct FFI call failed: {}",
                                        ffi_error
                                    )));
                                }
                            }
                        }
                        Err(join_error) => {
                            error!("? Direct FFI task failed: {}", join_error);
                            if let Ok(mut error_logger) = ServiceLogger::ffi() {
                                error_logger.error(&format!(
                                    "? Direct HandleWebViewMsg task failed: {}",
                                    join_error
                                ));
                            }
                            return Err(AppError::FfiError(format!(
                                "Direct FFI task failed: {}",
                                join_error
                            )));
                        }
                    }
                }
                Err(timeout_error) => {
                    error!("? Direct FFI call timed out: {}", timeout_error);
                    if let Ok(mut error_logger) = ServiceLogger::ffi() {
                        error_logger.error(&format!(
                            "? Direct HandleWebViewMsg call timed out: {}",
                            timeout_error
                        ));
                    }

                    if attempt < config.retry_attempts + 1 {
                        warn!("?? Timeout on attempt {}, retrying...", attempt);
                        break; // Break to continue outer loop
                    }

                    return Err(AppError::FfiError(format!(
                        "Direct FFI call timed out: {}",
                        timeout_error
                    )));
                }
            }
        }

        // If we get here, all attempts failed
        error!("? All FFI attempts failed - MFC application never became ready");
        Err(AppError::FfiError(
            "All FFI attempts failed - MFC application never became ready".to_string(),
        ))
    }

    /// Get lightweight device list via GET_PANELS_LIST (Action 4)
    /// Returns list of available panels without loading full point data
    /// This is much faster than LOGGING_DATA as it only queries panel metadata
    pub(crate) async fn get_panels_list_via_ffi() -> Result<Vec<PanelInfo>, AppError> {
        info!("?? Starting GET_PANELS_LIST FFI call (Action 4)");

        // Create sync logger for this operation
        let mut sync_logger =
            ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());

        const GET_PANELS_TIMEOUT_SECS: u64 = 45;
        const GET_PANELS_MAX_ATTEMPTS: u64 = 2;

        let mut last_error: Option<AppError> = None;

        for attempt in 1..=GET_PANELS_MAX_ATTEMPTS {
            let telemetry_db = establish_t3_device_connection().await.ok();
            if let Some(db) = telemetry_db {
                crate::logging::service::emit_app_log(
                    &db,
                    "info",
                    "POLL",
                    Some("ffi_sync"),
                    None,
                    &format!(
                        "GET_PANELS_LIST attempt {}/{} started",
                        attempt, GET_PANELS_MAX_ATTEMPTS
                    ),
                    Some("action=4"),
                )
                .await;
            }

            // Run FFI call in blocking task with timeout
            let spawn_result = tokio::time::timeout(
                Duration::from_secs(GET_PANELS_TIMEOUT_SECS),
                tokio::task::spawn_blocking(move || {
                    info!("?? Calling HandleWebViewMsg(GET_PANELS_LIST) for device list...");

                    // Prepare buffer for response - increased size for large device lists
                    const BUFFER_SIZE: usize = 1048576; // 1MB buffer for large device lists (was 10KB)
                    let mut buffer: Vec<u8> = vec![0; BUFFER_SIZE];

                    // Call HandleWebViewMsg with Action 4 (GET_PANELS_LIST)
                    let result = match call_handle_webview_msg(
                        WebViewMessageType::GET_PANELS_LIST as i32,
                        &mut buffer,
                    ) {
                        Ok(code) => code,
                        Err(err) => {
                            error!(
                                "? Failed to call HandleWebViewMsg(GET_PANELS_LIST): {}",
                                err
                            );
                            return Err(format!("Failed to call HandleWebViewMsg: {}", err));
                        }
                    };

                    if result == -2 {
                        return Err("MFC application not initialized".to_string());
                    } else if result != 0 {
                        let null_pos = buffer.iter().position(|&x| x == 0).unwrap_or(buffer.len());
                        let _error_response = String::from_utf8_lossy(&buffer[..null_pos]).to_string();
                        error!(
                            "? HandleWebViewMsg(GET_PANELS_LIST) returned error code: {}",
                            result
                        );
                        return Err(format!("HandleWebViewMsg returned error code: {}", result));
                    }

                    // Parse response
                    let null_pos = buffer.iter().position(|&x| x == 0).unwrap_or(buffer.len());
                    let result_str = String::from_utf8_lossy(&buffer[..null_pos]).to_string();

                    if result_str.is_empty() || result_str == "{}" {
                        warn!("?? GET_PANELS_LIST returned empty response");
                        return Err("GET_PANELS_LIST returned empty response".to_string());
                    }

                    info!("? GET_PANELS_LIST returned {} bytes", result_str.len());
                    Ok(result_str)
                }),
            )
            .await;

            let attempt_result: Result<Vec<PanelInfo>, AppError> = match spawn_result {
                Ok(join_result) => match join_result {
                    Ok(ffi_result) => match ffi_result {
                        Ok(json_data) => {
                            // Parse JSON response: {"action":"GET_PANELS_LIST_RES","data":[...]}
                            let json_value: JsonValue = serde_json::from_str(&json_data).map_err(|e| {
                                AppError::ParseError(format!(
                                    "Failed to parse GET_PANELS_LIST JSON: {}",
                                    e
                                ))
                            })?;

                            let panels: Vec<PanelInfo> = json_value
                                .get("data")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|panel_json| {
                                            let panel_name = clean_cpp_string(
                                                panel_json.get("panel_name")?.as_str()?,
                                                "(Unknown)",
                                            );
                                            Some(PanelInfo {
                                                panel_number: panel_json
                                                    .get("panel_number")?
                                                    .as_i64()?
                                                    as i32,
                                                serial_number: panel_json
                                                    .get("serial_number")?
                                                    .as_i64()?
                                                    as i32,
                                                panel_name,
                                                pid: panel_json
                                                    .get("pid")
                                                    .and_then(|v| v.as_i64())
                                                    .map(|v| v as i32),
                                                object_instance: panel_json
                                                    .get("object_instance")
                                                    .and_then(|v| v.as_i64())
                                                    .map(|v| v as i32),
                                                online_time: panel_json
                                                    .get("online_time")
                                                    .and_then(|v| v.as_i64()),
                                            })
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();

                            if panels.is_empty() {
                                sync_logger.warn("?? No panels returned from GET_PANELS_LIST");
                            }

                            Ok(panels)
                        }
                        Err(ffi_error) => {
                            error!("? GET_PANELS_LIST FFI call failed: {}", ffi_error);
                            sync_logger.error(&format!("? GET_PANELS_LIST failed: {}", ffi_error));
                            Err(AppError::FfiError(format!(
                                "GET_PANELS_LIST failed: {}",
                                ffi_error
                            )))
                        }
                    },
                    Err(join_error) => {
                        error!("? GET_PANELS_LIST task failed: {}", join_error);
                        sync_logger.error(&format!("? GET_PANELS_LIST task failed: {}", join_error));
                        Err(AppError::FfiError(format!(
                            "GET_PANELS_LIST task failed: {}",
                            join_error
                        )))
                    }
                },
                Err(timeout_error) => {
                    error!("? GET_PANELS_LIST timed out: {}", timeout_error);
                    sync_logger.error(&format!("? GET_PANELS_LIST timed out: {}", timeout_error));
                    Err(AppError::FfiError(format!(
                        "GET_PANELS_LIST timed out: {}",
                        timeout_error
                    )))
                }
            };

            match attempt_result {
                Ok(panels) => {
                    if attempt > 1 {
                        let telemetry_db = establish_t3_device_connection().await.ok();
                        if let Some(db) = telemetry_db {
                            crate::logging::service::emit_app_log(
                                &db,
                                "info",
                                "POLL",
                                Some("ffi_sync"),
                                None,
                                &format!(
                                    "GET_PANELS_LIST recovered on attempt {}/{}",
                                    attempt, GET_PANELS_MAX_ATTEMPTS
                                ),
                                Some("action=4 policy=retry_recovered"),
                            )
                            .await;
                        }
                    }
                    return Ok(panels);
                }
                Err(e) => {
                    last_error = Some(e);
                    if attempt < GET_PANELS_MAX_ATTEMPTS {
                        let backoff_secs = attempt * 2;
                        sync_logger.warn(&format!(
                            "?? GET_PANELS_LIST attempt {}/{} failed, retrying in {}s",
                            attempt, GET_PANELS_MAX_ATTEMPTS, backoff_secs
                        ));
                        let telemetry_db = establish_t3_device_connection().await.ok();
                        if let Some(db) = telemetry_db {
                            crate::logging::service::emit_app_log(
                                &db,
                                "warn",
                                "POLL",
                                Some("ffi_sync"),
                                None,
                                &format!(
                                    "GET_PANELS_LIST attempt {}/{} failed, retrying in {}s",
                                    attempt, GET_PANELS_MAX_ATTEMPTS, backoff_secs
                                ),
                                Some("action=4 policy=retry_pending"),
                            )
                            .await;
                        }
                        sleep(Duration::from_secs(backoff_secs)).await;
                        continue;
                    }
                }
            }
        }

        Err(last_error.unwrap_or_else(|| {
            AppError::FfiError("GET_PANELS_LIST failed with unknown error".to_string())
        }))
    }

    /// Call T3000 C++ LOGGING_DATA function via FFI
    #[allow(dead_code)]
    pub(crate) async fn get_logging_data_via_ffi_static(config: &T3000MainConfig) -> Result<String, AppError> {
        info!("?? Starting FFI call to T3000_GetLoggingData");
        info!(
            "?? FFI Config - Timeout: {}s, Retry: {}",
            config.timeout_seconds, config.retry_attempts
        );

        // Create sync logger for FFI operations
        let mut sync_logger = ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::noop());

        // Run FFI call in a blocking task with timeout
        let spawn_result = tokio::time::timeout(
            Duration::from_secs(config.timeout_seconds),
            tokio::task::spawn_blocking(move || {
                info!("?? Calling T3000_GetLoggingData() via FFI...");

                // OLD APPROACH - DISABLED - Now using direct HandleWebViewMsg
                warn!("?? Old T3000_GetLoggingData approach disabled - using HandleWebViewMsg instead");
                let err: Result<String, AppError> = Err(AppError::FfiError("Old FFI approach disabled - use HandleWebViewMsg".to_string()));
                err

                /*
                unsafe {
                    let data_ptr = T3000_GetLoggingData();

                    if data_ptr.is_null() {
                        error!("? T3000_GetLoggingData returned null pointer");
                        sync_logger.error("? T3000_GetLoggingData returned NULL - No data available or C++ function failed");
                        return Err(AppError::FfiError("T3000_GetLoggingData returned null pointer".to_string()));
                    }

                    info!("? T3000_GetLoggingData returned valid pointer");
                    sync_logger.info("? T3000_GetLoggingData returned valid pointer - Starting memory processing");

                    // Convert C string to Rust string
                    let c_str = CStr::from_ptr(data_ptr);
                    let result = c_str.to_string_lossy().to_string();

                    info!("?? Raw C++ Response Size: {} bytes", result.len());

                    // Enhanced diagnostic check for test data
                    if result.contains("Test Device") || result.contains("test") ||
                       result.contains("mock") || result.contains("sample") {
                        warn!("??  CRITICAL: C++ returned test/mock data instead of real device data!");
                        sync_logger.error(&format!("??  CRITICAL DIAGNOSTIC: T3000_GetLoggingData() returned test data. Response size: {} bytes. This suggests:",
                            result.len()));
                        sync_logger.error("   1. No real T3000 devices are connected/responding");
                        sync_logger.error("   2. C++ function is returning fallback test data");
                        sync_logger.error("   3. T3000 network communication may be failing");
                        sync_logger.error("   4. Check T3000 device connectivity and C++ implementation");
                    }

                    info!("?? Raw C++ Response Preview: {}",
                         if result.len() > 200 {
                             format!("{}...", &result[..200])
                         } else {
                             result.clone()
                         });

                    // Log complete raw C++ response to structured log for debugging
                    sync_logger.info(&format!("?? Raw C++ Response FULL DATA ({} bytes):\n{}",
                                 result.len(), result));

                    // Also log the complete response for debugging
                    debug!("?? COMPLETE C++ RESPONSE:");
                    debug!("{}", result);

                    // Free the C++ allocated string
                    T3000_FreeLoggingDataString(data_ptr);
                    info!("?? C++ memory freed successfully");

                    Ok(result)
                }
                */
            })
        ).await;

        match spawn_result {
            Ok(join_result) => {
                match join_result {
                    Ok(ffi_result) => {
                        match ffi_result {
                            Ok(data) => {
                                info!(
                                    "? FFI call completed successfully - {} bytes received",
                                    data.len()
                                );

                                Ok(data)
                            }
                            Err(e) => {
                                error!("? FFI call failed: {}", e);

                                // Log FFI error to structured log
                                sync_logger.error(&format!("? FFI call failed: {}", e));

                                Err(e)
                            }
                        }
                    }
                    Err(join_err) => {
                        let error_msg = format!("? FFI task join failed: {}", join_err);
                        error!("{}", error_msg);
                        Err(AppError::ServiceError(error_msg))
                    }
                }
            }
            Err(timeout_err) => {
                let error_msg = format!("? FFI call timed out: {}", timeout_err);
                error!("{}", error_msg);
                Err(AppError::ServiceError(error_msg))
            }
        }
    }

}
