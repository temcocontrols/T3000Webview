use sea_orm_migration::{async_trait::async_trait, prelude::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Adds `Description`, `Label` and `Dates` to HOLIDAYS.
///
/// The desktop HOLIDAY dialog (BacnetAnnualRoutine.cpp) shows two text columns the
/// webview table never carried — "Full Label" (C++ `description`, 20 chars) and
/// "Label" (C++ `label`, 8 chars) — plus the calendar date list, which on the panel
/// is a 46-byte day-of-year bitmap (C++ `gp_DayState[panel][index]`, written with
/// WRITEANNUALSCHEDULE_T3000). `Dates` stores that list in a readable form
/// ("01-01,12-25"), so the grid can show and edit it.
///
/// Same shape as `m20261229_add_schedules_description_label`: `run_t3_device_migrations()`
/// drops `seaql_migrations` and re-runs every migration on each startup, so every
/// statement has to be idempotent — SQLite has no `ADD COLUMN IF NOT EXISTS`, hence
/// the ignored duplicate-column error.
#[async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        for sql in [
            "ALTER TABLE HOLIDAYS ADD COLUMN Description TEXT",
            "ALTER TABLE HOLIDAYS ADD COLUMN Label TEXT",
            "ALTER TABLE HOLIDAYS ADD COLUMN Dates TEXT",
        ] {
            let _ = db.execute_unprepared(sql).await;
        }

        Ok(())
    }
}
