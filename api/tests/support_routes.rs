//! Support report handlers driven directly: self-check, draft, bundle, list,
//! send, docs and screenshot preview.

use axum::extract::Query;
use axum::http::{header, HeaderMap, StatusCode};
use axum::Json;
use serde_json::Value;
use std::path::Path;
use t3_webview_api::support::docs_index;
use t3_webview_api::support::model::{ClientContext, ReportInput, SendRequest};
use t3_webview_api::support::routes::{
    bundle_handler, docs_page_handler, docs_search_handler, draft_handler, image_handler,
    list_handler, self_check_handler, send_handler, ImageQuery, PageQuery, SearchQuery,
};

/// `T3000_REPORT_DIR` is process-global, so the tests that set it must not overlap.
static REPORT_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());


    fn sample_input() -> ReportInput {
        ReportInput {
            kind: "bug".to_string(),
            summary: "trend log shows no history".to_string(),
            details: "enabled it yesterday".to_string(),
            expected: "a chart".to_string(),
            steps: "1. open Trend Logs".to_string(),
            context: ClientContext {
                device_serial: Some(12345),
                exe_version: "2026.11".to_string(),
                windows_version: "Windows 11".to_string(),
                building: "HQ".to_string(),
                panel: 1,
                ..Default::default()
            },
            log_text: "status: connected".to_string(),
            include_logs: true,
            screenshot_paths: Vec::new(),
            screenshot_data_urls: Vec::new(),
        }
    }

    #[tokio::test]
    async fn self_check_endpoint_answers_with_a_rule() {
        let ctx = ClientContext {
            message: "the trend log is not saved".to_string(),
            ..Default::default()
        };
        let Json(result) = self_check_handler(Json(ctx)).await;
        assert!(result.matched, "expected at least one suggestion");
        assert!(
            result.suggestions.iter().any(|s| s.rule_id == "trendlog-not-saved"),
            "got {:?}",
            result.suggestions.iter().map(|s| &s.rule_id).collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn draft_produces_a_usable_github_url() {
        let Json(draft) = draft_handler(Json(sample_input())).await;
        assert!(draft.title.starts_with("[Bug] "), "title was {}", draft.title);
        assert!(draft.github_url.contains("/issues/new?title="), "{}", draft.github_url);
        assert!(draft.labels.contains(&"bug".to_string()));
        assert!(draft.labels.contains(&"customer-report".to_string()));
        assert!(draft.body.contains("### Environment"));
        assert!(draft.body.contains("2026.11"));
        // The URL must stay short enough for a browser request line.
        assert!(draft.github_url.len() < 8000, "url was {} chars", draft.github_url.len());
    }

    #[tokio::test]
    async fn bundle_send_and_list_round_trip() {
        std::env::remove_var("T3000_REPORT_GITHUB_TOKEN");
        let root = std::env::temp_dir().join(format!("t3000-report-test-{}", std::process::id()));
        let _serial = REPORT_DIR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("T3000_REPORT_DIR", &root);
        std::fs::create_dir_all(&root).unwrap();
        let shot = root.join(format!("t3000-shot-{}.png", std::process::id()));
        std::fs::write(&shot, [0x89u8, b'P', b'N', b'G']).unwrap();

        let mut input = sample_input();
        input.screenshot_paths = vec![shot.display().to_string()];
        input.screenshot_data_urls = vec!["data:image/png;base64,iVBORw0KGgo=".to_string()];

        let Json(bundle) = bundle_handler(Json(input)).await.expect("bundle should be written");
        assert!(Path::new(&bundle.markdown_path).is_file());
        assert_eq!(bundle.attachments.len(), 2, "one copied file, one pasted image");
        assert!(bundle.files.len() >= 3, "report.json, report.md and the attachments");
        let listed = list_handler().await;
        assert_eq!(listed.0["total"], 1, "the bundle must show up in the list");

        // The list carries what the history UI shows, straight from report.json.
        let entry = &listed.0["reports"][0];
        assert_eq!(entry["summary"], "trend log shows no history");
        assert_eq!(entry["screenshots"], 2);
        assert!(
            entry["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f == "report.json"),
            "files should list report.json, got {:?}",
            entry["files"]
        );
        assert!(entry["send"].is_null(), "nothing has been sent yet");

        // Sending with no token must produce a browser URL and never reach GitHub.
        let Json(send) = send_handler(HeaderMap::new(), Json(SendRequest {
            kind: "bug".to_string(),
            title: "[Bug] trend log shows no history".to_string(),
            body: "### What happened\n\nnothing".to_string(),
            labels: vec!["bug".to_string()],
            bundle_id: Some(bundle.id.clone()),
        }))
        .await
        .expect("send should not fail without a token");
        assert_eq!(send.route, "browser", "no token means no API call");
        assert!(send.issue_number.is_none());
        assert!(send.url.unwrap().contains("/issues/new?title="));

        // The outcome is written back, so the history can show how it left T3000.
        let after = list_handler().await;
        let entry = &after.0["reports"][0];
        assert_eq!(entry["send"]["route"], "browser");
        let stored: Value = serde_json::from_str(
            &std::fs::read_to_string(Path::new(&bundle.dir).join("report.json")).unwrap(),
        )
        .unwrap();
        assert!(stored.get("send").is_some(), "report.json must keep the outcome");

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_file(&shot).ok();
        std::env::remove_var("T3000_REPORT_DIR");
    }

    #[tokio::test]
    async fn send_without_a_token_hands_back_a_browser_url() {
        std::env::remove_var("T3000_REPORT_GITHUB_TOKEN");
        let Json(result) = send_handler(HeaderMap::new(), Json(SendRequest {
            kind: "bug".to_string(),
            title: "[Bug] something".to_string(),
            body: "### What happened\n\nnothing".to_string(),
            labels: vec!["bug".to_string()],
            bundle_id: Some("20260101-000000-abcdef".to_string()),
        }))
        .await
        .expect("send should not fail without a token");

        assert_eq!(result.route, "browser");
        assert!(result.ok);
        let url = result.url.expect("a browser route must carry a url");
        assert!(url.contains("/issues/new?title="), "{}", url);
    }

    #[tokio::test]
    async fn bundle_only_copies_screenshots_from_the_report_folders() {
        let root = std::env::temp_dir().join(format!("t3000-report-guard-{}", std::process::id()));
        let _serial = REPORT_DIR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::create_dir_all(&root).unwrap();
        std::env::set_var("T3000_REPORT_DIR", &root);

        // A file on the host disk that T3000 did not write into a report folder.
        let outside = std::env::temp_dir().join(format!("t3000-private-{}.png", std::process::id()));
        std::fs::write(&outside, b"private-pixels").unwrap();

        let mut input = sample_input();
        input.screenshot_paths = vec![
            outside.display().to_string(),
            "C:/Windows/win.ini".to_string(),
            "../../Windows/win.ini".to_string(),
        ];
        let Json(bundle) = bundle_handler(Json(input))
            .await
            .expect("bundle should be written");
        assert!(
            bundle.attachments.is_empty(),
            "files outside the report folders must not be copied: {:?}",
            bundle.attachments
        );
        let copied: Vec<String> = std::fs::read_dir(&bundle.dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("screenshot-"))
            .collect();
        assert!(copied.is_empty(), "nothing outside must be copied: {:?}", copied);

        // A capture the host saved into the report folder is still attached.
        let inside = root.join("host-shot.png");
        std::fs::write(&inside, [0x89u8, b'P', b'N', b'G']).unwrap();
        let mut input = sample_input();
        input.screenshot_paths = vec![inside.display().to_string()];
        let Json(bundle) = bundle_handler(Json(input))
            .await
            .expect("bundle should be written");
        assert_eq!(bundle.attachments.len(), 1, "a capture in the report folder must be attached");

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_file(&outside).ok();
        std::env::remove_var("T3000_REPORT_DIR");
    }

    #[tokio::test]
    async fn a_screenshot_can_be_previewed_only_from_the_report_folders() {
        let root = std::env::temp_dir().join(format!("t3000-image-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let _serial = REPORT_DIR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("T3000_REPORT_DIR", &root);

        let inside = root.join("screen-1.png");
        std::fs::write(&inside, [0x89u8, b'P', b'N', b'G']).unwrap();

        let ok = image_handler(Query(ImageQuery {
            path: inside.display().to_string(),
        }))
        .await
        .expect("a screenshot in the report folder must be readable");
        assert_eq!(ok.headers().get(header::CONTENT_TYPE).unwrap(), "image/png");

        let not_an_image = root.join("report.md");
        std::fs::write(&not_an_image, "text").unwrap();
        let rejected = image_handler(Query(ImageQuery {
            path: not_an_image.display().to_string(),
        }))
        .await
        .expect_err("only images may be previewed");
        assert_eq!(rejected.0, StatusCode::BAD_REQUEST);

        let outside = std::env::temp_dir().join(format!("t3000-outside-{}.png", std::process::id()));
        std::fs::write(&outside, [0x89u8, b'P', b'N', b'G']).unwrap();
        let forbidden = image_handler(Query(ImageQuery {
            path: outside.display().to_string(),
        }))
        .await
        .expect_err("a file outside the report folders must not be served");
        assert_eq!(forbidden.0, StatusCode::FORBIDDEN);

        let missing = image_handler(Query(ImageQuery {
            path: root.join("gone.png").display().to_string(),
        }))
        .await
        .expect_err("a screenshot that was deleted must not be served");
        assert_eq!(missing.0, StatusCode::NOT_FOUND);

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_file(&outside).ok();
        std::env::remove_var("T3000_REPORT_DIR");
    }

    #[tokio::test]
    async fn docs_page_links_to_github_when_the_page_is_not_on_disk() {
        let Ok(Json(result)) = docs_page_handler(Query(PageQuery {
            id: "standard/this/page/does/not/exist".to_string(),
        }))
        .await
        else {
            panic!("a page that is not on disk must still answer with a link");
        };
        assert_eq!(
            result["url"].as_str(),
            Some("https://github.com/temcocontrols/T3000Webview/blob/main/docs/standard/this/page/does/not/exist.md")
        );
        assert!(result.get("markdown").is_none());
    }

    #[tokio::test]
    async fn docs_page_rejects_ids_that_leave_the_docs_folder() {
        for id in ["../secret", "/etc/passwd", "..\\..\\win.ini", "standard/../x", "c:/x"] {
            let result = docs_page_handler(Query(PageQuery { id: id.to_string() })).await;
            assert_eq!(
                result.err().map(|(status, _)| status),
                Some(StatusCode::BAD_REQUEST),
                "{id} must not resolve outside the documentation folder"
            );
        }
    }

    #[tokio::test]
    async fn docs_search_ranks_real_pages_when_docs_are_present() {
        if std::env::var("T3000_DOCS_ROOT").is_ok() {
            assert!(
                docs_index::count() > 0,
                "T3000_DOCS_ROOT is set but no markdown was indexed"
            );
        }
        if docs_index::count() == 0 {
            // No documentation on this machine; nothing to rank.
            return;
        }
        let Json(result) = docs_search_handler(Query(SearchQuery {
            q: "trend log".to_string(),
            limit: Some(3),
        }))
        .await;
        let hits = result["results"].as_array().cloned().unwrap_or_default();
        assert!(!hits.is_empty(), "a documented phrase must match at least one page");
        assert!(
            hits[0]["title"].as_str().map(|t| !t.is_empty()).unwrap_or(false),
            "every hit needs a title"
        );
    }
