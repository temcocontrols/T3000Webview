//! [ServerDatabase] section parsing and rewriting.

use t3_webview_api::ini_config::{parse_server_db_section, update_server_db_section, ServerDbIniConfig};


    #[test]
    fn test_parse_empty_content() {
        let config = parse_server_db_section("");
        assert!(!config.enabled);
        assert_eq!(config.role, "client");
    }

    #[test]
    fn test_parse_no_section() {
        let content = "[SomeOther]\nfoo=bar\n";
        let config = parse_server_db_section(content);
        assert!(!config.enabled);
    }

    #[test]
    fn test_parse_full_section() {
        let content = "\
[Network]
ip=192.168.1.1

[ServerDatabase]
enabled=1
role=server

[AnotherSection]
key=val
";
        let config = parse_server_db_section(content);
        assert!(config.enabled);
        assert_eq!(config.role, "server");
        assert_eq!(config.role, "server");
    }

    #[test]
    fn test_parse_client_role() {
        let content = "[ServerDatabase]\nenabled=1\nrole=client\n";
        let config = parse_server_db_section(content);
        assert!(config.enabled);
        assert_eq!(config.role, "client");
    }

    #[test]
    fn test_parse_case_insensitive_section() {
        let content = "[serverdatabase]\nenabled=1\nrole=Server\n";
        let config = parse_server_db_section(content);
        assert!(config.enabled);
        assert_eq!(config.role, "server");
    }

    #[test]
    fn test_parse_with_comments() {
        let content = "\
; This is a comment
[ServerDatabase]
; enabled toggle
enabled=1
# role setting
role=server
";
        let config = parse_server_db_section(content);
        assert!(config.enabled);
        assert_eq!(config.role, "server");
    }

    #[test]
    fn test_update_existing_section() {
        let content = "[Network]\nip=1.2.3.4\n\n[ServerDatabase]\nenabled=0\nrole=client\n\n[Other]\nfoo=bar\n";
        let config = ServerDbIniConfig {
            enabled: true,
            role: "server".to_string(),
        };
        let result = update_server_db_section(content, &config);
        assert!(result.contains("[ServerDatabase]\nenabled=1\nrole=server\n"));
        assert!(result.contains("[Network]"));
        assert!(result.contains("[Other]"));
    }

    #[test]
    fn test_update_append_new_section() {
        let content = "[Network]\nip=1.2.3.4\n";
        let config = ServerDbIniConfig {
            enabled: true,
            role: "server".to_string(),
        };
        let result = update_server_db_section(content, &config);
        assert!(result.contains("[ServerDatabase]\nenabled=1\nrole=server\n"));
    }
