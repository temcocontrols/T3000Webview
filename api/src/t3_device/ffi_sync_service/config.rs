use super::*;

impl T3000MainService {
    /// Sync trendlog configurations for all devices (ONE-TIME operation)
    /// This calls the NEW BacnetWebView_GetTrendlogList/Entry C++ export functions
    pub(crate) async fn sync_all_trendlog_configs() -> Result<(), AppError> {
        use crate::t3_device::trendlog_monitor_service::TrendlogMonitorService;
        use std::sync::Arc;
        use tokio::sync::Mutex;
        use tokio::time::{sleep, Duration};

        let mut sync_logger =
            ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());

        sync_logger.info("?? Starting one-time trendlog configuration sync for all devices...");

        // TIMING FIX: Wait for device data to be loaded into g_monitor_data before syncing
        // This ensures g_monitor_data[panel_id] has real device data (not "Monitor 1" defaults)
        const DEVICE_DATA_LOAD_DELAY_SECS: u64 = 5;
        sync_logger.info(&format!(
            "? Waiting {} seconds for device data to load into g_monitor_data...",
            DEVICE_DATA_LOAD_DELAY_SECS
        ));
        sleep(Duration::from_secs(DEVICE_DATA_LOAD_DELAY_SECS)).await;
        sync_logger.info("? Device data load delay complete, proceeding with trendlog sync");

        // Get database connection (center DB when enabled, else local SQLite)
        let db = establish_device_conn_for_sync().await?;

        // Get all devices from database
        let all_devices = devices::Entity::find()
            .all(&db)
            .await
            .map_err(|e| AppError::DatabaseError(format!("Failed to query devices: {}", e)))?;

        sync_logger.info(&format!(
            "?? Found {} devices to sync trendlog configs",
            all_devices.len()
        ));

        // Create trendlog monitor service
        let db_arc = Arc::new(Mutex::new(db));
        let trendlog_service = TrendlogMonitorService::new(db_arc);

        let mut total_synced = 0;
        let mut total_failed = 0;

        // Sync trendlog config for each device
        for device in all_devices {
            // Use panel_number (Panel_Number column) as primary source, fall back to panel_id (PanelId column)
            let panel_id = device.panel_number.or(device.panel_id).unwrap_or(0);
            let serial_number = device.serial_number;

            if panel_id == 0 {
                sync_logger.warn(&format!(
                    "?? Skipping device {} - invalid panel_id (both Panel_Number and PanelId are empty)",
                    serial_number
                ));
                continue;
            }

            sync_logger.info(&format!(
                "?? Syncing trendlog config for device {} (panel_id: {})",
                serial_number, panel_id
            ));

            // Small delay between devices to ensure data is available
            const PER_DEVICE_DELAY_MS: u64 = 500;
            sleep(Duration::from_millis(PER_DEVICE_DELAY_MS)).await;

            match trendlog_service
                .sync_trendlogs_to_database(panel_id, serial_number)
                .await
            {
                Ok(count) => {
                    total_synced += count;
                    sync_logger.info(&format!(
                        "? Device {} - synced {} trendlogs",
                        serial_number, count
                    ));
                }
                Err(e) => {
                    total_failed += 1;
                    sync_logger.warn(&format!(
                        "?? Device {} - trendlog sync failed: {}",
                        serial_number, e
                    ));
                }
            }
        }

        sync_logger.info(&format!(
            "?? Trendlog config sync complete - {} trendlogs synced, {} devices failed",
            total_synced, total_failed
        ));

