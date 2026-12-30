use sea_orm_migration::{async_trait::async_trait, prelude::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Adds `Description` to REMOTE_POINTS.
///
/// The desktop Network Point window (BacnetRemotePoint.cpp) shows a Description
/// column resolved from the sub-device's product id and register number using the
/// C++ address tables (TSTAT_6_ADDRESS / TSTAT_5EH_LCD_ADDRESS / T3_6CT / T3_RTD /
/// T3_8I13O). Only the panel has those tables, so the FFI read returns the text and
/// it is stored here with the rest of the record.
///
/// Same shape as `m20261229_add_holidays_description_label_dates`:
/// `run_t3_device_migrations()` drops `seaql_migrations` and re-runs every migration
/// on each startup, so every statement has to be idempotent — SQLite has no
/// `ADD COLUMN IF NOT EXISTS`, hence the ignored duplicate-column error.
#[async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        let _ = db
            .execute_unprepared("ALTER TABLE REMOTE_POINTS ADD COLUMN Description TEXT")
            .await;

        Ok(())
    }
}
