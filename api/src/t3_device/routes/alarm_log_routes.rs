// Alarm Log API Routes
// Batch save and refresh persistence for the panel's 16-record alarm log
// (C++ Alarm_point / Str_alarm_DB), stored in the ALARM_LOG table.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{error, info, warn};

use crate::app_state::T3AppState;
use crate::entity::t3_device::alarm_log;
use sea_orm::sea_query::Expr;
use sea_orm::*;

/// Number of records in the panel alarm log (C++ BAC_ALARMLOG_COUNT).
pub const ALARM_LOG_COUNT: i32 = 16;

/// Request payload for batch saving alarm log rows.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSaveAlarmLogRequest {
    pub alarms: Vec<Value>,
}

/// Response for batch save operations.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSaveAlarmLogResponse {
    pub success: bool,
    pub updated_count: i32,
    pub failed_count: i32,
    pub errors: Vec<String>,
}

/// Creates and returns the alarm log batch save routes.
pub fn create_alarm_log_routes() -> Router<T3AppState> {
    Router::new()
        .route("/alarms/:serial/batch_save", axum::routing::post(batch_save_alarm_log))
}

fn value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "1".to_string() } else { "0".to_string() }),
        other => Some(other.to_string()),
    }
}

fn field_string(item: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| item.get(*key).and_then(value_to_string))
}

/// Normalise a device flag (0/1) that may arrive as a number or as the
/// desktop's display text ("ACK", "Done", "YES", "NO", "").
fn normalize_flag(value: Option<String>) -> Option<String> {
    let raw = value?;
    let lower = raw.trim().to_ascii_lowercase();
    Some(match lower.as_str() {
        "" | "0" | "no" | "false" | "unack" => "0".to_string(),
        "1" | "yes" | "true" | "ack" | "done" => "1".to_string(),
        _ => raw,
    })
}

fn extract_index(item: &Value) -> Option<i32> {
    for key in ["alarmIndex", "alarm_index", "index", "alarmId"] {
        if let Some(value) = item.get(key) {
            let parsed = value
                .as_i64()
                .or_else(|| value.as_str().and_then(|s| s.trim().parse::<i64>().ok()));
            if let Some(index) = parsed {
                if (0..ALARM_LOG_COUNT as i64).contains(&index) {
                    return Some(index as i32);
                }
            }
        }
    }
    None
}

async fn upsert_alarm_log_row<C: ConnectionTrait>(
    db: &C,
    serial: i32,
    index: i32,
    item: &Value,
) -> Result<(), String> {
    let index_text = index.to_string();

    let existing = alarm_log::Entity::find()
        .filter(alarm_log::Column::SerialNumber.eq(serial))
        .filter(alarm_log::Column::AlarmIndex.eq(index_text.clone()))
        .one(db)
        .await
        .map_err(|e| format!("Database query error: {}", e))?;

    let alarm = field_string(item, &["alarm"]);
    let panel = field_string(item, &["panel"]);
    let message = field_string(item, &["message"]);
    let alarm_time = field_string(item, &["alarmTime", "alarm_time", "time"]);
    let acknowledged = normalize_flag(field_string(item, &["acknowledged"]));
    let restored = normalize_flag(field_string(item, &["restored"]));
    let ddelete = normalize_flag(field_string(item, &["ddelete"]));

    if existing.is_some() {
        let mut update = alarm_log::Entity::update_many()
            .filter(alarm_log::Column::SerialNumber.eq(serial))
            .filter(alarm_log::Column::AlarmIndex.eq(index_text));

        if let Some(value) = alarm {
            update = update.col_expr(alarm_log::Column::Alarm, Expr::value(value));
        }
        if let Some(value) = panel {
            update = update.col_expr(alarm_log::Column::Panel, Expr::value(value));
        }
        if let Some(value) = message {
            update = update.col_expr(alarm_log::Column::Message, Expr::value(value));
        }
        if let Some(value) = alarm_time {
            update = update.col_expr(alarm_log::Column::AlarmTime, Expr::value(value));
        }
        if let Some(value) = acknowledged {
            update = update.col_expr(alarm_log::Column::Acknowledged, Expr::value(value));
        }
        if let Some(value) = restored {
            update = update.col_expr(alarm_log::Column::Restored, Expr::value(value));
        }
        if let Some(value) = ddelete {
            update = update.col_expr(alarm_log::Column::Ddelete, Expr::value(value));
        }

        update
            .exec(db)
            .await
            .map_err(|e| format!("Failed to update alarm log row: {}", e))?;
    } else {
        let model = alarm_log::ActiveModel {
            serial_number: Set(serial),
            alarm_index: Set(Some(index_text)),
            alarm: Set(alarm),
            panel: Set(panel),
            message: Set(message),
            alarm_time: Set(alarm_time),
            acknowledged: Set(acknowledged),
            restored: Set(restored),
            ddelete: Set(ddelete),
        };

        alarm_log::Entity::insert(model)
            .exec(db)
            .await
            .map_err(|e| format!("Failed to insert alarm log row: {}", e))?;
    }

    Ok(())
}

