pub mod routes;
pub mod services;
// Renamed modules: `building_db` (was t3000_building_db) and `device_tree` (was
// t3000_tree). The old names stay as aliases so existing imports keep resolving.
pub mod building_db;            // Building (ALL_NODE) device import from the device database
pub use self::building_db as t3000_building_db; // legacy path
pub mod device_tree;            // In-memory device tree via FFI export (no DB, no I/O)
pub use self::device_tree as t3000_tree; // legacy path
pub mod constants;              // T3000 Constants for TRENDLOG_DATA fields (DataSource, CreatedBy)
pub mod points_service;         // T3000 Points Management Service (input, output, variable points)
pub mod schedules_service;      // T3000 Schedules Management Service
pub mod programs_service;       // T3000 Programs Management Service
pub mod trendlogs_service;      // T3000 Trendlogs Management Service
pub mod trendlog_ffi_service;   // T3000 TrendLog FFI Service for complete info retrieval
pub mod trendlog_monitor_service; // Lightweight service for new C++ trendlog export functions
// pub mod ffi_test_helper;     // Moved to tests/ - FFI diagnostic endpoints (used by public/ffi-test.html)
pub mod trendlog_data_service;  // T3000 TrendLog Historical Data Service (TRENDLOG_DATA table)
pub mod trendlog_parent_cache;  // Parent ID cache for split-table optimization
pub mod migrate_trendlog_split; // Migration script for TRENDLOG_DATA split-table optimization
pub mod sync_writer;          // SyncWriter — direct-to-centerDB or local SQLite abstraction for FFI sync
// Renamed FFI modules (`ffi_sync_service` / `ffi_api_service`); the historical
// `t3_ffi_*` names stay as aliases so existing imports keep resolving.
pub mod ffi_sync_service;  // MAIN SERVICE - Primary FFI & Sync integration service (collects ALL data)
pub use self::ffi_sync_service as t3_ffi_sync_service; // legacy path
pub mod ffi_api_service;     // FFI API Service - HTTP API endpoints with FFI integration (same JSON as WebSocket)
pub use self::ffi_api_service as t3_ffi_api_service; // legacy path
pub mod trendlog_webmsg_service; // T3000 TrendLog via HandleWebViewMsg (working approach instead of direct FFI)
pub mod websocket_handler;  //  MOVED EARLY - Must initialize before route modules for proper logging
pub mod action17_refresh_helper; // Shared lookup for Action 17 panelId/objectinstance payloads
pub mod write_guard;            // Rules shared by every full-record write (never blank a stored value)
// ---------------------------------------------------------------------------
// Route modules. The files live in `routes/` and are declared in `routes.rs`;
// they are re-exported here so every historical `crate::t3_device::<name>_routes::…`
// import keeps resolving.
// ---------------------------------------------------------------------------
pub use self::routes::{
    alarms_update_routes,
    alarm_refresh_routes,
    arrays_refresh_routes,
    arrays_update_routes,
    conversion_tables_refresh_routes,
    conversion_tables_update_routes,
    custom_units_refresh_routes,
    custom_units_update_routes,
    email_settings_routes,
    expansion_io_routes,
    graphics_batch_routes,
    graphics_refresh_routes,
    graphics_update_routes,
    holidays_batch_routes,
    holidays_update_routes,
    holiday_refresh_routes,
    input_batch_routes,
    input_refresh_routes,
    input_update_routes,
    output_batch_routes,
    output_refresh_routes,
    output_update_routes,
    pid_batch_routes,
    pid_controllers_update_routes,
    pid_loop_refresh_routes,
    point_sets_routes,
    programs_batch_routes,
    programs_update_routes,
    program_refresh_routes,
    schedules_batch_routes,
    schedules_update_routes,
    schedule_refresh_routes,
    settings_routes,
    specialized_routes,
    trendlog_enhanced_routes,
    trendlog_monitor_routes,
    trendlog_refresh_routes,
    trendlog_webmsg_routes,
    users_refresh_routes,
    users_update_routes,
    variable_batch_routes,
    variable_refresh_routes,
    variable_update_routes,
};
