//! Database Management Module
//!
//! Comprehensive database management system including:
//! - Application settings storage (localStorage replacement)
//! - Database partitioning and cleanup
//! - Size monitoring and optimization
//! - Automated maintenance tasks

use sea_orm::*;
use sea_orm::prelude::Expr;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use chrono::{DateTime, Utc, Duration};

use crate::constants::get_t3000_database_path;
use crate::entity::{application_settings, database_partitions, database_partition_config, database_files};
use crate::error::Result;
use std::sync::{Arc, RwLock};

pub mod endpoints;
pub mod config_api;
pub mod partition_monitor_service;
pub mod partition_query_service;
pub mod data_sync_service;
pub mod data_sync_endpoints;
pub mod sync_health;
pub mod db_backend_config;
pub mod db_backend_routes;
pub mod mssql_queries;
pub mod mssql_generic_crud;
pub mod mssql_trendlog_service;
pub mod network_scan;
pub mod registry_service;
pub mod config_service;   // impl DatabaseConfigService (the struct stays here)
pub mod files_service;    // DatabaseFilesService (file operations / metadata)
pub use self::files_service::DatabaseFilesService; // keeps `server_db::DatabaseFilesService` valid

/// Partition metadata cache for faster queries
static PARTITION_CACHE: std::sync::OnceLock<Arc<RwLock<HashMap<String, PartitionMetadata>>>> = std::sync::OnceLock::new();

#[derive(Debug, Clone)]
pub struct PartitionMetadata {
    pub partition_id: String,
    pub file_path: String,
    pub start_date: DateTime<Utc>,
    pub end_date: DateTime<Utc>,
    pub record_count: i64,
    pub is_active: bool,
}

/// Partitioning configuration with overlap and retention settings
#[derive(Debug, Clone)]
pub struct PartitioningRuntimeConfig {
    pub overlap_hours: i32,           // Default: 24 (keep 24h in main DB)
    pub max_partitions: i32,          // Default: 30 (retention limit)
    pub check_interval_hours: i32,    // Default: 4 (background check every 4h)
    pub archive_folder: String,       // Default: "Archive" subfolder
    pub enable_caching: bool,         // Default: true (cache partition metadata)
}

impl Default for PartitioningRuntimeConfig {
    fn default() -> Self {
        Self {
            overlap_hours: 24,
            max_partitions: 30,
            check_interval_hours: 4,
            archive_folder: "Archive".to_string(),
            enable_caching: true,
        }
    }
}

/// Result of period transition and partition rotation
#[derive(Debug, Serialize, Deserialize)]
#[derive(Default)]
pub struct PartitionTransitionResult {
    pub period_changed: bool,
    pub current_period: String,
    pub previous_period: String,
    pub partitions_created: i32,
    pub data_migrated_mb: i32,
    pub overlap_maintained: bool,
    pub errors: Vec<String>,
}


/// Smart query execution plan for historical data queries
#[derive(Debug, Clone)]
pub struct SmartQueryPlan {
    pub query_main_db: bool,
    pub partition_files: Vec<PartitionMetadata>,
    pub estimated_records: i64,
    pub cache_hit: bool,
}

/// Application Configuration Service
pub struct ApplicationConfigService;

impl ApplicationConfigService {
    /// Get configuration by key
    pub async fn get_config(
        db: &DatabaseConnection,
        key: &str,
        user_id: Option<i32>,
        device_serial: Option<String>,
        panel_id: Option<i32>,
    ) -> Result<Option<application_settings::Model>> {
        let mut query = application_settings::Entity::find()
            .filter(application_settings::Column::ConfigKey.eq(key));

        if let Some(uid) = user_id {
            query = query.filter(application_settings::Column::UserId.eq(uid));
        } else {
            query = query.filter(application_settings::Column::UserId.is_null());
        }

        if let Some(serial) = device_serial {
            query = query.filter(application_settings::Column::DeviceSerial.eq(serial));
        } else {
            query = query.filter(application_settings::Column::DeviceSerial.is_null());
        }

        if let Some(pid) = panel_id {
            query = query.filter(application_settings::Column::PanelId.eq(pid));
        } else {
            query = query.filter(application_settings::Column::PanelId.is_null());
        }

        Ok(query.one(db).await?)
    }

