//! HVAC drawings on the design hub must not be listed, read, replaced, or deleted
//! by a caller the station has not authenticated.
//!
//! These tests drive the same router `server_start` serves (`create_t3_app`).
//! They fail while an anonymous caller, or a caller presenting a non-credential
//! `Authorization` value, can still see or change a drawing on disk. They do
//! not pin a status code, an error string, or a particular login scheme: any
//! fix that refuses the caller before a drawing is disclosed or touched should
//! pass. A refusal that first creates, rewrites, or removes a file still fails.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::eez_studio::hvac_drawing_dir;
use t3_webview_api::server::create_t3_app;

/// Header value that is not a credential this product would accept.
const UNAUTHENTICATED_AUTHORIZATION: &str = "Bearer placeholder-not-a-credential";

fn isolated_station_root() -> &'static PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!(
            "t3-hvac-drawing-auth-{}",
            std::process::id()
        ));
        let eez = root.join("ResourceFile").join("webview").join("t3web").join("t3-eez");
        std::fs::create_dir_all(&eez).expect("isolated station data root");
        // `data_root` / `hvac_root` honor this when the t3-eez directory exists,
        // so the handlers read and write this tree instead of a developer checkout.
        std::env::set_var("TEMCO_T3000_PATH", &root);
        root
    })
}

fn fresh_id(label: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{label}-{n}")
}

fn drawing_file(id: &str) -> PathBuf {
    isolated_station_root();
    let dir = hvac_drawing_dir(id).expect("drawing id stays under the HVAC root");
    dir.join(format!("{id}.json"))
}

fn seed_drawing(id: &str, marker: &str) -> PathBuf {
    let file = drawing_file(id);
    std::fs::create_dir_all(file.parent().unwrap()).expect("seed directory");
    let body = serde_json::json!({
        "name": marker,
        "layout": marker,
    });
    std::fs::write(&file, body.to_string()).expect("seed drawing");
    file
}

fn directory_entries(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            names.push(entry.file_name().to_string_lossy().to_string());
        }
    }
    names.sort();
    names
}

async fn memory_db() -> DatabaseConnection {
    let mut options = sea_orm::ConnectOptions::new("sqlite::memory:");
    options
        .max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    sea_orm::Database::connect(options)
        .await
        .expect("in-memory database for the router state")
}

async fn station_router() -> Router {
    isolated_station_root();
    let db = memory_db().await;
    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    create_t3_app(state)
        .await
        .expect("the station router must build")
}

async fn call(app: &Router, method: &str, uri: &str, authorization: Option<&str>, body: Option<&str>) -> (StatusCode, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let request = builder
        .body(Body::from(body.unwrap_or("").to_string()))
        .expect("request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("the station router must answer");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("response body");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    (status, text)
}

fn anonymous_and_bogus() -> [Option<&'static str>; 2] {
    [None, Some(UNAUTHENTICATED_AUTHORIZATION)]
}

#[tokio::test]
async fn unauthenticated_caller_cannot_list_saved_hvac_drawings() {
    let id = fresh_id("list");
    let marker = format!("layout-name-{id}");
    let file = seed_drawing(&id, &marker);
    let app = station_router().await;

    for authorization in anonymous_and_bogus() {
        let (status, body) = call(
            &app,
            "GET",
            "/api/design-hub/hvac-drawings",
            authorization,
            None,
        )
        .await;
        assert!(
            !body.contains(&marker) && !body.contains(&id),
            "listing drawings disclosed a stored drawing (status {status}): {body}"
        );
        // A successful list payload is the disclosure even if the marker was renamed.
        if status.is_success() {
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let drawings = parsed
                .get("drawings")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            assert!(
                drawings.is_empty(),
                "an unauthenticated list returned drawings: {body}"
            );
        }
    }

    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        serde_json::json!({"name": marker, "layout": marker}).to_string(),
        "listing must not rewrite the drawing"
    );
}

#[tokio::test]
async fn unauthenticated_caller_cannot_read_an_hvac_drawing() {
    let id = fresh_id("read");
    let marker = format!("layout-body-{id}");
    let file = seed_drawing(&id, &marker);
    let stored = std::fs::read_to_string(&file).unwrap();
    let app = station_router().await;
    let uri = format!("/api/design-hub/hvac-drawings/{id}");

    for authorization in anonymous_and_bogus() {
        let (status, body) = call(&app, "GET", &uri, authorization, None).await;
        assert!(
            !body.contains(&marker),
            "reading a drawing returned its contents (status {status}): {body}"
        );
        assert!(
            !status.is_success(),
            "reading a drawing succeeded for a caller who is not authenticated (status {status})"
        );
    }

    assert_eq!(std::fs::read_to_string(&file).unwrap(), stored);
}

#[tokio::test]
async fn unauthenticated_caller_cannot_replace_an_hvac_drawing() {
    let id = fresh_id("replace");
    let marker = format!("original-layout-{id}");
    let file = seed_drawing(&id, &marker);
    let stored = std::fs::read_to_string(&file).unwrap();
    let dir = file.parent().unwrap().to_path_buf();
    let before = directory_entries(&dir);
    let app = station_router().await;
    let uri = format!("/api/design-hub/hvac-drawings/{id}");
    let attacker = serde_json::json!({
        "name": format!("replaced-layout-{id}"),
        "layout": format!("attacker-layout-{id}"),
    })
    .to_string();

    for authorization in anonymous_and_bogus() {
        let (_status, _body) = call(&app, "PUT", &uri, authorization, Some(&attacker)).await;
        assert_eq!(
            std::fs::read_to_string(&file).unwrap_or_default(),
            stored,
            "an unauthenticated save replaced the drawing"
        );
        assert_eq!(
            directory_entries(&dir),
            before,
            "an unauthenticated save created or left a file beside the drawing"
        );
    }
}

#[tokio::test]
async fn unauthenticated_caller_cannot_create_an_hvac_drawing() {
    let id = fresh_id("create");
    isolated_station_root();
    let dir = hvac_drawing_dir(&id).expect("drawing id");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!dir.exists(), "the new drawing folder must start absent");
    let app = station_router().await;
    let uri = format!("/api/design-hub/hvac-drawings/{id}");
    let attacker = serde_json::json!({
        "name": format!("planted-layout-{id}"),
        "layout": format!("planted-body-{id}"),
    })
    .to_string();

    for authorization in anonymous_and_bogus() {
        let (_status, _body) = call(&app, "PUT", &uri, authorization, Some(&attacker)).await;
        assert!(
            !dir.exists(),
            "an unauthenticated save created a drawing folder at {}",
            dir.display()
        );
    }
}

#[tokio::test]
async fn unauthenticated_caller_cannot_delete_an_hvac_drawing() {
    let id = fresh_id("delete");
    let marker = format!("kept-layout-{id}");
    let file = seed_drawing(&id, &marker);
    let stored = std::fs::read_to_string(&file).unwrap();
    let app = station_router().await;
    let uri = format!("/api/design-hub/hvac-drawings/{id}");

    for authorization in anonymous_and_bogus() {
        let (_status, _body) = call(&app, "DELETE", &uri, authorization, None).await;
        assert!(
            file.is_file(),
            "an unauthenticated delete removed the drawing file"
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap_or_default(),
            stored,
            "an unauthenticated delete changed the drawing"
        );
    }
}
