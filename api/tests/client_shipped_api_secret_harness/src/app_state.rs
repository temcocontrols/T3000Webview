//! The handlers only use this struct. It matches `AppState` in `api/src/app_state.rs`.
//! The rest of that file opens the Windows device database, which these tests do not call.

use std::sync::Arc;

use sea_orm::DatabaseConnection;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct AppState {
    pub conn: Arc<Mutex<DatabaseConnection>>,
}
