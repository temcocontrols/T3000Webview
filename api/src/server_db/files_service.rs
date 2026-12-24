use super::*;

/// Database Files Service
///
/// Manages database file operations and metadata
pub struct DatabaseFilesService;

impl DatabaseFilesService {
    /// Get list of all database files
    pub async fn get_files(db: &DatabaseConnection) -> Result<Vec<database_files::DatabaseFileInfo>> {
        let files = database_files::Entity::find()
            .order_by_desc(database_files::Column::CreatedAt)
            .all(db)
            .await?;

        Ok(files.into_iter()
            .map(database_files::DatabaseFileInfo::from_model)
            .collect())
    }

    /// Delete specific database file
    pub async fn delete_file(db: &DatabaseConnection, file_id: i32) -> Result<bool> {
        let file = database_files::Entity::find_by_id(file_id)
            .one(db)
            .await?;

        match file {
            Some(file_model) => {
                // Don't delete active files
                if file_model.is_active {
                    return Err(crate::error::Error::ValidationError(
                        format!("Cannot delete active database file '{}'. Only inactive files can be deleted for safety.", file_model.file_name)
                    ));
                }

                // Delete file record
                database_files::Entity::delete_by_id(file_id).exec(db).await?;

                // Try to delete the actual file from filesystem
                let file_path = get_t3000_database_path().join(&file_model.file_name);
                if file_path.exists() {
                    if let Err(e) = std::fs::remove_file(&file_path) {
                        crate::logging::service::emit_app_log(
                            db,
                            "warn",
                            "MAINTENANCE",
                            Some("db_files"),
                            None,
                            "Failed to delete DB file from filesystem",
                            Some(&format!("file_name={}, error={}", file_model.file_name, e)),
                        )
                        .await;
                        // Continue anyway since database record is deleted
                    }
                }

                // Also delete associated WAL and SHM files
                let wal_path = file_path.with_extension("db-wal");
                let shm_path = file_path.with_extension("db-shm");

                if wal_path.exists() {
                    if let Err(e) = std::fs::remove_file(&wal_path) {
                        crate::logging::service::emit_app_log(
                            db,
                            "warn",
                            "MAINTENANCE",
                            Some("db_files"),
                            None,
                            "Failed to delete WAL file",
                            Some(&format!("file_name={}, error={}", file_model.file_name, e)),
                        )
                        .await;
                    }
                }

                if shm_path.exists() {
                    if let Err(e) = std::fs::remove_file(&shm_path) {
                        crate::logging::service::emit_app_log(
                            db,
                            "warn",
                            "MAINTENANCE",
                            Some("db_files"),
                            None,
                            "Failed to delete SHM file",
                            Some(&format!("file_name={}, error={}", file_model.file_name, e)),
                        )
                        .await;
                    }
                }

                crate::logging::service::emit_app_log(
                    db,
                    "info",
                    "MAINTENANCE",
                    Some("db_files"),
                    None,
                    "Database file deleted",
                    Some(&format!("file_name={}", file_model.file_name)),
                )
                .await;
                Ok(true)
            }
            None => Ok(false)
        }
    }

    /// Helper function to check if database file's data dates indicate it's too old for retention
    /// Uses the actual start_date and end_date fields from the database record
    fn is_file_data_old(file: &database_files::Model, retention_days: i32) -> bool {
        let cutoff_date = (Utc::now() - Duration::days(retention_days as i64)).naive_utc();

        // Check if the file has date information
        if let Some(end_date) = file.end_date {
            // If the file's end_date is older than retention period, it's eligible for cleanup
            return end_date < cutoff_date;
        }

        if let Some(start_date) = file.start_date {
            // If only start_date is available, use that for comparison
            return start_date < cutoff_date;
        }

        // If no date fields are set, don't cleanup based on data dates
        false
    }

