//! Sync Health API
//!
//! Single aggregate endpoint `GET /api/sync/health` that returns everything
//! the dashboard needs about sync status and database health — role, center DB
//! connection state, last-sync time, records written today, DB size and path.
//!
//! All data is read from:
//!   - `T3AppState` (role, MSSQL pool, connections)
//!   - `DATA_SYNC_METADATA` table (last sync time, records today)
//!   - Filesystem (DB file size + path)
//!
//! Additionally provides:
//!   `GET  /api/sync/event-log`  — paginated sync event log
//!   `POST /api/sync/event-log`  — write one event (called by FFI sync loop)

use axum::{
    extract::{Query, State},
    response::Json,
};
use sea_orm::*;
use std::collections::{BTreeSet, HashMap};

use crate::app_state::T3AppState;
use crate::error::Result;

// ============================================================================
// Sync Health Response
// ============================================================================

use super::*;

pub(crate) const CREATE_APP_LOG_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS T3_APP_LOG (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    ts_unix       INTEGER NOT NULL,
    ts_fmt        TEXT    NOT NULL,
    level         TEXT    NOT NULL DEFAULT 'info',
    category      TEXT    NOT NULL DEFAULT 'SERVER_EVENT',
    source        TEXT,
    hostname      TEXT,
    role          TEXT,
    device_serial TEXT,
    message       TEXT    NOT NULL DEFAULT '',
    details       TEXT
)
"#;

pub(crate) const CREATE_APP_LOG_IDX1: &str =
    "CREATE INDEX IF NOT EXISTS idx_t3_app_log_ts  ON T3_APP_LOG (ts_unix DESC)";
pub(crate) const CREATE_APP_LOG_IDX2: &str =
    "CREATE INDEX IF NOT EXISTS idx_t3_app_log_cat ON T3_APP_LOG (category)";
pub(crate) const CREATE_APP_LOG_IDX3: &str =
    "CREATE INDEX IF NOT EXISTS idx_t3_app_log_lvl ON T3_APP_LOG (level)";

/// Ensure T3_APP_LOG table and indexes exist (idempotent, called lazily or at startup).
pub async fn ensure_app_log_table(db: &sea_orm::DatabaseConnection) {
    for sql in &[CREATE_APP_LOG_SQL, CREATE_APP_LOG_IDX1, CREATE_APP_LOG_IDX2, CREATE_APP_LOG_IDX3] {
        let _ = db
            .execute(sea_orm::Statement::from_string(
                sea_orm::DatabaseBackend::Sqlite,
                String::from(*sql),
            ))
            .await;
    }
}

/// Backwards-compat alias used by older call sites.
pub async fn ensure_event_log_table(db: &sea_orm::DatabaseConnection) {
    ensure_app_log_table(db).await;
}

pub(crate) fn canonical_category(category: &str) -> String {
    crate::logging::policy::canonical_category(category)
}

pub(crate) fn category_filter_variants(category: &str) -> Vec<String> {
    let upper = category.trim().to_ascii_uppercase();
    let canonical = canonical_category(&upper);
    match canonical.as_str() {
        "CONFIG" => vec!["CONFIG".to_string(), "DB_CONFIG".to_string()],
        "STARTUP" => vec![
            "STARTUP".to_string(),
            "SERVER_EVENT".to_string(),
            "T3_WEBVIEW_INITIALIZE".to_string(),
        ],
        "MAINTENANCE" => vec![
            "MAINTENANCE".to_string(),
            "T3_DATABASE_MIGRATION".to_string(),
            "T3_PARTITIONMONITOR".to_string(),
            "T3_DATABASESIZEMONITOR".to_string(),
            "T3_WEBVIEW_DATABASE".to_string(),
        ],
        "POLL" => vec![
            "POLL".to_string(),
            "TRENDLOG_BACKEND".to_string(),
            "SAMPLING".to_string(),
            "FFI_POLL".to_string(),
            "T3_WEBVIEW_POLL".to_string(),
        ],
        "DEVICE" => vec![
            "DEVICE".to_string(),
            "DEVICE_SYNC".to_string(),
            "T3_WEBVIEW_DEVICE".to_string(),
        ],
        "TRENDLOG" => vec![
            "TRENDLOG".to_string(),
            "TREND_LOG".to_string(),
            "TD_READ".to_string(),
            "TD_WRITE".to_string(),
            "TD_INPUTS".to_string(),
            "TD_FFI".to_string(),
            "TD_SYNC".to_string(),
            "T3_WEBVIEW_TRENDLOG".to_string(),
            "T3_WEBVIEW_TRL_FFI".to_string(),
            "T3_PARTITIONQUERY".to_string(),
        ],
        "API_REQ" => vec!["API_REQ".to_string(), "T3_WEBVIEW_API".to_string()],
        "WEBSOCKET" => vec!["WEBSOCKET".to_string(), "T3_WEBVIEW_SOCKET".to_string()],
        "FFI_CALL" => vec![
            "FFI_CALL".to_string(),
            "T3_WEBVIEW_FFI".to_string(),
            "T3_FFI".to_string(),
        ],
        "MESSAGE_ACTION" => vec![
            "MESSAGE_ACTION".to_string(),
            "T3_WEBVIEW_MSGACTION".to_string(),
        ],
        _ => vec![canonical],
    }
}

