pub mod routes;
pub mod services;
pub mod building_db;            // Building (ALL_NODE) device import from the device database
pub mod device_tree;            // In-memory device tree via FFI export (no DB, no I/O)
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
pub mod ffi_sync_service;  // MAIN SERVICE - Primary FFI & Sync integration service (collects ALL data)
pub mod ffi_api_service;     // FFI API Service - HTTP API endpoints with FFI integration (same JSON as WebSocket)
pub mod trendlog_webmsg_service; // T3000 TrendLog via HandleWebViewMsg (working approach instead of direct FFI)
pub mod websocket_handler;  //  MOVED EARLY - Must initialize before route modules for proper logging
pub mod action17_refresh_helper; // Shared lookup for Action 17 panelId/objectinstance payloads
pub mod write_guard;            // Rules shared by every full-record write (never blank a stored value)
