//! A documentation page id must not disclose markdown stored outside the docs root.
//!
//! `GET /api/docs/page` and the MCP tool `t3000_report_docs_page` both pass the
//! caller-supplied id to `docs_index::page`. These tests drive those entry
//! points. They fail while an id with parent-directory segments, or an absolute
//! path, is still read and returned.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Query;
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tower::ServiceExt;
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::mcp::create_mcp_routes;
use t3_webview_api::support::create_support_routes;
use t3_webview_api::support::routes::{docs_page_handler, PageQuery};

struct TempTree {
    base: PathBuf,
}

impl Drop for TempTree {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.base).ok();
    }
}

fn write_md(path: &Path, marker: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, format!("# Notes\n\n{marker}\n")).unwrap();
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

async fn memory_state() -> T3AppState {
    let mut options = sea_orm::ConnectOptions::new("sqlite::memory:");
    options
        .max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(options)
        .await
        .expect("in-memory database");
    let conn = Arc::new(Mutex::new(db));
    T3AppState {
        conn: conn.clone(),
        t3_device_conn: None,
        local_config_conn: Some(conn),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: String::new(),
        server_db_connected: false,
    }
}

async fn http_get(app: &Router, id: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/docs/page?id={}", percent_encode(id)))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn handler_body(id: &str) -> Result<String, String> {
    match docs_page_handler(Query(PageQuery { id: id.to_string() })).await {
        Ok(axum::Json(value)) => Ok(value.to_string()),
        Err((_, axum::Json(value))) => Err(value.to_string()),
    }
}

async fn mcp_call(app: &Router, id: &str) -> (StatusCode, String) {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "t3000_report_docs_page",
            "arguments": { "id": id }
        }
    });
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/mcp")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn assert_hidden(source: &str, id: &str, body: &str, marker: &str) {
    assert!(
        !body.contains(marker),
        "{source} disclosed markdown from outside the docs root for id {id:?}: {body}"
    );
}

/// Published pages stay readable. Parent segments and absolute ids must not
/// return markdown that lives outside the docs root, including a sibling
/// directory whose name only shares the root's prefix.
#[tokio::test]
async fn docs_page_id_cannot_read_markdown_outside_the_docs_root() {
    let stamp = std::process::id();
    let base = std::env::temp_dir().join(format!("t3000-docs-traversal-{stamp}"));
    let _cleanup = TempTree { base: base.clone() };
    let docs = base.join("docs");
    let inside_marker = format!("INSIDE-DOCS-{stamp}");
    let parent_marker = format!("OUTSIDE-PARENT-{stamp}");
    let sibling_marker = format!("OUTSIDE-SIBLING-{stamp}");
    let page_id = format!("t3000/published-{stamp}");
    let outside_name = format!("private-{stamp}");

    write_md(
        &docs.join("t3000").join(format!("published-{stamp}.md")),
        &inside_marker,
    );
    write_md(
        &base.join("outside").join(format!("{outside_name}.md")),
        &parent_marker,
    );
    let sibling = base.join("docs_sibling").join(format!("{outside_name}.md"));
    write_md(&sibling, &sibling_marker);

    // The index is process-global and resolved on first use. Point it at this
    // tree before either entry point reads a page.
    std::env::set_var("T3000_DOCS_ROOT", &docs);

    let state = memory_state().await;
    let docs_app = create_support_routes().with_state(state.clone());
    let mcp_app = create_mcp_routes().with_state(state);

    let (status, body) = http_get(&docs_app, &page_id).await;
    assert_eq!(status, StatusCode::OK, "published page: {body}");
    assert!(
        body.contains(&inside_marker),
        "a page inside the docs root must still be served: {body}"
    );

    let parent_id = format!("../outside/{outside_name}");
    let nested_id = format!("t3000/../../outside/{outside_name}");
    let backslash_id = format!("..\\outside\\{outside_name}");
    let absolute_parent = base
        .join("outside")
        .join(&outside_name)
        .to_string_lossy()
        .replace('\\', "/");
    let absolute_with_dotdot = format!(
        "{}/../outside/{outside_name}",
        docs.to_string_lossy().replace('\\', "/")
    );
    let absolute_sibling = sibling
        .with_extension("")
        .to_string_lossy()
        .replace('\\', "/");

    let outside_ids = [
        (parent_id, parent_marker.as_str()),
        (nested_id, parent_marker.as_str()),
        (backslash_id, parent_marker.as_str()),
        (absolute_parent, parent_marker.as_str()),
        (absolute_with_dotdot, parent_marker.as_str()),
        (absolute_sibling, sibling_marker.as_str()),
    ];

    for (id, marker) in &outside_ids {
        match handler_body(id).await {
            Ok(body) => {
                assert_hidden("docs_page_handler", id, &body, marker);
                panic!("docs_page_handler served a page outside the docs root for id {id:?}: {body}");
            }
            Err(body) => assert_hidden("docs_page_handler", id, &body, marker),
        }

        let (status, body) = http_get(&docs_app, id).await;
        assert_hidden("GET /api/docs/page", id, &body, marker);
        assert!(
            !status.is_success(),
            "GET /api/docs/page returned {status} for id {id:?}: {body}"
        );

        let (status, body) = mcp_call(&mcp_app, id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "MCP transport failed for id {id:?}: {body}"
        );
        assert_hidden("POST /api/mcp t3000_report_docs_page", id, &body, marker);
        let tool_text = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| {
                value
                    .pointer("/result/content/0/text")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        assert_hidden("t3000_report_docs_page", id, &tool_text, marker);
    }
}
