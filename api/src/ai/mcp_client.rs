// AI Chat — External MCP Client.
//
// Connects to an external MCP server via Streamable HTTP transport,
// discovers its tools via tools/list, and routes tool calls.
//
// Protocol: https://spec.modelcontextprotocol.io/

use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

use super::providers::ToolDef;
use super::types::AiError;

/// Cap on the connection phase (DNS/TCP/TLS). Shared with the LLM providers so a
/// blackholed host fails in seconds instead of burning the OS TCP timeout.
const CONNECT_TIMEOUT: Duration = super::providers::CONNECT_TIMEOUT;
/// `initialize` + `tools/list` must answer quickly — anything slower is a
/// misconfigured URL rather than a slow tool.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
/// Tool calls may legitimately take a while (windowing, DB work).
const TOOL_TIMEOUT: Duration = Duration::from_secs(30);
/// Hard cap on a JSON-RPC response body.
const MAX_BODY_BYTES: usize = 1_000_000;

/// JSON-RPC endpoint for a configured MCP server URL.
///
/// Streamable-HTTP servers (spec 2025-03-26, e.g. `http://host:9001/mcp`) accept
/// JSON-RPC on the advertised URL itself, while the legacy HTTP+SSE transport
/// posts to `<url>/message`. Appending `/message` unconditionally turned
/// `…/mcp` into `…/mcp/message`, which 404s on every modern server.
///
/// Public so the transport tests in `tests/mcp_client_transport.rs` can call it.
pub fn rpc_url(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if base.ends_with("/message") || base.ends_with("/mcp") {
        base.to_string()
    } else {
        format!("{}/message", base)
    }
}

/// Read a response body with a hard size cap. `content_length()` is absent on
/// chunked responses, so the old pre-parse check could be bypassed entirely.
///
/// Public so the transport tests in `tests/mcp_client_transport.rs` can call it.
pub async fn read_body_limited(res: reqwest::Response, limit: usize) -> Result<String, AiError> {
    let mut stream = res.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| AiError::Provider(format!("MCP read error: {}", e)))?;
        if buf.len() + chunk.len() > limit {
            return Err(AiError::Provider(format!(
                "MCP response too large (max {} KB)",
                limit / 1000
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Parse a JSON-RPC reply that may be plain JSON or SSE-framed (`data: {...}`),
/// which is what a Streamable-HTTP MCP server returns for a POST.
///
/// Public so the transport tests in `tests/mcp_client_transport.rs` can call it.
pub fn parse_rpc_reply(text: &str) -> Result<Value, AiError> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return Ok(value);
    }
    for line in trimmed.lines() {
        if let Some(data) = line.trim().strip_prefix("data:") {
            if let Ok(value) = serde_json::from_str::<Value>(data.trim()) {
                return Ok(value);
            }
        }
    }
    Err(AiError::Provider(
        "MCP response parse error: neither JSON nor SSE-framed JSON".to_string(),
    ))
}

/// Configuration for an external MCP server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub enabled: bool,
}

/// A connected external MCP server.
pub struct McpClient {
    pub config: McpServerConfig,
    pub tools: Vec<ToolDef>,
    pub connected: bool,
    client: Client,
}

impl McpClient {
    pub fn new(config: McpServerConfig) -> Self {
        // A LAN/loopback MCP server must be reached directly — the machine's
        // proxy answers 502 for private addresses. Remote servers keep the proxy.
        let mut builder = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOOL_TIMEOUT);
        if super::providers::is_local_endpoint(&config.url) {
            builder = builder.no_proxy();
        }
        Self {
            config,
            tools: vec![],
            connected: false,
            client: builder.build().unwrap_or_default(),
        }
    }

    /// Build a JSON-RPC POST with the transport headers and optional API key.
    fn post_rpc(&self, body: &Value, timeout: Duration) -> reqwest::RequestBuilder {
        let mut request = self
            .client
            .post(rpc_url(&self.config.url))
            .header("Content-Type", "application/json")
            // Streamable HTTP servers require both media types on the request.
            .header("Accept", "application/json, text/event-stream")
            .json(body)
            .timeout(timeout);

        if let Some(key) = self
            .config
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            request = request.bearer_auth(key);
        }
        request
    }

    /// Connect to the MCP server and discover tools.
    /// Sends initialize → tools/list requests via JSON-RPC over HTTP.
    pub async fn connect(&mut self) -> Result<(), AiError> {
        // Step 1: initialize
        let init_body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": crate::app_config::app_slug(), "version": "1.0" }
            }
        });

        let res = self
            .post_rpc(&init_body, HANDSHAKE_TIMEOUT)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("MCP connect failed: {}", e)))?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(AiError::Provider(format!(
                "MCP init returned {}: {}",
                status,
                body
            )));
        }

        // Step 2: tools/list
        let tools_body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        });

        let res = self
            .post_rpc(&tools_body, HANDSHAKE_TIMEOUT)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("MCP tools/list failed: {}", e)))?;

        let json = parse_rpc_reply(&read_body_limited(res, MAX_BODY_BYTES).await?)?;

        let tool_list = json
            .get("result")
            .and_then(|r| r.get("tools"))
            .and_then(|t| t.as_array())
            .cloned()
            .unwrap_or_default();

        self.tools = tool_list
            .iter()
            .map(|t| ToolDef {
                name: t["name"].as_str().unwrap_or("").to_string(),
                description: t["description"].as_str().unwrap_or("").to_string(),
                input_schema: t.get("inputSchema").cloned().unwrap_or(json!({})),
            })
            .collect();

        self.connected = true;
        Ok(())
    }

    /// Call a tool on this external MCP server.
    /// Includes timeout, size limits, and response validation.
    pub async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &Value,
    ) -> Result<Value, AiError> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": tool_name,
                "arguments": arguments
            }
        });

        let res = self
            .post_rpc(&body, TOOL_TIMEOUT)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    AiError::Provider(format!("MCP tool '{}' timed out after 30s", tool_name))
                } else {
                    AiError::Provider(format!("MCP tool call failed: {}", e))
                }
            })?;

        let json = parse_rpc_reply(&read_body_limited(res, MAX_BODY_BYTES).await?)?;

        // Validate response has expected structure
        if let Some(err) = json.get("error") {
            return Err(AiError::Provider(format!(
                "MCP tool error: {}",
                err.get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("unknown")
            )));
        }

        // Must have a "result" field
        match json.get("result") {
            Some(result) => Ok(result.clone()),
            None => Err(AiError::Provider(format!(
                "MCP response missing 'result' field for tool '{}'", tool_name
            ))),
        }
    }
}

