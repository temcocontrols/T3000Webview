//! Loopback/LAN detection used to bypass the machine proxy.

use t3_webview_api::ai::providers::is_local_endpoint;


    #[test]
    fn loopback_and_lan_endpoints_are_local() {
        assert!(is_local_endpoint("http://127.0.0.1:1200/v1"));
        assert!(is_local_endpoint("http://localhost:11434/v1"));
        assert!(is_local_endpoint("http://192.168.1.22:1027/v1"));
        assert!(is_local_endpoint("http://10.0.0.5:8080/v1"));
        assert!(is_local_endpoint("http://172.16.4.9:8080/v1"));
        assert!(is_local_endpoint("http://172.31.4.9:8080/v1"));
        assert!(is_local_endpoint("http://169.254.1.1/v1"));
        assert!(is_local_endpoint("http://[::1]:8080/v1"));
        assert!(is_local_endpoint("http://modelbox.local:8080/v1"));
        assert!(is_local_endpoint("http://user:pass@192.168.1.22:1027/v1"));
    }

    #[test]
    fn public_endpoints_are_not_local() {
        assert!(!is_local_endpoint("https://generativelanguage.googleapis.com/v1beta"));
        assert!(!is_local_endpoint("https://api.anthropic.com/v1"));
        assert!(!is_local_endpoint("http://172.32.4.9:8080/v1"));
        assert!(!is_local_endpoint("http://8.8.8.8/v1"));
        assert!(!is_local_endpoint("https://llm.example.com/v1"));
    }
