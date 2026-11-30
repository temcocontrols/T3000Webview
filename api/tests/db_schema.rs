//! Embedded SQL schema is present and carries a version.

use t3_webview_api::db_schema::{get_embedded_schema_version, EMBEDDED_SCHEMA};


    #[test]
    fn test_embedded_schema_not_empty() {
        assert!(!EMBEDDED_SCHEMA.is_empty(), "Embedded schema should not be empty");
    }

    #[test]
    fn test_embedded_schema_contains_devices_table() {
        assert!(
            EMBEDDED_SCHEMA.contains("CREATE TABLE IF NOT EXISTS DEVICES"),
            "Schema should contain DEVICES table"
        );
    }

    #[test]
    fn test_get_schema_version() {
        let version = get_embedded_schema_version();
        assert!(!version.is_empty(), "Schema version should not be empty");
        println!("Embedded schema version: {}", version);
    }
