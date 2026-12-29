use sea_orm_migration::{async_trait::async_trait, prelude::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Brings the older TSTAT_SCHEDULES table up to the columns the
/// `tstat_schedules` entity selects.
///
/// The live table was created without `Away_Setpoint`, `Temp_Setpoint`,
/// `created_at` and `updated_at`, so `GET /devices/:serial/tstat-schedules`
/// failed with "no such column: TSTAT_SCHEDULES.Away_Setpoint".
///
/// Idempotent: `run_t3_device_migrations()` re-runs every migration on
/// startup and SQLite has no `ADD COLUMN IF NOT EXISTS`, so the
/// duplicate-column error is ignored.
#[async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        for sql in [
            "ALTER TABLE TSTAT_SCHEDULES ADD COLUMN Away_Setpoint INTEGER",
            "ALTER TABLE TSTAT_SCHEDULES ADD COLUMN Temp_Setpoint INTEGER",
            "ALTER TABLE TSTAT_SCHEDULES ADD COLUMN created_at TEXT",
            "ALTER TABLE TSTAT_SCHEDULES ADD COLUMN updated_at TEXT",
        ] {
            let _ = db.execute_unprepared(sql).await;
        }

        Ok(())
    }
}