    /// Set configuration value
    pub async fn set_config(
        db: &DatabaseConnection,
        key: String,
        value: serde_json::Value,
        user_id: Option<i32>,
        device_serial: Option<String>,
        panel_id: Option<i32>,
        version: Option<String>,
    ) -> Result<application_settings::Model> {
        let config_type = match &value {
            serde_json::Value::String(_) => "string".to_string(),
            serde_json::Value::Number(_) => "number".to_string(),
            serde_json::Value::Bool(_) => "boolean".to_string(),
            _ => "json".to_string(),
        };

        let existing = Self::get_config(db, &key, user_id, device_serial.clone(), panel_id).await?;

        if let Some(existing_config) = existing {
            // Update existing config
            let mut active_model: application_settings::ActiveModel = existing_config.into();
            active_model.config_value = Set(value.to_string());
            active_model.config_type = Set(config_type);
            active_model.version = Set(version);
            active_model.updated_at = Set(Utc::now().naive_utc());
            Ok(active_model.update(db).await?)
        } else {
            // Create new config
            let new_config = application_settings::ActiveModel {
                config_key: Set(key),
                config_value: Set(value.to_string()),
                config_type: Set(config_type),
                user_id: Set(user_id),
                device_serial: Set(device_serial),
                panel_id: Set(panel_id),
                version: Set(version),
                is_system: Set(false),
                created_at: Set(Utc::now().naive_utc()),
                updated_at: Set(Utc::now().naive_utc()),
                ..Default::default()
            };
            Ok(new_config.insert(db).await?)
        }
    }

    /// Backward compatibility: Get setting using old category.key format
    pub async fn get_setting(
        db: &DatabaseConnection,
        category: &str,
        setting_key: &str,
        user_id: Option<i32>,
        device_serial: Option<String>,
    ) -> Result<Option<application_settings::Model>> {
        // Convert old category.key format to new unified key
        let key = format!("{}.{}", category, setting_key);
        Self::get_config(db, &key, user_id, device_serial, None).await
    }

    /// Backward compatibility: Set setting using old category.key format
    pub async fn set_setting(
        db: &DatabaseConnection,
        category: String,
        setting_key: String,
        value: serde_json::Value,
        user_id: Option<i32>,
        device_serial: Option<String>,
        version: Option<String>,
    ) -> Result<application_settings::Model> {
        // Convert old category.key format to new unified key
        let key = format!("{}.{}", category, setting_key);
        Self::set_config(db, key, value, user_id, device_serial, None, version).await
    }

    /// Get all settings for a category (prefix-based search)
    pub async fn get_category_settings(
        db: &DatabaseConnection,
        category: &str,
        user_id: Option<i32>,
        device_serial: Option<String>,
    ) -> Result<Vec<application_settings::Model>> {
        // Use prefix search with the new schema
        let prefix = format!("{}.", category);
        let mut query = application_settings::Entity::find()
            .filter(application_settings::Column::ConfigKey.like(format!("{}%", prefix)));

        if let Some(uid) = user_id {
            query = query.filter(application_settings::Column::UserId.eq(uid));
        } else {
            query = query.filter(application_settings::Column::UserId.is_null());
        }

        if let Some(serial) = device_serial {
            query = query.filter(application_settings::Column::DeviceSerial.eq(serial));
        } else {
            query = query.filter(application_settings::Column::DeviceSerial.is_null());
        }

        Ok(query.all(db).await?)
    }

    /// Migrate localStorage data to database
    pub async fn migrate_localstorage_data(
        db: &DatabaseConnection,
        localstorage_data: HashMap<String, serde_json::Value>,
    ) -> Result<i32> {
        let mut migrated_count = 0;

        for (key, value) in localstorage_data {
            let category = if key.starts_with("modbusRegister") {
                "modbusRegisterGridState".to_string()
            } else if key.starts_with("localSettings") {
                "localSettings".to_string()
            } else if key.starts_with("appState") {
                "appState".to_string()
            } else {
                "general".to_string()
            };

            let _ = Self::set_setting(
                db,
                category,
                key,
                value,
                None,
                None,
                Some("LOCALSTORAGE_MIGRATION".to_string()),
            ).await?;

            migrated_count += 1;
        }

        Ok(migrated_count)
    }
}

/// Database Partition Service
pub struct DatabasePartitionService;

