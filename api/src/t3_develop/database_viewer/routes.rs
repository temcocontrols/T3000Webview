/**
 * Database Viewer Routes
 *
 * Read-only endpoints for listing SQLite databases and their tables
 */

use axum::{extract::Query, Json, http::StatusCode, response::IntoResponse};
use serde::{Deserialize, Serialize};
use rusqlite::{Connection, OpenFlags};
use std::path::{Component, Path, PathBuf};
use std::fs;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub modified: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub name: String,
    pub row_count: Option<i64>,
}

/// List available databases
pub async fn list_databases() -> impl IntoResponse {
    let db_path = get_database_path();

    let entries = match fs::read_dir(&db_path) {
        Ok(e) => e,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({
            "error": format!("Failed to read database directory: {}", e)
        }))),
    };

    let mut databases = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if has_database_extension(&path) {
            if let Ok(metadata) = entry.metadata() {
                let name = entry.file_name().to_string_lossy().to_string();
                let modified = metadata.modified().ok().map(|time| {
                    let datetime: chrono::DateTime<chrono::Utc> = time.into();
                    datetime.to_rfc3339()
                });

                databases.push(DatabaseInfo {
                    name,
                    path: path.to_string_lossy().to_string(),
                    size: metadata.len(),
                    modified,
                });
            }
        }
    }

    databases.sort_by(|a, b| a.name.cmp(&b.name));

    (StatusCode::OK, Json(serde_json::json!({
        "databases": databases
    })))
}

/// List tables in a database
pub async fn list_tables(Query(query): Query<serde_json::Value>) -> impl IntoResponse {
    let db_name = match query.get("database").and_then(|v| v.as_str()) {
        Some(name) => name,
        None => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({
            "error": "Database parameter required"
        }))),
    };

    let db_path = match resolve_database_file(db_name) {
        Some(path) => path,
        None => return (StatusCode::NOT_FOUND, Json(serde_json::json!({
            "error": "Database not found"
        }))),
    };

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_NOFOLLOW
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = match Connection::open_with_flags(&db_path, flags) {
        Ok(c) => c,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({
            "error": format!("Failed to open database: {}", e)
        }))),
    };

    let mut stmt = match conn.prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name") {
        Ok(s) => s,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({
            "error": format!("Failed to query tables: {}", e)
        }))),
    };

    let tables_result: Result<Vec<String>, rusqlite::Error> = stmt.query_map([], |row| row.get(0))
        .and_then(|rows| rows.collect());

    let table_names = match tables_result {
        Ok(names) => names,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({
            "error": format!("Failed to fetch tables: {}", e)
        }))),
    };

    let mut tables = Vec::new();
    for name in table_names {
        let count_query = format!("SELECT COUNT(*) FROM \"{}\"", name);
        let row_count = conn.query_row(&count_query, [], |row| row.get::<_, i64>(0)).ok();

        tables.push(TableInfo {
            name,
            row_count,
        });
    }

    (StatusCode::OK, Json(serde_json::json!({
        "tables": tables
    })))
}

/// Resolve a database listed by `list_databases`: a bare file name with a
/// database extension naming a regular file (not a symlink) directly inside
/// the database directory.
fn resolve_database_file(name: &str) -> Option<PathBuf> {
    let mut components = Path::new(name).components();
    let file_name = match (components.next(), components.next()) {
        (Some(Component::Normal(file_name)), None) => file_name,
        _ => return None,
    };
    if file_name.to_str() != Some(name) || !has_database_extension(Path::new(file_name)) {
        return None;
    }

    let path = get_database_path().join(file_name);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !metadata.file_type().is_file() {
        return None;
    }
    Some(path)
}

fn has_database_extension(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str()),
        Some("db" | "db3" | "sqlite")
    )
}

/// Get database path
fn get_database_path() -> PathBuf {
    std::env::var("T3000_DATABASE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            // Get the current executable's directory and append Database folder
            std::env::current_exe()
                .ok()
                .and_then(|exe_path| exe_path.parent().map(|p| p.join("Database")))
                .unwrap_or_else(|| PathBuf::from("Database"))
        })
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_only_regular_database_files_inside_directory() {
        let root = std::env::temp_dir().join(format!("t3-db-viewer-{}", std::process::id()));
        let dir = root.join("Database");
        fs::create_dir_all(dir.join("subdir")).unwrap();
        let outside = root.join("outside.sqlite");
        Connection::open(dir.join("device.sqlite")).unwrap();
        Connection::open(&outside).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dir.join("linked.sqlite")).unwrap();
        std::env::set_var("T3000_DATABASE_PATH", &dir);

        assert_eq!(resolve_database_file("device.sqlite"), Some(dir.join("device.sqlite")));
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

        fs::remove_dir_all(&root).unwrap();
    }
}
