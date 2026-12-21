// AI Chat — Shared types for LLM chat requests, SSE streaming events,
// session messages, and provider settings.

use serde::{Deserialize, Serialize};

// ═══ Request / Response Types ═══

/// Incoming chat request from the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    /// Provider key: "local", "anthropic", or "gemini".
    pub provider: String,
    /// Model name, e.g. "llama3.1:8b", "claude-3-5-sonnet-20241022".
    pub model: String,
    /// Conversation messages for this turn.
    pub messages: Vec<Message>,
    /// Optional session ID to resume an existing conversation.
    pub session_id: Option<String>,
    /// Optional provider settings. `api_key` may come from here; `endpoint` is
    /// ignored — the chat dials only the operator-saved endpoint.
    pub settings: Option<AiSettings>,
}

/// A single conversation message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
    /// Function/tool name — populated for tool-role messages so providers
    /// can construct correctly-named functionResponse / tool_result blocks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Opaque frontend UI state — thinking steps, tool-call records and
    /// message blocks. Round-tripped verbatim between the webview and the
    /// session file so loaded history replays thinking details. Never sent
    /// to the LLM (providers build their request bodies from explicit fields).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub ui: Option<serde_json::Value>,
}

/// A tool call requested by the LLM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type", default = "default_tool_type")]
    pub call_type: String,
    pub function: FunctionCall,
}

fn default_tool_type() -> String {
    "function".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    /// JSON-encoded arguments string.
    pub arguments: String,
    /// Gemini thinking models attach an opaque `thoughtSignature` to function
    /// calls; it must be echoed back on the next turn or the API rejects the
    /// request with a 400 error. Only the Gemini provider populates this.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub thought_signature: Option<String>,
}

/// Provider connection settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiSettings {
    pub endpoint: Option<String>,
    pub api_key: Option<String>,
}

// ═══ SSE Stream Events ═══

/// Events streamed back to the frontend via SSE.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", content = "data")]
pub enum StreamEvent {
    /// A chunk of streaming text.
    #[serde(rename = "text_delta")]
    TextDelta { content: String },
    /// A chunk of reasoning/thinking content (separate from final text).
    #[serde(rename = "thinking_delta")]
    ThinkingDelta { content: String },
    /// Reasoning phase ended — sent before the final answer starts.
    #[serde(rename = "thinking_end")]
    ThinkingEnd { steps: usize, duration_ms: u64 },
    /// The LLM has requested a tool call.
    #[serde(rename = "tool_call")]
    ToolCall {
        id: String,
        name: String,
        #[serde(rename = "args")]
        arguments: String,
        /// Opaque Gemini thought signature attached to a function call. Carried
        /// through the tool-call loop and echoed back to Gemini on the next turn.
        #[serde(skip_serializing_if = "Option::is_none", default)]
        thought_signature: Option<String>,
    },
    /// The result of a locally-executed tool.
    #[serde(rename = "tool_result")]
    ToolResult { id: String, result: String },
    /// Progress update while the request is still in flight — not an error.
    ///
    /// Without these the UI can only show a static "Thinking…" for as long as
    /// the provider takes to answer, which on an unreachable endpoint looks
    /// like a hang.
    #[serde(rename = "status")]
    Status { phase: String, message: String },
    /// The turn is complete.
    #[serde(rename = "done")]
    Done {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        finish_reason: Option<String>,
    },
    /// A fatal error occurred.
    #[serde(rename = "error")]
    Error { message: String },
}

impl StreamEvent {
    /// Serialize to a single `data: {...}\n\n` SSE frame.
    pub fn to_sse_frame(&self) -> String {
        match serde_json::to_string(self) {
            Ok(json) => format!("data: {}\n\n", json),
            Err(e) => format!(
                "data: {{\"event\":\"error\",\"data\":{{\"message\":\"Serialization error: {}\"}}}}\n\n",
                e
            ),
        }
    }
}

// ═══ AI Error ═══

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("Unknown tool: {0}")]
    UnknownTool(String),

    #[error("Provider error: {0}")]
    Provider(String),

    #[error("Session not found: {0}")]
    SessionNotFound(String),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("{0}")]
    Stream(String),

    #[error("Tool execution error: {0}")]
    ToolExecution(String),

    #[error("No provider configured")]
    NoProvider,
}