impl DatabasePartitionService {
    /// Create a new partition
    pub async fn create_partition(
        db: &DatabaseConnection,
        table_name: String,
        partition_type: String,
        start_date: DateTime<Utc>,
        end_date: DateTime<Utc>,
    ) -> Result<database_partitions::Model> {
        let partition_identifier = match partition_type.as_str() {
            "DAILY" => start_date.format("%Y-%m-%d").to_string(),
            "WEEKLY" => start_date.format("%Y-W%U").to_string(),
            "MONTHLY" => start_date.format("%Y-%m").to_string(),
            _ => start_date.format("%Y-%m-%d").to_string(),
        };

        let new_partition = database_partitions::ActiveModel {
            table_name: Set(table_name),
            partition_type: Set(partition_type.clone()),
            partition_identifier: Set(partition_identifier),
            partition_start_date: Set(start_date.naive_utc()),
            partition_end_date: Set(end_date.naive_utc()),
            record_count: Set(0),
            size_bytes: Set(0),
            is_active: Set(true),
            is_archived: Set(false),
            retention_days: Set(Some(match partition_type.as_str() {
                "DAILY" => 30,
                "WEEKLY" => 84,
                "MONTHLY" => 365,
                _ => 30,
            })),
            auto_cleanup_enabled: Set(true),
            created_at: Set(Utc::now().naive_utc()),
            updated_at: Set(Utc::now().naive_utc()),
            ..Default::default()
        };

        Ok(new_partition.insert(db).await?)
    }

    /// Get all partitions for a table
    pub async fn get_table_partitions(
        db: &DatabaseConnection,
        table_name: &str,
    ) -> Result<Vec<database_partitions::Model>> {
        Ok(database_partitions::Entity::find()
            .filter(database_partitions::Column::TableName.eq(table_name))
            .order_by_desc(database_partitions::Column::PartitionStartDate)
            .all(db)
            .await?)
    }

    /// Update partition statistics
    pub async fn update_partition_stats(
        db: &DatabaseConnection,
        partition_id: i32,
        record_count: i64,
        size_bytes: i64,
    ) -> Result<database_partitions::Model> {
        let partition = database_partitions::Entity::find_by_id(partition_id)
            .one(db)
            .await?
            .ok_or(crate::error::Error::NotFound)?;

        let mut active_model: database_partitions::ActiveModel = partition.into();
        active_model.record_count = Set(record_count);
        active_model.size_bytes = Set(size_bytes);
        active_model.updated_at = Set(Utc::now().naive_utc());

        Ok(active_model.update(db).await?)
    }

    /// Archive old partitions based on retention policy
    pub async fn cleanup_old_partitions(db: &DatabaseConnection) -> Result<CleanupResult> {
        let partitions = database_partitions::Entity::find()
            .filter(database_partitions::Column::AutoCleanupEnabled.eq(true))
            .filter(database_partitions::Column::IsArchived.eq(false))
            .all(db)
            .await?;

        let mut touched = 0;

        let now = Utc::now().naive_utc();

        for partition in partitions {
            if let Some(retention_days) = partition.retention_days {
                let retention_date = now - Duration::days(retention_days as i64);

                if partition.partition_end_date < retention_date {
                    // Archive the partition
                    let mut active_model: database_partitions::ActiveModel = partition.clone().into();
                    active_model.is_archived = Set(true);
                    active_model.is_active = Set(false);
                    active_model.last_cleanup_at = Set(Some(now));
                    active_model.updated_at = Set(now);
                    active_model.update(db).await?;

                    // Archive the partition. Nothing is deleted yet: dropping the
                    // partition's tables is still unimplemented, so this must not
                    // report space or rows as freed.
                    let mut active_model: database_partitions::ActiveModel = partition.clone().into();
                    active_model.is_archived = Set(true);
                    active_model.is_active = Set(false);
                    active_model.last_cleanup_at = Set(Some(now));
                    active_model.updated_at = Set(now);
                    active_model.update(db).await?;

                    touched += 1;
                }
            }
        }

        let message = if touched > 0 {
            format!(
                "Archived {} old partition(s). No data was deleted - dropping archived \
                 partitions is not implemented, so no space was reclaimed.",
                touched
            )
        } else {
            "No old partitions found to clean up".to_string()
        };

        Ok(CleanupResult {
            files_deleted: 0,
            space_saved: CleanupResult::format_bytes(0),
            space_saved_bytes: 0,
            deleted_files: vec![],
            message,
            records_removed: 0,
        })
    }
}

/// Database size monitoring service
pub struct DatabaseSizeService;

