use super::*;

impl T3000MainService {
    pub(crate) async fn insert_data_sync_metadata(
        writer: &super::sync_writer::SyncWriter,
        local_db: &sea_orm::DatabaseConnection,
        data_type: &str,
        serial_number: &str,
        panel_id: Option<i32>,
        records_synced: i32,
        success: bool,
        error_message: Option<String>,
    ) -> Result<(), AppError> {
        let now = chrono::Utc::now();
        let sync_time_i64 = now.timestamp();
        let sync_time_i32 = if sync_time_i64 > i32::MAX as i64 {
            i32::MAX
        } else {
            sync_time_i64 as i32
        };
        let sync_time_fmt = now.format("%Y-%m-%d %H:%M:%S").to_string();

        match writer {
            super::sync_writer::SyncWriter::Sqlite(db) => {
                let req = InsertSyncMetadataRequest {
                    data_type: data_type.to_string(),
                    serial_number: serial_number.to_string(),
                    panel_id,
                    records_synced,
                    sync_method: "FFI_BACKEND".to_string(),
                    success,
                    error_message,
                };
                DataSyncMetadataService::insert_sync_metadata(db, req)
                    .await
                    .map_err(|e| AppError::DatabaseError(e.to_string()))?;
            }
            super::sync_writer::SyncWriter::Both(_, pool) => {
                mssql_queries::insert_sync_metadata(
                    pool,
                    sync_time_i32,
                    &sync_time_fmt,
                    data_type,
                    serial_number,
                    panel_id,
                    records_synced,
                    "FFI_BACKEND",
                    if success { 1 } else { 0 },
                    error_message.as_deref(),
                )
                .await
                .map_err(AppError::DatabaseError)?;

                // Mirror to local SQLite so the dashboard (sync_health reads
                // DATA_SYNC_METADATA from local SQLite) can show "Last Sync"
                // and "Devices Today" even when the primary target is MSSQL.
                let req = InsertSyncMetadataRequest {
                    data_type: data_type.to_string(),
                    serial_number: serial_number.to_string(),
                    panel_id,
                    records_synced,
                    sync_method: "FFI_BACKEND".to_string(),
                    success,
                    error_message,
                };
                let _ = DataSyncMetadataService::insert_sync_metadata(local_db, req).await;
            }
        }

        Ok(())
    }

    pub async fn new(config: T3000MainConfig) -> Result<Self, AppError> {
        let db = establish_device_conn_for_sync().await?;

        Ok(Self {
            db,
            config,
            is_running: Arc::new(AtomicBool::new(false)),
            websocket_sender: None,
        })
    }

    pub fn set_websocket_sender(&mut self, sender: tokio::sync::broadcast::Sender<String>) {
        self.websocket_sender = Some(sender);
    }

    /// Start the periodic logging data sync service
    pub async fn start_sync_service(&self) -> Result<(), AppError> {
        if self
            .is_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return Err(AppError::ServiceError(
                "Logging data service is already running".to_string(),
            ));
        }

