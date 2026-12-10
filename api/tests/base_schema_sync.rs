//! Catch-up migration for `webview_t3_device.db`
//! (`migration/src/m20261208_base_schema_sync.rs`).
//!
//! The base schema is only executed when the database file is created, so an
//! installation that keeps its existing file never receives objects added to it
//! later. That is how a device ended up without `PROTOCOL_SETTINGS` and without
//! `GRAPHICS.Graphic_Full_Label`, which broke device refresh, the Inputs/Outputs
//! views and the Virtual device workflow.
//!
//! The migration runs on every startup (`seaql_migrations` is dropped on purpose),
//! so these tests pin the two properties that make that safe: every statement is
//! valid SQL, and running the set twice changes nothing the second time.

use migration::m20261208_base_schema_sync::STATEMENTS;

fn apply(conn: &rusqlite::Connection) {
    for statement in STATEMENTS {
        // The migration ignores errors on purpose (already-present object).
        let _ = conn.execute(statement, []);
    }
}

fn table_columns(conn: &rusqlite::Connection, table: &str) -> Vec<String> {
    conn.prepare(&format!("PRAGMA table_info(\"{}\")", table))
        .map(|mut stmt| {
            stmt.query_map([], |row| row.get::<_, String>(1))
                .map(|rows| rows.filter_map(|r| r.ok()).collect())
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

fn count(conn: &rusqlite::Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap_or(0)
}

#[test]
fn statements_cover_the_objects_that_were_missing() {
    let all = STATEMENTS.join("\n").to_ascii_uppercase();
    assert!(all.contains("CREATE TABLE IF NOT EXISTS PROTOCOL_SETTINGS"));
    assert!(all.contains("CREATE TABLE IF NOT EXISTS NETWORK_SETTINGS"));
    assert!(all.contains("ALTER TABLE GRAPHICS ADD COLUMN GRAPHIC_LABEL"));
    assert!(all.contains("ALTER TABLE GRAPHICS ADD COLUMN GRAPHIC_FULL_LABEL"));
    assert!(STATEMENTS.len() > 40, "got {} statements", STATEMENTS.len());
}

#[test]
fn every_statement_is_valid_sql() {
    let conn = rusqlite::Connection::open_in_memory().expect("in-memory database");
    // Every T3 database has GRAPHICS; the two ALTER statements target it.
    conn.execute_batch("CREATE TABLE GRAPHICS (id INTEGER PRIMARY KEY, SerialNumber INTEGER, Graphic_ID TEXT);")
        .expect("graphics table");

    let mut failed: Vec<String> = Vec::new();
    for statement in STATEMENTS {
        if let Err(e) = conn.execute(statement, []) {
            let head: String = statement.lines().next().unwrap_or("").chars().take(70).collect();
            failed.push(format!("{} | {}", e, head));
        }
    }
    assert!(
        failed.is_empty(),
        "{} statement(s) are not valid SQL: {:#?}",
        failed.len(),
        failed
    );
}

/// The customer's case: a database created before these objects existed.
#[test]
fn repairs_a_database_created_before_these_objects_existed() {
    let conn = rusqlite::Connection::open_in_memory().expect("in-memory database");
    conn.execute_batch(
        "CREATE TABLE GRAPHICS (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             SerialNumber INTEGER NOT NULL,
             Graphic_ID TEXT
         );
         CREATE TABLE APPLICATION_CONFIG (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             config_key TEXT NOT NULL,
             config_value TEXT NOT NULL
         );
         INSERT INTO APPLICATION_CONFIG (config_key, config_value) VALUES ('database.version', '1.0');
         INSERT INTO APPLICATION_CONFIG (config_key, config_value) VALUES ('ui.theme', 'light');",
    )
    .expect("old shape");

    apply(&conn);

    let tables = count(
        &conn,
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='PROTOCOL_SETTINGS'",
    );
    assert_eq!(tables, 1, "PROTOCOL_SETTINGS must exist");

    let graphics = table_columns(&conn, "GRAPHICS");
    assert!(
        graphics.iter().any(|c| c == "Graphic_Full_Label"),
        "GRAPHICS.Graphic_Full_Label missing: {:?}",
        graphics
    );

    let settings = count(
        &conn,
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN \
         ('TIME_SETTINGS','DYNDNS_SETTINGS','HARDWARE_INFO','ALARM_SETTINGS','USERS')",
    );
    assert_eq!(settings, 5, "the other settings tables must exist too");

    let config_rows = count(&conn, "SELECT COUNT(*) FROM APPLICATION_CONFIG");
    assert_eq!(config_rows, 2, "the migration must not touch existing rows");
}

/// Second startup must be a no-op, not an accumulation.
#[test]
fn is_safe_to_run_twice() {
    let conn = rusqlite::Connection::open_in_memory().expect("in-memory database");
    apply(&conn);
    let tables_after_first = count(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE type='table'");
    let triggers_after_first = count(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger'");
    let indexes_after_first = count(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE type='index'");

    apply(&conn);
    apply(&conn);

    assert_eq!(
        count(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE type='table'"),
        tables_after_first,
        "running the migration again changed the table set"
    );
    assert_eq!(
        count(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger'"),
        triggers_after_first
    );
    assert_eq!(
        count(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE type='index'"),
        indexes_after_first
    );
    assert!(tables_after_first > 15, "got {} tables", tables_after_first);
}
