//! Connection-failure behaviour of the local OpenAI-compatible provider.

use t3_webview_api::ai::providers::local::LocalProvider;
use t3_webview_api::ai::providers::LlmProvider;
use t3_webview_api::ai::types::StreamEvent;


    /// A dead local model server must also report progress before failing.
    #[tokio::test]
    async fn unreachable_local_endpoint_emits_status_before_failing() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<StreamEvent>();
        let started = std::time::Instant::now();

        let result = LocalProvider
            .stream_chat("http://127.0.0.1:1/v1", None, "local-x", &[], &[], &tx)
            .await;

        drop(tx);

        let mut phases = Vec::new();
        while let Some(event) = rx.recv().await {
            if let StreamEvent::Status { phase, .. } = event {
                phases.push(phase);
            }
        }

        assert!(result.is_err(), "connection refused must surface as an error");
        assert!(
            phases.iter().any(|p| p == "connecting"),
            "expected a connecting status, got {:?}",
            phases
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(15),
            "took {:?} — connect timeout is not applied",
            started.elapsed()
        );
    }