        Ok(())
    }

    /// Populate extended device information using additional FFI calls
    /// This function tries to get complete device configuration from g_Device_Basic_Setting
    pub(crate) fn populate_extended_device_info(device_info: &mut DeviceInfo) {
        let panel_id = device_info.panel_id;

        // Try to get basic device settings using the new FFI function
        let mut buffer = vec![0u8; 4096];
        match call_get_device_basic_settings(panel_id, &mut buffer) {
            Ok(result) if result > 0 => {
                // Function succeeded - parse the JSON response
                if let Ok(settings_json) = String::from_utf8(buffer[..result as usize].to_vec()) {
                    if let Ok(settings_value) = serde_json::from_str::<JsonValue>(&settings_json) {
                        // Use FFI logger for this operation
                        let mut ffi_logger = ServiceLogger::ffi()
                            .unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
                        ffi_logger.info(&format!(
                            "? Got extended device settings for panel {}",
                            panel_id
                        ));

                        // Parse the Device_Basic_Setting fields and populate our extended info
                        device_info.ip_address = settings_value
                            .get("ip_address")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        device_info.modbus_address = settings_value
                            .get("modbus_id")
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32);
                        device_info.modbus_port = settings_value
                            .get("modbus_port")
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32);
                        device_info.bacnet_mstp_mac_id = settings_value
                            .get("mstp_id")
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32);
                        device_info.port = settings_value
                            .get("panel_number")
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32);
                        device_info.show_label_name = settings_value
                            .get("panel_name")
                            .and_then(|v| v.as_str())
                            .map(|s| clean_cpp_string(s, "(Unknown)")); // Keep "(Unknown)" as-is from C++

                        // Try to get BACnet object instance for BACnet devices
                        if let Some(obj_instance) = settings_value
                            .get("object_instance")
                            .and_then(|v| v.as_i64())
                        {
                            if device_info.bacnet_mstp_mac_id.is_none() {
                                device_info.bacnet_mstp_mac_id = Some(obj_instance as i32);
                            }
                        }
                    } else {
                        let mut ffi_logger = ServiceLogger::ffi()
                            .unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
                        ffi_logger.warn(&format!(
                            "?? Failed to parse device settings JSON for panel {}",
                            panel_id
                        ));
                    }
                } else {
                    let mut ffi_logger = ServiceLogger::ffi()
                        .unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
                    ffi_logger.warn(&format!(
                        "?? Invalid UTF-8 in device settings response for panel {}",
                        panel_id
                    ));
                }
            }
            Ok(_) => {
                // Function not available or returned no data - this is OK for older T3000 versions
                debug!("?? Extended device settings function not available for panel {} - using fallback", panel_id);

                // Fallback: populate what we can from existing LOGGING_DATA
                device_info.ip_address = Some(device_info.panel_ipaddress.clone());
                device_info.port = Some(device_info.panel_id);
                device_info.show_label_name = Some(clean_cpp_string(&device_info.panel_name, "(Unknown)")); // Keep "(Unknown)" as-is from C++
                device_info.connection_type = Some("LOGGING_DATA".to_string()); // Indicate data source
            }
            Err(e) => {
                let mut ffi_logger = ServiceLogger::ffi()
                    .unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
                ffi_logger.warn(&format!(
                    "?? Failed to get device settings for panel {}: {}",
                    panel_id, e
                ));

                // Fallback: populate what we can from existing LOGGING_DATA
                device_info.ip_address = Some(device_info.panel_ipaddress.clone());
                device_info.port = Some(device_info.panel_id);
                device_info.show_label_name = Some(clean_cpp_string(&device_info.panel_name, "(Unknown)")); // Keep "(Unknown)" as-is from C++
                device_info.connection_type = Some("FALLBACK".to_string()); // Indicate fallback data source
            }
        }

        // Try to get network configuration using the second new FFI function
        buffer.fill(0);
        match call_get_device_network_config(panel_id, &mut buffer) {
            Ok(result) if result > 0 => {
                if let Ok(network_json) = String::from_utf8(buffer[..result as usize].to_vec()) {
                    if let Ok(network_value) = serde_json::from_str::<JsonValue>(&network_json) {
                        let mut ffi_logger = ServiceLogger::ffi()
                            .unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
                        ffi_logger.info(&format!(
                            "? Got network configuration for panel {}",
                            panel_id
                        ));

                        // Parse network configuration fields
                        device_info.pc_ip_address = network_value
                            .get("pc_ip_address")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        device_info.bacnet_ip_port = network_value
                            .get("bacnet_ip_port")
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32);

                        // Update connection type if available
                        if let Some(conn_type) = network_value
                            .get("connection_type")
                            .and_then(|v| v.as_str())
                        {
                            device_info.connection_type = Some(conn_type.to_string());
                        }
                    }
                }
            }
            Ok(_) => {
                debug!("?? Network configuration function not available for panel {} - OK for older T3000", panel_id);
            }
            Err(e) => {
                debug!(
                    "?? Network configuration error for panel {}: {} - OK for older T3000",
                    panel_id, e
                );
            }
        }

        let mut ffi_logger =
            ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
        ffi_logger.info(&format!("?? Extended device info populated for panel {} - IP: {:?}, Port: {:?}, Modbus: {:?}, BACnet: {:?}",
              panel_id, device_info.ip_address, device_info.port, device_info.modbus_address, device_info.bacnet_mstp_mac_id));
    }

    /// Static method to sync logging data (for use in spawned tasks)
    /// Implements TWO-TIER sync strategy:
    /// - QUICK SYNC: Use cached device list, only call LOGGING_DATA (every ffi.sync_interval_secs)
    /// - FULL REDISCOVERY: Call GET_PANELS_LIST + LOGGING_DATA (every rediscover.interval_secs)
    ///
    /// Write path is chosen automatically at the start of each cycle:
    /// - MSSQL pool present → writes directly to MSSQL center DB (SyncWriter::MssqlDirect)
    /// - Otherwise         → writes to local SQLite or SeaORM center DB (SyncWriter::Sqlite)
    pub(crate) async fn try_auto_resume_sampling(local_db: &DatabaseConnection) -> Result<bool, String> {
        let ini_cfg = crate::ini_config::read_server_db_config_auto();

        // Pause guard only matters for center-DB server sync.
        if !ini_cfg.enabled || ini_cfg.role != "server" {
            crate::app_state::set_sampling_active();
            return Ok(true);
        }

        // If a pool is already available, we can safely resume.
        if crate::server_db_writer::get_server_mssql_pool().is_some() {
            crate::app_state::set_sampling_active();
            return Ok(true);
        }

        let active_cfg = crate::server_db::db_backend_config::load_active_config(local_db)
            .await
            .map_err(|e| format!("load_active_backend_config failed: {}", e))?;

        match active_cfg.backend_type {
            crate::server_db::db_backend_config::BackendType::Mssql => {
                let tib = crate::server_db::db_backend_config::build_mssql_config(&active_cfg)
                    .map_err(|e| format!("build_mssql_config failed: {}", e))?;
                let pool = crate::server_db::mssql_queries::create_mssql_pool(tib, 5)
                    .await
                    .map_err(|e| format!("create_mssql_pool failed: {}", e))?;

                crate::server_db_writer::set_reconnect_mssql_pool(pool);
                crate::app_state::set_sampling_active();
                Ok(true)
            }
            _ => Ok(false),
        }
    }

}
