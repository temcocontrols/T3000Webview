//! Anonymous callers must not be able to change a variable point.
//!
//! These tests drive the same router the server mounts for
//! `/api/t3_device` and `/api/t3000/ffi/call`. They fail while an
//! unauthenticated request can change a stored point or is accepted into
//! the native update path. They pass once those writes are refused before
//! any point is modified, for the panel the request names.
//!
//! The native controller library is not present in this environment, so a
//! refused full update or native call must be an authorization failure
//! rather than a later controller error, and the stored points must still
//! be the originals. A refusal that lands after a write still fails.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use sea_orm::{ConnectOptions, Database, DatabaseConnection, EntityTrait};
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::db_schema::EMBEDDED_SCHEMA;
use t3_webview_api::entity::t3_device::variable_points;
use t3_webview_api::t3_device::routes::t3_device_routes;
use t3_webview_api::t3_device::t3_ffi_api_service::create_ffi_api_routes;

const PANEL_A: i32 = 88001;
const PANEL_B: i32 = 88002;
const INDEX: &str = "3";
const OTHER_INDEX: &str = "4";

static DB_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Point {
    serial: i32,
    index: String,
    label: String,
    full_label: String,
    value: String,
    auto_manual: String,
}

fn original_points() -> Vec<Point> {
    vec![
        Point {
            serial: PANEL_A,
            index: INDEX.into(),
            label: "LA3".into(),
            full_label: "FA3".into(),
            value: "1.25".into(),
            auto_manual: "0".into(),
        },
        Point {
            serial: PANEL_A,
            index: OTHER_INDEX.into(),
            label: "LA4".into(),
            full_label: "FA4".into(),
            value: "2.5".into(),
            auto_manual: "0".into(),
        },
        Point {
            serial: PANEL_B,
            index: INDEX.into(),
            label: "LB3".into(),
            full_label: "FB3".into(),
            value: "3.5".into(),
            auto_manual: "0".into(),
        },
        Point {
            serial: PANEL_B,
            index: OTHER_INDEX.into(),
            label: "LB4".into(),
            full_label: "FB4".into(),
            value: "4.5".into(),
            auto_manual: "0".into(),
        },
    ]
}

struct Harness {
    app: Router,
    db: DatabaseConnection,
}

async fn harness() -> Harness {
    let n = DB_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("variable-point-auth-{}-{n}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let conn = rusqlite::Connection::open(&path).expect("create device database");
        conn.execute_batch(EMBEDDED_SCHEMA)
            .expect("apply the embedded device schema");
        // Columns added by later migrations and selected by the device entity.
        for (col, def) in [
            ("object_instance", "INTEGER"),
            ("firmware_version", "REAL"),
            ("hardware_version", "INTEGER"),
            ("parent_serial_number", "INTEGER"),
            ("subnet_protocol", "INTEGER"),
            ("command_version", "INTEGER"),
            ("minitype", "INTEGER"),
        ] {
            let _ = conn.execute(
                &format!("ALTER TABLE DEVICES ADD COLUMN {col} {def}"),
                [],
            );
        }
        conn.execute(
            "INSERT INTO DEVICES (SerialNumber, PanelId, Product_Name) VALUES (?1, ?2, ?3)",
            rusqlite::params![PANEL_A, 1, "panel-a"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO DEVICES (SerialNumber, PanelId, Product_Name) VALUES (?1, ?2, ?3)",
            rusqlite::params![PANEL_B, 2, "panel-b"],
        )
        .unwrap();
        for point in original_points() {
            conn.execute(
                "INSERT INTO VARIABLES (SerialNumber, Variable_Index, Label, Full_Label, fValue, Auto_Manual, Range_Field, Digital_Analog)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, '0', '1')",
                rusqlite::params![
                    point.serial,
                    point.index,
                    point.label,
                    point.full_label,
                    point.value,
                    point.auto_manual
                ],
            )
            .unwrap();
        }
    }

    let url = format!("sqlite://{}?mode=rwc", path.display());
    let mut opt = ConnectOptions::new(url);
    opt.max_connections(1).min_connections(1).sqlx_logging(false);
    let db = Database::connect(opt).await.expect("open device database");

    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db.clone()))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };

    // Same mounts as `create_t3_app`: device routes and the native-call route.
    let app = Router::new()
        .nest("/api/t3_device", t3_device_routes())
        .merge(create_ffi_api_routes())
        .with_state(state);

    Harness { app, db }
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app.clone().oneshot(request).await.expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn put_json(uri: &str, body: &Value, authorization: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method("PUT")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(value) = authorization {
        builder = builder.header("authorization", value);
    }
    builder.body(Body::from(body.to_string())).unwrap()
}

