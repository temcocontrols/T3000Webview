//! The Auto/Manual field can be written as a code or as a word.
//!
//! On 2026-11-30 a 49-point batch was sent with every Auto/Manual value
//! inverted (`1` where the customer's list said Manual, `0` where it said Auto)
//! and nothing in the tool surface objected — the flag is silent, and the device
//! then refused to update the points that should have been in Auto.
//! `normalize_auto_manual` makes the intent explicit and rejects anything that
//! is neither.

use t3_webview_api::mcp::dispatch::normalize_auto_manual;

fn norm(value: &str) -> String {
    normalize_auto_manual(value).expect("value should be accepted")
}

#[test]
fn codes_are_passed_through() {
    assert_eq!(norm("1"), "1");
    assert_eq!(norm("0"), "0");
}

#[test]
fn words_mean_what_they_say() {
    assert_eq!(norm("auto"), "1", "Auto means the program may write the point");
    assert_eq!(norm("manual"), "0", "Manual means it may not");
    assert_eq!(norm("AUTO"), "1");
    assert_eq!(norm("  Manual  "), "0");
}

#[test]
fn booleans_are_accepted() {
    assert_eq!(norm("true"), "1");
    assert_eq!(norm("false"), "0");
}

#[test]
fn anything_else_is_rejected_with_the_two_valid_forms() {
    for bad in ["2", "", "automatic", "man"] {
        let error = normalize_auto_manual(bad).expect_err("must be rejected");
        assert!(
            error.contains("auto") && error.contains("manual"),
            "the error must name both accepted forms, got: {}",
            error
        );
    }
}
