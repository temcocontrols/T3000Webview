use super::*;

impl T3000MainService {
    pub(crate) async fn sync_logging_data_static(config: T3000MainConfig) -> Result<(), AppError> {
        // Create logger for this sync operation
        let mut sync_logger =
            ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());

        sync_logger.info(&format!(
            "?? Config: Timeout {}s, Retry {}x",
            config.timeout_seconds, config.retry_attempts
        ));

        // Always use local SQLite for metadata / audit trail
        let local_db = establish_t3_device_connection().await.map_err(|e| {
            sync_logger.error(&format!("? Local database connection failed: {}", e));
            e
        })?;

        crate::server_db::sync_health::ensure_app_log_table(&local_db).await;

        // Start TRENDLOG_BACKEND flow (total_steps=0 = variable; actual count depends on rediscovery path)
        let t_cycle = std::time::Instant::now();
        let t_device_loop = std::time::Instant::now();
        let sync_flow = crate::logging::flow::FlowHandle::start(
            &local_db, "TRENDLOG_BACKEND", "ffi_sync", 0, None,
        ).await;
        sync_flow.step(&local_db, "cycle_start", "info", "ffi_sync", "ok", 0,
            &format!(
                "Cycle start: sync_interval_secs={} timeout_secs={} retry_attempts={}",
                config.sync_interval_secs,
                config.timeout_seconds,
                config.retry_attempts
            ),
            None,
        ).await;

        let mut sampling_check_recorded = false;

        // CHECK SAMPLING STATE ════════════════════════════════════════════════════════════════════════════════════════════
        if crate::app_state::is_sampling_paused() {
            let reason = crate::app_state::get_pause_reason().unwrap_or_default();
            sync_logger.warn(&format!(
                "??  Sampling paused — probing center DB before this cycle: {}",
                reason
            ));

            crate::logging::service::emit_app_log(
                &local_db,
                "warn",
                "POLL",
                Some("ffi_sync"),
                None,
                "Sampling paused → attempting auto-resume probe",
                Some(&format!("reason={}", reason)),
            )
            .await;

            match Self::try_auto_resume_sampling(&local_db).await {
                Ok(true) => {
                    sync_logger.info("?? Sampling auto-resumed after successful center DB probe");
                    crate::logging::service::emit_app_log(
                        &local_db,
                        "info",
                        "POLL",
                        Some("ffi_sync"),
                        None,
                        "Sampling auto-resumed after center DB probe",
                        None,
                    )
                    .await;
                    sync_flow.step(&local_db, "sampling_check", "info", "ffi_sync", "ok", 0,
                        "Sampling auto-resumed", None).await;
                    sampling_check_recorded = true;
                    // fall-through: skip the duplicate "Sampling active" step below
                }
                Ok(false) => {
                    sync_logger.warn("??  Sampling remains paused — skipping this cycle");
                    sync_flow.step(&local_db, "sampling_check", "warn", "ffi_sync", "skip", 0,
                        "Sampling paused → cycle skipped", None).await;
                    sync_flow.done(&local_db, "skip").await;
                    return Ok(());
                }
                Err(e) => {
                    sync_logger.warn(&format!(
                        "??  Auto-resume probe failed — skipping cycle: {}",
                        e
                    ));
                    sync_flow.step(&local_db, "sampling_check", "warn", "ffi_sync", "skip", 0,
                        &format!("Auto-resume probe failed: {}", e), None).await;
                    sync_flow.done(&local_db, "skip").await;
                    return Ok(());
                }
            }
        }
        // ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════

        crate::logging::service::emit_app_log(
            &local_db,
            "info",
            "POLL",
            Some("ffi_sync"),
            None,
            "Starting FFI sync cycle",
            Some(&format!("sync_interval_secs={}", config.sync_interval_secs)),
        )
        .await;

        // Only record "Sampling active" step if not already recorded above (paused+auto-resumed).
        if !sampling_check_recorded {
            sync_flow.step(&local_db, "sampling_check", "info", "ffi_sync", "ok", 0,
                "Sampling active", None).await;
        }

        // Decide write target: MSSQL direct (center DB) if pool active, else SQLite/SeaORM
        let writer = super::sync_writer::SyncWriter::from_pool_or_sqlite().await.map_err(|e| {
            sync_logger.error(&format!("? Failed to initialize sync writer: {}", e));
            e
        })?;

        let (_writer_target_text, writer_target_detail) = match &writer {
            super::sync_writer::SyncWriter::Both(_, _) => (
                "SQLite + MSSQL (basic info both, trendlog MSSQL only)",
                "target=sqlite_and_mssql",
            ),
            super::sync_writer::SyncWriter::Sqlite(db) => match db.get_database_backend() {
                sea_orm::DatabaseBackend::Sqlite => ("Local SQLite", "target=local_sqlite"),
                sea_orm::DatabaseBackend::MySql | sea_orm::DatabaseBackend::Postgres => {
                    ("Center DB (SeaORM backend)", "target=center_seaorm")
                }
            },
        };

        // Strict policy: when Shared DB mode is enabled, do not continue if
        // resolved write target is local SQLite. Skip this cycle; service keeps running.
        let server_cfg = crate::ini_config::read_server_db_config_auto();

