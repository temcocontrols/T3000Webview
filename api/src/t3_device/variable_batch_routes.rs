// Variable Batch Save API Routes
// Provides batch update endpoint for multiple variable points

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Router,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tracing::{error, info};

use crate::app_state::T3AppState;
use crate::entity::t3_device::variable_points;
use crate::t3_device::write_guard;
use sea_orm::*;
use sea_orm::sea_query::Expr;

/// Request payload for batch updating variables
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSaveVariablesRequest {
    pub variables: Vec<VariableUpdate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariableUpdate {
    pub variable_index: String,
    pub variable_id: Option<String>,
    pub panel: Option<String>,
    pub full_label: Option<String>,
    pub label: Option<String>,
    pub f_value: Option<String>,
    pub range_field: Option<String>,
    pub auto_manual: Option<String>,
    pub filter_field: Option<String>,
    pub digital_analog: Option<String>,
    pub status: Option<String>,
    pub units: Option<String>,
    pub calibration: Option<String>,
    pub sign: Option<String>,
    pub calibration_h: Option<i32>,
    pub calibration_l: Option<i32>,
    pub control: Option<String>,
    /// Clear the stored Label deliberately. Without this, an empty `label` keeps
    /// whatever is already stored instead of erasing it.
    #[serde(default)]
    pub clear_label: bool,
    /// Same for the Full Label (the human-readable description).
    #[serde(default)]
    pub clear_full_label: bool,
}

/// Response for batch save operation
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSaveResponse {
    pub success: bool,
    pub updated_count: i32,
    pub failed_count: i32,
    pub errors: Vec<String>,
}

/// Creates and returns the variable batch save routes
pub fn create_variable_batch_routes() -> Router<T3AppState> {
    Router::new()
        .route("/variables/:serial/batch_save", axum::routing::post(batch_save_variables))
}

/// Batch update multiple variables in a transaction
/// POST /api/t3_device/variables/:serial/batch_save
pub async fn batch_save_variables(
    State(state): State<T3AppState>,
    Path(serial): Path<i32>,
    Json(payload): Json<BatchSaveVariablesRequest>,
) -> Result<Json<BatchSaveResponse>, (StatusCode, String)> {
    info!("BATCH_SAVE: Updating {} variables for serial: {}", payload.variables.len(), serial);

    // Get database connection — fall back to fresh local SQLite when center DB (MSSQL)
    // is active and t3_device_conn is None.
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

    // Retry entire transaction up to 10 times with exponential backoff
    let max_retries = 10;
    let mut last_error = String::new();

    for attempt in 1..=max_retries {
        match execute_variable_batch_save(&db_connection, serial, &payload).await {
            Ok(response) => {
                if attempt > 1 {
                    info!("Batch save succeeded on attempt {}/{}", attempt, max_retries);
                }
                return Ok(Json(response));
            }
            Err(e) => {
                last_error = e.clone();

                // Check if it's a database lock error
                if e.contains("database is locked")
                    && attempt < max_retries {
                        // Exponential backoff: 100ms, 200ms, 400ms, 800ms, 1600ms, 3200ms, 6400ms, 12800ms, 25600ms
                        let delay_ms = 100 * (2_u64.pow(attempt - 1));
                        info!("Database locked (attempt {}/{}), retrying in {}ms", attempt, max_retries, delay_ms);
                        tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
                        continue;
                    }

                // Non-retryable error or max retries reached
                error!("Batch save failed on attempt {}/{}: {}", attempt, max_retries, e);
                if attempt < max_retries {
                    break;
                } else {
                    return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Failed after {} retries: {}", max_retries, last_error)));
                }
            }
        }
    }

    Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Transaction failed: {}", last_error)))
}

/// Execute the batch save operation within a transaction
async fn execute_variable_batch_save(
    db_connection: &DatabaseConnection,
    serial: i32,
    payload: &BatchSaveVariablesRequest,
) -> Result<BatchSaveResponse, String> {
    let mut updated_count = 0;
    let mut failed_count = 0;
    let mut errors = Vec::new();

    // Start transaction
    let txn = db_connection.begin().await
        .map_err(|e| format!("Transaction start error: {}", e))?;

    // A batch payload can be a *subset* of the points, and it can carry empty
    // text for rows that were only partly loaded. Both used to destroy data: the
    // delete below dropped every row of the serial and the insert then stored the
    // empty strings — "the MCP's copy looked fine but the web interface lost all
    // the other variables". Capture the stored text first and only replace the
    // rows this payload actually carries.
    let mut stored_text: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    let indices: Vec<String> = payload
        .variables
        .iter()
        .map(|update| update.variable_index.clone())
        .collect();
    if let Ok(rows) = variable_points::Entity::find()
        .filter(variable_points::Column::SerialNumber.eq(serial))
        .all(&txn)
        .await
    {
        for row in rows {
            if let Some(index) = row.variable_index.clone() {
                stored_text.insert(index, (row.label, row.full_label));
            }
        }
    }

    for index in &indices {
        variable_points::Entity::delete_many()
            .filter(variable_points::Column::SerialNumber.eq(serial))
            .filter(variable_points::Column::VariableIndex.eq(index))
            .exec(&txn)
            .await
            .map_err(|e| format!("Failed to clean existing variable data: {}", e))?;
    }

    // Insert all variable points fresh
    for variable_update in &payload.variables {
        let index = &variable_update.variable_index;

        // An empty label/description never overwrites a stored one unless the
        // caller asked for a clear; this is the same rule as the single-record
        // routes (see `write_guard`).
        let (stored_label, stored_full_label) = stored_text
            .get(index.as_str())
            .cloned()
            .unwrap_or((None, None));
        let label = write_guard::text_field_for_replace(
            variable_update.label.clone(),
            stored_label,
            variable_update.clear_label,
        );
        let full_label = write_guard::text_field_for_replace(
            variable_update.full_label.clone(),
            stored_full_label,
            variable_update.clear_full_label,
        );

        // Find existing variable record
        let existing_variable = variable_points::Entity::find()
            .filter(variable_points::Column::SerialNumber.eq(serial))
            .filter(variable_points::Column::VariableIndex.eq(index))
            .one(&txn)
            .await;

        match existing_variable {
            Ok(Some(_existing)) => {
                // UPDATE using update_many() with explicit filters
                // (Can't use ActiveModel.update() because PK doesn't include Variable_Index)
                let update_result = variable_points::Entity::update_many()
                    .filter(variable_points::Column::SerialNumber.eq(serial))
                    .filter(variable_points::Column::VariableIndex.eq(index))
                    .col_expr(variable_points::Column::VariableId, Expr::value(variable_update.variable_id.clone()))
                    .col_expr(variable_points::Column::Panel, Expr::value(variable_update.panel.clone()))
                    .col_expr(variable_points::Column::FullLabel, Expr::value(full_label.clone()))
                    .col_expr(variable_points::Column::Label, Expr::value(label.clone()))
                    .col_expr(variable_points::Column::FValue, Expr::value(variable_update.f_value.clone()))
                    .col_expr(variable_points::Column::RangeField, Expr::value(variable_update.range_field.clone()))
                    .col_expr(variable_points::Column::AutoManual, Expr::value(variable_update.auto_manual.clone()))
                    .col_expr(variable_points::Column::FilterField, Expr::value(variable_update.filter_field.clone()))
                    .col_expr(variable_points::Column::DigitalAnalog, Expr::value(variable_update.digital_analog.clone()))
                    .col_expr(variable_points::Column::Status, Expr::value(variable_update.status.clone()))
                    .col_expr(variable_points::Column::Units, Expr::value(variable_update.units.clone()))
                    .col_expr(variable_points::Column::Calibration, Expr::value(variable_update.calibration.clone()))
                    .col_expr(variable_points::Column::Sign, Expr::value(variable_update.sign.clone()))
                    .col_expr(variable_points::Column::CalibrationH, Expr::value(variable_update.calibration_h.map(|v| v.to_string())))
                    .col_expr(variable_points::Column::CalibrationL, Expr::value(variable_update.calibration_l.map(|v| v.to_string())))
                    .col_expr(variable_points::Column::CalibrationSign, Expr::value(variable_update.sign.clone()))
                    .col_expr(variable_points::Column::Control, Expr::value(variable_update.control.clone()))
                    .exec(&txn)
                    .await;

                match update_result {
                    Ok(res) => {
                        if res.rows_affected > 0 {
                            updated_count += 1;
                        } else {
                            failed_count += 1;
                            errors.push(format!("Variable {}: No rows updated", index));
                        }
                    }
                    Err(e) => {
                        let error_msg = format!("{}", e);
                        // If database is locked, abort immediately to trigger retry
                        if error_msg.contains("database is locked") || error_msg.contains("code: 5") {
                            error!("Database locked during variable {} update, aborting transaction", index);
                            return Err(error_msg);
                        }
                        failed_count += 1;
                        errors.push(format!("Variable {}: {}", index, error_msg));
                        error!("Failed to update variable {}: {:?}", index, e);
                    }
                }
            }
            Ok(None) => {
                // INSERT new record
                let new_variable = variable_points::ActiveModel {
                    serial_number: Set(serial),
                    variable_index: Set(Some(index.clone())),
                    variable_id: Set(variable_update.variable_id.clone()),
                    panel: Set(variable_update.panel.clone()),
                    full_label: Set(full_label),
                    label: Set(label),
                    f_value: Set(variable_update.f_value.clone()),
                    range_field: Set(variable_update.range_field.clone()),
                    auto_manual: Set(variable_update.auto_manual.clone()),
                    filter_field: Set(variable_update.filter_field.clone()),
                    digital_analog: Set(variable_update.digital_analog.clone()),
                    status: Set(variable_update.status.clone()),
                    units: Set(variable_update.units.clone()),
                    calibration: Set(variable_update.calibration.clone()),
                    sign: Set(variable_update.sign.clone()),
                    calibration_h: Set(variable_update.calibration_h.map(|v| v.to_string())),
                    calibration_l: Set(variable_update.calibration_l.map(|v| v.to_string())),
                    calibration_sign: Set(variable_update.sign.clone()),
                    control: Set(variable_update.control.clone()),
                    ..Default::default()
                };

                match new_variable.insert(&txn).await {
                    Ok(_) => {
                        updated_count += 1;
                    }
                    Err(e) => {
                        let error_msg = format!("{}", e);
                        // If database is locked, abort immediately to trigger retry
                        if error_msg.contains("database is locked") || error_msg.contains("code: 5") {
                            error!("Database locked during variable {} insert, aborting transaction", index);
                            return Err(error_msg);
                        }
                        failed_count += 1;
                        errors.push(format!("Variable {}: {}", index, error_msg));
                        error!("Failed to insert variable {}: {:?}", index, e);
                    }
                }
            }
            Err(e) => {
                let error_msg = format!("{}", e);
                // If database is locked, abort immediately to trigger retry
                if error_msg.contains("database is locked") || error_msg.contains("code: 5") {
                    error!("Database locked during variable {} find, aborting transaction", index);
                    return Err(error_msg);
                }
                failed_count += 1;
                errors.push(format!("Variable {}: Database error", index));
                error!("Database error for variable {}: {:?}", index, e);
            }
        }
    }

    // Commit transaction
    txn.commit().await
        .map_err(|e| format!("{}", e))?;

    info!("Batch save complete: {} updated, {} failed", updated_count, failed_count);

    Ok(BatchSaveResponse {
        success: failed_count == 0,
        updated_count,
        failed_count,
        errors,
    })
}