pub(crate) async fn get_log_validation(
    State(state): State<T3AppState>,
) -> Result<Json<serde_json::Value>> {
    let db = match get_local_log_db_conn(&state).await {
        Some(d) => d,
        None => {
            return Ok(Json(serde_json::json!({
                "ok": false,
                "error": "DB unavailable"
            })))
        }
    };

    ensure_app_log_table(&db).await;

    let canonical_set: BTreeSet<String> = default_log_settings()
        .into_iter()
        .map(|cfg| cfg.category)
        .collect();

    let rows = db
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT category, COUNT(*) AS cnt FROM T3_APP_LOG GROUP BY category ORDER BY cnt DESC"
                .to_string(),
        ))
        .await
        .unwrap_or_default();

    let mut alias_categories: Vec<LogValidationAliasItem> = Vec::new();
    let mut unknown_categories: Vec<LogValidationUnknownItem> = Vec::new();

    for row in rows {
        let raw_category = row.try_get::<String>("", "category").unwrap_or_default();
        let count = row.try_get::<i64>("", "cnt").unwrap_or(0);
        if raw_category.is_empty() {
            continue;
        }

        let canonical = canonical_category(&raw_category);
        let raw_upper = raw_category.trim().to_ascii_uppercase();

        if raw_upper != canonical {
            alias_categories.push(LogValidationAliasItem {
                raw_category: raw_category.clone(),
                canonical_category: canonical.clone(),
                count,
            });
        }

        if !canonical_set.contains(&canonical) {
            unknown_categories.push(LogValidationUnknownItem {
                raw_category,
                count,
            });
        }
    }

    let total_rows = db
        .query_one(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT COUNT(*) AS cnt FROM T3_APP_LOG".to_string(),
        ))
        .await
        .ok()
        .flatten()
        .and_then(|r| r.try_get::<i64>("", "cnt").ok())
        .unwrap_or(0);

    let mojibake_rows = db
        .query_one(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT COUNT(*) AS cnt FROM T3_APP_LOG WHERE message LIKE '%鈥%' OR details LIKE '%鈥%' OR message LIKE '%�%' OR details LIKE '%�%'".to_string(),
        ))
        .await
        .ok()
        .flatten()
        .and_then(|r| r.try_get::<i64>("", "cnt").ok())
        .unwrap_or(0);

    let mojibake_samples = db
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT id, category, message FROM T3_APP_LOG WHERE message LIKE '%鈥%' OR details LIKE '%鈥%' OR message LIKE '%�%' OR details LIKE '%�%' ORDER BY id DESC LIMIT 5".to_string(),
        ))
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            serde_json::json!({
                "id": r.try_get::<i64>("", "id").unwrap_or(0),
                "category": r.try_get::<String>("", "category").unwrap_or_default(),
                "message": r.try_get::<String>("", "message").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(serde_json::json!({
        "ok": true,
        "totalRows": total_rows,
        "canonicalCategoryCount": canonical_set.len(),
        "canonicalCategories": canonical_set.into_iter().collect::<Vec<_>>(),
        "aliasCategories": alias_categories,
        "unknownCategories": unknown_categories,
        "mojibakeRows": mojibake_rows,
        "mojibakeSamples": mojibake_samples,
    })))
}

