use sea_orm_migration::{async_trait::async_trait, prelude::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Adds `Description` and `Label` to SCHEDULES.
///
/// The desktop SCHEDULE dialog (BacnetWeeklyRoutine.cpp) shows two text columns
/// that the webview table never carried: "Full Label" (C++ `description`) and
/// "Label" (C++ `label`). Without them the web grid cannot show the same rows.
///
/// Same shape as `m20260812_add_lan_scan_fields`: `run_t3_device_migrations()`
/// drops `seaql_migrations` and re-runs every migration on each startup, so
/// every statement has to be idempotent — SQLite has no
/// `ADD COLUMN IF NOT EXISTS`, hence the ignored duplicate-column error.
#[async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        for sql in [
            "ALTER TABLE SCHEDULES ADD COLUMN Description TEXT",
            "ALTER TABLE SCHEDULES ADD COLUMN Label TEXT",
        ] {
            let _ = db.execute_unprepared(sql).await;
        }

        Ok(())
    }
}
