//! `SPA_DIR` is the directory the file routes write into and the static handler serves.
//! This is the definition in `api/src/utils.rs`. The rest of that module starts the
//! device database, which these tests do not call.

use lazy_static::lazy_static;
use std::env;

lazy_static! {
    pub static ref SPA_DIR: String =
        env::var("SPA_DIR").unwrap_or_else(|_| "./ResourceFile/webview/www".to_string());
}