        // Use unified logging - remove duplicate console logs
        use crate::logging::logger::ServiceLogger;
        let mut logger =
            ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());

        logger.info(&format!(
            "?? Starting T3000 LOGGING_DATA sync service with {}-second intervals",
            self.config.sync_interval_secs
        ));
        logger.info("? Running immediate sync on startup, then continuing with periodic sync...");

        // Write a startup entry immediately to local SQLite so the Activity Log
        // is never empty right after the binary starts.  SERVER_EVENT always
        // goes to local SQLite regardless of center-DB mode.
        let server_cfg = crate::ini_config::read_server_db_config_auto();
        let center_db_note = if server_cfg.enabled {
            format!("center_db=enabled role={}", server_cfg.role)
        } else {
            "center_db=disabled (standalone)".to_string()
        };
        crate::server_db::sync_health::ensure_app_log_table(&self.db).await;
        crate::logging::service::emit_app_log(
            &self.db,
            "info",
            "STARTUP",
            Some("ffi_sync"),
            None,
            "FFI sync service started → waiting for T3000.exe initialization",
            Some(&format!(
                "sync_interval_secs={} {}",
                self.config.sync_interval_secs, center_db_note
            )),
        )
        .await;

        let mut config = self.config.clone(); // Make config mutable for dynamic reload
        let is_running = self.is_running.clone();
        // Clone the already-open local DB connection so we can write startup log
        // entries from inside the spawn without needing to re-establish (which
        // returns Box<dyn Error>, not Send, and would fail tokio::spawn).
        let spawn_db = self.db.clone();

        tokio::spawn(async move {
            // Create logger for the spawned task
            let mut task_logger = ServiceLogger::ffi()
                .unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());

            // DELAY: Wait 30 seconds on first startup to let T3000.exe fully initialize.
            // HandleWebViewMsg accesses g_Input_data[panel_id] and g_Output_data[panel_id]
            // which are only populated in CDialogCM5_BacNet::OnInitialUpdate(). That runs
            // after m_pMainWnd is set, so IsAppInitialized() alone does not guarantee
            // these vectors are ready. Calling too early causes a C++ "vector subscript
            // out of range" assertion that crashes the application.
            task_logger.info("?? Waiting 30 seconds for T3000.exe to fully initialize (g_Input_data/g_Output_data must be populated)...");
            sleep(Duration::from_secs(30)).await;
            task_logger.info("? Initialization delay completed, starting sync...");

            // Write a "T3000.exe ready" entry to local SQLite → this appears in the
            // Activity Log before the first full sync cycle lands in MSSQL.
            // Uses the pre-cloned connection captured before the spawn (avoids
            // re-establishing, which is not Send).
            crate::logging::service::emit_app_log(
                &spawn_db,
                "info",
                "STARTUP",
                Some("ffi_sync"),
                None,
                "T3000.exe initialization complete → starting first sync cycle",
                None,
            )
            .await;

            // Run immediate sync on startup with full rediscovery
            task_logger.info("?? Performing immediate startup sync with full rediscovery...");
            let startup_sync_ok = if let Err(e) = Self::sync_logging_data_static(config.clone()).await {
                task_logger.error(&format!("? Immediate startup sync failed: {}", e));
                // Also log critical errors to Initialize category
                if let Ok(mut init_logger) = ServiceLogger::initialize() {
                    init_logger.error(&format!("Immediate startup sync failed: {}", e));
                }
                false
            } else {
                task_logger.info("? Immediate startup sync completed successfully");
                true
            };

            // Sync trendlog configurations for all devices (ONE-TIME at startup)
            // Spawned as a background task so it never blocks the periodic sync loop.
            task_logger.info("?? Spawning one-time trendlog configuration sync in background...");
            tokio::spawn(async move {
                if let Err(e) = Self::sync_all_trendlog_configs().await {
                    let mut bg_logger = ServiceLogger::ffi()
                        .unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
                    bg_logger.error(&format!("? Background trendlog config sync failed: {}", e));
                }
            });

            // If startup sync failed, retry once after a short delay before entering the normal 900s cycle.
            // This avoids waiting 900s when T3000 just needed a bit more time to initialize.
            if !startup_sync_ok && is_running.load(Ordering::Relaxed) {
                task_logger.info("?? Startup sync failed — retrying in 60 seconds (short retry before normal 900s cycle)...");
                sleep(Duration::from_secs(60)).await;
                if is_running.load(Ordering::Relaxed) {
                    task_logger.info("?? Short retry: Calling sync_logging_data_static...");
                    if let Err(e) = Self::sync_logging_data_static(config.clone()).await {
                        task_logger.error(&format!("? Short retry sync also failed: {}", e));
                    } else {
                        task_logger.info("? Short retry sync succeeded");
                    }
                }
            }

            // Continue with periodic sync loop (TWO-TIER sync)
            let mut cycle_count: u64 = 0;
            while is_running.load(Ordering::Relaxed) {
                cycle_count += 1;
                task_logger.info(&format!("?? [CYCLE #{}] Periodic sync loop iteration started", cycle_count));

                // Write heartbeat to SQLite so we can confirm the loop is alive
                crate::logging::service::emit_app_log(
                    &spawn_db, "info", "POLL", Some("ffi_sync"), None,
                    &format!("[CYCLE #{}] Loop iteration started", cycle_count),
                    None,
                ).await;

                // Reload sync intervals from database before each sleep cycle (dynamic configuration)
                let current_sync_interval = Self::reload_sync_interval_from_db()
                    .await
                    .unwrap_or(config.sync_interval_secs);
                let current_rediscover_interval = Self::reload_rediscover_interval_from_db()
                    .await
                    .unwrap_or(3600);

                // Log if sync interval changed
                if current_sync_interval != config.sync_interval_secs {
                    let old_interval = config.sync_interval_secs;
                    task_logger.info(&format!(
                        "?? Sync interval updated: {}s ({} min) → {}s ({} min)",
                        config.sync_interval_secs,
                        config.sync_interval_secs / 60,
                        current_sync_interval,
                        current_sync_interval / 60
                    ));
                    config.sync_interval_secs = current_sync_interval;
                    // Activity Log: interval change
                    let new_interval = current_sync_interval;
                    tokio::spawn(async move {
                        if let Ok(db) = establish_t3_device_connection().await.map_err(|e| e.to_string()) {
                            crate::logging::service::emit_app_log(
                                &db, "info", "POLL", Some("ffi_sync"), None,
                                &format!("Sync interval changed: {}s -> {}s", old_interval, new_interval),
                                None,
                            ).await;
                        }
                    });
                }

                // Update rediscover interval in state
                {
                    let mut interval = REDISCOVER_INTERVAL_SECS.write().await;
                    if *interval != current_rediscover_interval {
                        task_logger.info(&format!(
                            "?? Rediscover interval updated: {}s ({} min) → {}s ({} min)",
                            *interval,
                            *interval / 60,
                            current_rediscover_interval,
                            current_rediscover_interval / 60
                        ));
                        *interval = current_rediscover_interval;
                    }
                }

                // Sleep until next sync interval
                task_logger.info(&format!(
                    "? Waiting {} seconds until next sync cycle",
                    config.sync_interval_secs
                ));
                sleep(Duration::from_secs(config.sync_interval_secs)).await;

                crate::logging::service::emit_app_log(
                    &spawn_db, "info", "POLL", Some("ffi_sync"), None,
                    &format!("[CYCLE #{}] Sleep done, calling sync", cycle_count),
                    None,
                ).await;

                // Perform periodic logging data sync → errors are logged but never stop the service
                if is_running.load(Ordering::Relaxed) {
                    crate::logging::service::emit_app_log(
                        &spawn_db, "info", "POLL", Some("ffi_sync"), None,
                        &format!("[CYCLE #{}] Calling sync_logging_data_static", cycle_count),
                        None,
                    ).await;
                    if let Err(e) = Self::sync_logging_data_static(config.clone()).await {
                        task_logger.error(&format!("? [CYCLE #{}] Periodic sync failed: {} — will retry next cycle", cycle_count, e));
                    } else {
                        task_logger.info(&format!("? [CYCLE #{}] Sync cycle completed — sleeping {}s", cycle_count, config.sync_interval_secs));
                    }
                } else {
                    crate::logging::service::emit_app_log(
                        &spawn_db, "warn", "POLL", Some("ffi_sync"), None,
                        &format!("[CYCLE #{}] is_running became false → exiting loop", cycle_count),
                        None,
                    ).await;
                }
            }

            crate::logging::service::emit_app_log(
                &spawn_db, "warn", "POLL", Some("ffi_sync"), None,
                "FFI sync service loop exited",
                None,
            ).await;
            task_logger.info("?? T3000 LOGGING_DATA sync service stopped (is_running=false)");
        });

        Ok(())
    }

    /// Stop the periodic sync service
    pub fn stop_sync_service(&self) {
        self.is_running.store(false, Ordering::Relaxed);

        // Use unified logging
        let mut logger =
            ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
        logger.info("Stopping T3000 LOGGING_DATA sync service");
    }

    /// Test the direct T3000 HandleWebViewMsg integration
    pub async fn test_direct_integration(&self) -> Result<String, AppError> {
        let mut logger =
            ServiceLogger::ffi().unwrap_or_else(|_| ServiceLogger::new("fallback_ffi").unwrap());
        logger.info("?? Testing direct T3000 HandleWebViewMsg integration");

        // Call the direct FFI function with default values (panel 1, serial 0 means fetch first device)
        let result = Self::get_logging_data_via_direct_ffi(&self.config, 1, 0).await?;

        // Log test results
        let is_real_data =
            !result.contains("Test Device") && !result.contains("test") && !result.contains("mock");

        if is_real_data {
            logger.info("?? SUCCESS: Direct integration returned REAL device data!");
        } else {
            logger.warn("??  WARNING: Direct integration still returns test data");
        }

        Ok(result)
    }

    /// Check if the service is currently running
    pub fn is_running(&self) -> bool {
        self.is_running.load(Ordering::Relaxed)
    }

    /// Perform one-time logging data sync (can be called independently)
    pub async fn sync_once(&self) -> Result<(), AppError> {
        Self::sync_logging_data_static(self.config.clone()).await
    }

    /// Reload sync interval from APPLICATION_CONFIG table (dynamic configuration)
    /// This allows changing the sync interval without restarting the service
    pub(crate) async fn reload_sync_interval_from_db() -> Result<u64, AppError> {
        use crate::entity::application_settings;

        let db = establish_t3_device_connection().await?;

        // Query APPLICATION_CONFIG for ffi.sync_interval_secs
        let config = application_settings::Entity::find()
            .filter(application_settings::Column::ConfigKey.eq("ffi.sync_interval_secs"))
            .one(&db)
            .await
            .map_err(|e| {
                AppError::DatabaseError(format!("Failed to query sync interval: {}", e))
            })?;

        match config {
            Some(cfg) => {
                // Parse config_value as JSON to handle both Number and String formats
                // New format: 300 (JSON number)
                // Old format: "300" (JSON string with quotes)
                let json_value: serde_json::Value = serde_json::from_str(&cfg.config_value)
                    .unwrap_or_else(|_| {
                        // Fallback: treat as plain string if not valid JSON
                        serde_json::Value::String(cfg.config_value.clone())
                    });

                let interval = match json_value {
                    serde_json::Value::Number(n) => n
                        .as_u64()
                        .ok_or_else(|| AppError::ParseError("Invalid number format".to_string()))?,
                    serde_json::Value::String(s) => s.parse::<u64>().map_err(|_| {
                        AppError::ParseError(format!("Invalid string number: {}", s))
                    })?,
                    _ => {
                        return Err(AppError::ParseError(
                            "Invalid config value type".to_string(),
                        ));
                    }
                };

                Ok(interval)
            }
            None => {
                // Config not found, return default
                Ok(300) // 5 minutes default
            }
        }
    }

    pub(crate) async fn reload_rediscover_interval_from_db() -> Result<u64, AppError> {
        use crate::entity::application_settings;

        let db = establish_t3_device_connection().await?;

        // Query APPLICATION_CONFIG for rediscover.interval_secs
        let config = application_settings::Entity::find()
            .filter(application_settings::Column::ConfigKey.eq("rediscover.interval_secs"))
            .one(&db)
            .await
            .map_err(|e| {
                AppError::DatabaseError(format!("Failed to query rediscover interval: {}", e))
            })?;

        match config {
            Some(cfg) => {
                // Parse config_value as JSON to handle both Number and String formats
                // New format: 3600 (JSON number)
                // Old format: "3600" (JSON string with quotes)
                let json_value: serde_json::Value = serde_json::from_str(&cfg.config_value)
                    .unwrap_or_else(|_| {
                        // Fallback: treat as plain string if not valid JSON
                        serde_json::Value::String(cfg.config_value.clone())
                    });

                let interval = match json_value {
                    serde_json::Value::Number(n) => n
                        .as_u64()
                        .ok_or_else(|| AppError::ParseError("Invalid number format".to_string()))?,
                    serde_json::Value::String(s) => s.parse::<u64>().map_err(|_| {
                        AppError::ParseError(format!("Invalid string number: {}", s))
                    })?,
                    _ => {
                        return Err(AppError::ParseError(
                            "Invalid config value type".to_string(),
                        ));
                    }
                };

                Ok(interval)
            }
            None => {
                // Config not found, return default
                Ok(3600) // 1 hour default
            }
        }
    }

    /// Check if we should perform a full rediscovery (GET_PANELS_LIST)
    /// Returns true if:
    /// - Never performed rediscovery before (LAST_REDISCOVER_TIME is None)
    /// - Elapsed time since last rediscovery >= REDISCOVER_INTERVAL_SECS
    pub(crate) async fn should_rediscover() -> bool {
        let last_rediscover = LAST_REDISCOVER_TIME.read().await;
        let interval_secs = *REDISCOVER_INTERVAL_SECS.read().await;

        match *last_rediscover {
            None => {
                // Never performed rediscovery, do it now
                true
            }
            Some(last_time) => {
                let now = Utc::now();
                let elapsed_secs = (now - last_time).num_seconds() as u64;

                elapsed_secs >= interval_secs
            }
        }
    }

    /// Update the cached device list after a successful GET_PANELS_LIST operation
    pub(crate) async fn update_cached_device_list(device_list: Vec<PanelInfo>) {
        let mut cache = CACHED_DEVICE_LIST.write().await;
        *cache = Some(device_list);
    }

    /// Get the cached device list
    /// Returns error if cache is empty (rediscovery needed)
    pub(crate) async fn get_cached_device_list() -> Result<Vec<PanelInfo>, AppError> {
        let cache = CACHED_DEVICE_LIST.read().await;
        match cache.as_ref() {
            Some(list) => Ok(list.clone()),
            None => Err(AppError::NotFound(
                "Device list cache is empty, rediscovery required".to_string(),
            )),
        }
    }

    /// Update the last rediscovery timestamp to current time
    pub(crate) async fn update_last_rediscover_time() {
        let mut last_time = LAST_REDISCOVER_TIME.write().await;
        *last_time = Some(Utc::now());
    }

    pub(crate) fn panel_identity(panel: &PanelInfo) -> String {
        let oi = panel
            .object_instance
            .map(|v| v.to_string())
            .unwrap_or_else(|| "None".to_string());
        format!(
            "SN-{} Panel#{} OI={} Name='{}'",
            panel.serial_number, panel.panel_number, oi, panel.panel_name
        )
    }

    /// Compare cached panel mapping to a fresh GET_PANELS_LIST result.
    /// Returns human-readable drift details that should be treated as hard failures.
    pub(crate) fn collect_panel_mapping_drift(cached: &[PanelInfo], discovered: &[PanelInfo]) -> Vec<String> {
        let mut drift: Vec<String> = Vec::new();

        for cached_panel in cached {
            let discovered_panel = discovered
                .iter()
                .find(|p| p.serial_number == cached_panel.serial_number);

            match discovered_panel {
                Some(found) => {
                    if found.panel_number != cached_panel.panel_number
                        || found.object_instance != cached_panel.object_instance
                    {
                        drift.push(format!(
                            "SN-{} mapping drift: cached(panel={}, oi={:?}) -> discovered(panel={}, oi={:?})",
                            cached_panel.serial_number,
                            cached_panel.panel_number,
                            cached_panel.object_instance,
                            found.panel_number,
                            found.object_instance
                        ));
                    }
                }
                None => {
                    drift.push(format!(
                        "Cached device missing from discovery: {}",
                        Self::panel_identity(cached_panel)
                    ));
                }
            }
        }

        for discovered_panel in discovered {
            let exists_in_cache = cached
                .iter()
                .any(|p| p.serial_number == discovered_panel.serial_number);
            if !exists_in_cache {
                drift.push(format!(
                    "New device found in discovery: {}",
                    Self::panel_identity(discovered_panel)
                ));
            }
        }

        drift
    }

}
