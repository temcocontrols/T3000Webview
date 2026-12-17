/**
 * System Logs Routes
 *
 * Endpoints for viewing application logs from the
 * ResourceFile\webview\t3web\logs folder
 */

use axum::{extract::Query, Json, http::StatusCode, response::IntoResponse};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DateFolder {
    pub path: String,
    pub display_date: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFileInfo {
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogQuery {
    pub level: Option<String>,
    pub source: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesQuery {
    pub date: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentQuery {
    pub date: String,
    pub file: String,
}

/// Get available date folders from ResourceFile\webview\t3web\logs
pub async fn get_dates() -> impl IntoResponse {
    let log_base = get_t3weblog_path();

    let mut dates = Vec::new();

    if let Ok(year_months) = fs::read_dir(&log_base) {
        for year_month_entry in year_months.flatten() {
            if !year_month_entry.path().is_dir() {
                continue;
            }

            let year_month = year_month_entry.file_name().to_string_lossy().to_string();

            // Skip non-date directories (e.g. "detail/", "backup/").
            // Valid year-month dirs match "YYYY-MM" exactly.
            if !is_year_month_dir(&year_month) {
                continue;
            }

            // Read day folders within year-month
            if let Ok(days) = fs::read_dir(year_month_entry.path()) {
                for day_entry in days.flatten() {
                    if !day_entry.path().is_dir() {
                        continue;
                    }

                    let day = day_entry.file_name().to_string_lossy().to_string();

                    // Skip non-MMDD day folders (4 digits)
                    if day.len() != 4 || !day.chars().all(|c| c.is_ascii_digit()) {
                        continue;
                    }

                    let path = format!("{}/{}", year_month, day);
                    let display_date = format_date_display(&year_month, &day);

                    // Count files and sum size for this day folder
                    let (file_count, total_size) = count_files_in_dir(&day_entry.path());

                    dates.push(serde_json::json!({
                        "path": path,
                        "displayDate": display_date,
                        "fileCount": file_count,
                        "totalSize": total_size,
                    }));
                }
            }
        }
    }

    // Sort by path descending (newest first)
    dates.sort_by(|a, b| b["path"].as_str().unwrap_or("").cmp(a["path"].as_str().unwrap_or("")));

    (StatusCode::OK, Json(dates))
}

/// Returns true for "YYYY-MM" directory names only.
fn is_year_month_dir(name: &str) -> bool {
    name.len() == 7
        && name.as_bytes()[4] == b'-'
        && name[..4].bytes().all(|b| b.is_ascii_digit())
        && name[5..].bytes().all(|b| b.is_ascii_digit())
}

/// Count .txt files and sum their sizes in a directory.
fn count_files_in_dir(dir: &std::path::Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut size = 0u64;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("txt") {
                count += 1;
                size += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    (count, size)
}

/// Get log files for a specific date
pub async fn get_files(Query(query): Query<FilesQuery>) -> impl IntoResponse {
    let mut files = Vec::new();

    let folder_path = match resolve_day_dir(&query.date) {
        Some(p) => p,
        None => return (StatusCode::BAD_REQUEST, Json(files)),
    };

    if let Ok(entries) = fs::read_dir(&folder_path) {
        for entry in entries.flatten() {
            if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                let name = entry.file_name().to_string_lossy().to_string();

                // Only include .txt files
                if !name.ends_with(".txt") {
                    continue;
                }

                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);

                files.push(LogFileInfo { name, size });
            }
        }
    }

    // Sort by name
    files.sort_by(|a, b| a.name.cmp(&b.name));

    (StatusCode::OK, Json(files))
}

/// Get the log path — delegates to constants::get_t3000_log_path()
/// (ResourceFile\webview\t3web\logs)
/// which resolves TEMCO_T3000_PATH env var → dev relative path → exe dir.
fn get_t3weblog_path() -> PathBuf {
    std::env::var("T3WEBLOG_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| crate::constants::get_t3000_log_path())
}

/// Accepts only "YYYY-MM/MMDD", the shape `get_dates` returns.
fn parse_date_param(date: &str) -> Option<(&str, &str)> {
    let (year_month, day) = date.split_once('/')?;
    if !is_year_month_dir(year_month)
        || day.len() != 4
        || !day.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((year_month, day))
}

/// Accepts only a bare `*.txt` file name: no separators, drive prefixes or dot segments.
fn is_log_file_name(name: &str) -> bool {
    name.len() > 4
        && name.ends_with(".txt")
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_dir())
        .unwrap_or(false)
}

/// Resolves a validated date folder under the log root. Every component must be
/// a real directory (not a symlink or junction) and the canonical result must
/// stay inside the canonical log root.
fn resolve_day_dir(date: &str) -> Option<PathBuf> {
    let (year_month, day) = parse_date_param(date)?;
    let root = get_t3weblog_path().canonicalize().ok()?;
    let month_dir = root.join(year_month);
    let day_dir = month_dir.join(day);
    if !is_real_dir(&month_dir) || !is_real_dir(&day_dir) {
        return None;
    }
    let day_dir = day_dir.canonicalize().ok()?;
    if !day_dir.starts_with(&root) {
        return None;
    }
    Some(day_dir)
}

#[cfg(unix)]
fn file_identity(m: &fs::Metadata) -> impl PartialEq {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino())
}

#[cfg(not(unix))]
fn file_identity(m: &fs::Metadata) -> impl PartialEq {
    (m.len(), m.modified().ok(), m.created().ok())
}

/// Opens a log file inside the log root. The file's identity is recorded when it
/// is validated and compared against the opened handle, so a path component
/// swapped for a link in between is refused rather than followed.
fn open_log_file(date: &str, file: &str) -> Option<fs::File> {
    if !is_log_file_name(file) {
        return None;
    }
    let file_path = resolve_day_dir(date)?.join(file);
    let checked = fs::symlink_metadata(&file_path).ok()?;
    if !checked.file_type().is_file() {
        return None;
    }
    let handle = fs::File::open(&file_path).ok()?;
    let opened = handle.metadata().ok()?;
    if !opened.is_file() || file_identity(&opened) != file_identity(&checked) {
        return None;
    }
    Some(handle)
}

/// Get log file content
pub async fn get_content(Query(query): Query<ContentQuery>) -> impl IntoResponse {
    let mut handle = match open_log_file(&query.date, &query.file) {
        Some(h) => h,
        None => return (StatusCode::NOT_FOUND, "Log file not found".to_string()).into_response(),
    };

    let mut content = String::new();
    match handle.read_to_string(&mut content) {
        Ok(_) => (StatusCode::OK, content).into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            format!("Failed to read log file: {}", e)
        ).into_response(),
    }
}

/// Clear all log files under the ResourceFile\webview\t3web\logs directory tree.
pub async fn clear_logs() -> impl IntoResponse {
    let log_base = get_t3weblog_path();
    let mut deleted: u32 = 0;
    let mut errors: Vec<String> = Vec::new();

    if log_base.exists() {
        // Walk the directory tree and delete every file
        fn remove_dir_files(dir: &std::path::Path, deleted: &mut u32, errors: &mut Vec<String>) {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    // file_type() does not follow links, so a linked directory is never descended into.
                    let file_type = match entry.file_type() {
                        Ok(t) => t,
                        Err(_) => continue,
                    };
                    if file_type.is_file() {
                        match fs::remove_file(&path) {
                            Ok(_) => *deleted += 1,
                            Err(e) => errors.push(format!("{}: {}", path.display(), e)),
                        }
                    } else if file_type.is_dir() {
                        remove_dir_files(&path, deleted, errors);
                        // Remove the now-empty sub-directory (best-effort)
                        let _ = fs::remove_dir(&path);
                    }
                }
            }
        }
        remove_dir_files(&log_base, &mut deleted, &mut errors);
    }

    (StatusCode::OK, Json(serde_json::json!({
        "success": true,
        "deleted_files": deleted,
        "errors": errors,
        "message": format!("{} log file(s) deleted", deleted)
    })))
}

