use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use sea_orm::{Statement, ConnectionTrait};
use serde::Serialize;

use crate::app_state::T3AppState;
use super::super::*;

/// Device capacity information for Project Point View
#[derive(Serialize)]
pub struct DeviceCapacity {
    pub serial_number: String,
    pub device_name: String,
    pub inputs: CapacityInfo,
    pub outputs: CapacityInfo,
    pub variables: CapacityInfo,
    pub programs: CapacityInfo,
    pub schedules: CapacityInfo,
    pub holidays: CapacityInfo,
    pub pid_controllers: CapacityInfo,
    pub graphics: CapacityInfo,
    pub trendlogs: CapacityInfo,
}

#[derive(Serialize)]
pub struct CapacityInfo {
    pub used: i32,
    pub total: i32,
    pub percentage: f32,
}

/// Get device capacity and usage information
pub(crate) async fn get_device_capacity(
    State(state): State<T3AppState>,
    Path(serial_number): Path<String>,
) -> Result<Json<DeviceCapacity>, StatusCode> {
    // MSSQL branch
    if let Some(pool) = &state.mssql_pool {
        use crate::server_db::mssql_generic_crud;

        let serial_num: i32 = serial_number.parse().map_err(|_| StatusCode::BAD_REQUEST)?;

        // Get device info
        let devices = mssql_generic_crud::select_all(pool, "DEVICES", 1, 10000).await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let device = devices.iter()
            .find(|d| d.get("Serial_ID").and_then(|v| v.as_str()) == Some(&serial_number)
                    || d.get("SerialNumber").and_then(|v| v.as_i64()).map(|v| v.to_string()).as_deref() == Some(&serial_number))
            .ok_or(StatusCode::NOT_FOUND)?;

        let device_name = device.get("Product_name").or(device.get("Product_Name"))
            .and_then(|v| v.as_str()).unwrap_or("Unknown").to_string();
        let product_class_id = device.get("Product_class_ID").or(device.get("Product_Class_ID"))
            .and_then(|v| v.as_i64()).unwrap_or(0) as i32;

        let (input_total, output_total, var_total) = match product_class_id {
            74 | 88 => (64, 64, 128),
            35 => (32, 32, 64),
            _ => (64, 64, 128),
        };

        let input_count = mssql_generic_crud::count_by_device(pool, "INPUTS", serial_num).await.unwrap_or(0) as i32;
        let output_count = mssql_generic_crud::count_by_device(pool, "OUTPUTS", serial_num).await.unwrap_or(0) as i32;
        let var_count = mssql_generic_crud::count_by_device(pool, "VARIABLES", serial_num).await.unwrap_or(0) as i32;
        let program_count = mssql_generic_crud::count_by_device(pool, "PROGRAMS", serial_num).await.unwrap_or(0) as i32;
        let schedule_count = mssql_generic_crud::count_by_device(pool, "SCHEDULES", serial_num).await.unwrap_or(0) as i32;
        let holiday_count = mssql_generic_crud::count_by_device(pool, "HOLIDAYS", serial_num).await.unwrap_or(0) as i32;
        let pid_count = mssql_generic_crud::count_by_device(pool, "PID_TABLE", serial_num).await.unwrap_or(0) as i32;
        let graphic_count = mssql_generic_crud::count_by_device(pool, "GRAPHICS", serial_num).await.unwrap_or(0) as i32;
        let trendlog_count = mssql_generic_crud::count_by_device(pool, "TRENDLOGS", serial_num).await.unwrap_or(0) as i32;

        let calc_percentage = |used: i32, total: i32| -> f32 {
            if total == 0 { 0.0 } else { (used as f32 / total as f32) * 100.0 }
        };

        return Ok(Json(DeviceCapacity {
            serial_number: serial_number.clone(),
            device_name,
            inputs: CapacityInfo { used: input_count, total: input_total, percentage: calc_percentage(input_count, input_total) },
            outputs: CapacityInfo { used: output_count, total: output_total, percentage: calc_percentage(output_count, output_total) },
            variables: CapacityInfo { used: var_count, total: var_total, percentage: calc_percentage(var_count, var_total) },
            programs: CapacityInfo { used: program_count, total: 16, percentage: calc_percentage(program_count, 16) },
            schedules: CapacityInfo { used: schedule_count, total: 8, percentage: calc_percentage(schedule_count, 8) },
            holidays: CapacityInfo { used: holiday_count, total: 4, percentage: calc_percentage(holiday_count, 4) },
            pid_controllers: CapacityInfo { used: pid_count, total: 16, percentage: calc_percentage(pid_count, 16) },
            graphics: CapacityInfo { used: graphic_count, total: 16, percentage: calc_percentage(graphic_count, 16) },
            trendlogs: CapacityInfo { used: trendlog_count, total: 12, percentage: calc_percentage(trendlog_count, 12) },
        }));
    }

    let db = get_t3_device_conn!(state);
    let backend = db.get_database_backend();

    // Get device information
    let device_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT Product_name, Product_class_ID FROM DEVICES WHERE Serial_ID = {}", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );

    let device_result = db.query_one(device_query).await
        .map_err(|_| StatusCode::NOT_FOUND)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let device_name: String = device_result.try_get("", "Product_name")
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let product_class_id: i32 = device_result.try_get("", "Product_class_ID")
        .unwrap_or(0);

    // Get capacity totals based on product type
    let (input_total, output_total, var_total) = match product_class_id {
        74 | 88 => (64, 64, 128),  // T3-TB, T3-LB
        35 => (32, 32, 64),         // T3-8O
        _ => (64, 64, 128),         // Default
    };

    // Count used inputs
    let input_count_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM INPUTS WHERE Panel_Number = {} AND Label != ''", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );
    let input_count = db.query_one(input_count_query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0);

    // Count used outputs
    let output_count_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM OUTPUTS WHERE Panel_Number = {} AND Label != ''", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );
    let output_count = db.query_one(output_count_query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0);

    // Count used variables
    let var_count_query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM VARIABLES WHERE Panel_Number = {} AND Label != ''", bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial_number.clone())],
    );
    let var_count = db.query_one(var_count_query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0);

    // Count used programs, schedules, holidays, etc.
    let program_count = count_records(&db, "PROGRAMS", &serial_number).await;
    let schedule_count = count_records(&db, "SCHEDULES", &serial_number).await;
    let holiday_count = count_records(&db, "HOLIDAYS", &serial_number).await;
    let pid_count = count_records_with_desc(&db, "PID_TABLE", &serial_number).await;
    let graphic_count = count_records(&db, "GRAPHICS", &serial_number).await;
    let trendlog_count = count_records(&db, "TRENDLOGS", &serial_number).await;

    // Calculate percentages
    let calc_percentage = |used: i32, total: i32| -> f32 {
        if total == 0 { 0.0 } else { (used as f32 / total as f32) * 100.0 }
    };

    Ok(Json(DeviceCapacity {
        serial_number: serial_number.clone(),
        device_name,
        inputs: CapacityInfo {
            used: input_count,
            total: input_total,
            percentage: calc_percentage(input_count, input_total),
        },
        outputs: CapacityInfo {
            used: output_count,
            total: output_total,
            percentage: calc_percentage(output_count, output_total),
        },
        variables: CapacityInfo {
            used: var_count,
            total: var_total,
            percentage: calc_percentage(var_count, var_total),
        },
        programs: CapacityInfo {
            used: program_count,
            total: 16,
            percentage: calc_percentage(program_count, 16),
        },
        schedules: CapacityInfo {
            used: schedule_count,
            total: 8,
            percentage: calc_percentage(schedule_count, 8),
        },
        holidays: CapacityInfo {
            used: holiday_count,
            total: 4,
            percentage: calc_percentage(holiday_count, 4),
        },
        pid_controllers: CapacityInfo {
            used: pid_count,
            total: 16,
            percentage: calc_percentage(pid_count, 16),
        },
        graphics: CapacityInfo {
            used: graphic_count,
            total: 16,
            percentage: calc_percentage(graphic_count, 16),
        },
        trendlogs: CapacityInfo {
            used: trendlog_count,
            total: 12,
            percentage: calc_percentage(trendlog_count, 12),
        },
    }))
}

// Helper function to count records with Label field
pub(crate) async fn count_records(db: &sea_orm::DatabaseConnection, table: &str, serial: &str) -> i32 {
    let backend = db.get_database_backend();
    let query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM {} WHERE SerialNumber = {} AND Label != ''", table, bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial.to_string())],
    );
    db.query_one(query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0)
}

// Helper function for PID_TABLE which uses Description field
pub(crate) async fn count_records_with_desc(db: &sea_orm::DatabaseConnection, table: &str, serial: &str) -> i32 {
    let backend = db.get_database_backend();
    let query = Statement::from_sql_and_values(
        backend,
        format!("SELECT COUNT(*) as count FROM {} WHERE SerialNumber = {} AND Description != ''", table, bind_placeholder(backend, 1)),
        [sea_orm::Value::from(serial.to_string())],
    );
    db.query_one(query).await
        .ok()
        .and_then(|r| r)
        .and_then(|r| r.try_get::<i32>("", "count").ok())
        .unwrap_or(0)
}

