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

// ═══ text_field_to_store — what the batch routes actually write ═══
//
// A batch save cannot use `(None, true)` — it needs the value to store. These
// pin the conversion, because getting it wrong writes `NULL` over a live label.

#[test]
fn to_store_returns_the_stored_value_when_the_incoming_one_is_empty() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_to_store(
        Some(String::new()),
        Some("HPCIRCRN".to_string()),
        false,
    );
    assert_eq!(stored.as_deref(), Some("HPCIRCRN"), "the label must survive");
}

#[test]
fn to_store_honours_an_explicit_clear() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_to_store(
        Some(String::new()),
        Some("HPCIRCRN".to_string()),
        true,
    );
    assert_eq!(stored.as_deref(), Some(""), "an explicit clear does write empty");
}

#[test]
fn to_store_writes_a_new_value() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_to_store(
        Some("HPDAY".to_string()),
        Some("HPCIRCRN".to_string()),
        false,
    );
    assert_eq!(stored.as_deref(), Some("HPDAY"));
}

#[test]
fn to_store_passes_a_missing_field_through() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_to_store(
        None,
        Some("HPCIRCRN".to_string()),
        false,
    );
    assert_eq!(stored, None, "a field that was not sent is not written");
}

// ═══ text_field_for_replace — what the delete-then-insert batch routes store ═══
//
// There is no "leave it alone" in a delete-then-insert, so an absent field must
// fall back to the stored text instead of writing NULL over it.

#[test]
fn replace_keeps_the_stored_value_for_a_missing_field() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_for_replace(
        None,
        Some("HPCIRCRN".to_string()),
        false,
    );
    assert_eq!(stored.as_deref(), Some("HPCIRCRN"));
}

#[test]
fn replace_keeps_the_stored_value_for_an_empty_field() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_for_replace(
        Some(String::new()),
        Some("HPCIRCRN".to_string()),
        false,
    );
    assert_eq!(stored.as_deref(), Some("HPCIRCRN"));
}

#[test]
fn replace_writes_a_new_value() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_for_replace(
        Some("HPDAY".to_string()),
        Some("HPCIRCRN".to_string()),
        false,
    );
    assert_eq!(stored.as_deref(), Some("HPDAY"));
}

#[test]
fn replace_honours_an_explicit_clear_even_when_the_field_is_absent() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_for_replace(
        None,
        Some("HPCIRCRN".to_string()),
        true,
    );
    assert_eq!(stored.as_deref(), Some(""));
}

#[test]
fn replace_of_two_empties_stays_empty() {
    let stored = t3_webview_api::t3_device::write_guard::text_field_for_replace(
        Some(String::new()),
        None,
        false,
    );
    assert_eq!(stored, None);
}