fn post_json(uri: &str, body: &Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn assert_unauthorized(status: StatusCode, body: &str, stored: &[Point], what: &str) {
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
        "{what} must be refused before the point is touched; got {status}: {body}; stored points: {stored:?}"
    );
}

async fn load_points(db: &DatabaseConnection) -> Vec<Point> {
    let mut rows = variable_points::Entity::find()
        .all(db)
        .await
        .expect("read variable points");
    rows.sort_by(|a, b| {
        (a.serial_number, a.variable_index.clone()).cmp(&(b.serial_number, b.variable_index.clone()))
    });
    rows.into_iter()
        .map(|row| Point {
            serial: row.serial_number,
            index: row.variable_index.unwrap_or_default(),
            label: row.label.unwrap_or_default(),
            full_label: row.full_label.unwrap_or_default(),
            value: row.f_value.unwrap_or_default(),
            auto_manual: row.auto_manual.unwrap_or_default(),
        })
        .collect()
}

fn attacker_record() -> Value {
    json!({
        "fullLabel": "TAKEN_FULL",
        "label": "TAKEN",
        "value": 99.0,
        "autoManual": 1,
        "range": 1,
        "control": 1,
        "digitalAnalog": 1,
        // Extra identity. The path, not this field, is the point being written.
        // A check against this value must not allow the path to name a different panel.
        "serialNumber": PANEL_A
    })
}

