//! Transport tests for the external MCP client.
//!
//! Covers endpoint selection, JSON/SSE reply parsing, the bearer key, tool
//! routing, connection failures and the response size cap.

use axum::{routing::post, Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use t3_webview_api::ai::mcp_client::{
    parse_rpc_reply, read_body_limited, rpc_url, McpClient, McpClientManager, McpServerConfig,
};

#[test]
fn rpc_url_honours_streamable_http_and_legacy_paths() {
    // Streamable HTTP server: the URL is the JSON-RPC endpoint.
    assert_eq!(rpc_url("http://h:1/mcp"), "http://h:1/mcp");
    assert_eq!(rpc_url("http://h:1/mcp/"), "http://h:1/mcp");
    // Legacy HTTP+SSE: already points at the message endpoint.
    assert_eq!(rpc_url("http://h:1/message"), "http://h:1/message");
    // Legacy SSE base URL still needs /message appended.
    assert_eq!(rpc_url("http://h:1/sse"), "http://h:1/sse/message");
}

#[test]
fn parse_rpc_reply_accepts_json_and_sse_frames() {
    let plain = parse_rpc_reply(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#).unwrap();
    assert_eq!(plain["id"], 1);

    let sse = parse_rpc_reply(
        "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\n\n",
    )
    .unwrap();
    assert_eq!(sse["id"], 2);

    assert!(parse_rpc_reply("definitely not json").is_err());
}

/// Records (authorization, accept) of every request the mock receives.
async fn spawn_mock_mcp() -> (String, Arc<Mutex<Vec<(String, String)>>>) {
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
    let seen_handler = seen.clone();
    let app = Router::new().route(
        "/mcp",
        post(move |headers: axum::http::HeaderMap, body: String| {
            let seen = seen_handler.clone();
            async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let accept = headers
                    .get("accept")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                seen.lock().unwrap_or_else(|e| e.into_inner()).push((auth, accept));

                let request: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let id = request["id"].clone();
                let payload = match request["method"].as_str().unwrap_or("") {
                    "initialize" => json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": "2024-11-05" } }),
                    "tools/list" => json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": [
                        { "name": "mock_echo", "description": "Echo", "inputSchema": { "type": "object" } }
                    ] } }),
                    "tools/call" => json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [ { "type": "text", "text": "pong" } ] } }),
                    _ => json!({ "jsonrpc": "2.0", "id": id, "error": { "message": "unknown method" } }),
                };
                Json(payload)
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{}/mcp", addr), seen)
}

fn config(id: &str, url: String, api_key: Option<&str>) -> McpServerConfig {
    McpServerConfig {
        id: id.to_string(),
        name: id.to_string(),
        url,
        api_key: api_key.map(|k| k.to_string()),
        enabled: true,
    }
}

#[tokio::test]
async fn connect_uses_the_advertised_endpoint_and_sends_the_api_key() {
    let (url, seen) = spawn_mock_mcp().await;
    let mut client = McpClient::new(config("mock", url, Some("secret")));

    client.connect().await.expect("connect should succeed");
    assert!(client.connected);
    assert_eq!(client.tools.len(), 1);
    assert_eq!(client.tools[0].name, "mock_echo");

    let calls = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(calls.len(), 2, "initialize + tools/list");
    assert!(
        calls.iter().all(|(auth, _)| auth == "Bearer secret"),
        "api_key must be sent: {:?}",
        calls
    );
    assert!(calls.iter().all(|(_, accept)| accept.contains("text/event-stream")));
}

#[tokio::test]
async fn call_tool_returns_the_result_payload() {
    let (url, _seen) = spawn_mock_mcp().await;
    let mut client = McpClient::new(config("mock", url, None));
    client.connect().await.expect("connect");

    let result = client
        .call_tool("mock_echo", &json!({ "text": "hi" }))
        .await
        .expect("tool call");
    assert_eq!(result["content"][0]["text"], "pong");
}

#[tokio::test]
async fn unreachable_server_reports_an_error_but_stays_registered() {
    let manager = McpClientManager::new();
    // Port 1 on loopback refuses immediately.
    let result = manager
        .add_server(config("dead", "http://127.0.0.1:1/mcp".to_string(), None))
        .await;

    assert!(result.is_err(), "connect failure must be reported");
    assert_eq!(manager.get_configs().await.len(), 1, "still registered");
    assert!(manager.get_external_tools().await.is_empty(), "no tools advertised");
    assert!(manager.try_call_external("mock_echo", &json!({})).await.is_none());
}

#[tokio::test]
async fn oversized_bodies_are_rejected() {
    let app = Router::new().route(
        "/big",
        post(|| async { "x".repeat(200) }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("http://{}/big", addr))
        .send()
        .await
        .unwrap();

    let error = read_body_limited(response, 50).await.unwrap_err();
    assert!(error.to_string().contains("too large"), "got: {}", error);
}
