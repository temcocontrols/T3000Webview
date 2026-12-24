use super::*;

impl T3000MainService {
    /// Insert trend log data (always INSERT, never UPDATE for historical data)
    #[allow(dead_code)]
    pub(crate) async fn insert_trend_log_static(
        txn: &DatabaseTransaction,
        serial_number: i32,
        panel_id: i32,
        point: &PointData,
        point_type: &str,
        logging_time: &str,
        _sync_metadata_id: i32,
    ) -> Result<usize, AppError> {
        let units = Self::derive_units_from_range(point.range);

        // Generate point_id from JSON or fallback
        let point_id = point
            .id
            .clone()
            .unwrap_or_else(|| format!("{}{}", point_type, point.index));

        // Create parent key
        let parent_key = ParentKey {
            serial_number,
            panel_id,
            point_id: point_id.clone(),
            point_index: point.index as i32,
            point_type: point_type.to_string(),
        };

        // Get or create parent record using cache
        let parent_id = get_trendlog_cache()
            .get_or_create_parent(
                txn,
                parent_key,
                point.digital_analog.map(|da| da.to_string()),
                Some(point.range.to_string()),
                Some(units),
            )
            .await?;

        // Insert detail record with time-series data
        let detail_model = trendlog_data_detail::ActiveModel {
            parent_id: Set(parent_id),
            value: Set(point.value.to_string()),
            logging_time_fmt: Set(Self::format_unix_timestamp_to_local(logging_time)),
        };

        trendlog_data_detail::Entity::insert(detail_model)
            .exec(txn)
            .await
            .map_err(|e| {
                AppError::DatabaseError(format!("Failed to insert trend log detail: {}", e))
            })?;

        Ok(1)
    }

