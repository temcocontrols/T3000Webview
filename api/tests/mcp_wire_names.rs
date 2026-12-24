//! MCP tool names carry the fixed `t3_` prefix (`t3_point_read`).
//!
//! The id in `mcp::TOOLS` is the name `tools/list` advertises and `dispatch.rs`
//! matches — there is no second naming scheme. It is the same for every build,
//! so the name never follows the exe name. The old `t3000_*` spelling is still
//! accepted on input, and rewritten inside prose.

use t3_webview_api::mcp::wire;

#[test]
fn every_tool_id_carries_the_t3_prefix() {
    let mut count = 0usize;
    for tool in t3_webview_api::mcp::TOOLS.iter() {
        assert!(tool.name.starts_with("t3_"), "{} lacks the prefix", tool.name);
        // No tool id leaks the shipped "t3000" spelling.
        assert!(!tool.name.contains("t3000"), "{} still carries t3000", tool.name);
        // MCP clients require ^[a-zA-Z0-9_-]{1,64}$.
        assert!(
            tool.name.len() <= 64
                && tool.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
            "invalid tool name {}",
            tool.name
        );
        count += 1;
    }
    assert!(count >= 70, "expected the whole tool list, got {}", count);
}

#[test]
fn canonical_name_maps_the_legacy_id_onto_the_tool_id() {
    // A prompt, saved session or client config written for the T3000 build keeps
    // dispatching: `t3000_point_read` → `t3_point_read`.
    for tool in t3_webview_api::mcp::TOOLS.iter() {
        let legacy = format!("t3000_{}", tool.name.trim_start_matches("t3_"));
        assert_eq!(wire::canonical_name(&legacy), tool.name, "legacy {} did not map", legacy);
        assert_eq!(wire::canonical_name(tool.name), tool.name);
    }
    // Unknown names pass through so the dispatcher can report them.
    assert_eq!(wire::canonical_name("t3_no_such_tool"), "t3_no_such_tool");
    assert_eq!(wire::canonical_name("t3000_no_such_tool"), "t3000_no_such_tool");
    assert_eq!(wire::canonical_name("mock_echo"), "mock_echo");
}

#[test]
fn tool_references_inside_prose_are_rewritten() {
    let text = "pass point_index_1based to t3000_point_read / t3000_point_write, and tagging lives under t3000_haystack_*";
    assert_eq!(
        wire::rewrite_tool_refs(text),
        "pass point_index_1based to t3_point_read / t3_point_write, and tagging lives under t3_haystack_*"
    );
    // Already-current names are left alone.
    let current = "use t3_device_list first";
    assert_eq!(wire::rewrite_tool_refs(current), current);
    // A t3000_ token that is not a tool (a table, a path) stays literal.
    let other = "see t3000_config.ini and t3000_unknown_thing";
    assert_eq!(wire::rewrite_tool_refs(other), other);
}

#[test]
fn schema_strings_are_rewritten_recursively() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": {
            "hint": { "type": "string", "description": "use t3000_device_list first" }
        }
    });
    let out = wire::rewrite_value(&schema);
    assert_eq!(out["properties"]["hint"]["description"], "use t3_device_list first");
    // Non-string values are untouched.
    assert_eq!(out["type"], "object");
}
