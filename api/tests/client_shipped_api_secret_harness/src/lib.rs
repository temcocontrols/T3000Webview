//! Test harness that compiles the product's auth middleware and the route
//! modules it protects. Those modules are the files under `api/src`, included
//! from their real paths so a fix to them is what this crate runs.

#[path = "../../../src/error.rs"]
pub mod error;
#[path = "../../../src/auth.rs"]
pub mod auth;
#[path = "../../../src/entity/mod.rs"]
pub mod entity;
#[path = "../../../src/file/mod.rs"]
pub mod file;
#[path = "../../../src/user/mod.rs"]
pub mod user;
#[path = "../../../src/reg_defs/mod.rs"]
pub mod reg_defs;
#[path = "../../../migration/src/lib.rs"]
pub mod product_migration;

pub mod app_state;
pub mod utils;

use axum::routing::get_service;
use axum::Router;
use tower_http::services::ServeDir;

use app_state::AppState;
use file::routes::file_routes;
use reg_defs::routes::modbus_register_routes;
use user::routes::user_routes;
use utils::SPA_DIR;

/// Same composition as `create_app` in `api/src/server.rs`: the Modbus, user,
/// and file routers, then the unauthenticated static client.
pub fn build_router(state: AppState) -> Router {
    let static_files = Router::new().nest_service(
        "/",
        get_service(ServeDir::new(SPA_DIR.as_str())).handle_error(|_| async move {
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "internal server error",
            )
        }),
    );

    Router::new()
        .nest(
            "/api",
            modbus_register_routes()
                .merge(user_routes())
                .merge(file_routes()),
        )
        .with_state(state)
        .fallback_service(static_files)
}

#[cfg(test)]
mod bypass;