/// Helper function to format date display
fn format_date_display(year_month: &str, day: &str) -> String {
    // Parse year_month (e.g., "2026-01") and day (e.g., "0121")
    let parts: Vec<&str> = year_month.split('-').collect();
    if parts.len() != 2 {
        return format!("{}/{}", year_month, day);
    }

    let year = parts[0];
    let month = parts[1];
    let day_num = &day[2..]; // Remove leading "01" from "0121" to get "21"

    let month_name = match month {
        "01" => "Jan", "02" => "Feb", "03" => "Mar", "04" => "Apr",
        "05" => "May", "06" => "Jun", "07" => "Jul", "08" => "Aug",
        "09" => "Sep", "10" => "Oct", "11" => "Nov", "12" => "Dec",
        _ => month,
    };

    format!("{} {}, {}", month_name, day_num, year)
}

/// Get logs (legacy endpoint)
pub async fn get_logs(Query(query): Query<LogQuery>) -> impl IntoResponse {
    let log_path = get_log_path();

    // Read log file
    let log_file = log_path.join("application.log");
    let content = match fs::read_to_string(&log_file) {
        Ok(c) => c,
        Err(_) => {
            // Return empty logs if file doesn't exist yet
            return (StatusCode::OK, Json(serde_json::json!({
                "logs": Vec::<LogEntry>::new(),
                "total": 0
            })));
        }
    };

    // Parse log entries (simple line-by-line parsing)
    let mut logs = Vec::new();
    for line in content.lines().rev().take(query.limit.unwrap_or(100)) {
        if line.is_empty() {
            continue;
        }

        // Simple parsing - format: [timestamp] [level] [source] message
        let parts: Vec<&str> = line.splitn(4, ['[', ']']).collect();
        if parts.len() >= 4 {
            let timestamp = parts[1].trim().to_string();
            let level = parts[2].trim().to_string();
            let rest: Vec<&str> = parts[3].splitn(2, ']').collect();
            let source = if rest.len() > 1 {
                rest[0].trim_start_matches('[').trim().to_string()
            } else {
                "Unknown".to_string()
            };
            let message = if rest.len() > 1 {
                rest[1].trim().to_string()
            } else {
                parts[3].trim().to_string()
            };

            // Apply filters
            if let Some(ref filter_level) = query.level {
                if filter_level != "All" && &level != filter_level {
                    continue;
                }
            }

            if let Some(ref filter_source) = query.source {
                if filter_source != "All" && &source != filter_source {
                    continue;
                }
            }

            logs.push(LogEntry {
                timestamp,
                level,
                source,
                message,
            });
        }
    }

    let total = logs.len();

    (StatusCode::OK, Json(serde_json::json!({
        "logs": logs,
        "total": total
    })))
}

/// Get log path
fn get_log_path() -> PathBuf {
    std::env::var("T3000_LOG_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(r"D:\1025\github\temcocontrols\T3000_Building_Automation_System\T3000 Output\Debug")
        })
}