pub(crate) fn sqlite_category_filter_sql(cat_filter: Option<&str>) -> String {
    match cat_filter {
        Some(c) if !c.is_empty() => {
            let variants = category_filter_variants(c);
            let quoted = variants
                .iter()
                .map(|v| format!("'{}'", v.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(", ");
            format!(" AND category IN ({})", quoted)
        }
        _ => String::new(),
    }
}

pub(crate) fn parse_bool_config(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

/// Write one entry to T3_APP_LOG.
///
/// Routing:
///   • High-volume sync categories (TRENDLOG_BACKEND, SAMPLING, …)
///       – MSSQL pool active → write to MSSQL only (fire-and-forget).
///       – MSSQL pool down   → fallback to local SQLite so the Activity Log
///                             still shows "MSSQL unavailable" context.
///   • All other categories → local SQLite always.
///
/// Best-effort — errors are swallowed to never affect the calling operation.
/// Legacy shim: write with category=POLL, source=ffi_sync
pub async fn write_sync_event(
    db: &sea_orm::DatabaseConnection,
    level: &str,
    device_serial: Option<&str>,
    message: &str,
) {
    crate::logging::service::emit_app_log(
        db,
        level,
        "POLL",
        Some("ffi_sync"),
        device_serial,
        message,
        None,
    )
    .await;
}

// ============================================================================
// GET /api/sync/event-log
// ============================================================================

/// Convert a serde_json::Value row (from MSSQL or SQLite raw query) into AppLogEntry.
pub(crate) fn json_to_log_entry(v: &serde_json::Value) -> AppLogEntry {
    AppLogEntry {
        id:            v["id"].as_i64().unwrap_or(0),
        ts_unix:       v["ts_unix"].as_i64().unwrap_or(0),
        ts:            v["ts_fmt"].as_str().unwrap_or("").to_string(),
        level:         EventLevel::from_str(v["level"].as_str().unwrap_or("info")),
        category:      v["category"].as_str().unwrap_or("SERVER_EVENT").to_string(),
        sink:          v["sink"].as_str().map(|s| s.to_string()),
        source:        v["source"].as_str().map(|s| s.to_string()),
        hostname:      v["hostname"].as_str().map(|s| s.to_string()),
        role:          v["role"].as_str().map(|s| s.to_string()),
        device_serial: v["device_serial"].as_str().map(|s| s.to_string()),
        message:       v["message"].as_str().unwrap_or("").to_string(),
        details:       v["details"].as_str().map(|s| s.to_string()),
    }
}

/// Read rows from local SQLite T3_APP_LOG as serde_json::Value, suitable for merging.
/// Fetches at most `fetch_count` rows, most-recent-first.
pub(crate) async fn query_sqlite_log_raw(
    db: &sea_orm::DatabaseConnection,
    level_filter: Option<&str>,
    cat_filter: Option<&str>,
    fetch_count: u32,
) -> Vec<serde_json::Value> {
    let level_sql = match level_filter {
        Some("error") => " AND level = 'error'",
        Some("warn")  => " AND level = 'warn'",
        Some("info")  => " AND level = 'info'",
        Some("debug") => " AND level = 'debug'",
        _ => "",
    };
    let cat_sql = sqlite_category_filter_sql(cat_filter);
    let sql = format!(
        "SELECT id, ts_unix, ts_fmt, level, category, source, hostname, role, \
                device_serial, message, details \
         FROM T3_APP_LOG WHERE 1=1{}{} \
         ORDER BY ts_unix DESC LIMIT {}",
        level_sql, cat_sql, fetch_count
    );

    let rows = db
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            sql,
        ))
        .await
        .unwrap_or_default();

    rows.into_iter()
        .map(|r| {
            serde_json::json!({
                "id":            r.try_get::<i64>("", "id").unwrap_or(0),
                "ts_unix":       r.try_get::<i64>("", "ts_unix").unwrap_or(0),
                "ts_fmt":        r.try_get::<String>("", "ts_fmt").unwrap_or_default(),
                "level":         r.try_get::<String>("", "level").unwrap_or_else(|_| "info".into()),
                "category":      r.try_get::<String>("", "category").unwrap_or_else(|_| "SERVER_EVENT".into()),
                "sink":          "SQLITE",
                "source":        r.try_get::<Option<String>>("", "source").ok().flatten(),
                "hostname":      r.try_get::<Option<String>>("", "hostname").ok().flatten(),
                "role":          r.try_get::<Option<String>>("", "role").ok().flatten(),
                "device_serial": r.try_get::<Option<String>>("", "device_serial").ok().flatten(),
                "message":       r.try_get::<String>("", "message").unwrap_or_default(),
                "details":       r.try_get::<Option<String>>("", "details").ok().flatten(),
            })
        })
        .collect()
}

pub(crate) async fn count_sqlite_log_raw(
    db: &sea_orm::DatabaseConnection,
    level_filter: Option<&str>,
    cat_filter: Option<&str>,
) -> i64 {
    let level_sql = match level_filter {
        Some("error") => " AND level = 'error'",
        Some("warn") => " AND level = 'warn'",
        Some("info") => " AND level = 'info'",
        Some("debug") => " AND level = 'debug'",
        _ => "",
    };
    let cat_sql = sqlite_category_filter_sql(cat_filter);

    let count_sql = format!(
        "SELECT COUNT(*) AS cnt FROM T3_APP_LOG WHERE 1=1{}{}",
        level_sql, cat_sql
    );

    db.query_one(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        count_sql,
    ))
    .await
    .ok()
    .flatten()
    .and_then(|r| r.try_get::<i64>("", "cnt").ok())
    .unwrap_or(0)
}

