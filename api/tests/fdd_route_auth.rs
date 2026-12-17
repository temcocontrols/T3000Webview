//! Unauthenticated callers must not use the fault-diagnostics HTTP API.
//!
//! The production router (`create_t3_app`, the router `server_start` serves on
//! every interface) mounts `create_fdd_routes` beside the file and user routes.
//! Those routes require a credential. These tests drive the same router with
//! `tower::ServiceExt::oneshot` and assert the security property: a caller who
//! does not present a credential is refused, stored findings stay stored, and
//! seeded rules (including the economizer-freezing and supply-temperature
//! rules) stay enabled and unchanged.
//!
//! MCP tools (`t3000_fdd_*`) are a separate entry point and are not covered here.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use sea_orm::ConnectionTrait;
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::fdd::{self, rules};
use t3_webview_api::server::create_t3_app;

const DEVICE_SERIAL: i32 = 4242;
const FREEZING_RULE: &str = "ECON-6";
const SUPPLY_HIGH_RULE: &str = "SAT-HIGH";
const FORGED_RULE: &str = "FORGED-RULE";

struct Harness {
    app: axum::Router,
    db: sea_orm::DatabaseConnection,
    _db_file: tempfile_path::TempPath,
}

mod tempfile_path {
    use std::path::{Path, PathBuf};

    /// Deletes the sqlite file (and its sidecar journals) when dropped.
    pub struct TempPath(PathBuf);

    impl TempPath {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "t3000-fdd-auth-{}-{}.sqlite",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempPath {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
            let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
        }
    }
}

async fn harness() -> Harness {
    let db_file = tempfile_path::TempPath::new();
    let url = format!("sqlite://{}?mode=rwc", db_file.path().display());
    let mut opt = sea_orm::ConnectOptions::new(&url);
    opt.max_connections(4)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("sqlite connection for the production router");

    fdd::ensure_schema(&db)
        .await
        .expect("seeded FDD schema is part of normal startup");
    seed_history_and_trend(&db).await;

    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db.clone()))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    let app = create_t3_app(state)
        .await
        .expect("production router must build");

    Harness {
        app,
        db,
        _db_file: db_file,
    }
}

/// One stored finding per seeded rule the attack targets, plus trend samples
/// that would make an unauthenticated analyze persist a new freezing finding.
async fn seed_history_and_trend(db: &sea_orm::DatabaseConnection) {
    rules::persist_finding(
        db,
        DEVICE_SERIAL,
        "AHU-1",
        FREEZING_RULE,
        "Economizer freezing risk",
        "critical",
        1.0,
        &json!({ "field": "mat", "limit": 2.0 }),
    )
    .await
    .expect("seed freezing finding");
    rules::persist_finding(
        db,
        DEVICE_SERIAL,
        "AHU-1",
        SUPPLY_HIGH_RULE,
        "Supply air temperature too high",
        "critical",
        2.0,
        &json!({ "field": "sat", "limit": 100 }),
    )
    .await
    .expect("seed supply-temp finding");

    exec(
        db,
        "CREATE TABLE HAYSTACK_POINT_TAGS (
            serial_number INTEGER,
            point_type TEXT,
            point_index TEXT,
            point_id TEXT,
            tag_name TEXT
        )",
    )
    .await;
    exec(
        db,
        &format!(
            "INSERT INTO HAYSTACK_POINT_TAGS (serial_number, point_type, point_index, point_id, tag_name)
             VALUES ({serial}, 'INPUT', '1', 'MAT', 'mixed'), ({serial}, 'INPUT', '1', 'MAT', 'temp')",
            serial = DEVICE_SERIAL
        ),
    )
    .await;
    exec(
        db,
        "CREATE TABLE TRENDLOG_DATA (
            id INTEGER PRIMARY KEY,
            SerialNumber INTEGER,
            PointType TEXT,
            PointIndex INTEGER
        )",
    )
    .await;
    exec(
        db,
        &format!(
            "INSERT INTO TRENDLOG_DATA (id, SerialNumber, PointType, PointIndex) VALUES (1, {serial}, 'INPUT', 1)",
            serial = DEVICE_SERIAL
        ),
    )
    .await;
    exec(
        db,
        "CREATE TABLE TRENDLOG_DATA_DETAIL (
            ParentId INTEGER,
            Value TEXT,
            LoggingTime_Fmt TEXT
        )",
    )
    .await;
    let now = chrono::Utc::now();
    for minutes_ago in [3_i64, 2, 1] {
        let ts = (now - chrono::Duration::minutes(minutes_ago))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        exec(
            db,
            &format!(
                "INSERT INTO TRENDLOG_DATA_DETAIL (ParentId, Value, LoggingTime_Fmt) VALUES (1, '0.5', '{ts}')"
            ),
        )
        .await;
    }
}

