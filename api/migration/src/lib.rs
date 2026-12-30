pub use sea_orm_migration::prelude::*;

mod m20240401_215840_create_tables;
mod m20240404_213650_update_tables;
mod m20240418_145628_add_devices_table;
mod m20240519_114859_update_files_table;
mod m20251222_add_lcd_options;
mod m20260403_add_raw_calibration_fields;
mod m20260521_add_flow_log_tables;
mod m20260529_add_trendlog_point_sets_table;
mod m20260604_add_backend_and_registry_tables;
mod m20260604_add_app_log_table;
mod m20260607_add_haystack_v2;
mod m20260607_remove_haystack_v1;
mod m20260611_add_device_online_status;
mod m20260715_add_auto_tagging_rules;
mod m20260812_add_lan_scan_fields;
mod m20260819_add_fdd_tables;
pub mod m20261208_base_schema_sync;
mod m20261229_add_schedules_description_label;
mod m20261229_add_tstat_schedule_columns;
mod m20261229_add_holidays_description_label_dates;
mod m20261230_add_alarm_log;
mod m20261230_add_remote_points_description;

/// Migrator for webview_database.db (users, files, app config, LCD options)
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20240401_215840_create_tables::Migration),
            Box::new(m20240404_213650_update_tables::Migration),
            Box::new(m20240418_145628_add_devices_table::Migration),
            Box::new(m20240519_114859_update_files_table::Migration),
            Box::new(m20251222_add_lcd_options::Migration),
        ]
    }
}

/// Migrator for webview_t3_device.db (DEVICES, INPUTS, OUTPUTS, VARIABLES, etc.)
pub struct T3DeviceMigrator;

#[async_trait::async_trait]
impl MigratorTrait for T3DeviceMigrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20260403_add_raw_calibration_fields::Migration),
            Box::new(m20260521_add_flow_log_tables::Migration),
            Box::new(m20260529_add_trendlog_point_sets_table::Migration),
            Box::new(m20260604_add_backend_and_registry_tables::Migration),
            Box::new(m20260604_add_app_log_table::Migration),
            Box::new(m20260607_add_haystack_v2::Migration),
            Box::new(m20260607_remove_haystack_v1::Migration),
            Box::new(m20260611_add_device_online_status::Migration),
            Box::new(m20260715_add_auto_tagging_rules::Migration),
            Box::new(m20260812_add_lan_scan_fields::Migration),
            Box::new(m20260819_add_fdd_tables::Migration),
            // Catch-up for installations created before these objects existed in the
            // base schema; idempotent, see the module docs.
            Box::new(m20261208_base_schema_sync::Migration),
            // SCHEDULES.Description / SCHEDULES.Label (SCHEDULE dialog's Full Label + Label).
            Box::new(m20261229_add_schedules_description_label::Migration),
            // TSTAT_SCHEDULES columns the entity selects (Away/Temp setpoint, timestamps).
            Box::new(m20261229_add_tstat_schedule_columns::Migration),
            // HOLIDAYS.Description / .Label / .Dates (HOLIDAY dialog's Full Label, Label
            // and the calendar date list).
            Box::new(m20261229_add_holidays_description_label_dates::Migration),
            // ALARM_LOG table (the desktop ALARM window's 16-record log).
            Box::new(m20261230_add_alarm_log::Migration),
            // REMOTE_POINTS.Description (the desktop Network Point window's Description column).
            Box::new(m20261230_add_remote_points_description::Migration),
        ]
    }
}