    /// Replicate basic data (DEVICES, INPUTS, OUTPUTS, VARIABLES) from local SQLite
    /// to the server DB after a sync cycle. Called only when role=server and server enabled.
    /// Returns (devices, inputs, outputs, variables) counts replicated.
    pub(crate) async fn replicate_basic_data_to_server(
        local_db: &DatabaseConnection,
        serial_numbers: &[i32],
    ) -> Result<(u64, u64, u64, u64), AppError> {
        let server_conn_arc = crate::server_db_writer::get_server_conn()
            .ok_or_else(|| AppError::DatabaseError("Server DB connection not available".into()))?;
        let server = server_conn_arc.lock().await;

        let mut dev_count: u64 = 0;
        let mut inp_count: u64 = 0;
        let mut out_count: u64 = 0;
        let mut var_count: u64 = 0;

        for &sn in serial_numbers {
            // Replicate DEVICES
            if let Ok(Some(device)) = devices::Entity::find()
                .filter(devices::Column::SerialNumber.eq(sn))
                .one(local_db)
                .await
            {
                // Clone fields needed for potential update fallback
                let status_clone = device.status.clone();
                let address_clone = device.address.clone();
                let building_clone = device.building_name.clone();

                let model = devices::ActiveModel {
                    serial_number: Set(device.serial_number),
                    panel_id: Set(device.panel_id),
                    building_name: Set(device.building_name),
                    product_name: Set(device.product_name),
                    address: Set(device.address),
                    status: Set(device.status),
                    description: Set(device.description),
                    ip_address: Set(device.ip_address),
                    port: Set(device.port),
                    bacnet_mstp_mac_id: Set(device.bacnet_mstp_mac_id),
                    modbus_address: Set(device.modbus_address),
                    pc_ip_address: Set(device.pc_ip_address),
                    modbus_port: Set(device.modbus_port),
                    bacnet_ip_port: Set(device.bacnet_ip_port),
                    show_label_name: Set(device.show_label_name),
                    connection_type: Set(device.connection_type),
                    ..Default::default()
                };
                if devices::Entity::insert(model).exec(&*server).await.is_ok() {
                    dev_count += 1;
                } else {
                    // Insert failed (likely duplicate) → try update key fields
                    let _ = devices::Entity::update_many()
                        .filter(devices::Column::SerialNumber.eq(sn))
                        .col_expr(devices::Column::Status, Expr::value(status_clone.unwrap_or_default()))
                        .col_expr(devices::Column::Address, Expr::value(address_clone.unwrap_or_default()))
                        .col_expr(devices::Column::BuildingName, Expr::value(building_clone.unwrap_or_default()))
                        .exec(&*server)
                        .await;
                    dev_count += 1;
                }
            }

            // Replicate INPUTS
            if let Ok(inputs) = input_points::Entity::find()
                .filter(input_points::Column::SerialNumber.eq(sn))
                .all(local_db)
                .await
            {
                for ip in &inputs {
                    // Try insert, ignore conflicts (server may already have this point)
                    let model = input_points::ActiveModel {
                        serial_number: Set(ip.serial_number),
                        input_id: Set(ip.input_id.clone()),
                        input_index: Set(ip.input_index.clone()),
                        panel: Set(ip.panel.clone()),
                        full_label: Set(ip.full_label.clone()),
                        auto_manual: Set(ip.auto_manual.clone()),
                        f_value: Set(ip.f_value.clone()),
                        units: Set(ip.units.clone()),
                        range_field: Set(ip.range_field.clone()),
                        calibration: Set(ip.calibration.clone()),
                        sign: Set(ip.sign.clone()),
                        status: Set(ip.status.clone()),
                        filter_field: Set(ip.filter_field.clone()),
                        digital_analog: Set(ip.digital_analog.clone()),
                        label: Set(ip.label.clone()),
                        type_field: Set(ip.type_field.clone()),
                        calibration_h: Set(ip.calibration_h.clone()),
                        calibration_l: Set(ip.calibration_l.clone()),
                        calibration_sign: Set(ip.calibration_sign.clone()),
                        control: Set(ip.control.clone()),
                        ..Default::default()
                    };
                    if input_points::Entity::insert(model).exec(&*server).await.is_ok() {
                        inp_count += 1;
                    } else {
                        // Update existing point in server
                        let _ = input_points::Entity::update_many()
                            .filter(input_points::Column::SerialNumber.eq(sn))
                            .filter(input_points::Column::InputIndex.eq(ip.input_index.clone()))
                            .col_expr(input_points::Column::FValue, Expr::value(ip.f_value.clone().unwrap_or_default()))
                            .col_expr(input_points::Column::Status, Expr::value(ip.status.clone().unwrap_or_default()))
                            .col_expr(input_points::Column::FullLabel, Expr::value(ip.full_label.clone().unwrap_or_default()))
                            .col_expr(input_points::Column::Units, Expr::value(ip.units.clone().unwrap_or_default()))
                            .exec(&*server)
                            .await;
                        inp_count += 1;
                    }
                }
            }

            // Replicate OUTPUTS
            if let Ok(outputs) = output_points::Entity::find()
                .filter(output_points::Column::SerialNumber.eq(sn))
                .all(local_db)
                .await
            {
                for op in &outputs {
                    let model = output_points::ActiveModel {
                        serial_number: Set(op.serial_number),
                        output_id: Set(op.output_id.clone()),
                        output_index: Set(op.output_index.clone()),
                        panel: Set(op.panel.clone()),
                        full_label: Set(op.full_label.clone()),
                        auto_manual: Set(op.auto_manual.clone()),
                        f_value: Set(op.f_value.clone()),
                        units: Set(op.units.clone()),
                        range_field: Set(op.range_field.clone()),
                        status: Set(op.status.clone()),
                        digital_analog: Set(op.digital_analog.clone()),
                        label: Set(op.label.clone()),
                        type_field: Set(op.type_field.clone()),
                        ..Default::default()
                    };
                    if output_points::Entity::insert(model).exec(&*server).await.is_ok() {
                        out_count += 1;
                    } else {
                        let _ = output_points::Entity::update_many()
                            .filter(output_points::Column::SerialNumber.eq(sn))
                            .filter(output_points::Column::OutputIndex.eq(op.output_index.clone()))
                            .col_expr(output_points::Column::FValue, Expr::value(op.f_value.clone().unwrap_or_default()))
                            .col_expr(output_points::Column::Status, Expr::value(op.status.clone().unwrap_or_default()))
                            .col_expr(output_points::Column::FullLabel, Expr::value(op.full_label.clone().unwrap_or_default()))
                            .col_expr(output_points::Column::Units, Expr::value(op.units.clone().unwrap_or_default()))
                            .exec(&*server)
                            .await;
                        out_count += 1;
                    }
                }
            }

            // Replicate VARIABLES
            if let Ok(vars) = variable_points::Entity::find()
                .filter(variable_points::Column::SerialNumber.eq(sn))
                .all(local_db)
                .await
            {
                for vp in &vars {
                    let model = variable_points::ActiveModel {
                        serial_number: Set(vp.serial_number),
                        variable_id: Set(vp.variable_id.clone()),
                        variable_index: Set(vp.variable_index.clone()),
                        panel: Set(vp.panel.clone()),
                        full_label: Set(vp.full_label.clone()),
                        auto_manual: Set(vp.auto_manual.clone()),
                        f_value: Set(vp.f_value.clone()),
                        units: Set(vp.units.clone()),
                        status: Set(vp.status.clone()),
                        digital_analog: Set(vp.digital_analog.clone()),
                        label: Set(vp.label.clone()),
                        ..Default::default()
                    };
                    if variable_points::Entity::insert(model).exec(&*server).await.is_ok() {
                        var_count += 1;
                    } else {
                        let _ = variable_points::Entity::update_many()
                            .filter(variable_points::Column::SerialNumber.eq(sn))
                            .filter(variable_points::Column::VariableIndex.eq(vp.variable_index.clone()))
                            .col_expr(variable_points::Column::FValue, Expr::value(vp.f_value.clone().unwrap_or_default()))
                            .col_expr(variable_points::Column::Status, Expr::value(vp.status.clone().unwrap_or_default()))
                            .col_expr(variable_points::Column::FullLabel, Expr::value(vp.full_label.clone().unwrap_or_default()))
                            .col_expr(variable_points::Column::Units, Expr::value(vp.units.clone().unwrap_or_default()))
                            .exec(&*server)
                            .await;
                        var_count += 1;
                    }
                }
            }
        }

        Ok((dev_count, inp_count, out_count, var_count))
    }