async fn exec(db: &sea_orm::DatabaseConnection, sql: &str) {
    db.execute(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        sql.to_string(),
    ))
    .await
    .unwrap_or_else(|e| panic!("fixture sql failed: {e}\n{sql}"));
}

/// Credential-less request, including a cross-origin browser `Origin`.
/// `authorization` is an optional header that is not a valid credential.
async fn call(
    app: &axum::Router,
    method: Method,
    uri: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::ORIGIN, "https://untrusted.example")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    let request = builder
        .body(match body {
            Some(value) => Body::from(value.to_string()),
            None => Body::empty(),
        })
        .expect("request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    (status, text)
}

fn assert_refused(status: StatusCode, body: &str, what: &str) {
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
        "{what} was not refused to an unauthenticated caller (status {status}, body {body})"
    );
}

async fn finding_count(db: &sea_orm::DatabaseConnection, rule_id: &str) -> usize {
    rules::list_findings(db, Some(DEVICE_SERIAL), Some(rule_id), 100)
        .await
        .expect("findings readable from the database")
        .len()
}

async fn rule_snapshot(db: &sea_orm::DatabaseConnection, rule_id: &str) -> rules::Rule {
    rules::get_rule_any(db, rule_id)
        .await
        .expect("rule query")
        .unwrap_or_else(|| panic!("seeded rule {rule_id} missing before the request"))
}

fn callers() -> [Option<&'static str>; 2] {
    [None, Some("placeholder-token")]
}

#[tokio::test]
async fn unauthenticated_clear_does_not_delete_fault_history() {
    let h = harness().await;
    let before_freezing = finding_count(&h.db, FREEZING_RULE).await;
    let before_supply = finding_count(&h.db, SUPPLY_HIGH_RULE).await;
    assert!(before_freezing >= 1 && before_supply >= 1);

    for auth in callers() {
        let (status, body) = call(
            &h.app,
            Method::DELETE,
            "/api/fdd/faults",
            auth,
            None,
        )
        .await;
        assert_refused(status, &body, "DELETE /api/fdd/faults");
        assert_eq!(
            finding_count(&h.db, FREEZING_RULE).await,
            before_freezing,
            "clearing faults removed freezing history"
        );
        assert_eq!(
            finding_count(&h.db, SUPPLY_HIGH_RULE).await,
            before_supply,
            "clearing faults removed supply-temperature history"
        );
    }
}

#[tokio::test]
async fn unauthenticated_create_does_not_insert_a_rule() {
    let h = harness().await;
    let body = json!({
        "ruleId": FORGED_RULE,
        "ruleName": "Forged supply fault",
        "category": "sensor",
        "ruleKind": "ThresholdAbove",
        "requiredRoles": ["sat"],
        "params": { "field": "sat", "limit": 1, "confirm_rows": 1 },
        "severity": "critical",
        "enabled": true
    });
    for auth in callers() {
        let (status, text) = call(
            &h.app,
            Method::POST,
            "/api/fdd/rules",
            auth,
            Some(body.clone()),
        )
        .await;
        assert_refused(status, &text, "POST /api/fdd/rules");
        let stored = rules::get_rule_any(&h.db, FORGED_RULE)
            .await
            .expect("rule query");
        assert!(
            stored.is_none(),
            "unauthenticated create inserted {FORGED_RULE}"
        );
    }
}

#[tokio::test]
async fn unauthenticated_update_does_not_replace_the_freezing_rule() {
    let h = harness().await;
    let before = rule_snapshot(&h.db, FREEZING_RULE).await;
    assert!(before.enabled, "seeded freezing rule starts enabled");
    let body = json!({
        "rule_name": "Replaced freezing rule",
        "rule_kind": "ThresholdAbove",
        "severity": "info",
        "enabled": false,
        "params": { "field": "mat", "limit": 500.0 }
    });
    for auth in callers() {
        let (status, text) = call(
            &h.app,
            Method::PUT,
            &format!("/api/fdd/rules/{FREEZING_RULE}"),
            auth,
            Some(body.clone()),
        )
        .await;
        assert_refused(status, &text, "PUT /api/fdd/rules/ECON-6");
        let after = rule_snapshot(&h.db, FREEZING_RULE).await;
        assert_eq!(after.rule_name, before.rule_name);
        assert_eq!(after.rule_kind, before.rule_kind);
        assert_eq!(after.severity, before.severity);
        assert_eq!(after.enabled, before.enabled);
        assert_eq!(after.params, before.params, "freezing threshold was replaced");
    }
}

