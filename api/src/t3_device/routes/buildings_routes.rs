// Buildings - read only.
//
// The buildings of a T3000 installation live in the master database (`Building` in T3000.db)
// and in the `Database\Buildings\<name>` folders, both owned by the desktop app: a building is
// added, changed or deleted in the desktop "Building Configration" page (Alt+B), never here.
// This route only reads the rows that page reads, through `building_db::read_building_rows`
// (which opens T3000.db read-only), so the web page and the desktop list cannot disagree.

use axum::{
    extract::State,
    http::StatusCode,
    response::Json,
    routing::get,
    Router,
};
use serde_json::{json, Value};
use tracing::debug;

use crate::app_state::T3AppState;
use crate::t3_device::building_db;

pub fn create_buildings_routes() -> Router<T3AppState> {
    Router::new().route("/buildings", get(list_buildings))
}

/// GET /api/t3_device/buildings
async fn list_buildings(
    State(_state): State<T3AppState>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match building_db::read_building_rows().await {
        Ok(buildings) => {
            debug!("list_buildings: {} building(s)", buildings.len());
            Ok(Json(json!({ "buildings": buildings })))
        }
        Err(error) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": error })),
        )),
    }
}
