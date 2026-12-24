//! [ServerDatabase] section parsing and rewriting, and which settings file is used
//! (`<AppOutputName>_config.ini` first, legacy `setting.ini` as the fallback).

use t3_webview_api::ini_config::{
    candidate_ini_names, parse_server_db_section, pick_ini_path, read_server_db_config,
    update_server_db_section, write_server_db_config, ServerDbIniConfig, LEGACY_INI_NAME,
};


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

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("t3_ini_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_pick_ini_path_prefers_the_file_with_the_section() {
        // A per-build `<name>_config.ini` that only holds host keys must not hide the
        // shared-DB settings a user still has in the legacy setting.ini.
        let dir = temp_dir("pick");
        let build = dir.join("T1111_config.ini");
        let legacy = dir.join(LEGACY_INI_NAME);
        std::fs::write(&build, "[Other]\nfoo=bar\n").unwrap();
        std::fs::write(&legacy, "[ServerDatabase]\nenabled=1\nrole=server\n").unwrap();

        assert_eq!(pick_ini_path(&[build.clone(), legacy.clone()]), legacy);

        // Once the per-build file carries the section, it wins.
        std::fs::write(&build, "[ServerDatabase]\nenabled=0\nrole=client\n").unwrap();
        assert_eq!(pick_ini_path(&[build.clone(), legacy.clone()]), build);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pick_ini_path_falls_back_to_the_legacy_file_then_the_build_name() {
        let dir = temp_dir("fallback");
        let build = dir.join("T3000_config.ini");
        let legacy = dir.join(LEGACY_INI_NAME);

        // Neither exists: a fresh setup writes the per-build name.
        assert_eq!(pick_ini_path(&[build.clone(), legacy.clone()]), build);

        // Only the legacy file exists (an install that predates the per-build config).
        std::fs::write(&legacy, "[Network]\nip=1.2.3.4\n").unwrap();
        assert_eq!(pick_ini_path(&[build.clone(), legacy.clone()]), legacy);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_candidate_names_are_build_name_then_legacy() {
        let names = candidate_ini_names();
        assert_eq!(names.last().map(String::as_str), Some(LEGACY_INI_NAME));
        let first = names.first().cloned().unwrap_or_default();
        assert!(
            first.ends_with("_config.ini"),
            "first candidate should be the per-build config, got {names:?}"
        );
    }

    #[test]
    fn test_missing_empty_or_garbage_ini_keeps_standalone_defaults() {
        // No file at all: a fresh install before anything is configured.
        let missing = std::path::Path::new("t3-ini-file-that-does-not-exist.ini");
        let cfg = read_server_db_config(missing);
        assert!(!cfg.enabled);
        assert_eq!(cfg.role, "client");

        // File exists but carries only unrelated keys (no [ServerDatabase] section).
        let dir = temp_dir("garbage");
        let file = dir.join("T1111_config.ini");
        std::fs::write(&file, "just some host keys\n[MBPOLL_Setting]\nCOM Port=COM1\n").unwrap();
        let cfg = read_server_db_config(&file);
        assert!(!cfg.enabled);
        assert_eq!(cfg.role, "client");

        // A binary / non-UTF-8 file must not panic either.
        std::fs::write(&file, [0xffu8, 0xfe, 0x00, 0x80]).unwrap();
        let cfg = read_server_db_config(&file);
        assert!(!cfg.enabled);
        assert_eq!(cfg.role, "client");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_write_creates_the_file_and_keeps_other_sections() {
        let dir = temp_dir("write");
        let file = dir.join("T3000_config.ini");

        // Fresh install: the file does not exist yet, the write creates it.
        write_server_db_config(
            &file,
            &ServerDbIniConfig { enabled: true, role: "server".to_string() },
        )
        .unwrap();
        assert!(file.is_file());
        let read_back = read_server_db_config(&file);
        assert!(read_back.enabled);
        assert_eq!(read_back.role, "server");

        // Existing file with host keys: only the [ServerDatabase] block changes.
        std::fs::write(
            &file,
            "[MBPOLL_Setting]\nCOM Port=COM1\n[ServerDatabase]\nenabled=1\nrole=server\n[Other]\nfoo=bar\n",
        )
        .unwrap();
        write_server_db_config(
            &file,
            &ServerDbIniConfig { enabled: false, role: "client".to_string() },
        )
        .unwrap();
        let content = std::fs::read_to_string(&file).unwrap();
        assert!(content.contains("[ServerDatabase]\nenabled=0\nrole=client\n"));
        assert!(content.contains("[MBPOLL_Setting]"));
        assert!(content.contains("[Other]"));
        let _ = std::fs::remove_dir_all(&dir);
    }
