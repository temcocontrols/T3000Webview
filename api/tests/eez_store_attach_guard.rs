//! The studio store connection cannot ATTACH another SQLite file.
//!
//! `forbid_attach` sets `SQLITE_LIMIT_ATTACHED = 0` on the store connection, so the
//! obfuscated `ATT/**/ACH` script that slips past the textual `store_exec_refused`
//! filter fails inside SQLite instead of opening another database.

use t3_webview_api::eez_studio::forbid_attach;

#[test]
fn store_connection_cannot_attach_other_files() {
    let dir = std::env::temp_dir().join(format!("t3-store-attach-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("other.db");
    let conn = rusqlite::Connection::open(dir.join("store.db")).unwrap();
    forbid_attach(&conn);
    let path = other.to_string_lossy().replace('\'', "''");
    for sql in [
        format!("ATTACH DATABASE '{}' AS x", path),
        format!("ATT/**/ACH DATABASE '{}' AS x", path),
        format!("attach '{}' as x", path),
        format!("SELECT 1; ATTACH '{}' AS x", path),
    ] {
        let _ = conn.execute_batch(&sql);
        let _ = conn.prepare(&sql).and_then(|mut s| s.execute([]));
    }
    assert!(conn.execute_batch(&format!("ATTACH DATABASE '{}' AS x", path)).is_err());
    assert!(!other.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
