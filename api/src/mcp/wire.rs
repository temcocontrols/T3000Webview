//! Tool-name prefix — every MCP tool is named `t3_<slug>`.
//!
//! `tools.rs` declares them, `dispatch.rs` matches them, and the names
//! `tools/list` advertises are the very same ids — there is no second naming
//! scheme. The prefix is identical for every build (T3000, T1111, T22222 …), so
//! prompts, saved sessions and docs stay valid, and it keeps our tools apart
//! from other MCP servers that share the flat tool list of a client like Claude
//! Desktop.
//!
//! The old `t3000_*` ids are still accepted: [`canonical_name`] maps them onto
//! the `t3_*` id on `tools/call`, and [`rewrite_tool_refs`] rewrites them inside
//! prose (descriptions, instructions, tool results) so nothing a client sees
//! still says `t3000_`.

use serde_json::Value;

use crate::mcp::tools::TOOLS;

/// Prefix of every tool name.
pub const TOOL_PREFIX: &str = "t3_";

/// Prefix the tools used to carry — accepted on input, never emitted.
pub const LEGACY_PREFIX: &str = "t3000_";

/// True when `name` is one of the tools this server serves.
pub fn is_known_tool(name: &str) -> bool {
    TOOLS.iter().any(|t| t.name == name)
}

/// Tool id for a name a client sent. Accepts `t3_<slug>` and the legacy
/// `t3000_<slug>`, so a client configured against an older build keeps
/// dispatching.
pub fn canonical_name(name: &str) -> String {
    match name.strip_prefix(LEGACY_PREFIX) {
        Some(rest) => {
            let candidate = format!("{}{}", TOOL_PREFIX, rest);
            if is_known_tool(&candidate) {
                candidate
            } else {
                name.to_string()
            }
        }
        None => name.to_string(),
    }
}

fn is_tool_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A legacy `t3000_…` token inside prose is a tool reference when its `t3_`
/// form is a real tool name, a prefix of one (`t3_haystack_`) or starts with one.
fn is_tool_ref(token: &str) -> bool {
    let candidate = match token.strip_prefix(LEGACY_PREFIX) {
        Some(rest) => format!("{}{}", TOOL_PREFIX, rest),
        None => return false,
    };
    TOOLS.iter().any(|t| {
        t.name == candidate || t.name.starts_with(&candidate) || candidate.starts_with(t.name)
    })
}

/// Rewrite legacy `t3000_…` tool references inside prose (descriptions,
/// instructions, tool results) to the `t3_` names the server advertises.
/// Non-tool tokens (paths, table names, …) are left untouched.
pub fn rewrite_tool_refs(text: &str) -> String {
    if !text.contains(LEGACY_PREFIX) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0usize;
    while let Some(rel) = text[i..].find(LEGACY_PREFIX) {
        let start = i + rel;
        out.push_str(&text[i..start]);
        let mut end = start + LEGACY_PREFIX.len();
        while end < text.len() && text[end..].chars().next().map(is_tool_char).unwrap_or(false) {
            end += text[end..].chars().next().unwrap().len_utf8();
        }
        let token = &text[start..end];
        if is_tool_ref(token) {
            out.push_str(TOOL_PREFIX);
            out.push_str(&token[LEGACY_PREFIX.len()..]);
        } else {
            out.push_str(token);
        }
        i = end;
    }
    out.push_str(&text[i..]);
    out
}

/// [`rewrite_tool_refs`] over every string inside a JSON value (input schemas
/// carry tool references in their property descriptions as well).
pub fn rewrite_value(value: &Value) -> Value {
    match value {
        Value::String(s) => Value::String(rewrite_tool_refs(s)),
        Value::Array(items) => Value::Array(items.iter().map(rewrite_value).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), rewrite_value(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}
