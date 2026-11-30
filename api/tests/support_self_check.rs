//! Self-check rules: matching, context-only rules, generic tips and the cap.

use t3_webview_api::support::model::{ClientContext, Suggestion};
use t3_webview_api::support::self_check::{evaluate, MAX_SUGGESTIONS};


    fn ids(suggestions: &[Suggestion]) -> Vec<String> {
        suggestions.iter().map(|s| s.rule_id.clone()).collect()
    }

    fn filled() -> ClientContext {
        ClientContext {
            device_serial: Some(12345),
            device_count: Some(3),
            area: "Trend Logs".to_string(),
            message: String::new(),
            exe_version: "2026.11".to_string(),
            windows_version: "Windows 11".to_string(),
            building: "HQ".to_string(),
            panel: 1,
            log_text: "status: connected".to_string(),
        }
    }

    #[test]
    fn a_known_symptom_matches_its_rule() {
        let ctx = ClientContext {
            message: "the trend log is not saved after I enabled it".to_string(),
            ..filled()
        };
        let (suggestions, _) = evaluate(&ctx);
        assert!(
            ids(&suggestions).contains(&"trendlog-not-saved".to_string()),
            "expected the trendlog rule, got {:?}",
            ids(&suggestions)
        );
    }

    #[test]
    fn a_complete_context_does_not_invent_problems() {
        // Nothing wrong was described, so no rule may fire on the context alone.
        let (suggestions, _) = evaluate(&filled());
        let context_rules = [
            "no-device-selected",
            "empty-building",
            "not-in-t3000",
            "no-runtime-log",
        ];
        let fired: Vec<&String> = suggestions
            .iter()
            .map(|s| &s.rule_id)
            .filter(|id| context_rules.contains(&id.as_str()))
            .collect();
        assert!(fired.is_empty(), "context rules fired unexpectedly: {:?}", fired);
    }

    #[test]
    fn generic_tips_are_present_for_a_complete_context() {
        // A report with a device and a log still gets the tips that apply to almost every fault.
        let (suggestions, _) = evaluate(&filled());
        let ids = ids(&suggestions);
        for expected in [
            "restart-first",
            "another-panel",
            "note-the-time",
            "latest-build",
        ] {
            assert!(ids.contains(&expected.to_string()), "missing {}", expected);
        }
    }

    #[test]
    fn a_missing_host_is_reported_once() {
        let ctx = ClientContext {
            message: "something is wrong".to_string(),
            ..Default::default()
        };
        let (suggestions, searched) = evaluate(&ctx);
        let ids = ids(&suggestions);
        for expected in ["no-device-selected", "not-in-t3000", "no-runtime-log"] {
            assert!(ids.contains(&expected.to_string()), "missing {}", expected);
        }
        assert_eq!(searched, t3_webview_api::support::docs_index::count());
    }

    #[test]
    fn suggestions_are_unique_and_bounded() {
        let ctx = ClientContext {
            message: "offline, no response, trend log not saved, cannot write, com port busy, \
                      firmware upgrade failed, schedule not running, blank graphic, database sync \
                      failed, ollama model missing, msi setup permission denied, licence expired"
                .to_string(),
            ..Default::default()
        };
        let (suggestions, _) = evaluate(&ctx);
        assert!(suggestions.len() <= MAX_SUGGESTIONS, "got {}", suggestions.len());
        let mut seen = std::collections::HashSet::new();
        for s in &suggestions {
            assert!(seen.insert(s.rule_id.clone()), "duplicate rule {}", s.rule_id);
        }
    }
