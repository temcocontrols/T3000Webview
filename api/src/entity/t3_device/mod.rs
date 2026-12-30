// T3000 Device Database Entities Module - Pure T3000 Structure
pub mod devices;
pub mod alarms;
pub mod alarm_log;
pub mod all_node;
pub mod graphics;
pub mod holidays;
pub mod input_points;
pub mod monitor_data;
pub mod output_points;
pub mod pid_controllers;
pub mod programs;
pub mod schedules;
pub mod trendlog_data;
pub mod trendlog_data_detail;
pub mod trendlog_data_old;
pub mod trendlog_data_sync_metadata;
pub mod trendlog_inputs;
pub mod trendlog_point_sets;
pub mod trendlog_views;
pub mod trendlogs;
pub mod variable_points;
pub mod haystack_entity;

// Extended T3000 Tables (Arrays, Tables, Users, Settings)
pub mod array_points;
pub mod conversion_tables;  // Renamed from tables to avoid SQL keyword conflict
pub mod custom_units;
pub mod variable_units;
pub mod users;
pub mod remote_points;
pub mod email_alarms;
pub mod extio_devices;
pub mod tstat_schedules;
pub mod graphic_labels;
pub mod msv_data;
pub mod alarm_settings;
pub mod network_settings;
pub mod communication_settings;
pub mod protocol_settings;
pub mod time_settings;
pub mod dyndns_settings;
pub mod hardware_info;
pub mod feature_flags;
pub mod wifi_settings;
pub mod misc_settings;
pub mod remote_tstat_db;

