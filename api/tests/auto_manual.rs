//! The Auto/Manual field can be written as a code or as a word.
//!
//! Device polarity, from the desktop source: `BAC_AUTO = 0` and `BAC_MANUAL = 1`
//! (`T3000\global_define.h:380-381`), which `BacnetVariable.cpp:294-300` prints as
//! "Auto" for 0 and "Manual" for anything else. The numbers read like an on/off
//! flag, so the words are the safe form and `normalize_auto_manual` maps them to
//! the right code instead of letting the caller guess.

use t3_webview_api::mcp::dispatch::normalize_auto_manual;
use t3_webview_api::t3_device::write_guard::is_auto_mode;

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
    assert_eq!(norm("auto"), "0", "Auto means the program may write the point");
    assert_eq!(norm("manual"), "1", "Manual means it may not");
    assert_eq!(norm("AUTO"), "0");
    assert_eq!(norm("  Manual  "), "1");
}

#[test]
fn booleans_are_rejected_as_ambiguous() {
    // `true` does not say which side of the pair it means, and guessing is what
    // produced an inverted flag in the first place.
    for bad in ["true", "false"] {
        assert!(
            normalize_auto_manual(bad).is_err(),
            "{} must be rejected",
            bad
        );
    }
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

#[test]
fn the_guard_reads_codes_and_words_alike() {
    // Point tables store the device code; the program and schedule tables are
    // written with the words by some paths and with "0"/"1" by others.
    assert_eq!(is_auto_mode(Some("0")), Some(true), "0 = BAC_AUTO");
    assert_eq!(is_auto_mode(Some("1")), Some(false), "1 = BAC_MANUAL");
    assert_eq!(is_auto_mode(Some("AUTO")), Some(true));
    assert_eq!(is_auto_mode(Some(" manual ")), Some(false));
    assert_eq!(is_auto_mode(Some("")), None);
    assert_eq!(is_auto_mode(None), None);
}