#[tokio::test]
async fn unauthenticated_toggle_does_not_disable_the_supply_temp_rule() {
    let h = harness().await;
    let before = rule_snapshot(&h.db, SUPPLY_HIGH_RULE).await;
    assert!(before.enabled);
    for auth in callers() {
        let (status, text) = call(
            &h.app,
            Method::POST,
            &format!("/api/fdd/rules/{SUPPLY_HIGH_RULE}/toggle"),
            auth,
            Some(json!({ "enabled": false })),
        )
        .await;
        assert_refused(status, &text, "POST /api/fdd/rules/SAT-HIGH/toggle");
        let after = rule_snapshot(&h.db, SUPPLY_HIGH_RULE).await;
        assert!(after.enabled, "supply-temperature rule was disabled");
        assert_eq!(after.params, before.params);
        assert_eq!(after.rule_kind, before.rule_kind);
    }
}

#[tokio::test]
async fn unauthenticated_delete_leaves_the_rule_and_its_findings() {
    let h = harness().await;
    let before_rule = rule_snapshot(&h.db, SUPPLY_HIGH_RULE).await;
    let before_count = finding_count(&h.db, SUPPLY_HIGH_RULE).await;
    assert!(before_count >= 1);
    for auth in callers() {
        let (status, text) = call(
            &h.app,
            Method::DELETE,
            &format!("/api/fdd/rules/{SUPPLY_HIGH_RULE}"),
            auth,
            None,
        )
        .await;
        assert_refused(status, &text, "DELETE /api/fdd/rules/SAT-HIGH");
        let after = rule_snapshot(&h.db, SUPPLY_HIGH_RULE).await;
        assert_eq!(after.rule_id, before_rule.rule_id);
        assert_eq!(after.enabled, before_rule.enabled);
        assert_eq!(after.params, before_rule.params);
        assert_eq!(
            finding_count(&h.db, SUPPLY_HIGH_RULE).await,
            before_count,
            "deleting the rule also deleted its findings"
        );
    }
}

#[tokio::test]
async fn unauthenticated_list_does_not_disclose_rules_or_findings() {
    let h = harness().await;
    for auth in callers() {
        let (rules_status, rules_body) = call(
            &h.app,
            Method::GET,
            "/api/fdd/rules",
            auth,
            None,
        )
        .await;
        assert_refused(rules_status, &rules_body, "GET /api/fdd/rules");
        assert!(
            !rules_body.contains(FREEZING_RULE) && !rules_body.contains("Economizer freezing"),
            "rule list disclosed the seeded catalog: {rules_body}"
        );

        let (faults_status, faults_body) = call(
            &h.app,
            Method::GET,
            &format!("/api/fdd/faults?serial={DEVICE_SERIAL}"),
            auth,
            None,
        )
        .await;
        assert_refused(faults_status, &faults_body, "GET /api/fdd/faults");
        assert!(
            !faults_body.contains(FREEZING_RULE) && !faults_body.contains(SUPPLY_HIGH_RULE),
            "fault list disclosed stored findings: {faults_body}"
        );
    }
}

#[tokio::test]
async fn unauthenticated_analyze_does_not_persist_a_new_finding() {
    let h = harness().await;
    let before = finding_count(&h.db, FREEZING_RULE).await;
    let body = json!({
        "serialNumber": DEVICE_SERIAL,
        "equipment": "AHU-1",
        "rangeHours": 24,
        "ruleIds": [FREEZING_RULE]
    });
    for auth in callers() {
        let (status, text) = call(
            &h.app,
            Method::POST,
            "/api/fdd/analyze",
            auth,
            Some(body.clone()),
        )
        .await;
        assert_refused(status, &text, "POST /api/fdd/analyze");
        assert!(
            !text.contains("fault_hours") && !text.contains("insufficient_roles"),
            "analyze response disclosed a diagnostic result: {text}"
        );
        assert_eq!(
            finding_count(&h.db, FREEZING_RULE).await,
            before,
            "analyze persisted a new freezing finding"
        );
    }
}