pub(crate) async fn query_sqlite_log_category_counts(
    db: &sea_orm::DatabaseConnection,
    level_filter: Option<&str>,
    cat_filter: Option<&str>,
) -> HashMap<String, i64> {
    let level_sql = match level_filter {
        Some("error") => " AND level = 'error'",
        Some("warn")  => " AND level = 'warn'",
        Some("info")  => " AND level = 'info'",
        Some("debug") => " AND level = 'debug'",
        _ => "",
    };
    let cat_sql = sqlite_category_filter_sql(cat_filter);

    let sql = format!(
        "SELECT category, COUNT(*) AS cnt FROM T3_APP_LOG WHERE 1=1{}{} GROUP BY category",
        level_sql, cat_sql
    );

    let rows = db
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            sql,
        ))
        .await
        .unwrap_or_default();

    let mut counts = HashMap::new();
    for row in rows {
        let category = row.try_get::<String>("", "category").unwrap_or_default();
        let count = row.try_get::<i64>("", "cnt").unwrap_or(0);
        if !category.is_empty() {
            let canonical = canonical_category(&category);
            *counts.entry(canonical).or_insert(0) += count;
        }
    }
    counts
}

pub(crate) async fn query_sqlite_log_level_counts(
    db: &sea_orm::DatabaseConnection,
    cat_filter: Option<&str>,
) -> HashMap<String, i64> {
    let cat_sql = sqlite_category_filter_sql(cat_filter);
    let sql = format!(
        "SELECT level, COUNT(*) AS cnt FROM T3_APP_LOG WHERE 1=1{} GROUP BY level",
        cat_sql
    );
    let rows = db
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            sql,
        ))
        .await
        .unwrap_or_default();
    let mut counts = HashMap::new();
    for row in rows {
        let level = row.try_get::<String>("", "level").unwrap_or_default().to_lowercase();
        let count = row.try_get::<i64>("", "cnt").unwrap_or(0);
        if !level.is_empty() {
            *counts.entry(level).or_insert(0) += count;
        }
    }
    counts
}

pub(crate) async fn query_sqlite_log_categories(db: &sea_orm::DatabaseConnection) -> Vec<String> {
    let sql = "SELECT DISTINCT category FROM T3_APP_LOG WHERE category IS NOT NULL AND category <> '' ORDER BY category ASC";
    let rows = db
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            sql.to_string(),
        ))
        .await
        .unwrap_or_default();

    rows.into_iter()
        .filter_map(|r| r.try_get::<String>("", "category").ok())
        .collect()
}

