use sea_orm_migration::{async_trait::async_trait, prelude::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Adds the ALARM_LOG table: the panel's 16-record alarm log (C++ `Alarm_point` /
/// `Str_alarm_DB`), mirroring the desktop ALARM window. It is deliberately a
/// separate table from ALARMS, which holds the alarm settings/notification list
/// read by the MCP alarm tools.
///
/// Same shape as `m20261229_add_holidays_description_label_dates`:
/// `run_t3_device_migrations()` drops `seaql_migrations` and re-runs every
/// migration on each startup, so every statement has to be idempotent.
#[async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        let _ = db
            .execute_unprepared(
                "CREATE TABLE IF NOT EXISTS ALARM_LOG (
                    SerialNumber INTEGER NOT NULL,
                    Alarm_index TEXT,
                    Alarm TEXT,
                    Panel TEXT,
                    Message TEXT,
                    Alarm_time TEXT,
                    Acknowledged TEXT,
                    Restored TEXT,
                    Ddelete TEXT
                )",
            )
            .await;

        Ok(())
    }
}
