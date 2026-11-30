//! Log-preview truncation tests for the T3000 WebSocket server.
//!
//! Device payloads carry non-ASCII text, so cutting a preview at a fixed byte
//! offset must not split a character.

use t3_webview_api::t3_socket::server::truncate_for_log;

#[test]
fn truncate_keeps_short_text_intact() {
    assert_eq!(truncate_for_log("short", 200), "short");
}

#[test]
fn truncate_cuts_at_char_boundary() {
    // 3 bytes per character, so byte 200 lands inside a character.
    let text = "测".repeat(100);
    let truncated = truncate_for_log(&text, 200);
    assert!(truncated.ends_with("..."));
    let body = truncated.trim_end_matches('.');
    assert_eq!(body.len(), 198);
    assert!(body.chars().all(|c| c == '测'));
}