pub(crate) async fn get_event_log(
    State(state): State<T3AppState>,
    Query(q): Query<EventLogQuery>,
) -> Result<Json<serde_json::Value>> {
    let limit = q.limit.min(5000) as usize;
    let offset = (q.page as usize).saturating_mul(limit);
    // Fetch enough rows from each source to satisfy the requested page.
    let fetch_count = (offset + limit) as u32;

    let level_filter = q
        .level
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .and_then(|s| match s.as_str() {
            "error" | "err" => Some("error"),
            "warn" | "warning" => Some("warn"),
            "info" => Some("info"),
            "debug" => Some("debug"),
            _ => None,
        });
    let cat_filter   = q.category.as_deref().filter(|s| !s.is_empty());

    // ── When MSSQL pool is active: merge rows from both stores ────────────────
    // High-volume sync logs (TRENDLOG_BACKEND, SAMPLING, …) live in MSSQL.
    // System/config logs (DB_CONFIG, SERVER_EVENT, …) live in local SQLite.
    // The two sets are disjoint, so no deduplication is needed.
    if let Some(pool) = crate::server_db_writer::get_server_mssql_pool() {
        // Fetch from MSSQL
        let mssql_rows = crate::server_db::mssql_queries::query_app_log(
            pool,
            level_filter,
            cat_filter,
            fetch_count,
        )
        .await
        .unwrap_or_default();

        let mssql_total = crate::server_db::mssql_queries::count_app_log(
            pool,
            level_filter,
            cat_filter,
        )
        .await
        .unwrap_or(0);

        let mssql_categories = crate::server_db::mssql_queries::query_app_log_categories(pool)
            .await
            .unwrap_or_default();

        let mssql_category_counts = crate::server_db::mssql_queries::query_app_log_category_counts(
            pool,
            level_filter,
            cat_filter,
        )
        .await
        .unwrap_or_default();

        let mssql_level_counts = crate::server_db::mssql_queries::query_app_log_level_counts(
            pool,
            cat_filter,
        )
        .await
        .unwrap_or_default();

        // Fetch from local SQLite
        let (sqlite_rows, sqlite_total, sqlite_categories, sqlite_category_counts, sqlite_level_counts) = if let Some(db) = get_local_log_db_conn(&state).await {
            ensure_app_log_table(&db).await;
            (
                query_sqlite_log_raw(&db, level_filter, cat_filter, fetch_count).await,
                count_sqlite_log_raw(&db, level_filter, cat_filter).await,
                query_sqlite_log_categories(&db).await,
                query_sqlite_log_category_counts(&db, level_filter, cat_filter).await,
                query_sqlite_log_level_counts(&db, cat_filter).await,
            )
        } else {
            (Vec::new(), 0, Vec::new(), HashMap::new(), HashMap::new())
        };

        // Merge and sort descending by ts_unix
        let mut all_rows: Vec<(i64, serde_json::Value)> = mssql_rows
            .into_iter()
            .chain(sqlite_rows)
            .map(|v| (v["ts_unix"].as_i64().unwrap_or(0), v))
            .collect();
        all_rows.sort_unstable_by(|a, b| b.0.cmp(&a.0));

        let total = mssql_total + sqlite_total;

        let mut category_set: BTreeSet<String> = BTreeSet::new();
        category_set.extend(default_log_settings().into_iter().map(|c| c.category));
        category_set.extend(sqlite_categories.into_iter().map(|c| canonical_category(&c)));
        category_set.extend(mssql_categories.into_iter().map(|c| canonical_category(&c)));
        let categories: Vec<String> = category_set.into_iter().collect();

        let mut category_counts: HashMap<String, i64> = HashMap::new();
        for (cat, cnt) in sqlite_category_counts {
            *category_counts.entry(cat).or_insert(0) += cnt;
        }
        for (cat, cnt) in mssql_category_counts {
            let canonical = canonical_category(&cat);
            *category_counts.entry(canonical).or_insert(0) += cnt;
        }
        for cat in &categories {
            category_counts.entry(cat.clone()).or_insert(0);
        }

        let mut level_counts: HashMap<String, i64> = HashMap::new();
        for (lvl, cnt) in sqlite_level_counts {
            *level_counts.entry(lvl).or_insert(0) += cnt;
        }
        for (lvl, cnt) in mssql_level_counts {
            *level_counts.entry(lvl).or_insert(0) += cnt;
        }

        let entries: Vec<AppLogEntry> = all_rows
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(_, v)| json_to_log_entry(&v))
            .collect();

        return Ok(Json(serde_json::json!({
            "entries": entries,
            "total":   total,
            "categories": categories,
            "categoryCounts": category_counts,
            "levelCounts": level_counts,
            "page":    q.page,
            "limit":   limit,
        })));
    }

    // ── Local SQLite only (MSSQL not active) ─────────────────────────────────
    let db = match get_local_log_db_conn(&state).await {
        Some(d) => d,
        None => {
            return Ok(Json(serde_json::json!({ "entries": [], "total": 0 })));
        }
    };

    ensure_app_log_table(&db).await;

    let level_sql = match level_filter {
        Some("error") => " AND level = 'error'",
        Some("warn")  => " AND level = 'warn'",
        Some("info")  => " AND level = 'info'",
        Some("debug") => " AND level = 'debug'",
        _ => "",
    };
    let cat_sql = sqlite_category_filter_sql(cat_filter);

    let sql = format!(
        "SELECT id, ts_unix, ts_fmt, level, category, source, hostname, role, device_serial, message, details \
         FROM T3_APP_LOG WHERE 1=1{}{} \
         ORDER BY ts_unix DESC LIMIT {} OFFSET {}",
        level_sql, cat_sql, limit, offset
    );

    let rows = db
        .query_all(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            sql,
        ))
        .await
        .unwrap_or_default();

    let total = count_sqlite_log_raw(&db, level_filter, cat_filter).await;
    let level_counts = query_sqlite_log_level_counts(&db, cat_filter).await;
    let mut category_counts = query_sqlite_log_category_counts(&db, level_filter, cat_filter).await;
    let mut category_set: BTreeSet<String> = BTreeSet::new();
    category_set.extend(default_log_settings().into_iter().map(|c| c.category));
    category_set.extend(
        query_sqlite_log_categories(&db)
            .await
            .into_iter()
            .map(|c| canonical_category(&c)),
    );
    let categories: Vec<String> = category_set.into_iter().collect();
    for cat in &categories {
        category_counts.entry(cat.clone()).or_insert(0);
    }

    let entries: Vec<AppLogEntry> = rows
        .into_iter()
        .map(|r| AppLogEntry {
            id:           r.try_get("", "id").unwrap_or(0),
            ts_unix:      r.try_get("", "ts_unix").unwrap_or(0),
            ts:           r.try_get("", "ts_fmt").unwrap_or_default(),
            level:        EventLevel::from_str(&r.try_get::<String>("", "level").unwrap_or_default()),
            category:     r.try_get("", "category").unwrap_or_else(|_| "SERVER_EVENT".into()),
            sink:         Some("SQLITE".to_string()),
            source:       r.try_get::<Option<String>>("", "source").ok().flatten(),
            hostname:     r.try_get::<Option<String>>("", "hostname").ok().flatten(),
            role:         r.try_get::<Option<String>>("", "role").ok().flatten(),
            device_serial:r.try_get::<Option<String>>("", "device_serial").ok().flatten(),
            message:      r.try_get("", "message").unwrap_or_default(),
            details:      r.try_get::<Option<String>>("", "details").ok().flatten(),
        })
        .collect();

    Ok(Json(serde_json::json!({
        "entries": entries,
        "total": total,
        "categories": categories,
        "categoryCounts": category_counts,
        "levelCounts": level_counts,
        "page": q.page,
        "limit": limit,
    })))
}