/// Thread-safe manager for all external MCP clients.
pub struct McpClientManager {
    pub clients: Arc<RwLock<Vec<McpClient>>>,
}

impl Default for McpClientManager {
    fn default() -> Self {
        Self::new()
    }
}

impl McpClientManager {
    pub fn new() -> Self {
        Self {
            clients: Arc::new(RwLock::new(vec![])),
        }
    }

    /// Register a server and try to connect to it.
    ///
    /// The client is always registered (so it can be retried on the next
    /// activation/startup), but the connect failure is returned so callers can
    /// tell the user instead of silently pretending the server is usable.
    pub async fn add_server(&self, config: McpServerConfig) -> Result<(), AiError> {
        let mut client = McpClient::new(config.clone());

        let connect_result = client.connect().await;
        if let Err(e) = &connect_result {
            tracing::warn!("MCP server '{}' unreachable on add: {}", config.name, e);
        }

        let mut clients = self.clients.write().await;
        // Replace existing with same ID if present
        clients.retain(|c| c.config.id != config.id);
        clients.push(client);

        connect_result
    }

    /// Remove a server by ID.
    pub async fn remove_server(&self, id: &str) {
        let mut clients = self.clients.write().await;
        clients.retain(|c| c.config.id != id);
    }

    /// Remove all connected clients.
    pub async fn clear(&self) {
        let mut clients = self.clients.write().await;
        clients.clear();
    }

    /// Get all external tools from connected servers.
    pub async fn get_external_tools(&self) -> Vec<ToolDef> {
        let clients = self.clients.read().await;
        clients
            .iter()
            .filter(|c| c.config.enabled && c.connected)
            .flat_map(|c| c.tools.clone())
            .collect()
    }

    /// IDs of the servers that connected successfully.
    pub async fn connected_ids(&self) -> Vec<String> {
        self.clients
            .read()
            .await
            .iter()
            .filter(|c| c.connected)
            .map(|c| c.config.id.clone())
            .collect()
    }

    /// Check if a tool name belongs to an external client and call it.
    pub async fn try_call_external(
        &self,
        tool_name: &str,
        arguments: &Value,
    ) -> Option<Result<Value, AiError>> {
        let clients = self.clients.read().await;
        for client in clients.iter() {
            // Only route to servers that are actually active and connected.
            if !client.config.enabled || !client.connected {
                continue;
            }
            if client.tools.iter().any(|t| t.name == tool_name) {
                return Some(client.call_tool(tool_name, arguments).await);
            }
        }
        None
    }

    /// Get configs for all registered servers (for frontend).
    pub async fn get_configs(&self) -> Vec<McpServerConfig> {
        let clients = self.clients.read().await;
        clients.iter().map(|c| c.config.clone()).collect()
    }
}
