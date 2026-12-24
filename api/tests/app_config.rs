//! Build identity (action 23 `APP_CONFIG_RES`): fallback shape, field precedence and the
//! documentation word swap that shows the running build's name instead of "T3000".

use serde_json::json;
use t3_webview_api::app_config::{brand_text_with, fallback_config, slugify, Resolved};
use t3_webview_api::host;

#[test]
fn fallback_leaves_branding_empty_and_names_the_running_exe() {
    let cfg = fallback_config();
    assert_eq!(cfg["action"], "APP_CONFIG_RES");
    // Empty fields = "the web UI keeps its own default".
    assert_eq!(cfg["AppTitleString"], "");
    assert_eq!(cfg["AppConfigName"], "");
    let exe = cfg["AppExeOutputName"].as_str().unwrap_or("");
    if !host::app_name().is_empty() {
        assert!(exe.ends_with(".exe"), "exe name should be <stem>.exe, got {exe:?}");
    }
}

#[test]
fn host_values_win_and_empty_values_fall_back() {
    let full = Resolved {
        source: "ffi",
        config: json!({
            "AppTitleString": "T1111 Building Automation System",
            "AppExeOutputName": "T1111.exe",
            "Version": "2019.3.8.0",
            "Locale": 1033
        }),
    };
    assert_eq!(full.title(), "T1111 Building Automation System");
    assert_eq!(full.exe_name(), "T1111.exe");
    assert_eq!(full.str_field("Version"), Some("2019.3.8.0"));

    let empty = Resolved { source: "fallback", config: json!({}) };
    assert_eq!(empty.title(), host::app_name());
    assert_eq!(empty.exe_name(), format!("{}.exe", host::app_name()));
}

#[test]
fn resolved_serialises_as_source_plus_config() {
    let v = serde_json::to_value(Resolved { source: "ffi", config: json!({"AppTitleString": "X"}) }).unwrap();
    assert_eq!(v["source"], "ffi");
    assert_eq!(v["config"]["AppTitleString"], "X");
}

fn branded(text: &str) -> String {
    brand_text_with(text, "T1111 Building Automation System", "T1111", "T1111.exe")
}

#[test]
fn prose_is_branded_but_identifiers_are_not() {
    assert_eq!(branded("Welcome to T3000 Building Automation System"), "Welcome to T1111 Building Automation System");
    assert_eq!(branded("Open T3000.exe and run T3000"), "Open T1111.exe and run T1111");
    // Paths, tables, files and constants stay literal.
    assert_eq!(branded("`T3000.db` under /api/t3000, T3000_DEVICES, T3000-x, t3000_web"),
               "`T3000.db` under /api/t3000, T3000_DEVICES, T3000-x, t3000_web");
}

#[test]
fn code_blocks_are_untouched_and_inline_code_only_renames_the_exe() {
    let md = "Use T3000 here.\n\n```\nT3000.exe / T3000\n```\n\nRun `T3000.exe` or `T3000_DEVICES`.\n";
    let out = branded(md);
    assert!(out.contains("Use T1111 here."), "{out}");
    assert!(out.contains("```\nT3000.exe / T3000\n```"), "{out}");
    assert!(out.contains("Run `T1111.exe` or `T3000_DEVICES`."), "{out}");
}

#[test]
fn heading_anchors_follow_the_branded_heading() {
    assert_eq!(branded("## T3000 Overview\n\n[jump](#t3000-overview)"),
               "## T1111 Overview\n\n[jump](#t1111-overview)");
    // "t3000" as the name would leave the shipped anchors alone.
    assert_eq!(brand_text_with("#t3000-a", "T3000", "T3000", "T3000.exe"), "#t3000-a");
}

#[test]
fn slugify_matches_github_anchor_style() {
    assert_eq!(slugify("T1111 Building System"), "t1111-building-system");
    assert_eq!(slugify("T-2000 / Pro"), "t-2000-pro");
}
