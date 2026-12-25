// AI Chat — Axum route handlers.
//
// POST   /api/ai/chat          — SSE streaming chat (with tool-call loop)
// DELETE /api/ai/sessions/:id  — Clear a session
// GET    /api/ai/settings    — Get stored AI settings (Phase 3)
// PUT    /api/ai/settings    — Save AI settings (Phase 3)
// GET    /api/ai/tools       — List available MCP tools for transparency

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{
        sse::{Event, Sse},
        IntoResponse, Json,
    },
    routing::{get, patch, post, put},
    Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::Arc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tracing::info;

use crate::app_state::T3AppState;
use crate::mcp::tools::TOOLS;
use crate::ai::prompt_builder;

use super::providers::{get_provider, ToolDef};
use super::session::SessionManager;
use super::types::{AiError, ChatRequest, Message, StreamEvent};
use super::mcp_client::{McpClient, McpClientManager, McpServerConfig};
use chrono::Utc;

// ═══ Lazy-initialized singletons ═══

static SESSION_MANAGER: once_cell::sync::Lazy<Arc<SessionManager>> =
    once_cell::sync::Lazy::new(|| Arc::new(SessionManager::new()));

pub(crate) static MCP_CLIENT_MANAGER: once_cell::sync::Lazy<Arc<McpClientManager>> =
    once_cell::sync::Lazy::new(|| {
        let mgr = Arc::new(McpClientManager::new());
        let mgr_clone = mgr.clone();
        tokio::spawn(async move {
            if let Ok(configs) = super::session_store::load_mcp_servers() {
                for config in configs {
                    if config.enabled {
                        let _ = mgr_clone.add_server(config).await;
                    } else {
                        // Load disabled servers into memory without connecting
                        let mut clients = mgr_clone.clients.write().await;
                        clients.push(McpClient::new(config));
                    }
                }
            }
        });
        mgr
    });

// ═══ Tool definitions (built-in + external) ═══

/// Built-in tools plus external ones; built-ins win on a name clash and
/// duplicates are dropped. Pure so it can be unit-tested.
/// Public so the merge tests in `tests/ai_tool_merge.rs` can call it.
pub fn merge_tool_defs(mut tools: Vec<ToolDef>, external: Vec<ToolDef>) -> Vec<ToolDef> {
    for ext in external {
        if ext.name.is_empty() || tools.iter().any(|t| t.name == ext.name) {
            continue;
        }
        tools.push(ext);
    }
    tools
}

/// Built-in T3000 tools plus the tools of every connected external MCP server.
///
/// External tools must be advertised here — the model can only call a tool it
/// was told about, so previously an added MCP server was registered and callable
/// in `try_call_external` but never actually reachable from a chat.
async fn get_all_tool_defs() -> Vec<ToolDef> {
    // The model sees the same names the MCP `tools/list` advertises — the tool ids
    // themselves (`t3_device_list`) — and dispatches them unchanged.
    let tools: Vec<ToolDef> = TOOLS
        .iter()
        .map(|t| ToolDef {
            name: t.name.to_string(),
            description: crate::mcp::wire::rewrite_tool_refs(
                &crate::app_config::brand_text(t.description),
            ),
            input_schema: crate::mcp::wire::rewrite_value(&t.input_schema),
        })
        .collect();

    merge_tool_defs(tools, MCP_CLIENT_MANAGER.get_external_tools().await)
}

// ═══ POST /api/ai/chat ═══