impl DatabaseSizeService {
    /// Get database size statistics
    pub async fn get_database_stats(db: &DatabaseConnection) -> Result<DatabaseStats> {
        // Note: These queries are SQLite-specific
        // For other databases, the queries would need to be adapted

        let size_query = r#"
            SELECT page_count * page_size as size
            FROM pragma_page_count(), pragma_page_size()
        "#;

        let tables_query = r#"
            SELECT name,
                   (SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=m.name) as record_count
            FROM sqlite_master m
            WHERE type='table' AND name NOT LIKE 'sqlite_%'
        "#;

        // Execute raw SQL for database statistics
        let size_query_result = db.query_one(Statement::from_string(
            DatabaseBackend::Sqlite,
            size_query.to_string()
        )).await?
        .ok_or_else(|| crate::error::Error::DatabaseError("Failed to get database size".to_string()))?;

        let total_size: i64 = size_query_result.try_get("", "total_size")?;

        let table_stats: Vec<(String, i64)> = db.query_all(Statement::from_string(
            DatabaseBackend::Sqlite,
            tables_query.to_string()
        )).await?
        .into_iter()
        .map(|row| (
            row.try_get::<String>("", "name").unwrap_or_default(),
            row.try_get::<i64>("", "record_count").unwrap_or(0)
        ))
        .collect();

        Ok(DatabaseStats {
            total_size_bytes: total_size,
            table_stats,
            last_updated: Utc::now().naive_utc(),
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CleanupResult {
    #[serde(rename = "filesDeleted")]
    pub files_deleted: i32,
    #[serde(rename = "spaceSaved")]
    pub space_saved: String,
    #[serde(rename = "spaceSavedBytes")]
    pub space_saved_bytes: i64,
    #[serde(rename = "deletedFiles")]
    pub deleted_files: Vec<String>,
    pub message: String,
    #[serde(rename = "recordsRemoved")]
    pub records_removed: i64,
}

impl CleanupResult {
    fn format_bytes(bytes: i64) -> String {
        const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
        if bytes == 0 {
            return "0 B".to_string();
        }

        let size = bytes as f64;
        let i = (size.ln() / 1024_f64.ln()).floor() as usize;
        let i = i.min(UNITS.len() - 1);
        let formatted_size = size / 1024_f64.powi(i as i32);

        format!("{:.1} {}", formatted_size, UNITS[i])
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DatabaseStats {
    pub total_size_bytes: i64,
    pub table_stats: Vec<(String, i64)>,
    pub last_updated: chrono::NaiveDateTime,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LocalStorageMigrationRequest {
    pub data: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SettingRequest {
    pub category: String,
    pub key: String,
    pub value: serde_json::Value,
    pub user_id: Option<i32>,
    pub device_serial: Option<String>,
    pub panel_id: Option<i32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PartitionRequest {
    pub table_name: String,
    pub partition_type: String, // "DAILY", "WEEKLY", "MONTHLY"
    pub start_date: String,     // ISO 8601 format
    pub end_date: String,       // ISO 8601 format
}

#[derive(Debug, Default)]
pub struct ValidationResult {
    pub orphaned_records: i32,
    pub missing_files: i32,
    pub fixed_records: i32,
    pub created_files: i32,
}

/// Helper function to create SQLite database URLs that work on both Windows and Unix
fn create_sqlite_url(file_path: &std::path::Path) -> String {
    let path_str = file_path.to_string_lossy();
    if cfg!(windows) {
        // On Windows, handle long paths and normalize separators
        let normalized_path = path_str.replace("\\", "/");

        // Handle UNC paths and long paths on Windows
            let _path_length_warning = normalized_path.len() > 260;

        // Use proper SQLite URI format for Windows with mode=rwc to enable auto-create
        format!("sqlite:///{}?mode=rwc", normalized_path)
    } else {
        format!("sqlite://{}?mode=rwc", path_str)
    }
}

/// Helper function to format paths for SQLite ATTACH statements
pub fn format_path_for_attach(file_path: &std::path::Path) -> String {
    if cfg!(windows) {
        // On Windows, normalize the path and escape single quotes
        file_path.to_string_lossy().replace("\\", "/").replace("'", "''")
    } else {
        file_path.to_string_lossy().replace("'", "''")
    }
}

/// Trendlog Configuration Service
///
/// Manages database partitioning configuration and file management
pub struct DatabaseConfigService;


