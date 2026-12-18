//! Time-series loader — TRENDLOG_DATA_DETAIL → aligned `Vec<Sample>`.
//!
//! Pivots the long trendlog rows into a "wide" set of samples keyed by role,
//! exactly the shape the evaluator consumes.

use chrono::{Duration, Utc};
use sea_orm::ConnectionTrait;
use std::collections::{BTreeMap, HashMap};

use super::roles::RolePoint;

/// One timestamp with the values of every role that was present.
#[derive(Debug, Clone)]
pub struct Sample {
    /// LoggingTime_Fmt from the trendlog (e.g. "2025-10-28 13:35:49").
    pub ts: String,
    /// role → numeric value at this timestamp.
    pub values: HashMap<String, f64>,
}

/// Longest history window one analysis may cover (31 days).
pub const MAX_RANGE_HOURS: u64 = 24 * 31;

/// Most recent trend samples read per mapped point (two days of one-minute
/// samples). Keeps one request's working set independent of how much history
/// the device has stored; the host is a 32-bit process where large
/// allocations can fail.
pub const MAX_SAMPLES_PER_POINT: usize = 2_880;

/// Clamp a caller-supplied window to `MAX_RANGE_HOURS`.
pub fn effective_range_hours(range_hours: u64) -> u64 {
    range_hours.min(MAX_RANGE_HOURS)
}

/// Aligned samples plus whether any point hit `MAX_SAMPLES_PER_POINT`.
#[derive(Debug, Clone)]
pub struct Series {
    pub samples: Vec<Sample>,
    pub truncated: bool,
}

/// Load the most recent history for the mapped points of a device over
/// `range_hours`, bounded by `MAX_RANGE_HOURS` and `MAX_SAMPLES_PER_POINT`.
pub async fn load_series(
    db: &sea_orm::DatabaseConnection,
    serial: i32,
    role_map: &HashMap<String, RolePoint>,
    range_hours: u64,
) -> Result<Series, String> {
    let range_hours = effective_range_hours(range_hours);
    let start = (Utc::now() - Duration::hours(range_hours as i64))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();

    // time → role → value
    let mut by_time: BTreeMap<String, HashMap<String, f64>> = BTreeMap::new();
    let mut truncated = false;

    for (role, point) in role_map {
        // Locate the TRENDLOG_DATA parent row for this point.
        let parent_rows = db
            .query_all(sea_orm::Statement::from_sql_and_values(
                sea_orm::DatabaseBackend::Sqlite,
                "SELECT id FROM TRENDLOG_DATA WHERE SerialNumber = ? AND PointType = ? AND PointIndex = ? LIMIT 1",
                vec![serial.into(), point.point_type.clone().into(), point.point_index.into()],
            ))
            .await
            .map_err(|e| format!("Trendlog parent query failed: {}", e))?;
        let Some(parent_row) = parent_rows.first() else { continue };
        let parent_id: i64 = parent_row
            .try_get("", "id")
            .map_err(|e| format!("Trendlog parent id error: {}", e))?;

        // Pull the newest samples for this point (one extra row to detect
        // truncation), then restore chronological order. The (ParentId,
        // LoggingTime_Fmt DESC) index lets SQLite stop after LIMIT rows.
        let detail_rows = db
            .query_all(sea_orm::Statement::from_sql_and_values(
                sea_orm::DatabaseBackend::Sqlite,
                "SELECT Value, LoggingTime_Fmt FROM (\
                    SELECT Value, LoggingTime_Fmt FROM TRENDLOG_DATA_DETAIL \
                    WHERE ParentId = ? AND LoggingTime_Fmt >= ? \
                    ORDER BY LoggingTime_Fmt DESC LIMIT ?\
                ) ORDER BY LoggingTime_Fmt",
                vec![
                    parent_id.into(),
                    start.clone().into(),
                    (MAX_SAMPLES_PER_POINT as i64 + 1).into(),
                ],
            ))
            .await
            .map_err(|e| format!("Trendlog detail query failed: {}", e))?;

        let skip = detail_rows.len().saturating_sub(MAX_SAMPLES_PER_POINT);
        if skip > 0 {
            truncated = true;
        }

        for r in detail_rows.iter().skip(skip) {
            let v: String = r.try_get("", "Value").unwrap_or_default();
            let t: String = r.try_get("", "LoggingTime_Fmt").unwrap_or_default();
            if let Ok(num) = v.trim().parse::<f64>() {
                by_time.entry(t).or_default().insert(role.clone(), num);
            }
        }
    }

    Ok(Series {
        samples: by_time
            .into_iter()
            .map(|(ts, values)| Sample { ts, values })
            .collect(),
        truncated,
    })
}
