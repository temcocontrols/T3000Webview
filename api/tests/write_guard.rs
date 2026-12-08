//! Rules shared by every full-record write (`api/src/t3_device/write_guard.rs`).
//!
//! A full-record save sends every field, and an empty string is indistinguishable
//! from "the user cleared it" — the customer lost VAR51's Label this way, which
//! then stopped a program from compiling.

use t3_webview_api::t3_device::write_guard::resolve_text_field;

fn empty() -> Option<String> {
    Some(String::new())
}

#[test]
fn empty_never_overwrites_a_stored_value() {
    let (value, kept) = resolve_text_field(empty(), Some("HPCIRCRN".to_string()), false);
    assert_eq!(value, None, "an empty request must not carry a value to write");
    assert!(kept, "the stored label must be reported as kept");
}

#[test]
fn whitespace_only_is_treated_as_empty() {
    let (value, kept) = resolve_text_field(Some("   ".to_string()), Some("HPDAY".to_string()), false);
    assert_eq!(value, None);
    assert!(kept);
}

#[test]
fn explicit_clear_is_honoured() {
    let (value, kept) = resolve_text_field(empty(), Some("HPCIRCRN".to_string()), true);
    assert_eq!(value.as_deref(), Some(""), "an explicit clear writes the empty value");
    assert!(!kept);
}

#[test]
fn empty_over_empty_is_a_no_op() {
    let (value, kept) = resolve_text_field(empty(), None, false);
    assert_eq!(value.as_deref(), Some(""));
    assert!(!kept);
}

#[test]
fn missing_field_stays_missing() {
    let (value, kept) = resolve_text_field(None, Some("HPS2DB".to_string()), false);
    assert_eq!(value, None);
    assert!(!kept, "a field that was not sent is neither written nor kept");
}

#[test]
fn normal_value_is_written() {
    let (value, kept) = resolve_text_field(
        Some("HPDAY".to_string()),
        Some("OLD LABEL".to_string()),
        false,
    );
    assert_eq!(value.as_deref(), Some("HPDAY"));
    assert!(!kept);
}
