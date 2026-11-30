//! SQL Server browser (UDP 1434) response parsing.

use t3_webview_api::server_db::network_scan::parse_browser_response;


    #[test]
    fn test_parse_browser_response() {
        let payload = "ServerName;MYSERVER;InstanceName;SQLEXPRESS;IsClustered;No;Version;16.0.1000.6;tcp;1433;;";
        let instances = parse_browser_response("192.168.1.10", payload);
        assert_eq!(instances.len(), 1);
        assert_eq!(instances[0].host, "192.168.1.10");
        assert_eq!(instances[0].instance.as_deref(), Some("SQLEXPRESS"));
        assert_eq!(instances[0].port, Some(1433));
        assert_eq!(instances[0].version.as_deref(), Some("16.0.1000.6"));
    }

    #[test]
    fn test_parse_empty_payload() {
        let instances = parse_browser_response("10.0.0.1", "");
        assert!(instances.is_empty());
    }

    #[test]
    fn test_parse_multiple_instances() {
        let payload = "ServerName;SRV;InstanceName;INST1;tcp;1433;;;;ServerName;SRV;InstanceName;INST2;tcp;1434;;";
        let instances = parse_browser_response("10.0.0.5", payload);
        assert_eq!(instances.len(), 2);
        assert_eq!(instances[0].instance.as_deref(), Some("INST1"));
        assert_eq!(instances[1].instance.as_deref(), Some("INST2"));
    }
