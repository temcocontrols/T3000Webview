//! Backend config: type round-trip, password encryption, URL building and validation.

use t3_webview_api::server_db::db_backend_config::{
    build_seaorm_url, decrypt_password, encrypt_password, validate_config, BackendConfig, BackendType,
};


    #[test]
    fn test_backend_type_roundtrip() {
        for bt in [BackendType::Sqlite, BackendType::Mssql, BackendType::Postgres, BackendType::Mysql] {
            assert_eq!(BackendType::from_str(bt.as_str()), Some(bt));
        }
        assert_eq!(BackendType::from_str("unknown"), None);
    }

    #[test]
    fn test_password_encrypt_decrypt() {
        let original = "my_secret_password!@#$%";
        let encrypted = encrypt_password(original).expect("encrypt");
        assert_ne!(encrypted, original);
        let decrypted = decrypt_password(&encrypted).expect("decrypt");
        assert_eq!(decrypted, original);
    }

    #[test]
    fn test_password_empty() {
        let encrypted = encrypt_password("").expect("encrypt empty");
        let decrypted = decrypt_password(&encrypted).expect("decrypt empty");
        assert_eq!(decrypted, "");
    }

    #[test]
    fn test_build_postgres_url() {
        let config = BackendConfig {
            backend_type: BackendType::Postgres,
            is_active: true,
            host: Some("192.168.1.100".to_string()),
            port: Some(5432),
            instance: None,
            database_name: Some("T3000_Devices".to_string()),
            username: Some("admin".to_string()),
            password: Some("secret".to_string()),
            connection_url: None,
            extra_options: None,
            role: None,
        };
        let url = build_seaorm_url(&config).unwrap();
        assert_eq!(url, "postgres://admin:secret@192.168.1.100:5432/T3000_Devices");
    }

    #[test]
    fn test_build_mysql_url() {
        let config = BackendConfig {
            backend_type: BackendType::Mysql,
            is_active: true,
            host: Some("db.local".to_string()),
            port: None,
            instance: None,
            database_name: Some("t3000".to_string()),
            username: None,
            password: None,
            connection_url: None,
            extra_options: None,
            role: None,
        };
        let url = build_seaorm_url(&config).unwrap();
        assert_eq!(url, "mysql://root:@db.local:3306/t3000");
    }

    #[test]
    fn test_validate_sqlite() {
        let config = BackendConfig {
            backend_type: BackendType::Sqlite,
            is_active: true,
            host: None, port: None, instance: None,
            database_name: None, username: None, password: None,
            connection_url: None, extra_options: None,
            role: None,
        };
        assert!(validate_config(&config).is_ok());
    }

    #[test]
    fn test_validate_mssql_missing_host() {
        let config = BackendConfig {
            backend_type: BackendType::Mssql,
            is_active: false,
            host: None, port: Some(1433), instance: None,
            database_name: Some("T3000".to_string()),
            username: None, password: None,
            connection_url: None, extra_options: None,
            role: None,
        };
        assert!(validate_config(&config).is_err());
    }
