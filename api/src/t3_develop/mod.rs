/**
 * T3 Develop Module
 *
 * Developer tools backend services:
 * - File browser (filesystem operations)
 * - Database viewer (SQLite query execution)
 * - Transport tester (message logging/history)
 * - System logs (log file access)
 */

pub mod file_browser;
pub mod database_viewer;
pub mod system_logs;

use axum::{middleware, Router, routing::{get, post}};

/// Create develop routes
pub fn create_develop_routes<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    // Raw SQL and log deletion can erase the activity log, and the file browser
    // exposes the whole runtime tree (databases, logs, the AI assistant's saved
    // settings and server tokens), so they only run for a caller on the T3000
    // host machine. The file browser is a developer tool for the operator at
    // the PC, not a network file share.
    let operator_only = Router::new()
        .route("/database/query", post(database_viewer::routes::execute_query))
        .route("/logs/clear", post(system_logs::routes::clear_logs))
        .route("/files/list", get(file_browser::routes::list_files))
        .route("/files/read", get(file_browser::routes::read_file))
        .route_layer(middleware::from_fn(crate::local_operator::require_local_operator));

    Router::new()
        .merge(operator_only)
        // Database viewer routes
        .route("/database/list", get(database_viewer::routes::list_databases))
        .route("/database/tables", get(database_viewer::routes::list_tables))
        // System logs routes
        .route("/logs/get", get(system_logs::routes::get_logs))
        .route("/logs/dates", get(system_logs::routes::get_dates))
        .route("/logs/files", get(system_logs::routes::get_files))
        .route("/logs/content", get(system_logs::routes::get_content))
}