// ============================================================================
// POST /api/sync/event-log
// ============================================================================

pub(crate) async fn post_event(
    State(state): State<T3AppState>,
    Json(body): Json<InsertEventRequest>,
) -> Result<Json<serde_json::Value>> {
    if let Some(db) = get_local_log_db_conn(&state).await {
        ensure_app_log_table(&db).await;
        let level = body.level.as_ref().map(|l| l.as_str()).unwrap_or("info");
        let category = body.category.as_deref().unwrap_or("POLL");
        crate::logging::service::emit_app_log(
            &db,
            level,
            category,
            body.source.as_deref(),
            body.device_serial.as_deref(),
            &body.message,
            body.details.as_deref(),
        )
        .await;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ============================================================================
// GET /api/sync/health/ping — quick roundtrip through the active pool
// ============================================================================

pub(crate) async fn ping_center_db() -> impl axum::response::IntoResponse {
    use axum::http::StatusCode;

    let pool = match crate::server_db_writer::get_server_mssql_pool() {
        Some(p) => p,
        None => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({
                    "ok": false,
                    "error": "MSSQL pool not active"
                })),
            );
        }
    };

    let t0 = std::time::Instant::now();
    let result = async {
        let mut conn = pool.get().await.map_err(|e| e.to_string())?;
        conn.simple_query("SELECT 1 AS alive")
            .await
            .map_err(|e| e.to_string())?
            .into_row()
            .await
            .map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    }
    .await;

    let latency_ms = t0.elapsed().as_millis() as u64;

    match result {
        Ok(_) => (
            StatusCode::OK,
            axum::Json(serde_json::json!({
                "ok": true,
                "latency_ms": latency_ms
            })),
        ),
        Err(e) => (
            StatusCode::OK,
            axum::Json(serde_json::json!({
                "ok": false,
                "error": e,
                "latency_ms": latency_ms
            })),
        ),
    }
}

// ============================================================================
// GET /api/logs/settings  |  PUT /api/logs/settings
// Read/write per-category log config from APPLICATION_CONFIG
// Keys: log.category.<CATEGORY>.enabled / detail_mode / min_level / sink_db / sink_file
// ============================================================================