        // Center DB mode is enabled but unreachable → skip to avoid writing stale data
        // to local SQLite when the intent is to sync to center DB.
        // In standalone mode (server_cfg.enabled == false) we always continue and
        // write directly to local SQLite.
        if server_cfg.enabled
            && matches!(
                &writer,
                super::sync_writer::SyncWriter::Sqlite(db)
                    if db.get_database_backend() == sea_orm::DatabaseBackend::Sqlite
            ) {
                let reason = "Center DB mode is enabled but center DB is currently unavailable — skipping this cycle, will retry next cycle";
                sync_logger.warn(&format!("?? {}", reason));
                crate::logging::service::emit_app_log(
                    &local_db,
                    "warn",
                    "POLL",
                    Some("ffi_sync"),
                    None,
                    reason,
                    Some("policy=center_db_skip_retry"),
                )
                .await;
                sync_flow.done(&local_db, "skip").await;
                return Ok(());
            }

        crate::logging::service::emit_app_log(
            &local_db,
            "info",
            "CONFIG",
            Some("ffi_sync"),
            None,
            "Sync writer target selected",
            Some(writer_target_detail),
        )
        .await;

        // STEP 1: Decide whether to perform full rediscovery or use cache
        let should_do_rediscovery = Self::should_rediscover().await;
        let panels: Vec<PanelInfo>;

        sync_flow.step(&local_db, "rediscover_decision", "info", "ffi_sync", "ok", 0,
            if should_do_rediscovery { "Full rediscovery" } else { "Using cached device list" },
            None).await;

        if should_do_rediscovery {
            sync_logger
                .info("?? FULL REDISCOVERY: Calling GET_PANELS_LIST to refresh device list...");

            let get_panels_req = serde_json::json!({
                "action": WebViewMessageType::GET_PANELS_LIST as i32,
                "reason": "full_rediscovery",
            })
            .to_string();
            sync_flow.step_ffi(&local_db, "get_panels_list_start", "info", "ffi_sync", "ok", 0,
                "GET_PANELS_LIST start", Some(&get_panels_req)).await;

            // Get lightweight device list via GET_PANELS_LIST (Action 4)
            panels = match Self::get_panels_list_via_ffi().await {
                Ok(p) => p,
                Err(e) => {
                    sync_logger.error(&format!("GET_PANELS_LIST FFI failed: {}", e));
                    // Activity Log: T3000.exe load status (once) + timeout event
                    if T3000_LOAD_LOGGED.compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                        let (load_msg, load_level) = unsafe {
                            if std::ptr::addr_of!(BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN)
                                .read()
                                .is_some()
                            {
                                ("T3000.exe loaded → BacnetWebView_HandleWebViewMsg found", "info")
                            } else {
                                ("T3000.exe loaded but BacnetWebView_HandleWebViewMsg not found → FFI calls will fail", "error")
                            }
                        };
                        crate::logging::service::emit_app_log(
                            &local_db, load_level, "STARTUP", Some("ffi_sync"), None, load_msg, None,
                        ).await;
                    }

                    crate::logging::service::emit_app_log(
                        &local_db,
                        "error",
                        "POLL",
                        Some("ffi_sync"),
                        None,
                        "GET_PANELS_LIST failed during full rediscovery → sync cycle skipped",
                        Some("action=4 policy=strict_no_fallback"),
                    )
                    .await;
                    sync_flow.done(&local_db, "skip").await;
                    return Ok(());
                }
            };