    /// Replicate ALL data from local SQLite → MSSQL server via tiberius.
    /// Covers: DEVICES, INPUTS, OUTPUTS, VARIABLES + TRENDLOG_DATA + TRENDLOG_DATA_DETAIL.
    /// Returns (devices, points, trendlog_parents, trendlog_details) counts.
    /// NOTE: This path is superseded by `SyncWriter::MssqlDirect` which writes
    /// directly to MSSQL without an intermediate SQLite step. Kept for reference.
    #[allow(dead_code)]
    pub(crate) async fn replicate_all_data_to_mssql(
        local_db: &DatabaseConnection,
        serial_numbers: &[i32],
        pool: &crate::server_db::mssql_queries::MssqlPool,
        sync_interval_secs: u64,
    ) -> Result<(u64, u64, u64, u64), AppError> {
        use crate::server_db::mssql_queries;
        use crate::entity::t3_device::{trendlog_data, trendlog_data_detail};

        let mut dev_count: u64 = 0;
        let mut point_count: u64 = 0;
        let mut td_parent_count: u64 = 0;
        let mut td_detail_count: u64 = 0;

        for &sn in serial_numbers {
            // ---- DEVICES ----
            if let Ok(Some(device)) = devices::Entity::find()
                .filter(devices::Column::SerialNumber.eq(sn))
                .one(local_db)
                .await
            {
                if let Err(e) = mssql_queries::upsert_device(
                    pool,
                    device.serial_number,
                    device.panel_id,
                    device.main_building_name.as_deref(),
                    device.building_name.as_deref(),
                    device.floor_name.as_deref(),
                    device.room_name.as_deref(),
                    device.panel_number,
                    device.network_number,
                    device.product_name.as_deref(),
                    device.product_class_id,
                    device.product_id,
                    device.bautrate.as_deref(),
                    device.address.as_deref(),
                    device.description.as_deref(),
                    device.status.as_deref(),
                    device.ip_address.as_deref(),
                    device.port,
                    device.bacnet_mstp_mac_id,
                    device.modbus_address.map(|v| v as i32),
                    device.pc_ip_address.as_deref(),
                    device.modbus_port.map(|v| v as i32),
                    device.bacnet_ip_port.map(|v| v as i32),
                    device.show_label_name.as_deref(),
                    device.connection_type.as_deref(),
                ).await {
                    tracing::warn!("MSSQL DEVICES upsert failed for SN {}: {}", sn, e);
                } else {
                    dev_count += 1;
                }
            }

            // ---- INPUTS ----
            if let Ok(inputs) = input_points::Entity::find()
                .filter(input_points::Column::SerialNumber.eq(sn))
                .all(local_db)
                .await
            {
                for ip in &inputs {
                    if let Err(e) = mssql_queries::upsert_point(
                        pool,
                        "INPUTS",
                        "InputId",
                        ip.serial_number,
                        ip.input_id.as_deref().unwrap_or(""),
                        ip.input_index.as_deref(),
                        ip.panel.as_deref(),
                        ip.full_label.as_deref(),
                        ip.auto_manual.as_deref(),
                        ip.f_value.as_deref(),
                        ip.units.as_deref(),
                        ip.range_field.as_deref(),
                        ip.status.as_deref(),
                        ip.digital_analog.as_deref(),
                        ip.label.as_deref(),
                    ).await {
                        tracing::warn!("MSSQL INPUTS upsert failed: {}", e);
                    } else {
                        point_count += 1;
                    }
                }
            }

            // ---- OUTPUTS ----
            if let Ok(outputs) = output_points::Entity::find()
                .filter(output_points::Column::SerialNumber.eq(sn))
                .all(local_db)
                .await
            {
                for op in &outputs {
                    if let Err(e) = mssql_queries::upsert_point(
                        pool,
                        "OUTPUTS",
                        "OutputId",
                        op.serial_number,
                        op.output_id.as_deref().unwrap_or(""),
                        op.output_index.as_deref(),
                        op.panel.as_deref(),
                        op.full_label.as_deref(),
                        op.auto_manual.as_deref(),
                        op.f_value.as_deref(),
                        op.units.as_deref(),
                        op.range_field.as_deref(),
                        op.status.as_deref(),
                        op.digital_analog.as_deref(),
                        op.label.as_deref(),
                    ).await {
                        tracing::warn!("MSSQL OUTPUTS upsert failed: {}", e);
                    } else {
                        point_count += 1;
                    }
                }
            }

            // ---- VARIABLES ----
            if let Ok(vars) = variable_points::Entity::find()
                .filter(variable_points::Column::SerialNumber.eq(sn))
                .all(local_db)
                .await
            {
                for vp in &vars {
                    if let Err(e) = mssql_queries::upsert_point(
                        pool,
                        "VARIABLES",
                        "VariableId",
                        vp.serial_number,
                        vp.variable_id.as_deref().unwrap_or(""),
                        vp.variable_index.as_deref(),
                        vp.panel.as_deref(),
                        vp.full_label.as_deref(),
                        vp.auto_manual.as_deref(),
                        vp.f_value.as_deref(),
                        vp.units.as_deref(),
                        None, // VARIABLES table has no Range_Field
                        vp.status.as_deref(),
                        vp.digital_analog.as_deref(),
                        vp.label.as_deref(),
                    ).await {
                        tracing::warn!("MSSQL VARIABLES upsert failed: {}", e);
                    } else {
                        point_count += 1;
                    }
                }
            }

            // ---- TRENDLOG_DATA (parent) + TRENDLOG_DATA_DETAIL (child) ----
            // Read all trendlog parent rows for this device from local SQLite,
            // get-or-create each in MSSQL, then copy their detail rows.
            if let Ok(parents) = trendlog_data::Entity::find()
                .filter(trendlog_data::Column::SerialNumber.eq(sn))
                .all(local_db)
                .await
            {
                for parent in &parents {
                    // Get or create parent in MSSQL (returns the MSSQL-side id)
                    let mssql_parent_id = match mssql_queries::get_or_create_trendlog_parent(
                        pool,
                        parent.serial_number,
                        parent.panel_id,
                        &parent.point_id,
                        parent.point_index,
                        &parent.point_type,
                        parent.digital_analog.as_deref(),
                        parent.range_field.as_deref(),
                        parent.units.as_deref(),
                        parent.description.as_deref(),
                    ).await {
                        Ok(id) => {
                            td_parent_count += 1;
                            id
                        }
                        Err(e) => {
                            tracing::warn!(
                                "MSSQL TRENDLOG_DATA get_or_create failed for SN {}, point {}: {}",
                                sn, parent.point_id, e
                            );
                            continue;
                        }
                    };

                    // Copy detail rows for this parent (from local SQLite parent.id).
                    // Use a dynamic lookback window based on sync interval so long intervals
                    // (e.g., 1 hour) do not miss rows during MSSQL replication.
                    let lookback_minutes = std::cmp::max(
                        15,
                        (sync_interval_secs.saturating_mul(2)).div_ceil(60) as i64,
                    );
                    let cutoff = (chrono::Local::now() - chrono::Duration::minutes(lookback_minutes))
                        .format("%Y-%m-%d %H:%M:%S")
                        .to_string();

                    if let Ok(details) = trendlog_data_detail::Entity::find()
                        .filter(trendlog_data_detail::Column::ParentId.eq(parent.id))
                        .filter(trendlog_data_detail::Column::LoggingTimeFmt.gte(&cutoff))
                        .all(local_db)
                        .await
                    {
                        for detail in &details {
                            if let Err(e) = mssql_queries::insert_trendlog_detail(
                                pool,
                                mssql_parent_id,
                                &detail.value,
                                &detail.logging_time_fmt,
                            ).await {
                                // Duplicate inserts may fail → that's OK
                                tracing::trace!(
                                    "MSSQL TRENDLOG_DATA_DETAIL insert skipped: {}", e
                                );
                            } else {
                                td_detail_count += 1;
                            }
                        }
                    }
                }
            }
        }

        Ok((dev_count, point_count, td_parent_count, td_detail_count))
    }
}