/// Upsert the alarm log rows returned by Action 17 (GET_WEBVIEW_LIST) into ALARM_LOG.
pub async fn save_alarm_log_items(
    db: &DatabaseConnection,
    serial: i32,
    items: &[Value],
) -> Result<i32, String> {
    let txn = db
        .begin()
        .await
        .map_err(|e| format!("Transaction start error: {}", e))?;

    let mut saved_count = 0;
    for item in items {
        let Some(index) = extract_index(item) else {
            warn!("Skipping alarm log item without a valid index: {:?}", item);
            continue;
        };
        upsert_alarm_log_row(&txn, serial, index, item).await?;
        saved_count += 1;
    }

    txn.commit()
        .await
        .map_err(|e| format!("Transaction commit error: {}", e))?;

    Ok(saved_count)
}

async fn execute_batch_save(
    db: &DatabaseConnection,
    serial: i32,
    items: &[Value],
) -> Result<BatchSaveAlarmLogResponse, String> {
    let mut updated_count = 0;
    let mut failed_count = 0;
    let mut errors = Vec::new();

    let txn = db
        .begin()
        .await
        .map_err(|e| format!("Transaction start error: {}", e))?;

    for item in items {
        let index = match extract_index(item) {
            Some(index) => index,
            None => {
                failed_count += 1;
                errors.push("Alarm log item has no valid index (0-15)".to_string());
                continue;
            }
        };

        match upsert_alarm_log_row(&txn, serial, index, item).await {
            Ok(_) => updated_count += 1,
            Err(e) => {
                if e.contains("database is locked") || e.contains("code: 5") {
                    return Err(e);
                }
                failed_count += 1;
                errors.push(format!("Alarm {}: {}", index + 1, e));
            }
        }
    }

    txn.commit()
        .await
        .map_err(|e| format!("Transaction commit error: {}", e))?;

    Ok(BatchSaveAlarmLogResponse {
        success: true,
        updated_count,
        failed_count,
        errors,
    })
}

/// Batch save alarm log rows to the database.
/// POST /api/t3_device/alarms/:serial/batch_save
pub async fn batch_save_alarm_log(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<BatchSaveAlarmLogRequest>,
) -> Result<Json<BatchSaveAlarmLogResponse>, (StatusCode, String)> {
    info!("BATCH_SAVE: Updating {} alarm log row(s) for serial: {}", payload.alarms.len(), serial);

    let db_connection = if let Some(conn) = &state.t3_device_conn {
        conn.lock().await.clone()
    } else {
        match crate::db_connection::establish_t3_device_connection().await {
            Ok(conn) => conn,
            Err(e) => {
                error!("T3000 local device database unavailable: {}", e);
                return Err((StatusCode::SERVICE_UNAVAILABLE, "T3000 device database unavailable".to_string()));
            }
        }
    };

    let max_retries = 10;
    let mut last_error = String::new();

    for attempt in 1..=max_retries {
        match execute_batch_save(&db_connection, serial, &payload.alarms).await {
            Ok(response) => {
                if attempt > 1 {
                    info!("Alarm log batch save succeeded on attempt {}/{}", attempt, max_retries);
                }
                return Ok(Json(response));
            }
            Err(e) => {
                last_error = e.clone();
                if e.contains("database is locked") && attempt < max_retries {
                    let delay_ms = 100 * (2_u64.pow(attempt - 1));
                    info!("Database locked (attempt {}/{}), retrying in {}ms", attempt, max_retries, delay_ms);
                    tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
                    continue;
                }
                if attempt < max_retries {
                    break;
                }
                return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Failed after {} retries: {}", max_retries, last_error)));
            }
        }
    }

    Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Transaction failed: {}", last_error)))
}