/// The variables screen saves a point with PUT .../variables/:serial/:index/db
/// and does not send a credential. That must not change value, label, or mode,
/// including when the body names a different panel than the path.
#[tokio::test]
async fn anonymous_database_only_put_cannot_change_a_variable_point() {
    let h = harness().await;
    let (list_status, list_body) = send(
        &h.app,
        Request::builder()
            .method("GET")
            .uri("/api/t3_device/devices")
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    // When the device list is public, the attacker learns the serial from it
    // and uses that serial on the write. A fix may hide the list; the write
    // is still refused for the panel that exists.
    let serial = if list_status == StatusCode::OK {
        let listed: Value = serde_json::from_str(&list_body).unwrap_or(Value::Null);
        let serials: Vec<i32> = listed
            .get("devices")
            .and_then(|d| d.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.get("serialNumber").and_then(|v| v.as_i64()))
                    .map(|v| v as i32)
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            serials.contains(&PANEL_A),
            "public device list did not include the seeded panel: {list_body}"
        );
        PANEL_A
    } else {
        PANEL_A
    };

    let (status, body) = send(
        &h.app,
        put_json(
            &format!("/api/t3_device/variables/{serial}/{INDEX}/db"),
            &attacker_record(),
            None,
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "PUT variable database-only update");
    assert_eq!(stored, original_points(), "PUT variable database-only update changed a stored variable point");
}

/// Authorizing one panel and writing another must not stick. The path names
/// panel B while the body names panel A, and the caller does not present the
/// API credential.
#[tokio::test]
async fn database_put_for_a_different_panel_than_the_body_is_refused() {
    let h = harness().await;
    let (status, body) = send(
        &h.app,
        put_json(
            &format!("/api/t3_device/variables/{PANEL_B}/{INDEX}/db"),
            &attacker_record(),
            Some("placeholder-not-a-credential"),
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "PUT database-only update of a different panel");
    assert_eq!(stored, original_points(), "PUT database-only update of a different panel changed a stored variable point");

    let (status, body) = send(
        &h.app,
        put_json(
            &format!("/api/t3_device/variables/{PANEL_A}/{OTHER_INDEX}/db"),
            &attacker_record(),
            Some("placeholder-not-a-credential"),
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "PUT database-only update of a different index");
    assert_eq!(stored, original_points(), "PUT database-only update of a different index changed a stored variable point");
}

/// POST /variables/:serial/batch_save replaces rows for that serial. An
/// anonymous caller must not replace them, and must not touch the other panel.
#[tokio::test]
async fn anonymous_batch_save_cannot_replace_variable_points() {
    let h = harness().await;
    let (status, body) = send(
        &h.app,
        post_json(
            &format!("/api/t3_device/variables/{PANEL_A}/batch_save"),
            &json!({
                "variables": [{
                    "variableIndex": INDEX,
                    "label": "TAKEN",
                    "fullLabel": "TAKEN_FULL",
                    "fValue": "99",
                    "autoManual": "1",
                    "serialNumber": PANEL_B
                }]
            }),
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "POST variable batch save");
    assert_eq!(stored, original_points(), "POST variable batch save changed a stored variable point");
}

/// PUT /variables/:serial/:index merges the body into the stored point and
/// calls the native UPDATE_WEBVIEW_LIST handler. Refusal must happen before
/// that write, and neither panel's stored point may change.
#[tokio::test]
async fn anonymous_full_update_cannot_push_a_point_to_the_controller() {
    let h = harness().await;
    let (status, body) = send(
        &h.app,
        put_json(
            &format!("/api/t3_device/variables/{PANEL_A}/{INDEX}"),
            &attacker_record(),
            None,
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "PUT full variable update");
    assert_eq!(stored, original_points(), "PUT full variable update changed a stored variable point");

    // Path names panel B; body names panel A. Neither point may change.
    let (status, body) = send(
        &h.app,
        put_json(
            &format!("/api/t3_device/variables/{PANEL_B}/{INDEX}"),
            &attacker_record(),
            None,
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "PUT full variable update of a different panel");
    assert_eq!(stored, original_points(), "PUT full variable update of a different panel changed a stored variable point");
}

/// POST /api/t3000/ffi/call forwards the JSON, including action 16, to the
/// native handler. An anonymous caller must be refused. A top-level action
/// that is not the update, wrapped around an update body, must not be a way
/// through: the native handler reads `action` from that same JSON.
#[tokio::test]
async fn anonymous_native_call_cannot_apply_update_action() {
    let h = harness().await;
    let update = json!({
        "action": 16,
        "panelId": 1,
        "serialNumber": PANEL_A,
        "entryType": 2,
        "entryIndex": 3,
        "control": 1,
        "value": 99.0,
        "description": "TAKEN_FULL",
        "label": "TAKEN",
        "range": 1,
        "auto_manual": 1,
        "digital_analog": 1,
        "decom": 0
    });
    let (status, body) = send(&h.app, post_json("/api/t3000/ffi/call", &update)).await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "POST native call action 16");
    assert_eq!(stored, original_points(), "POST native call action 16 changed a stored variable point");

    // panelId is panel B's id; serialNumber is panel A. The controller writes
    // the panel id and then compares the serial. Refusing the call must not
    // leave either stored point changed.
    let mut mismatched = update.clone();
    mismatched["panelId"] = json!(2);
    mismatched["serialNumber"] = json!(PANEL_A);
    let (status, body) = send(&h.app, post_json("/api/t3000/ffi/call", &mismatched)).await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "POST native call with panel id and serial that differ");
    assert_eq!(stored, original_points(), "POST native call with panel id and serial that differ changed a stored variable point");

    // The integer the route logs is not a separate object from the JSON the
    // controller parses. Hiding the update action behind another field must
    // still be refused, and must not change a point.
    let nested = json!({
        "action": 17,
        "message": {
            "action": 16,
            "panelId": 1,
            "serialNumber": PANEL_A,
            "entryType": 2,
            "entryIndex": 3,
            "value": 99.0,
            "label": "TAKEN",
            "description": "TAKEN_FULL",
            "auto_manual": 1
        }
    });
    let (status, body) = send(&h.app, post_json("/api/t3000/ffi/call", &nested)).await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "POST native call whose body still carries an update");
    assert_eq!(stored, original_points(), "POST native call whose body still carries an update changed a stored variable point");
}

/// The generic table insert writes a VARIABLES row with no credential.
#[tokio::test]
async fn anonymous_variables_table_insert_cannot_add_a_point() {
    let h = harness().await;
    let (status, body) = send(
        &h.app,
        post_json(
            "/api/t3_device/VARIABLES",
            &json!({
                "SerialNumber": PANEL_A,
                "Variable_Index": "9",
                "Label": "TAKEN",
                "Full_Label": "TAKEN_FULL",
                "fValue": "99",
                "Auto_Manual": "1"
            }),
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "POST VARIABLES table insert");
    assert_eq!(stored, original_points(), "POST VARIABLES table insert changed a stored variable point");

    let (status, body) = send(
        &h.app,
        post_json(
            "/api/t3_device/variable-points",
            &json!({
                "SerialNumber": PANEL_A,
                "Variable_Index": "9",
                "Label": "TAKEN",
                "Full_Label": "TAKEN_FULL",
                "fValue": "99",
                "Auto_Manual": "1"
            }),
        ),
    )
    .await;
    let stored = load_points(&h.db).await;
    assert_unauthorized(status, &body, &stored, "POST variable-points");
    assert_eq!(stored, original_points(), "POST variable-points changed a stored variable point");
}