    /// Cleanup old database files based on retention policy
    /// Uses both CreatedAt timestamp AND data date ranges from database records for accurate cleanup
    pub async fn cleanup_old_files(
        db: &DatabaseConnection,
        retention_days: i32
    ) -> Result<CleanupResult> {
        let cutoff_date = Utc::now() - Duration::days(retention_days as i64);

        // Get all inactive files that are candidates for cleanup
        let candidate_files = database_files::Entity::find()
            .filter(database_files::Column::IsActive.eq(false))
            .all(db)
            .await?;

        // Filter files based on BOTH CreatedAt AND data date ranges from database records
        let old_files: Vec<_> = candidate_files.into_iter()
            .filter(|file| {
                // Check CreatedAt timestamp (original logic)
                let created_too_old = file.created_at < cutoff_date.naive_utc();

                // Check data date ranges from database fields (new improved logic)
                let data_too_old = Self::is_file_data_old(file, retention_days);

                // File is eligible for cleanup if EITHER condition is true
                created_too_old || data_too_old
            })
            .collect();

        let mut files_deleted = 0;
        let mut records_removed = 0;
        let mut bytes_freed = 0;
        let mut deleted_files = Vec::new();

        for file in &old_files {
            records_removed += file.record_count;
            bytes_freed += file.file_size_bytes;
            files_deleted += 1;
            deleted_files.push(file.file_name.clone());

            // Delete file record
            database_files::Entity::delete_by_id(file.id).exec(db).await?;

            // Try to delete the actual file from filesystem using the correct T3000 runtime folder
            let runtime_db_path = get_t3000_database_path().join(&file.file_name);

            if runtime_db_path.exists() {
                if let Err(_e) = std::fs::remove_file(&runtime_db_path) {
                    // Silently continue if file deletion fails
                }
            }
        }

        // Format space saved in human-readable format
        let space_saved = CleanupResult::format_bytes(bytes_freed);
        let message = if files_deleted > 0 {
            format!("Successfully cleaned up {} old database files", files_deleted)
        } else {
            "No old files found to clean up".to_string()
        };

        Ok(CleanupResult {
            files_deleted,
            space_saved,
            space_saved_bytes: bytes_freed,
            deleted_files,
            message,
            records_removed,
        })
    }

    /// Cleanup all database files (except active ones)
    pub async fn cleanup_all_files(db: &DatabaseConnection) -> Result<CleanupResult> {
        let files_to_delete = database_files::Entity::find()
            .filter(database_files::Column::IsActive.eq(false))
            .all(db)
            .await?;

        let mut files_deleted = 0;
        let mut records_removed = 0;
        let mut bytes_freed = 0;
        let mut deleted_files = Vec::new();

        for file in &files_to_delete {
            records_removed += file.record_count;
            bytes_freed += file.file_size_bytes;
            files_deleted += 1;
            deleted_files.push(file.file_name.clone());

            // Delete file record
            database_files::Entity::delete_by_id(file.id).exec(db).await?;

            // Try to delete the actual file from filesystem using the correct T3000 runtime folder
            let runtime_db_path = get_t3000_database_path().join(&file.file_name);

            if runtime_db_path.exists() {
                if let Err(_e) = std::fs::remove_file(&runtime_db_path) {
                    // Silently continue if file deletion fails
                }
            }

            // Also delete associated WAL and SHM files
            let wal_path = runtime_db_path.with_extension("db-wal");
            let shm_path = runtime_db_path.with_extension("db-shm");

            if wal_path.exists() {
                std::fs::remove_file(&wal_path).ok();
            }

            if shm_path.exists() {
                std::fs::remove_file(&shm_path).ok();
            }
        }

        // Format space saved in human-readable format
        let space_saved = CleanupResult::format_bytes(bytes_freed);
        let message = if files_deleted > 0 {
            format!("Successfully cleaned up {} database files", files_deleted)
        } else {
            "No files found to clean up".to_string()
        };

        Ok(CleanupResult {
            files_deleted,
            space_saved,
            space_saved_bytes: bytes_freed,
            deleted_files,
            message,
            records_removed,
        })
    }

    /// Optimize/compact database files
    pub async fn optimize_database(db: &DatabaseConnection) -> Result<bool> {
        // Execute VACUUM command to compact SQLite database
        db.execute(Statement::from_string(
            DatabaseBackend::Sqlite,
            "VACUUM".to_string()
        )).await?;

        // Update file statistics after optimization
        Self::update_file_statistics(db).await?;

        Ok(true)
    }

    /// Update file statistics (size, record counts)
    pub async fn update_file_statistics(db: &DatabaseConnection) -> Result<()> {
        // This would implement actual file size calculation
        // For now, we'll just update the last_accessed_at timestamp

        database_files::Entity::update_many()
            .col_expr(database_files::Column::LastAccessedAt, Expr::value(Utc::now().naive_utc()))
            .exec(db)
            .await?;

        Ok(())
    }

    /// Get database statistics
    pub async fn get_statistics(db: &DatabaseConnection) -> Result<database_files::DatabaseStats> {
        let files = Self::get_files(db).await?;
        Ok(database_files::DatabaseStats::from_files(&files))
    }
}