pub async fn handle_ai_chat(
    State(state): State<T3AppState>,
    Json(req): Json<ChatRequest>,
) -> impl IntoResponse {
    let session_manager = SESSION_MANAGER.clone();

    // Create a channel for streaming events
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Result<Event, std::convert::Infallible>>();

    // Reject unconfigured requests before starting a chat — emit one SSE error
    // event and close the stream. The endpoint is the operator-saved one, never
    // a URL from the request body: this server dials whatever it is given.
    let endpoint = super::session::stored_endpoint_for(&req.provider);
    if req.model.trim().is_empty() || endpoint.is_none() {
        let _ = tx.send(Ok(Event::default().data(
            serde_json::to_string(&StreamEvent::Error {
                message: "AI assistant is not configured. Set your endpoint URL and model name in Settings.".to_string(),
            })
            .unwrap_or_else(|_| r#"{"event":"error","data":{"message":"AI assistant is not configured."}}"#.to_string()),
        )));
        drop(tx);
        return Sse::new(UnboundedReceiverStream::new(rx));
    }
    let endpoint = endpoint.unwrap_or_default();

    let session = session_manager.create_or_resume(&req, &endpoint).await;

    // Spawn the chat processing task
    let state_clone = state.clone();
    tokio::spawn(async move {
        if let Err(e) = process_chat(session_manager, session, &state_clone, &tx).await {
            let _ = tx.send(Ok(Event::default().data(
                serde_json::to_string(&StreamEvent::Error {
                    message: e.to_string(),
                })
                .unwrap_or_else(|_| r#"{"event":"error","data":{"message":"Unknown error"}}"#.to_string()),
            )));
        }
        // Channel closed when tx is dropped — SSE stream ends
    });

    let stream = UnboundedReceiverStream::new(rx);

    Sse::new(stream)
        .keep_alive(
            axum::response::sse::KeepAlive::new()
                .interval(std::time::Duration::from_secs(15))
                .text("keep-alive"),
        )
}

/// Core chat processing — manages the tool-call loop.
/// Events are forwarded to the SSE stream in real-time (no buffering).
async fn process_chat(
    session_manager: Arc<SessionManager>,
    session: super::session::Session,
    state: &T3AppState,
    tx: &tokio::sync::mpsc::UnboundedSender<Result<Event, Infallible>>,
) -> Result<(), AiError> {
    let provider = Arc::new(get_provider(&session.provider)?);
    let tools = get_all_tool_defs().await;
    info!("[AI] process_chat START: provider={} model={} endpoint={} tools={} session_msgs={}",
        session.provider, session.model, session.endpoint, tools.len(), session.messages.len());

    // Send the system prompt if this is a new conversation
    let messages = if session.messages.iter().any(|m| m.role == "system") {
        // Re-classify persona if user's latest message changes the intent
        let old_persona = session.messages.iter()
            .find(|m| m.role == "system")
            .and_then(|m| {
                if m.content.contains("## Role: Diagnostics") { Some("Diagnostics") }
                else if m.content.contains("## Role: BACnet/Network") { Some("BACnetDebugging") }
                else if m.content.contains("## Role: IO Configuration") { Some("IOEditing") }
                else if m.content.contains("## Role: Haystack/Brick") { Some("HaystackTagging") }
                else if m.content.contains("## Role: Schedule & Control") { Some("ScheduleProgramming") }
                else if m.content.contains("## Role: Graphics & Navigation") { Some("GraphicsEditor") }
                else if m.content.contains("## Role: Device Settings") { Some("SettingsConfiguration") }
                else if m.content.contains("## Role: Building Overview") { Some("BuildingOverview") }
                else { None }
            });
        let last_user = session.messages.iter().rfind(|m| m.role == "user")
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let provider_is_local = session.provider == "local";
        let memories = load_memories_for_prompt().unwrap_or_default();
        let new_persona = prompt_builder::classify_persona(last_user);
        if let Some(old) = old_persona {
            if old != new_persona.label() {
                info!("Persona switched: {} -> {}", old, new_persona.label());
            }
        }
        // Rebuild system prompt with current persona
        let new_system = prompt_builder::build_system_prompt(last_user, provider_is_local, &memories);
        let mut msgs = session.messages.clone();
        if let Some(first) = msgs.first_mut() {
            if first.role == "system" {
                first.content = new_system;
            }
        }
        msgs
    } else {
        let last_user = session.messages.iter().rfind(|m| m.role == "user")
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let provider_is_local = session.provider == "local";
        let memories = load_memories_for_prompt().unwrap_or_default();
        let mut msgs = vec![Message {
            role: "system".to_string(),
            content: prompt_builder::build_system_prompt(last_user, provider_is_local, &memories),
            name: None,
            tool_calls: None,
            tool_call_id: None,
            ui: None,
        }];
        msgs.extend(session.messages.clone());
        msgs
    };

    // Outer loop: keep calling the LLM until it produces a final response
    let mut current_messages = messages;
    let max_iterations = 100;

    for iteration in 0..max_iterations {
        info!("[AI] === Iteration {}/{} === messages={}", iteration + 1, max_iterations, current_messages.len());

        // Trim old tool results to prevent context overflow on local models
        if session.provider == "local" {
            trim_old_tool_results(&mut current_messages);
        }

        let (inner_tx, mut inner_rx) = tokio::sync::mpsc::unbounded_channel::<StreamEvent>();

        // Spawn the provider call — it streams events into inner_tx
        info!("[AI] Iteration {}: calling LLM provider...", iteration + 1);

        // Keep the UI informed. Without a status event the frontend can only
        // show a static "Thinking…" while the provider is contacted.
        let iteration_status = if iteration == 0 {
            format!("Sending request to {} ({})…", session.provider, session.model)
        } else {
            format!("Continuing after tool results (step {})…", iteration + 1)
        };
        if let Ok(status_json) = serde_json::to_string(&StreamEvent::Status {
            phase: "thinking".to_string(),
            message: iteration_status,
        }) {
            let _ = tx.send(Ok(Event::default().data(status_json)));
        }
        let llm_start = std::time::Instant::now();
        let provider_tx = inner_tx.clone();
        let provider_handle = {
            let provider = Arc::clone(&provider);
            let endpoint = session.endpoint.clone();
            let api_key = session.api_key.clone();
            let model = session.model.clone();
            let messages = current_messages.clone();
            let tools = tools.clone();
            tokio::spawn(async move {
                provider
                    .stream_chat(&endpoint, api_key.as_deref(), &model, &messages, &tools, &provider_tx)
                    .await
            })
        };

        // Drop our handle to inner_tx so the receiver closes when provider finishes
        drop(inner_tx);

        // ── Forward events to SSE in real-time while tracking tool calls ──
        // (id, name, args, gemini thought_signature)
        let mut tool_call_records: Vec<(String, String, String, Option<String>)> = vec![];
        let mut assistant_text = String::new();

        while let Some(event) = inner_rx.recv().await {
            // Track tool calls for the loop decision
            match &event {
                StreamEvent::ToolCall { id, name, arguments, thought_signature } => {
                    tool_call_records.push((id.clone(), name.clone(), arguments.clone(), thought_signature.clone()));
                }
                StreamEvent::TextDelta { content } => {
                    assistant_text.push_str(content);
                }
                _ => {}
            }

            // Forward immediately to the SSE stream
            let json = serde_json::to_string(&event).unwrap();
            let _ = tx.send(Ok(Event::default().data(json)));
        }

        // Wait for provider to complete and check for errors
        let finish_reason = match provider_handle.await {
            Ok(Ok(reason)) => {
                let elapsed = llm_start.elapsed();
                info!("[AI] Iteration {}: LLM done in {:?}, finish_reason={:?}, text_len={}, tool_calls={}",
                    iteration + 1, elapsed, reason, assistant_text.len(), tool_call_records.len());
                reason.unwrap_or_else(|| "stop".into())
            }
            Ok(Err(e)) => {
                info!("[AI] Iteration {}: LLM error: {}", iteration + 1, e);
                return Err(e);
            }
            Err(join_err) => {
                info!("[AI] Iteration {}: Provider task panicked: {}", iteration + 1, join_err);
                return Err(AiError::Stream(format!("Provider task panicked: {}", join_err)));
            }
        };

        // ── No tools called — this is the final turn ──
        if tool_call_records.is_empty() {
            info!("[AI] No tools called — final turn complete. text_len={} finish={}", assistant_text.len(), finish_reason);

            // Append assistant message to conversation
            if !assistant_text.is_empty() {
                current_messages.push(Message {
                    role: "assistant".to_string(),
                    content: assistant_text.clone(),
                    name: None,
                    tool_calls: None,
                    tool_call_id: None,
                    ui: None,
                });
            }

            // Send done event
            let done_json = serde_json::to_string(&StreamEvent::Done {
                session_id: session.id.clone(),
                finish_reason: Some(finish_reason),
            })
            .unwrap();
            let _ = tx.send(Ok(Event::default().data(done_json)));

            // Persist session
            let title = super::session_store::auto_title(
                current_messages
                    .iter().rfind(|m| m.role == "user")
                    .map(|m| m.content.as_str())
                    .unwrap_or("New Chat"),
            );
            match super::session_store::save_session(&super::session_store::SessionFile {
                id: session.id.clone(),
                title: title.clone(),
                created_at: Utc::now().to_rfc3339(),
                provider: session.provider.clone(),
                model: session.model.clone(),
                messages: current_messages.clone(),
            }) {
                Ok(()) => info!("[AI] Session saved: {} ({})", session.id, title),
                Err(e) => info!("[AI] Failed to save session {}: {}", session.id, e),
            }

            session_manager
                .update_messages(&session.id, current_messages)
                .await;

            return Ok(());
        }

        // ── Tools were called — execute them and loop ──
        info!("[AI] {} tool(s) called, executing (iteration {})", tool_call_records.len(), iteration + 1);

        let mut tool_results: Vec<(String, String)> = vec![];  // (id, result)
        let tool_start = std::time::Instant::now();

        for (tc_id, tc_name, tc_args, _thought_signature) in &tool_call_records {
            let tc_start = std::time::Instant::now();
            info!("[AI] Tool {}/{}: {} args={}", tool_results.len() + 1, tool_call_records.len(), tc_name, tc_args);

            // Safety guard: block write tools without confirm
            if is_write_tool(tc_name) && !has_confirm(tc_args) {
                info!("[AI] BLOCKED write tool {}: missing confirm:true in args", tc_name);
                let blocked = wrap_error(tc_name, "This write operation requires user confirmation. Please ask the user before proceeding.");
                let event = StreamEvent::ToolResult {
                    id: tc_id.clone(),
                    result: blocked.clone(),
                };
                let json = serde_json::to_string(&event).unwrap();
                let _ = tx.send(Ok(Event::default().data(json)));
                tool_results.push((tc_id.clone(), blocked));
                continue;
            }

            match execute_mcp_tool(tc_name, tc_args, state).await {
                Ok(result) => {
                    let elapsed = tc_start.elapsed();
                    let result_json = serde_json::to_string(&result).unwrap_or_else(|_| "null".to_string());
                    info!("[AI] Tool {} OK in {:?} -> {} chars", tc_name, elapsed, result_json.len());
                    let truncated = truncate_tool_result(&result_json);
                    let wrapped = wrap_result(tc_name, &truncated);
                    let event = StreamEvent::ToolResult {
                        id: tc_id.clone(),
                        result: wrapped.clone(),
                    };
                    let json = serde_json::to_string(&event).unwrap();
                    let _ = tx.send(Ok(Event::default().data(json)));
                    tool_results.push((tc_id.clone(), wrapped));
                }
                Err(e) => {
                    let elapsed = tc_start.elapsed();
                    info!("[AI] Tool {} FAILED in {:?}: {}", tc_name, elapsed, e);
                    let wrapped = wrap_error(tc_name, &e);
                    let event = StreamEvent::ToolResult {
                        id: tc_id.clone(),
                        result: wrapped.clone(),
                    };
                    let json = serde_json::to_string(&event).unwrap();
                    let _ = tx.send(Ok(Event::default().data(json)));
                    tool_results.push((tc_id.clone(), wrapped));
                }
            }
        }

        info!("[AI] All {} tools executed in {:?}", tool_results.len(), tool_start.elapsed());

        // Build assistant message with tool calls for the next iteration
        let openai_tool_calls: Vec<super::types::ToolCall> = tool_call_records
            .iter()
            .map(|(id, name, args, thought_signature)| super::types::ToolCall {
                id: id.clone(),
                call_type: "function".to_string(),
                function: super::types::FunctionCall {
                    name: name.clone(),
                    arguments: args.clone(),
                    thought_signature: thought_signature.clone(),
                },
            })
            .collect();

        current_messages.push(Message {
            role: "assistant".to_string(),
            content: String::new(),
            name: None,
            tool_calls: Some(openai_tool_calls),
            ui: None,
            tool_call_id: None,
        });

        // Build a lookup of tc_id → name from the tool_call_records
        let name_map: std::collections::HashMap<&str, &str> = tool_call_records
            .iter()
            .map(|(id, name, _, _)| (id.as_str(), name.as_str()))
            .collect();

        for (tc_id, result) in &tool_results {
            let tool_name = name_map.get(tc_id.as_str()).map(|s| s.to_string());
            current_messages.push(Message {
                role: "tool".to_string(),
                content: result.clone(),
                name: tool_name,
                tool_calls: None,
                ui: None,
                tool_call_id: Some(tc_id.clone()),
            });
        }

        // Continue the loop — the LLM will process the tool results
    }

    // Exceeded max iterations
    info!("[AI] MAX ITERATIONS ({}) exceeded — aborting. Last messages count: {}", max_iterations, current_messages.len());
    Err(AiError::Stream(
        "Unable to complete your request — maximum tool calls reached.\nTry again, start a new chat, or increase the local model token limit. If it persists, post and seek help at https://forums.temcocontrols.com/".to_string(),
    ))
}

/// Execute an MCP tool via the existing MCP dispatch machinery.
async fn execute_mcp_tool(
    name: &str,
    arguments: &str,
    state: &T3AppState,
) -> Result<Value, String> {
    super::tool_executor::execute_tool(name, arguments, state).await
}

/// Check if a tool is a write/dangerous tool that requires confirmation.
const WRITE_TOOLS: &[&str] = &[
    "t3_point_write",
    "t3_point_write_batch",
    "t3_settings_write",
    "t3_device_control",
    "t3_device_delete",
    "t3_fdd_rule_create",
    "t3_fdd_rule_update",
    "t3_fdd_rule_toggle",
    "t3_fdd_rule_import",
];

fn is_write_tool(name: &str) -> bool {
    // A legacy `t3000_*` name is mapped onto the id the list holds.
    let canonical = crate::mcp::wire::canonical_name(name);
    WRITE_TOOLS.contains(&canonical.as_str())
}

/// Verify that a write tool has confirm:true in its arguments.
fn has_confirm(arguments: &str) -> bool {
    arguments.contains("\"confirm\": true") || arguments.contains("\"confirm\":true")
}

/// Wrap a successful tool result in a consistent schema.
fn wrap_result(tool_name: &str, result_json: &str) -> String {
    // If result is already a well-formed JSON object, wrap it
    // Otherwise treat it as raw data
    format!(r#"{{"tool":"{}","ok":true,"data":{}}}"#, tool_name, result_json)
}

/// Wrap an error in a consistent schema.
fn wrap_error(tool_name: &str, message: &str) -> String {
    let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
    format!(r#"{{"tool":"{}","ok":false,"error":"{}"}}"#, tool_name, escaped)
}

/// Load site memories as key-value pairs for the system prompt.
fn load_memories_for_prompt() -> Result<Vec<(String, String)>, ()> {
    // Same file the MCP memory tools persist — `<runtime>\ResourceFile\webview\t3web\ai-assistant`.
    let path = crate::mcp::storage::memory_file();
    let content = std::fs::read_to_string(&path).unwrap_or_else(|_| "[]".into());
    let v: serde_json::Value = serde_json::from_str(&content).map_err(|_| ())?;
    let arr = v.as_array().ok_or(())?;
    let mut result = Vec::new();
    for entry in arr {
        let key = entry.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let content = entry.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !key.is_empty() {
            result.push((key, content));
        }
    }
    Ok(result)
}

/// Truncate tool results exceeding MAX_TOOL_RESULT_CHARS to prevent
/// local models from choking on large responses (trendlog exports, point lists).
const MAX_TOOL_RESULT_CHARS: usize = 8000;

fn truncate_tool_result(json: &str) -> String {
    if json.len() <= MAX_TOOL_RESULT_CHARS {
        return json.to_string();
    }
    let truncated = &json[..MAX_TOOL_RESULT_CHARS];
    format!(
        "{}...\n[truncated: {} total chars]",
        truncated,
        json.len(),
    )
}

/// Trim old tool results from the conversation to prevent context overflow.
/// Local models typically have 8K-32K context. Tool results accumulate quickly.
/// We keep the system prompt + last 2 user-assistant exchanges, trimming older tool results.
fn trim_old_tool_results(messages: &mut Vec<Message>) {
    // Rough token estimator: ~4 chars per token
    let total_chars: usize = messages.iter().map(|m| m.content.len()).sum();
    let estimated_tokens = total_chars / 4;

    // Only trim if approaching 30K tokens (effectively disabled for 32K+ models)
    if estimated_tokens < 30000 {
        return;
    }

    // Find the last 2 user messages and keep everything from the second-to-last onward
    let user_indices: Vec<usize> = messages.iter().enumerate()
        .filter(|(_, m)| m.role == "user")
        .map(|(i, _)| i)
        .collect();

    if user_indices.len() > 2 {
        let keep_from = user_indices[user_indices.len() - 2];
        // Keep system prompt (index 0) + messages from keep_from onward
        let system_msg = messages[0].clone();
        let kept: Vec<Message> = messages.drain(keep_from..).collect();
        messages.clear();
        messages.push(system_msg);
        messages.extend(kept);
    }

    // Also truncate remaining tool result messages that are still too long
    for msg in messages.iter_mut() {
        if msg.role == "tool" && msg.content.len() > MAX_TOOL_RESULT_CHARS {
            msg.content = truncate_tool_result(&msg.content);
        }
    }

    let new_chars: usize = messages.iter().map(|m| m.content.len()).sum();
    tracing::info!("[AI] Context trimmed: {}→{} chars (~{}→{} tokens)",
        total_chars, new_chars, total_chars/4, new_chars/4);
}

// ═══ DELETE /api/ai/sessions/:id ═══

pub async fn handle_delete_session(
    Path(session_id): Path<String>,
) -> impl IntoResponse {
    SESSION_MANAGER.delete(&session_id).await;
    let _ = super::session_store::delete_session(&session_id);
    StatusCode::NO_CONTENT
}

// ═══ POST /api/ai/delete-session ═══

pub async fn handle_delete_session_post(
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let session_id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if session_id.is_empty() {
        return Json(json!({"ok": false, "error": "Session ID required"})).into_response();
    }
    SESSION_MANAGER.delete(session_id).await;
    let _ = super::session_store::delete_session(session_id);
    Json(json!({"ok": true})).into_response()
}

// ═══ GET /api/ai/sessions (list) ═══

pub async fn handle_list_sessions() -> impl IntoResponse {
    match super::session_store::load_index() {
        Ok(index) => Json(json!({ "sessions": index })),
        Err(e) => {
            info!("[AI] Failed to load session index: {}", e);
            Json(json!({ "sessions": [] }))
        }
    }
}

// ═══ GET /api/ai/sessions/:id (single) ═══

pub async fn handle_get_session(
    Path(session_id): Path<String>,
) -> impl IntoResponse {
    info!("[AI] GET /api/ai/sessions/{}", session_id);
    match super::session_store::load_session(&session_id) {
        Ok(Some(session)) => {
            info!("[AI] GET session {} OK, {} messages", session_id, session.messages.len());
            Json(json!(session)).into_response()
        }
        Ok(None) => {
            info!("[AI] GET session {} NOT FOUND", session_id);
            StatusCode::NOT_FOUND.into_response()
        }
        Err(e) => {
            info!("[AI] GET session {} ERROR: {}", session_id, e);
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ═══ POST /api/ai/get-session (fallback) ═══

#[derive(Deserialize)]
pub struct GetSessionRequest {
    id: String,
}

pub async fn handle_get_session_post(
    Json(body): Json<GetSessionRequest>,
) -> impl IntoResponse {
    info!("[AI] POST /api/ai/get-session id={}", body.id);
    match super::session_store::load_session(&body.id) {
        Ok(Some(session)) => {
            info!("[AI] POST get-session {} OK, {} messages", body.id, session.messages.len());
            Json(json!(session)).into_response()
        }
        Ok(None) => {
            info!("[AI] POST get-session {} NOT FOUND", body.id);
            StatusCode::NOT_FOUND.into_response()
        }
        Err(e) => {
            info!("[AI] POST get-session {} ERROR: {}", body.id, e);
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ═══ PUT /api/ai/sessions/:id (rename) ═══

pub async fn handle_rename_session(
    Path(session_id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let new_title = body
        .get("title")
        .and_then(|t| t.as_str())
        .unwrap_or("Untitled");

    match super::session_store::load_session(&session_id) {
        Ok(Some(mut session)) => {
            session.title = new_title.to_string();
            if let Err(e) = super::session_store::save_session(&session) {
                info!("[AI] Failed to rename session {}: {}", session_id, e);
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            } else {
                Json(json!({ "ok": true })).into_response()
            }
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            info!("[AI] Failed to load session {}: {}", session_id, e);
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ═══ GET /api/ai/settings ═══

fn non_empty_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
}

/// Stored provider secrets never leave the server: the response only says
/// whether one is set.
fn redact_settings(mut settings: Value) -> Value {
    let has_key = non_empty_str(&settings, "api_key").is_some();
    if let Some(obj) = settings.as_object_mut() {
        obj.remove("api_key");
        obj.insert("api_key_set".to_string(), Value::Bool(has_key));
    }
    settings
}

pub async fn handle_get_settings() -> impl IntoResponse {
    match super::session_store::load_ai_settings() {
        Ok(settings) => Json(redact_settings(settings)),
        Err(_) => Json(json!({
            "provider": "local",
            "model": "",
            "endpoint": "",
            "api_key_set": false,
            "configured": false
        })),
    }
}

// ═══ PUT /api/ai/settings ═══

pub async fn handle_update_settings(
    Json(mut settings): Json<Value>,
) -> impl IntoResponse {
    // Clients no longer receive the stored key, so a save without one keeps
    // it — but only for the same provider and endpoint, so a caller cannot
    // point the stored key at a different server.
    if non_empty_str(&settings, "api_key").is_none() {
        let kept_key = super::session_store::load_ai_settings().ok().and_then(|stored| {
            let same_target = stored.get("provider") == settings.get("provider")
                && stored.get("endpoint") == settings.get("endpoint");
            if same_target {
                non_empty_str(&stored, "api_key").map(str::to_string)
            } else {
                None
            }
        });
        if let Some(obj) = settings.as_object_mut() {
            obj.insert(
                "api_key".to_string(),
                Value::String(kept_key.unwrap_or_default()),
            );
        }
    }
    let _ = super::session_store::save_ai_settings(&settings);
    info!(
        "[AI] Settings updated: provider={} model={}",
        settings.get("provider").and_then(|v| v.as_str()).unwrap_or(""),
        settings.get("model").and_then(|v| v.as_str()).unwrap_or("")
    );
    Json(json!({ "ok": true }))
}

// ═══ MCP Server CRUD ═══

pub async fn handle_list_mcp_servers() -> impl IntoResponse {
    let configs = MCP_CLIENT_MANAGER.get_configs().await;
    let servers: Vec<Value> = configs
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "url": c.url,
                "enabled": c.enabled,
                "has_api_key": c.api_key.as_deref().is_some_and(|k| !k.trim().is_empty()),
            })
        })
        .collect();
    Json(json!({ "servers": servers }))
}

pub async fn handle_add_mcp_server(
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let config = McpServerConfig {
        id: body.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        name: body.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        url: body.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        api_key: body.get("api_key").and_then(|v| v.as_str()).map(|s| s.to_string()),
        enabled: body.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
    };

    if config.name.trim().is_empty() {
        return Json(json!({"ok": false, "error": "Please enter a display name for the server"})).into_response();
    }
    if config.url.trim().is_empty() {
        return Json(json!({"ok": false, "error": "Please enter the MCP server URL"})).into_response();
    }
    if !config.url.starts_with("http://") && !config.url.starts_with("https://") {
        return Json(json!({"ok": false, "error": "URL must start with http:// or https://"})).into_response();
    }

    let config_id = config.id.clone();

    // Always register in memory (mark as not connected if disabled)
    if config.enabled {
        if let Err(e) = MCP_CLIENT_MANAGER.add_server(config.clone()).await {
            // add_server registers the client even on failure — roll it back so
            // the reported error matches reality (nothing was added).
            MCP_CLIENT_MANAGER.remove_server(&config_id).await;
            let msg = format!("{}", e);
            let friendly = if msg.contains("connect") || msg.contains("502") || msg.contains("refused") {
                "Could not reach the MCP server. Check the URL and make sure the server is running."
            } else if msg.contains("timeout") {
                "Connection timed out. The server may be down or the URL is incorrect."
            } else {
                "Failed to add server. Please check your settings and try again."
            };
            return Json(json!({"ok": false, "error": friendly})).into_response();
        }
    } else {
        // Add to memory without connecting
        let mut clients = MCP_CLIENT_MANAGER.clients.write().await;
        clients.push(McpClient::new(config.clone()));
    }

    // Save to file
    let mut configs = MCP_CLIENT_MANAGER.get_configs().await;
    // Avoid duplicate if already added above
    if !configs.iter().any(|c| c.id == config_id) {
        configs.push(config.clone());
    }
    let _ = super::session_store::save_mcp_servers(&configs);
    Json(json!({ "ok": true, "id": config_id })).into_response()
}

pub async fn handle_delete_mcp_server(
    Path(server_id): Path<String>,
) -> impl IntoResponse {
    MCP_CLIENT_MANAGER.remove_server(&server_id).await;
    let configs = MCP_CLIENT_MANAGER.get_configs().await;
    let _ = super::session_store::save_mcp_servers(&configs);
    StatusCode::NO_CONTENT.into_response()
}

// ═══ POST /api/ai/delete-mcp-server ═══

pub async fn handle_delete_mcp_server_post(
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let server_id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if server_id.is_empty() {
        return Json(json!({"ok": false, "error": "Server ID required"})).into_response();
    }
    MCP_CLIENT_MANAGER.remove_server(server_id).await;
    let configs = MCP_CLIENT_MANAGER.get_configs().await;
    let _ = super::session_store::save_mcp_servers(&configs);
    Json(json!({"ok": true})).into_response()
}

pub async fn handle_test_mcp_server(
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let url = body.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let api_key = body.get("api_key").and_then(|v| v.as_str()).unwrap_or("");

    if url.trim().is_empty() {
        return Json(json!({ "ok": false, "error": "Please enter a URL to test" })).into_response();
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Json(json!({ "ok": false, "error": "URL must start with http:// or https://" })).into_response();
    }

    // A LAN/loopback MCP server must be reached directly — the machine's proxy
    // answers 502 for private addresses.
    let mut client_builder = reqwest::Client::builder();
    if super::providers::is_local_endpoint(url) {
        client_builder = client_builder.no_proxy();
    }
    let client = client_builder.build().unwrap_or_default();

    let body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2024-11-05", "capabilities": {},
            "clientInfo": { "name": crate::app_config::app_slug(), "version": "1.0" } }
    });

    let mut request = client
        .post(super::mcp_client::rpc_url(url))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&body)
        .timeout(std::time::Duration::from_secs(5));

    // Servers behind auth otherwise always answer 401, which looked like a
    // wrong URL.
    if !api_key.trim().is_empty() {
        request = request.bearer_auth(api_key.trim());
    }

    match request.send().await
    {
        Ok(res) if res.status().is_success() => {
            Json(json!({ "ok": true })).into_response()
        }
        Ok(res) => {
            let hint = match res.status().as_u16() {
                404 => "Server not found at this URL. Make sure the path is correct (usually ends with /mcp).",
                502 | 503 => "Server is unreachable. Check that the host and port are correct and the server is running.",
                401 | 403 => "Authentication required. Please provide a valid API key.",
                _ => "Server returned an unexpected response. Verify the URL points to a valid MCP endpoint.",
            };
            Json(json!({ "ok": false, "error": hint })).into_response()
        }
        Err(e) => {
            let hint = if e.is_timeout() {
                "Connection timed out. The server didn't respond within 5 seconds."
            } else if e.is_connect() {
                "Could not connect. Check that the host and port are correct and the server is running."
            } else if e.to_string().contains("dns") {
                "Host not found. Please check the server address."
            } else {
                "Connection failed. Please verify the URL and try again."
            };
            Json(json!({ "ok": false, "error": hint })).into_response()
        }
    }
}

// ═══ PATCH /api/ai/mcp-servers/{id}/activate ═══

pub async fn handle_activate_mcp_server(
    Path(server_id): Path<String>,
) -> impl IntoResponse {
    // Deactivate all, then activate the selected one
    let mut configs = MCP_CLIENT_MANAGER.get_configs().await;
    for c in &mut configs {
        c.enabled = c.id == server_id;
    }
    let _ = super::session_store::save_mcp_servers(&configs);

    // Rebuild connections: remove all, re-add only enabled
    MCP_CLIENT_MANAGER.clear().await;
    let mut failures: Vec<String> = Vec::new();
    for c in &configs {
        if c.enabled {
            if let Err(e) = MCP_CLIENT_MANAGER.add_server(c.clone()).await {
                failures.push(format!("{}: {}", c.name, e));
            }
        }
    }

    activation_response(&failures)
}

/// Shared result shape for the two activate endpoints: report an unreachable
/// server instead of answering `ok` for a connection that never happened.
fn activation_response(failures: &[String]) -> axum::response::Response {
    if failures.is_empty() {
        return Json(json!({ "ok": true })).into_response();
    }
    Json(json!({
        "ok": false,
        "error": format!(
            "Could not connect to {}. Check the URL, the API key, and that the server is running.",
            failures.join("; ")
        )
    }))
    .into_response()
}

// ═══ POST /api/ai/activate-mcp-server ═══

pub async fn handle_activate_server_post(
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let server_id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if server_id.is_empty() {
        return Json(json!({"ok": false, "error": "Server ID required"})).into_response();
    }
    let mut configs = MCP_CLIENT_MANAGER.get_configs().await;

    // Toggle: if already active, deactivate; otherwise activate this one
    let currently_active = configs.iter().any(|c| c.id == server_id && c.enabled);

    for c in &mut configs {
        c.enabled = if currently_active {
            false // deactivate all
        } else {
            c.id == server_id // activate only this one
        };
    }
    let _ = super::session_store::save_mcp_servers(&configs);
    MCP_CLIENT_MANAGER.clear().await;
    let mut failures: Vec<String> = Vec::new();
    for c in &configs {
        if c.enabled {
            if let Err(e) = MCP_CLIENT_MANAGER.add_server(c.clone()).await {
                failures.push(format!("{}: {}", c.name, e));
            }
        } else {
            let mut clients = MCP_CLIENT_MANAGER.clients.write().await;
            clients.push(McpClient::new(c.clone()));
        }
    }
    activation_response(&failures)
}

/// Save a session with updated messages (used for partial save on stop/new-chat).
#[derive(Deserialize)]
pub struct SaveSessionRequest {
    id: String,
    messages: Vec<Message>,
}

pub async fn handle_save_session(
    Json(body): Json<SaveSessionRequest>,
) -> impl IntoResponse {
    info!("[AI] POST /api/ai/save-session id={} msgs={}", body.id, body.messages.len());
    let existing = super::session_store::load_session(&body.id).ok().flatten();
    let title = existing.as_ref()
        .map(|s| s.title.clone())
        .unwrap_or_else(|| {
            body.messages.iter().rfind(|m| m.role == "user")
                .map(|m| m.content.chars().take(50).collect())
                .unwrap_or_else(|| "New Chat".into())
        });
    let created_at = existing.as_ref()
        .map(|s| s.created_at.clone())
        .unwrap_or_else(|| Utc::now().to_rfc3339());
    let provider = existing.as_ref().map(|s| s.provider.clone()).unwrap_or_default();
    let model = existing.as_ref().map(|s| s.model.clone()).unwrap_or_default();

    let session = super::session_store::SessionFile {
        id: body.id.clone(),
        title,
        created_at,
        provider,
        model,
        messages: body.messages,
    };
    match super::session_store::save_session(&session) {
        Ok(()) => {
            info!("[AI] Session saved via save-session: {}", body.id);
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => {
            info!("[AI] Failed to save session {}: {}", body.id, e);
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ═══ GET /api/ai/tools ═══

pub async fn handle_list_tools() -> impl IntoResponse {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": crate::mcp::wire::rewrite_tool_refs(
                    &crate::app_config::brand_text(t.description),
                ),
                "input_schema": crate::mcp::wire::rewrite_value(&t.input_schema)
            })
        })
        .collect();

    Json(json!({
        "count": tools.len(),
        "tools": tools
    }))
}

// ═══ Router ═══

pub fn ai_routes() -> Router<T3AppState> {
    // Choosing where the assistant sends requests — the provider endpoint, or
    // an external MCP server URL — is a host-machine action. The server dials
    // these addresses, so a caller on the LAN must not be able to point it at
    // arbitrary hosts (loopback / router / internal devices). Chatting still
    // works from any machine, against the endpoint the operator saved.
    let operator_only = Router::new()
        .route("/api/ai/settings", put(handle_update_settings))
        .route("/api/ai/mcp-servers", post(handle_add_mcp_server))
        .route("/api/ai/mcp-servers/test", post(handle_test_mcp_server))
        .route("/api/ai/mcp-servers/{id}/activate", patch(handle_activate_mcp_server))
        .route("/api/ai/activate-mcp-server", post(handle_activate_server_post))
        .route_layer(axum::middleware::from_fn(crate::local_operator::require_local_operator));

    Router::new()
        .route("/api/ai/chat", post(handle_ai_chat))
        .route("/api/ai/sessions", get(handle_list_sessions))
        .route("/api/ai/sessions/{id}", get(handle_get_session).delete(handle_delete_session).put(handle_rename_session))
        .route("/api/ai/settings", get(handle_get_settings))
        .route("/api/ai/tools", get(handle_list_tools))
        .route("/api/ai/mcp-servers", get(handle_list_mcp_servers))
        .route("/api/ai/mcp-servers/{id}/delete", post(handle_delete_mcp_server))
        .route("/api/ai/delete-mcp-server", post(handle_delete_mcp_server_post))
        .route("/api/ai/delete-session", post(handle_delete_session_post))
        .route("/api/ai/get-session", post(handle_get_session_post))
        .route("/api/ai/save-session", post(handle_save_session))
        .merge(operator_only)
}
