//! Builds the developer log routes from the API sources.
//!
//! `system_log_routes` is `api/src/t3_develop/system_logs/routes.rs` itself.
//! `constants::get_t3000_log_path` is only reached when `T3WEBLOG_PATH` is
//! unset; these tests always set that variable, which is the branch
//! `get_t3weblog_path` takes first.

use std::path::PathBuf;

pub mod constants {
    use super::PathBuf;

    pub fn get_t3000_log_path() -> PathBuf {
        PathBuf::from("/t3-log-fallback-not-used-by-these-tests")
    }
}

#[path = "../../src/t3_develop/system_logs/routes.rs"]
pub mod system_log_routes;
