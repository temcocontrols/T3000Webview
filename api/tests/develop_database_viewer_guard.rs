//! The developer Database Viewer can only read the databases it lists.
//!
//! `resolve_database_file` accepts one bare file name with a database extension
//! directly inside the database folder (no traversal, no symlink), and
//! `prepare_read_only` refuses any statement SQLite reports as writing.

use rusqlite::Connection;
use t3_webview_api::t3_develop::database_viewer::routes::{
    open_read_only, prepare_read_only, resolve_database_file,
};

#[test]
fn resolves_only_regular_database_files_inside_directory() {
    let root = std::env::temp_dir().join(format!("t3-db-viewer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("Database");
    std::fs::create_dir_all(dir.join("subdir")).unwrap();
    let outside = root.join("outside.sqlite");
    Connection::open(dir.join("device.sqlite")).unwrap();
    Connection::open(&outside).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.join("linked.sqlite")).unwrap();
    std::env::set_var("T3000_DATABASE_PATH", &dir);

    assert_eq!(
        resolve_database_file("device.sqlite"),
        Some(dir.join("device.sqlite"))
    );
    let absolute = outside.to_string_lossy().to_string();
    for name in [
        "../outside.sqlite",
        "subdir/../../outside.sqlite",
        "./device.sqlite",
        "device.sqlite/",
        "linked.sqlite",
        "missing.sqlite",
        "subdir",
        absolute.as_str(),
    ] {
        assert_eq!(resolve_database_file(name), None, "{name}");
    }
    assert!(!dir.join("missing.sqlite").exists());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn read_only_prepare_refuses_writing_statements() {
    let dir = std::env::temp_dir().join(format!("t3-db-viewer-ro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("guard.sqlite");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE t (id INTEGER, name TEXT); INSERT INTO t VALUES (1, 'a');",
        )
        .unwrap();
    }

    let conn = open_read_only(&path).unwrap();

    assert!(prepare_read_only(&conn, "SELECT * FROM t").is_ok());
    assert!(prepare_read_only(&conn, "PRAGMA table_info(\"t\")").is_ok());
    assert!(prepare_read_only(&conn, "SELECT COUNT(*) AS count FROM t").is_ok());
    for sql in [
        "INSERT INTO t VALUES (2, 'b')",
        "UPDATE t SET name = 'x' WHERE id = 1",
        "DELETE FROM t WHERE id = 1",
        "DROP TABLE t",
        "CREATE TABLE z (id INTEGER)",
    ] {
        assert!(prepare_read_only(&conn, sql).is_err(), "{sql}");
    }

    // sqlite3_stmt_readonly() reports ATTACH as read-only, so the connection's
    // SQLITE_LIMIT_ATTACHED = 0 is what refuses it.
    let refused = match conn.prepare("ATTACH DATABASE ':memory:' AS m") {
        Err(_) => true,
        Ok(mut stmt) => stmt.execute([]).is_err(),
    };
    assert!(refused, "ATTACH must be refused on the viewer connection");

    let _ = std::fs::remove_dir_all(&dir);
}
