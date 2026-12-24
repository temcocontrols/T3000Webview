//! HTTP handlers for `/api/t3-device/*`, split by domain.
//! `routes.rs` keeps the helpers, the `get_t3_device_conn!` macro and the router
//! assembly (`t3_device_routes`); everything below is the handler bodies.

pub mod db_tables;
pub mod devices;
pub mod points;
pub mod schedules;
pub mod programs;
pub mod trendlogs;
pub mod table_records;
pub mod trendlog_data;
pub mod capacity;
pub mod project_tree;

pub(crate) use self::db_tables::*;
pub(crate) use self::devices::*;
pub(crate) use self::points::*;
pub(crate) use self::schedules::*;
pub(crate) use self::programs::*;
pub(crate) use self::trendlogs::*;
pub(crate) use self::table_records::*;
pub(crate) use self::trendlog_data::*;
pub(crate) use self::capacity::*;
pub(crate) use self::project_tree::*;