            // Activity Log: T3000.exe load status (once) + device list found
            if T3000_LOAD_LOGGED.compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                let (load_msg, load_level) = unsafe {
                    if std::ptr::addr_of!(BACNETWEBVIEW_HANDLE_WEBVIEW_MSG_FN)
                        .read()
                        .is_some()
                    {
                        ("T3000.exe loaded → BacnetWebView_HandleWebViewMsg found", "info")
                    } else {
                        ("T3000.exe loaded but BacnetWebView_HandleWebViewMsg not found → FFI calls will fail", "error")
                    }
                };
                crate::logging::service::emit_app_log(
                    &local_db, load_level, "STARTUP", Some("ffi_sync"), None, load_msg, None,
                ).await;
            }
            sync_logger.info(&format!(
                "?? Found {} devices via GET_PANELS_LIST",
                panels.len()
            ));
            {
                let sn_list = panels.iter().map(|p| p.serial_number.to_string()).collect::<Vec<_>>().join(", ");
                crate::logging::service::emit_app_log(
                    &local_db, "info", "POLL", Some("ffi_sync"), None,
                    &format!("GET_PANELS_LIST: {} device(s) found (SN: {})", panels.len(), sn_list),
                    None,
                ).await;
                let panels_json = serde_json::to_string_pretty(&panels)
                    .unwrap_or_else(|_| format!("[{} panels → serialization failed]", panels.len()));
                sync_flow.step_ffi(&local_db, "get_panels_list_done", "info", "ffi_sync", "ok", 0,
                    &format!("GET_PANELS_LIST done: {} panel(s)", panels.len()), Some(&panels_json)).await;
                sync_flow.step_ffi(&local_db, "get_panels_list", "info", "ffi_sync", "ok",
                    0, &format!("{} device(s): {}", panels.len(), sn_list), Some(&panels_json)).await;
            }

            if panels.is_empty() {
                sync_logger.warn("?? No devices found in GET_PANELS_LIST - skipping sync cycle");
                crate::logging::service::emit_app_log(
                    &local_db,
                    "warn",
                    "POLL",
                    Some("ffi_sync"),
                    None,
                    "No devices found in GET_PANELS_LIST; sync cycle skipped",
                    None,
                )
                .await;
                sync_flow.done(&local_db, "skip").await;
                return Ok(());
            }

            // Update cache with fresh device list
            Self::update_cached_device_list(panels.clone()).await;
            Self::update_last_rediscover_time().await;

            sync_logger.info(&format!(
                "? FULL REDISCOVERY: {} device(s) cached — SNs: {}",
                panels.len(),
                panels.iter().map(|p| p.serial_number.to_string()).collect::<Vec<_>>().join(", ")
            ));

            // Create GET_PANELS_LIST sync metadata record
            let rediscover_start_time = chrono::Utc::now();
            let rediscover_metadata = trendlog_data_sync_metadata::ActiveModel {
                sync_time_fmt: Set(rediscover_start_time
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()),
                message_type: Set("GET_PANELS_LIST".to_string()),
                panel_id: Set(None),      // NULL = all devices
                serial_number: Set(None), // NULL = all devices
                records_inserted: Set(Some(panels.len() as i32)),
                sync_interval: Set(*REDISCOVER_INTERVAL_SECS.read().await as i32),
                success: Set(Some(1)),
                error_message: Set(None),
                ..Default::default()
            };

            if let Err(e) = trendlog_data_sync_metadata::Entity::insert(rediscover_metadata)
                .exec(&local_db)
                .await
            {
                sync_logger.error(&format!(
                    "? Failed to create GET_PANELS_LIST metadata (non-fatal): {}",
                    e
                ));
            }

            // Mirror to MSSQL TRENDLOG_DATA_SYNC_METADATA
            if let super::sync_writer::SyncWriter::Both(_, pool) = &writer {
                let ts_fmt = rediscover_start_time.format("%Y-%m-%d %H:%M:%S").to_string();
                if let Err(e) = mssql_queries::insert_trendlog_sync_metadata(
                    pool,
                    &ts_fmt,
                    "GET_PANELS_LIST",
                    None,
                    None,
                    panels.len() as i32,
                    *REDISCOVER_INTERVAL_SECS.read().await as i32,
                    1,
                    None,
                ).await {
                    sync_logger.error(&format!("? Failed to write GET_PANELS_LIST to MSSQL TRENDLOG_DATA_SYNC_METADATA (non-fatal): {}", e));
                }
            }

            sync_logger.info("? GET_PANELS_LIST metadata record created");

            // Also insert into new DATA_SYNC_METADATA table
            let new_metadata_request = InsertSyncMetadataRequest {
                data_type: "GET_PANELS_LIST".to_string(),
                serial_number: "ALL".to_string(),
                panel_id: None,
                records_synced: panels.len() as i32,
                sync_method: "FFI_BACKEND".to_string(),
                success: true,
                error_message: None,
            };

            if let Err(e) = Self::insert_data_sync_metadata(
                &writer,
                &local_db,
                &new_metadata_request.data_type,
                &new_metadata_request.serial_number,
                new_metadata_request.panel_id,
                new_metadata_request.records_synced,
                new_metadata_request.success,
                new_metadata_request.error_message,
            )
            .await
            {
                sync_logger.error(&format!("? Failed to insert GET_PANELS_LIST to DATA_SYNC_METADATA: {}", e));
            }
        } else {
            sync_logger
                .info("? QUICK SYNC: Using cached device list, skipping GET_PANELS_LIST...");

            // Try to get cached device list
            match Self::get_cached_device_list().await {
                Ok(cached_panels) => {
                    sync_logger.info(&format!("?? Loaded {} cached devices", cached_panels.len()));

                    // Strict validation: refresh mapping via GET_PANELS_LIST and use fresh values.
                    // This prevents serial/panel drift from stale cache from corrupting action 17 calls.
                    let validation_req = serde_json::json!({
                        "action": WebViewMessageType::GET_PANELS_LIST as i32,
                        "reason": "quick_sync_validation",
                        "cached_devices": cached_panels.len(),
                    })
                    .to_string();
                    sync_flow.step_ffi(&local_db, "mapping_validation_start", "info", "ffi_sync", "ok", 0,
                        "Mapping validation start", Some(&validation_req)).await;

                    let discovered_panels = match Self::get_panels_list_via_ffi().await {
                        Ok(p) => p,
                        Err(e) => {
                            sync_logger.error(&format!(
                                "? QUICK SYNC validation failed: GET_PANELS_LIST error: {}",
                                e
                            ));
                            crate::logging::service::emit_app_log(
                                &local_db,
                                "error",
                                "POLL",
                                Some("ffi_sync"),
                                None,
                                "QUICK SYNC validation failed: GET_PANELS_LIST error; cycle skipped",
                                Some("action=4 policy=strict_no_fallback"),
                            )
                            .await;
                            sync_flow.done(&local_db, "skip").await;
                            return Ok(());
                        }
                    };

                    let discovered_json = serde_json::to_string_pretty(&discovered_panels)
                        .unwrap_or_else(|_| format!("[{} panels → serialization failed]", discovered_panels.len()));
                    sync_flow.step_ffi(&local_db, "mapping_validation_done", "info", "ffi_sync", "ok", 0,
                        &format!("Mapping validation done: {} discovered device(s)", discovered_panels.len()), Some(&discovered_json)).await;

                    if discovered_panels.is_empty() {
                        sync_logger.warn("?? QUICK SYNC validation returned no devices; skipping cycle");
                        crate::logging::service::emit_app_log(
                            &local_db,
                            "warn",
                            "POLL",
                            Some("ffi_sync"),
                            None,
                            "QUICK SYNC validation found no devices; cycle skipped",
                            Some("action=4 policy=strict_no_fallback"),
                        )
                        .await;
                        sync_flow.done(&local_db, "skip").await;
                        return Ok(());
                    }

                    let drift = Self::collect_panel_mapping_drift(&cached_panels, &discovered_panels);
                    if !drift.is_empty() {
                        let preview = drift.iter().take(8).cloned().collect::<Vec<_>>().join(" | ");
                        sync_logger.error(&format!(
                            "? Panel mapping drift detected ({} issue(s)): {}",
                            drift.len(),
                            preview
                        ));
                        crate::logging::service::emit_app_log(
                            &local_db,
                            "error",
                            "POLL",
                            Some("ffi_sync"),
                            None,
                            &format!(
                                "Panel mapping drift detected ({} issue(s)); using fresh discovery for strict correctness",
                                drift.len()
                            ),
                            Some(&preview),
                        )
                        .await;
                    }

                    panels = discovered_panels;
                    Self::update_cached_device_list(panels.clone()).await;
                    Self::update_last_rediscover_time().await;
                    sync_logger.info(&format!(
                        "? QUICK SYNC validation complete; using {} discovered devices",
                        panels.len()
                    ));
                    // Log each discovered device for diagnostics
                    for (i, p) in panels.iter().enumerate() {
                        sync_logger.info(&format!(
                            "  [{}/{}] SN={} Panel#{} OI={:?} Name='{}'",
                            i + 1, panels.len(), p.serial_number, p.panel_number, p.object_instance, p.panel_name
                        ));
                    }
                }
                Err(_) => {
                    // Cache is empty (should not happen after first run, but handle gracefully)
                    sync_logger.warn("?? Cache is empty, performing forced rediscovery...");
                    panels = match Self::get_panels_list_via_ffi().await {
                        Ok(p) => p,
                        Err(e) => {
                            sync_logger.error(&format!("? Forced rediscovery GET_PANELS_LIST failed: {} — skipping cycle, will retry next cycle", e));
                            crate::logging::service::emit_app_log(
                                &local_db, "warn", "POLL", Some("ffi_sync"), None,
                                "GET_PANELS_LIST failed (forced rediscovery) → sync cycle skipped, will retry",
                                Some("action=4"),
                            ).await;
                            sync_flow.done(&local_db, "skip").await;
                            return Ok(());
                        }
                    };

                    if panels.is_empty() {
                        sync_logger.warn("?? No devices found - skipping sync cycle");
                        crate::logging::service::emit_app_log(
                            &local_db,
                            "warn",
                            "POLL",
                            Some("ffi_sync"),
                            None,
                            "No devices found after forced rediscovery; sync cycle skipped",
                            None,
                        )
                        .await;
                        sync_flow.done(&local_db, "skip").await;
                        return Ok(());
                    }

                    Self::update_cached_device_list(panels.clone()).await;
                    Self::update_last_rediscover_time().await;
                    sync_logger.info("? Cache initialized with forced rediscovery");
                }
            }
        }

        // Legacy trendlog_data_sync_metadata stays local for diagnostic continuity.
        let sync_start_time = chrono::Utc::now();
        let sync_metadata = trendlog_data_sync_metadata::ActiveModel {
            sync_time_fmt: Set(sync_start_time.format("%Y-%m-%d %H:%M:%S").to_string()),
            message_type: Set("GET_WEBVIEW_LIST".to_string()),
            panel_id: Set(None),            // NULL = all devices
            serial_number: Set(None),       // NULL = all devices
            records_inserted: Set(Some(0)), // Will update later
            sync_interval: Set(config.sync_interval_secs as i32),
            success: Set(Some(1)), // Assume success, will update if error
            error_message: Set(None),
            ..Default::default()
        };

        let _sync_metadata_id = match trendlog_data_sync_metadata::Entity::insert(sync_metadata)
            .exec(&local_db)
            .await
        {
            Ok(result) => result.last_insert_id,
            Err(e) => {
                sync_logger.error(&format!("? Failed to create sync metadata (non-fatal): {} — continuing sync cycle", e));
                0 // fallback ID; only used for legacy metadata tracking
            }
        };

        // Mirror to MSSQL TRENDLOG_DATA_SYNC_METADATA
        if let super::sync_writer::SyncWriter::Both(_, pool) = &writer {
            let ts_fmt = sync_start_time.format("%Y-%m-%d %H:%M:%S").to_string();
            if let Err(e) = mssql_queries::insert_trendlog_sync_metadata(
                pool,
                &ts_fmt,
                "GET_WEBVIEW_LIST",
                None,
                None,
                0,
                config.sync_interval_secs as i32,
                1,
                None,
            ).await {
                sync_logger.error(&format!("? Failed to write GET_WEBVIEW_LIST to MSSQL TRENDLOG_DATA_SYNC_METADATA (non-fatal): {}", e));
            }
        }

        // Insert start-of-cycle marker into DATA_SYNC_METADATA using active writer target.
        if let Err(e) = Self::insert_data_sync_metadata(
            &writer,
            &local_db,
            "GET_WEBVIEW_LIST_CYCLE",
            "ALL",
            None,
            0,
            true,
            None,
        )
        .await
        {
            sync_logger.error(&format!("? Failed to insert GET_WEBVIEW_LIST_CYCLE to DATA_SYNC_METADATA: {}", e));
        }

        // STEP 2: Process each device sequentially with per-device GET_WEBVIEW_LIST calls (Action 17)
        let total_devices = panels.len();
        let mut successful_devices = 0;
        let mut failed_devices = 0;
        let mut skipped_devices = 0;

        // DIAGNOSTIC: Log full device list before processing
        sync_logger.info(&format!(
            "?? DEVICE LOOP START: {} total device(s) to process",
            total_devices
        ));
        for (i, p) in panels.iter().enumerate() {
            sync_logger.info(&format!(
                "  [{}/{}] SN={} Panel#{} OI={:?} Name='{}'",
                i + 1, total_devices, p.serial_number, p.panel_number, p.object_instance, p.panel_name
            ));
        }
        sync_flow.step(&local_db, "device_loop_start", "info", "ffi_sync", "ok", 0,
            &format!("Starting device loop: {} device(s)", total_devices), None).await;

        // Track SNs that were skipped due to missing object_instance or other issues
        let mut serial_zero_sns: Vec<String> = Vec::new();
        // Collect per-device summaries for file payload
        let mut device_raw_responses: Vec<String> = Vec::new();

        for (device_index, panel_info) in panels.iter().enumerate() {
            let device_start_time = std::time::Instant::now();

            sync_flow.step(&local_db, "device_start", "info", "ffi_sync", "ok", 0,
                &format!(
                    "device {}/{} start: SN={} Panel#{} OI={:?} Name='{}'",
                    device_index + 1,
                    total_devices,
                    panel_info.serial_number,
                    panel_info.panel_number,
                    panel_info.object_instance,
                    panel_info.panel_name
                ),
                None,
            ).await;

            // Validate object_instance → required for action 17
            let object_instance = match panel_info.object_instance {
                Some(oi) if oi > 0 => oi,
                _ => {
                    sync_logger.warn(&format!(
                        "?? Skipping device SN:{} — object_instance is None or 0 (required for GET_WEBVIEW_LIST action 17)",
                        panel_info.serial_number
                    ));
                    sync_flow.step(&local_db, "device_skip", "warn", "ffi_sync", "skip", 0,
                        &format!(
                            "skip device SN={} Panel#{} → missing object_instance",
                            panel_info.serial_number,
                            panel_info.panel_number
                        ),
                        None,
                    ).await;
                    skipped_devices += 1;
                    serial_zero_sns.push(format!("SN-{} Panel#{} (no oi)", panel_info.serial_number, panel_info.panel_number));
                    continue;
                }
            };

            // Call action 17 for each entry type sequentially and collect points
            // entryType uses BAC_* values: 0=BAC_OUT/OUTPUT, 1=BAC_IN/INPUT, 2=BAC_VAR/VARIABLE
            let entry_types: &[(i32, &str)] = &[
                (0, "OUTPUT"),
                (1, "INPUT"),
                (2, "VARIABLE"),
            ];

            let mut input_points: Vec<PointData> = Vec::new();
            let mut output_points: Vec<PointData> = Vec::new();
            let mut variable_points: Vec<PointData> = Vec::new();
            let mut device_call_failed = false;

            for (entry_type, entry_label) in entry_types {
                let entry_key = entry_label.to_ascii_lowercase();
                let step_action17_request = format!("action17_{}_request", entry_key);
                let step_action17_response = format!("action17_{}_response", entry_key);
                let step_action17_parse = format!("action17_{}_parse", entry_key);

                let action17_request = serde_json::json!({
                    "action": WebViewMessageType::GET_WEBVIEW_LIST as i32,
                    "panelId": panel_info.panel_number,
                    "serialNumber": panel_info.serial_number,
                    "objectinstance": object_instance,
                    "entryType": *entry_type,
                    "entryIndexStart": 0,
                    // Inputs go up to 128 (0-127); outputs/variables stop at 64.
                    "entryIndexEnd": if *entry_type == 1 { 127 } else { 63 },
                })
                .to_string();
                sync_flow.step_ffi(&local_db, &step_action17_request, "info", "ffi_sync", "ok", 0,
                    &format!(
                        "SN={} Panel#{} {} request",
                        panel_info.serial_number,
                        panel_info.panel_number,
                        entry_label
                    ),
                    Some(&action17_request),
                ).await;

                let json_data = match Self::get_webview_list_via_direct_ffi(
                    &config,
                    panel_info.panel_number,
                    panel_info.serial_number,
                    object_instance,
                    *entry_type,
                    0,
                    // Same type-dependent bound as the recorded request: inputs are
                    // BAC_INPUT_ITEM_COUNT (0-127), outputs/variables 0-63.
                    if *entry_type == 1 { 127 } else { 63 },
                ).await {
                    Ok(data) => data,
                    Err(e) => {
                        sync_logger.error(&format!(
                            "? GET_WEBVIEW_LIST action 17 ({}) failed for SN:{}: {}",
                            entry_label, panel_info.serial_number, e
                        ));
                        crate::logging::service::emit_app_log(
                            &local_db, "error", "DEVICE", Some("ffi_sync"),
                            Some(&panel_info.serial_number.to_string()),
                            &format!("SN-{} Panel#{}: GET_WEBVIEW_LIST ({}) action 17 FFI call failed → {}", panel_info.serial_number, panel_info.panel_number, entry_label, e),
                            None,
                        ).await;
                        sync_flow.step_ffi(&local_db, &step_action17_response, "error", "ffi_sync", "error", 0,
                            &format!(
                                "SN={} Panel#{} {} response failed",
                                panel_info.serial_number,
                                panel_info.panel_number,
                                entry_label
                            ),
                            Some(&format!("error={}", e)),
                        ).await;
                        device_call_failed = true;
                        break;
                    }
                };

                sync_flow.step_ffi(&local_db, &step_action17_response, "info", "ffi_sync", "ok", 0,
                    &format!(
                        "SN={} Panel#{} {} response bytes={}",
                        panel_info.serial_number,
                        panel_info.panel_number,
                        entry_label,
                        json_data.len()
                    ),
                    Some(&json_data),
                ).await;

                // Record raw response for diagnostics
                device_raw_responses.push(format!("=== SN-{} Panel#{} ({}) {} ===\n{}",
                    panel_info.serial_number, panel_info.panel_number, panel_info.panel_name, entry_label, json_data));

                let points = match Self::parse_webview_list_response(&json_data) {
                    Ok(pts) => pts,
                    Err(e) => {
                        sync_logger.error(&format!(
                            "? JSON parse failed for SN:{} {} - Error: {}",
                            panel_info.serial_number, entry_label, e
                        ));
                        crate::logging::service::emit_app_log(
                            &local_db, "error", "DEVICE", Some("ffi_sync"),
                            Some(&panel_info.serial_number.to_string()),
                            &format!("SN-{} Panel#{}: GET_WEBVIEW_LIST ({}) parse failed → {}", panel_info.serial_number, panel_info.panel_number, entry_label, e),
                            None,
                        ).await;
                        sync_flow.step_ffi(&local_db, &step_action17_parse, "error", "ffi_sync", "error", 0,
                            &format!(
                                "SN={} Panel#{} {} parse failed",
                                panel_info.serial_number,
                                panel_info.panel_number,
                                entry_label
                            ),
                            Some(&format!("error={}", e)),
                        ).await;
                        device_call_failed = true;
                        break;
                    }
                };

                sync_flow.step(&local_db, &step_action17_parse, "info", "ffi_sync", "ok", 0,
                    &format!(
                        "SN={} Panel#{} {} parsed points={}",
                        panel_info.serial_number,
                        panel_info.panel_number,
                        entry_label,
                        points.len()
                    ),
                    None,
                ).await;

                match *entry_type {
                    0 => output_points = points,
                    1 => input_points = points,
                    2 => variable_points = points,
                    _ => {}
                }
            }

            if device_call_failed {
                failed_devices += 1;
                let device_duration = device_start_time.elapsed();
                sync_flow.step(&local_db, "device_end", "error", "ffi_sync", "error",
                    device_duration.as_millis() as i64,
                    &format!("device failed: SN={} Panel#{}", panel_info.serial_number, panel_info.panel_number),
                    None,
                ).await;
                if device_index < total_devices - 1 {
                    sync_flow.step(&local_db, "device_sleep", "info", "ffi_sync", "ok", 0,
                        &format!("sleeping {}s for next device", PER_DEVICE_SLEEP_SECS),
                        None,
                    ).await;
                    tokio::time::sleep(Duration::from_secs(PER_DEVICE_SLEEP_SECS)).await;
                }
                continue;
            }

            let serial_number = panel_info.serial_number;

            // Build DeviceInfo from PanelInfo (action 17 doesn't return device metadata)
            let device_info = DeviceInfo {
                panel_id: panel_info.panel_number,
                panel_name: panel_info.panel_name.clone(),
                panel_serial_number: serial_number,
                panel_ipaddress: "0.0.0.0".to_string(),
                input_logging_time: "".to_string(),
                output_logging_time: "".to_string(),
                variable_logging_time: "".to_string(),
                ip_address: None,
                port: None,
                bacnet_mstp_mac_id: Some(object_instance),
                modbus_address: None,
                pc_ip_address: None,
                modbus_port: None,
                bacnet_ip_port: None,
                show_label_name: None,
                connection_type: Some("GET_WEBVIEW_LIST".to_string()),
            };

            let device_with_points = DeviceWithPoints {
                device_info,
                input_points,
                output_points,
                variable_points,
            };

            // UPSERT device basic info (INSERT or UPDATE)

            if let Err(e) =
                writer.sync_device(&device_with_points.device_info).await
            {
                sync_logger.error(&format!(
                    "? Device basic info sync failed - Serial: {}, Error: {}",
                    serial_number, e
                ));
                failed_devices += 1;
                let device_duration = device_start_time.elapsed();
                sync_flow.step(&local_db, "device_end", "error", "ffi_sync", "error",
                    device_duration.as_millis() as i64,
                    &format!("device db write failed: SN={} Panel#{}", panel_info.serial_number, panel_info.panel_number),
                    None,
                ).await;

                if device_index < total_devices - 1 {
                    sync_flow.step(&local_db, "device_sleep", "info", "ffi_sync", "ok", 0,
                        &format!("sleeping {}s for next device", PER_DEVICE_SLEEP_SECS),
                        None,
                    ).await;
                    tokio::time::sleep(Duration::from_secs(PER_DEVICE_SLEEP_SECS)).await;
                }
                continue;
            }

            if !device_with_points.input_points.is_empty() {
                for (point_index, point) in device_with_points.input_points.iter().enumerate() {
                    if let Err(e) =
                        writer.sync_input(serial_number, point).await
                    {
                        sync_logger.error(&format!(
                            "? INPUT point {}/{} failed - Index: {}, Label: '{}', Error: {}",
                            point_index + 1,
                            device_with_points.input_points.len(),
                            point.index,
                            point.full_label,
                            e
                        ));
                    }
                }
                // Insert DATA_SYNC_METADATA for INPUTS sync
                if let Err(e) = Self::insert_data_sync_metadata(
                    &writer,
                    &local_db,
                    "INPUTS",
                    &serial_number.to_string(),
                    Some(device_with_points.device_info.panel_id),
                    device_with_points.input_points.len() as i32,
                    true,
                    None,
                )
                .await
                {
                    sync_logger.error(&format!("? Failed to insert INPUTS sync metadata: {}", e));
                }
            }

            // UPSERT output points (INSERT or UPDATE)
            if !device_with_points.output_points.is_empty() {
                for (point_index, point) in device_with_points.output_points.iter().enumerate()
                {
                    if let Err(e) =
                        writer.sync_output(serial_number, point).await
                    {
                        sync_logger.error(&format!(
                            "? OUTPUT point {}/{} failed - Index: {}, Label: '{}', Error: {}",
                            point_index + 1,
                            device_with_points.output_points.len(),
                            point.index,
                            point.full_label,
                            e
                        ));
                    }
                }
                // Insert DATA_SYNC_METADATA for OUTPUTS sync
                if let Err(e) = Self::insert_data_sync_metadata(
                    &writer,
                    &local_db,
                    "OUTPUTS",
                    &serial_number.to_string(),
                    Some(device_with_points.device_info.panel_id),
                    device_with_points.output_points.len() as i32,
                    true,
                    None,
                )
                .await
                {
                    sync_logger.error(&format!("? Failed to insert OUTPUTS sync metadata: {}", e));
                }
            }

            // UPSERT variable points (INSERT or UPDATE)
            if !device_with_points.variable_points.is_empty() {
                for (point_index, point) in
                    device_with_points.variable_points.iter().enumerate()
                {
                    if let Err(e) =
                        writer.sync_variable(serial_number, point).await
                    {
                        sync_logger.error(&format!("? VARIABLE point {}/{} failed - Index: {}, Label: '{}', Error: {}",
                            point_index + 1, device_with_points.variable_points.len(), point.index, point.full_label, e));
                    }
                }
                // Insert DATA_SYNC_METADATA for VARIABLES sync
                if let Err(e) = Self::insert_data_sync_metadata(
                    &writer,
                    &local_db,
                    "VARIABLES",
                    &serial_number.to_string(),
                    Some(device_with_points.device_info.panel_id),
                    device_with_points.variable_points.len() as i32,
                    true,
                    None,
                )
                .await
                {
                    sync_logger.error(&format!("? Failed to insert VARIABLES sync metadata: {}", e));
                }
            }

            // INSERT trend log data (ALWAYS INSERT for historical data)
            let total_trend_points = device_with_points.input_points.len()
                + device_with_points.output_points.len()
                + device_with_points.variable_points.len();
            if total_trend_points > 0 {
                if let Err(e) = writer.insert_trendlogs(
                    serial_number,
                    &device_with_points,
                )
                .await
                {
                    sync_logger.error(&format!(
                        "? Trendlog insert failed - Serial: {}, Error: {}, Total points: {}",
                        serial_number, e, total_trend_points
                    ));
                }
            }

            successful_devices += 1;
            let device_duration = device_start_time.elapsed();
            sync_logger.info(&format!(
                "? [{}/{}] Device SN={} Panel#{} '{}' done in {:?} — IN={} OUT={} VAR={}",
                successful_devices, total_devices,
                serial_number, panel_info.panel_number, panel_info.panel_name,
                device_duration,
                device_with_points.input_points.len(),
                device_with_points.output_points.len(),
                device_with_points.variable_points.len(),
            ));

            // Delay between devices (configurable constant for diagnostics).
            if device_index < total_devices - 1 {
                sync_flow.step(&local_db, "device_sleep", "info", "ffi_sync", "ok", 0,
                    &format!("sleeping {}s for next device", PER_DEVICE_SLEEP_SECS),
                    None,
                ).await;
                tokio::time::sleep(Duration::from_secs(PER_DEVICE_SLEEP_SECS)).await;
            }
        }

        // Activity Log: cycle summary
        if total_devices > 0 {
            if successful_devices == 0 {
                let detail = if !serial_zero_sns.is_empty() {
                    format!("serial=0 devices: {}", serial_zero_sns.join(", "))
                } else {
                    format!("failed={} skipped={}", failed_devices, skipped_devices)
                };
                sync_logger.error(&format!(
                    "? CYCLE SUMMARY: 0/{} devices synced — ALL FAILED (skipped={} failed={})",
                    total_devices, skipped_devices, failed_devices
                ));
                crate::logging::service::emit_app_log(
                    &local_db, "error", "POLL", Some("ffi_sync"), None,
                    &format!("Cycle done: 0/{} devices synced → all skipped or failed (check object_instance / FFI errors)", total_devices),
                    Some(&detail),
                ).await;
            } else {
                sync_logger.info(&format!(
                    "? CYCLE SUMMARY: {}/{} devices synced (ok={} skipped={} failed={})",
                    successful_devices, total_devices, successful_devices, skipped_devices, failed_devices
                ));
                crate::logging::service::emit_app_log(
                    &local_db, "info", "POLL", Some("ffi_sync"), None,
                    &format!("Cycle done: {}/{} devices synced", successful_devices, total_devices),
                    Some(&format!("skipped={} failed={}", skipped_devices, failed_devices)),
                ).await;
            }
        }

        // Validation and replication apply only to the SQLite/SeaORM path.
        // MSSQL direct path already wrote straight to center DB → no replication needed.
        if !writer.is_mssql_direct() {
            // Validate data was actually inserted by doing a quick count check
            let validation_db = establish_device_conn_for_sync().await?;

            // Validate only successful devices
            let mut _validation_summary = String::new();
            for panel_info in &panels {
                let serial_number = panel_info.serial_number;

                // Check if device exists in database
                if let Ok(device_count) = devices::Entity::find()
                    .filter(devices::Column::SerialNumber.eq(serial_number))
                    .count(&validation_db)
                    .await
                {
                    _validation_summary.push_str(&format!(
                        "Device {}: {} record(s) in DEVICES table; ",
                        serial_number, device_count
                    ));
                }

                // Check input points count
                if let Ok(input_count) = input_points::Entity::find()
                    .filter(input_points::Column::SerialNumber.eq(serial_number))
                    .count(&validation_db)
                    .await
                {
                    _validation_summary.push_str(&format!("{} INPUT points; ", input_count));
                }

                // Check output points count
                if let Ok(output_count) = output_points::Entity::find()
                    .filter(output_points::Column::SerialNumber.eq(serial_number))
                    .count(&validation_db)
                    .await
                {
                    _validation_summary.push_str(&format!("{} OUTPUT points; ", output_count));
                }

                // Check variable points count
                if let Ok(variable_count) = variable_points::Entity::find()
                    .filter(variable_points::Column::SerialNumber.eq(serial_number))
                    .count(&validation_db)
                    .await
                {
                    _validation_summary.push_str(&format!("{} VARIABLE points; ", variable_count));
                }
            }

            // ---- SERVER DB REPLICATION (SQLite → center DB) ----
            // When center DB is MSSQL (Both writer), device/point data was already
            // written to MSSQL above by sync_device/sync_input/sync_output/sync_variable,
            // so no additional replication is needed for MSSQL.
            // For SeaORM center DB (PG/MySQL), replicate from local SQLite now.
            if crate::server_db_writer::is_server_write_active() {
                let serial_numbers: Vec<i32> = panels.iter().map(|p| p.serial_number).collect();

                if crate::server_db_writer::get_server_conn().is_some() {
                    // SeaORM center DB (PG / MySQL) replication
                    match Self::replicate_basic_data_to_server(&validation_db, &serial_numbers).await {
                        Ok(_stats) => {}
                        Err(e) => {
                            sync_logger.warn(&format!(
                                "?? Server DB replication (SeaORM) failed (local data is safe): {}",
                                e
                            ));
                        }
                    }
                }
                // MSSQL: already written by SyncWriter::Both → no second pass needed.
            }
        }
        sync_flow.step(&local_db, "interval_sleep", "info", "ffi_sync", "ok", 0,
            &format!("sleeping {}s for next interval", config.sync_interval_secs),
            None,
        ).await;

        let device_sync_level = if !serial_zero_sns.is_empty() { "warn" } else { "info" };
        // Build file payload: skipped device diagnostics (if any) + all raw GET_WEBVIEW_LIST responses
        let mut payload_parts: Vec<String> = Vec::new();
        if !serial_zero_sns.is_empty() {
            payload_parts.push(format!(
                "=== skipped devices (no object_instance or FFI error) ({} total) ===\n{}",
                serial_zero_sns.len(),
                serial_zero_sns.join(", "),
            ));
        }
        if !device_raw_responses.is_empty() {
            payload_parts.push(format!("=== GET_WEBVIEW_LIST responses ({} devices) ===\n{}",
                device_raw_responses.len(),
                device_raw_responses.join("\n\n")));
        }
        let device_sync_details: Option<String> = if payload_parts.is_empty() {
            None
        } else {
            Some(payload_parts.join("\n\n"))
        };
        sync_flow.step_ffi(&local_db, "device_sync", device_sync_level, "ffi_sync",
            if failed_devices == total_devices && total_devices > 0 { "error" } else { "ok" },
            t_device_loop.elapsed().as_millis() as i64,
            &format!("{} device(s) processed: ok={} fail={} skip={}",
                total_devices, successful_devices, failed_devices, skipped_devices),
            device_sync_details.as_deref()).await;

        sync_flow.step(&local_db, "sync_complete", "info", "ffi_sync",
            if failed_devices == total_devices && total_devices > 0 { "error" } else { "ok" },
            t_cycle.elapsed().as_millis() as i64,
            &format!("total={} ok={} fail={} skip={}",
                total_devices, successful_devices, failed_devices, skipped_devices),
            None).await;
        sync_flow.done(&local_db,
            if failed_devices == total_devices && total_devices > 0 { "error" } else { "ok" }).await;

        Ok(())
    }

}
