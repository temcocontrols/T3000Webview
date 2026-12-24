use super::*;

impl T3000MainService {
    /// Sync input point data (UPSERT: INSERT or UPDATE)
    pub(crate) async fn sync_input_point_static(
        txn: &impl ConnectionTrait,
        serial_number: i32,
        point: &PointData,
    ) -> Result<(), AppError> {
        let mut sync_logger = ServiceLogger::ffi()
            .map_err(|e| AppError::LoggerError(format!("Failed to create sync logger: {}", e)))?;

        // Check if input point exists using the new Input_Index column name
        let existing = input_points::Entity::find()
            .filter(input_points::Column::SerialNumber.eq(serial_number))
            .filter(input_points::Column::InputIndex.eq(Some(point.index.to_string())))
            .one(txn)
            .await
            .map_err(|e| AppError::DatabaseError(format!("Failed to query input point: {}", e)))?;

        // Derive units from range field
        let derived_units = Self::derive_units_from_range(point.range);

        match existing {
            Some(_) => {
                // UPDATE existing input point using update_many + col_expr
                // (Safe pattern: PK doesn't include Input_Index, so Entity::update() could target wrong rows)
                info!(
                    "?? Updating existing INPUT point {}:{} - ID: {:?}, Label: '{}'",
                    serial_number, point.index, point.id, point.full_label
                );

                let _update_result = input_points::Entity::update_many()
                    .filter(input_points::Column::SerialNumber.eq(serial_number))
                    .filter(input_points::Column::InputIndex.eq(Some(point.index.to_string())))
                    .col_expr(input_points::Column::InputId, Expr::value(point.id.clone()))
                    .col_expr(input_points::Column::Panel, Expr::value(Some(point.panel.to_string())))
                    .col_expr(input_points::Column::FullLabel, Expr::value(Some(point.full_label.clone())))
                    .col_expr(input_points::Column::AutoManual, Expr::value(Some(point.auto_manual.to_string())))
                    .col_expr(input_points::Column::FValue, Expr::value(Some(point.value.to_string())))
                    .col_expr(input_points::Column::Units, Expr::value(Some(derived_units.clone())))
                    .col_expr(input_points::Column::RangeField, Expr::value(Some(point.range.to_string())))
                    .col_expr(input_points::Column::Calibration, Expr::value(Some(point.calibration.to_string())))
                    .col_expr(input_points::Column::Sign, Expr::value(Some(point.sign.to_string())))
                    .col_expr(input_points::Column::Status, Expr::value(Some(point.status.to_string())))
                    .col_expr(input_points::Column::FilterField, Expr::value(point.filter.map(|f| f.to_string())))
                    .col_expr(input_points::Column::DigitalAnalog, Expr::value(point.digital_analog.map(|da| da.to_string())))
                    .col_expr(input_points::Column::Label, Expr::value(point.label.clone()))
                    .col_expr(input_points::Column::TypeField, Expr::value(point.command.clone()))
                    .col_expr(input_points::Column::CalibrationH, Expr::value(point.calibration_h.map(|v| v.to_string())))
                    .col_expr(input_points::Column::CalibrationL, Expr::value(point.calibration_l.map(|v| v.to_string())))
                    .col_expr(input_points::Column::CalibrationSign, Expr::value(Some(point.sign.to_string())))
                    .col_expr(input_points::Column::Control, Expr::value(point.control.map(|c| c.to_string())))
                    .exec(txn).await
                    .map_err(|e| {
                        sync_logger.error(&format!(
                            "? INPUT UPDATE failed - Serial: {}, ID: {:?}, Index: {}, Label: '{}', Value: {}, Units: '{}', Error: {}",
                            serial_number, point.id, point.index, point.full_label, point.value, derived_units, e
                        ));
                        AppError::DatabaseError(format!("Failed to update input point: {}", e))
                    })?;

                info!("? INPUT point {}:{} UPDATED", serial_number, point.index);
                if let Err(e) = crate::haystack::tags_service::auto_tag_point(
                    txn,
                    "INPUTS",
                    serial_number,
                    point.index,
                    Some(point.full_label.as_str()),
                    point.digital_analog,
                    Some(derived_units.as_str()),
                )
                .await
                {
                    warn!(
                        "?? Failed to upsert Haystack entity for INPUT {}:{}: {}",
                        serial_number,
                        point.index,
                        e
                    );
                }
                Ok(())
            }
            None => {
                // INSERT new input point
                info!(
                    "? Inserting new INPUT point {}:{} - ID: {:?}, Label: '{}'",
                    serial_number, point.index, point.id, point.full_label
                );

                let input_model = input_points::ActiveModel {
                    serial_number: Set(serial_number),
                    input_id: Set(point.id.clone()),
                    input_index: Set(Some(point.index.to_string())),
                    panel: Set(Some(point.panel.to_string())),
                    full_label: Set(Some(point.full_label.clone())),
                    auto_manual: Set(Some(point.auto_manual.to_string())),
                    f_value: Set(Some(point.value.to_string())),
                    units: Set(Some(derived_units.clone())),
                    range_field: Set(Some(point.range.to_string())),
                    calibration: Set(Some(point.calibration.to_string())),
                    sign: Set(Some(point.sign.to_string())),
                    status: Set(Some(point.status.to_string())),
                    filter_field: Set(point.filter.map(|f| f.to_string())),
                    digital_analog: Set(point.digital_analog.map(|da| da.to_string())),
                    label: Set(point.label.clone()),
                    type_field: Set(point.command.clone()),
                    calibration_h: Set(point.calibration_h.map(|v| v.to_string())),
                    calibration_l: Set(point.calibration_l.map(|v| v.to_string())),
                    calibration_sign: Set(Some(point.sign.to_string())),
                    control: Set(point.control.map(|c| c.to_string())),
                };

                let _insert_result = input_points::Entity::insert(input_model)
                    .exec(txn).await
                    .map_err(|e| {
                        sync_logger.error(&format!(
                            "? INPUT INSERT failed - Serial: {}, ID: {:?}, Index: {}, Label: '{}', Value: {}, Units: '{}', Error: {}",
                            serial_number, point.id, point.index, point.full_label, point.value, derived_units, e
                        ));
                        AppError::DatabaseError(format!("Failed to insert input point: {}", e))
                    })?;

                info!("? INPUT point {}:{} INSERTED", serial_number, point.index);
                if let Err(e) = crate::haystack::tags_service::auto_tag_point(
                    txn,
                    "INPUTS",
                    serial_number,
                    point.index,
                    Some(point.full_label.as_str()),
                    point.digital_analog,
                    Some(derived_units.as_str()),
                )
                .await
                {
                    warn!(
                        "?? Failed to upsert Haystack entity for INPUT {}:{}: {}",
                        serial_number,
                        point.index,
                        e
                    );
                }
                Ok(())
            }
        }
    }

    /// Sync output point data (UPSERT: INSERT or UPDATE)
    pub(crate) async fn sync_output_point_static(
        txn: &impl ConnectionTrait,
        serial_number: i32,
        point: &PointData,
    ) -> Result<(), AppError> {
        let mut sync_logger = ServiceLogger::ffi()
            .map_err(|e| AppError::LoggerError(format!("Failed to create sync logger: {}", e)))?;

        // Check if output point exists using the new Output_Index column name
        let existing = output_points::Entity::find()
            .filter(output_points::Column::SerialNumber.eq(serial_number))
            .filter(output_points::Column::OutputIndex.eq(Some(point.index.to_string())))
            .one(txn)
            .await
            .map_err(|e| AppError::DatabaseError(format!("Failed to query output point: {}", e)))?;

        // Derive units from range field
        let derived_units = Self::derive_units_from_range(point.range);

        match existing {
            Some(_) => {
                // UPDATE existing output point using update_many + col_expr
                // (Safe pattern: PK doesn't include Output_Index, so Entity::update() could target wrong rows)
                info!(
                    "?? Updating existing OUTPUT point {}:{} - ID: {:?}, Label: '{}'",
                    serial_number, point.index, point.id, point.full_label
                );

                let _update_result = output_points::Entity::update_many()
                    .filter(output_points::Column::SerialNumber.eq(serial_number))
                    .filter(output_points::Column::OutputIndex.eq(Some(point.index.to_string())))
                    .col_expr(output_points::Column::OutputId, Expr::value(point.id.clone()))
                    .col_expr(output_points::Column::Panel, Expr::value(Some(point.panel.to_string())))
                    .col_expr(output_points::Column::FullLabel, Expr::value(Some(point.full_label.clone())))
                    .col_expr(output_points::Column::AutoManual, Expr::value(Some(point.auto_manual.to_string())))
                    .col_expr(output_points::Column::FValue, Expr::value(Some(point.value.to_string())))
                    .col_expr(output_points::Column::Units, Expr::value(Some(derived_units.clone())))
                    .col_expr(output_points::Column::RangeField, Expr::value(Some(point.range.to_string())))
                    .col_expr(output_points::Column::Calibration, Expr::value(Some(point.calibration.to_string())))
                    .col_expr(output_points::Column::Sign, Expr::value(Some(point.sign.to_string())))
                    .col_expr(output_points::Column::Status, Expr::value(Some(point.status.to_string())))
                    .col_expr(output_points::Column::FilterField, Expr::value(point.filter.map(|f| f.to_string())))
                    .col_expr(output_points::Column::DigitalAnalog, Expr::value(point.digital_analog.map(|da| da.to_string())))
                    .col_expr(output_points::Column::Label, Expr::value(point.label.clone()))
                    .col_expr(output_points::Column::TypeField, Expr::value(point.command.clone()))
                    .col_expr(output_points::Column::CalibrationH, Expr::value(point.calibration_h.map(|v| v.to_string())))
                    .col_expr(output_points::Column::CalibrationL, Expr::value(point.calibration_l.map(|v| v.to_string())))
                    .col_expr(output_points::Column::CalibrationSign, Expr::value(Some(point.sign.to_string())))
                    .col_expr(output_points::Column::Control, Expr::value(point.control.map(|c| c.to_string())))
                    .exec(txn).await
                    .map_err(|e| {
                        sync_logger.error(&format!(
                            "? OUTPUT UPDATE failed - Serial: {}, ID: {:?}, Index: {}, Label: '{}', Value: {}, Units: '{}', Error: {}",
                            serial_number, point.id, point.index, point.full_label, point.value, derived_units, e
                        ));
                        AppError::DatabaseError(format!("Failed to update output point: {}", e))
                    })?;

                info!("? OUTPUT point {}:{} UPDATED", serial_number, point.index);
                if let Err(e) = crate::haystack::tags_service::auto_tag_point(
                    txn,
                    "OUTPUTS",
                    serial_number,
                    point.index,
                    Some(point.full_label.as_str()),
                    point.digital_analog,
                    Some(derived_units.as_str()),
                )
                .await
                {
                    warn!(
                        "?? Failed to upsert Haystack entity for OUTPUT {}:{}: {}",
                        serial_number,
                        point.index,
                        e
                    );
                }
                Ok(())
            }
            None => {
                // INSERT new output point
                info!(
                    "? Inserting new OUTPUT point {}:{} - ID: {:?}, Label: '{}'",
                    serial_number, point.index, point.id, point.full_label
                );

                let output_model = output_points::ActiveModel {
                    serial_number: Set(serial_number),
                    output_id: Set(point.id.clone()),
                    output_index: Set(Some(point.index.to_string())),
                    panel: Set(Some(point.panel.to_string())),
                    full_label: Set(Some(point.full_label.clone())),
                    auto_manual: Set(Some(point.auto_manual.to_string())),
                    f_value: Set(Some(point.value.to_string())),
                    units: Set(Some(derived_units.clone())),
                    range_field: Set(Some(point.range.to_string())),
                    calibration: Set(Some(point.calibration.to_string())),
                    sign: Set(Some(point.sign.to_string())),
                    status: Set(Some(point.status.to_string())),
                    filter_field: Set(point.filter.map(|f| f.to_string())),
                    digital_analog: Set(point.digital_analog.map(|da| da.to_string())),
                    label: Set(point.label.clone()),
                    type_field: Set(point.command.clone()),
                    calibration_h: Set(point.calibration_h.map(|v| v.to_string())),
                    calibration_l: Set(point.calibration_l.map(|v| v.to_string())),
                    calibration_sign: Set(Some(point.sign.to_string())),
                    control: Set(point.control.map(|c| c.to_string())),
                };

                let _insert_result = output_points::Entity::insert(output_model)
                    .exec(txn).await
                    .map_err(|e| {
                        sync_logger.error(&format!(
                            "? OUTPUT INSERT failed - Serial: {}, ID: {:?}, Index: {}, Label: '{}', Value: {}, Units: '{}', Error: {}",
                            serial_number, point.id, point.index, point.full_label, point.value, derived_units, e
                        ));
                        AppError::DatabaseError(format!("Failed to insert output point: {}", e))
                    })?;

                info!("? OUTPUT point {}:{} INSERTED", serial_number, point.index);
                if let Err(e) = crate::haystack::tags_service::auto_tag_point(
                    txn,
                    "OUTPUTS",
                    serial_number,
                    point.index,
                    Some(point.full_label.as_str()),
                    point.digital_analog,
                    Some(derived_units.as_str()),
                )
                .await
                {
                    warn!(
                        "?? Failed to upsert Haystack entity for OUTPUT {}:{}: {}",
                        serial_number,
                        point.index,
                        e
                    );
                }
                Ok(())
            }
        }
    }

    /// Sync variable point data (UPSERT: INSERT or UPDATE)
    pub(crate) async fn sync_variable_point_static(
        txn: &impl ConnectionTrait,
        serial_number: i32,
        point: &PointData,
    ) -> Result<(), AppError> {
        let mut sync_logger = ServiceLogger::ffi()
            .map_err(|e| AppError::LoggerError(format!("Failed to create sync logger: {}", e)))?;

        // Check if variable point exists using the new Variable_Index column name
        let existing = variable_points::Entity::find()
            .filter(variable_points::Column::SerialNumber.eq(serial_number))
            .filter(variable_points::Column::VariableIndex.eq(Some(point.index.to_string())))
            .one(txn)
            .await
            .map_err(|e| {
                AppError::DatabaseError(format!("Failed to query variable point: {}", e))
            })?;

        // Derive units from range field
        let derived_units = Self::derive_units_from_range(point.range);

        match existing {
            Some(_) => {
                // UPDATE existing variable point using update_many + col_expr
                // (Safe pattern: PK doesn't include Variable_Index, so Entity::update() could target wrong rows)
                info!(
                    "?? Updating existing VARIABLE point {}:{} - ID: {:?}, Label: '{}'",
                    serial_number, point.index, point.id, point.full_label
                );

                let _update_result = variable_points::Entity::update_many()
                    .filter(variable_points::Column::SerialNumber.eq(serial_number))
                    .filter(variable_points::Column::VariableIndex.eq(Some(point.index.to_string())))
                    .col_expr(variable_points::Column::VariableId, Expr::value(point.id.clone()))
                    .col_expr(variable_points::Column::Panel, Expr::value(Some(point.pid.to_string())))
                    .col_expr(variable_points::Column::FullLabel, Expr::value(Some(point.full_label.clone())))
                    .col_expr(variable_points::Column::AutoManual, Expr::value(Some(point.auto_manual.to_string())))
                    .col_expr(variable_points::Column::FValue, Expr::value(Some(point.value.to_string())))
                    .col_expr(variable_points::Column::Units, Expr::value(Some(derived_units.clone())))
                    .col_expr(variable_points::Column::RangeField, Expr::value(Some(point.range.to_string())))
                    .col_expr(variable_points::Column::Calibration, Expr::value(Some(point.calibration.to_string())))
                    .col_expr(variable_points::Column::Sign, Expr::value(Some(point.sign.to_string())))
                    .col_expr(variable_points::Column::FilterField, Expr::value(point.filter.map(|f| f.to_string())))
                    .col_expr(variable_points::Column::Status, Expr::value(Some(point.status.to_string())))
                    .col_expr(variable_points::Column::DigitalAnalog, Expr::value(point.digital_analog.map(|da| da.to_string())))
                    .col_expr(variable_points::Column::Label, Expr::value(point.label.clone()))
                    .col_expr(variable_points::Column::TypeField, Expr::value(point.command.clone()))
                    .col_expr(variable_points::Column::CalibrationH, Expr::value(point.calibration_h.map(|v| v.to_string())))
                    .col_expr(variable_points::Column::CalibrationL, Expr::value(point.calibration_l.map(|v| v.to_string())))
                    .col_expr(variable_points::Column::CalibrationSign, Expr::value(Some(point.sign.to_string())))
                    .col_expr(variable_points::Column::Control, Expr::value(point.control.map(|c| c.to_string())))
                    .exec(txn).await
                    .map_err(|e| {
                        sync_logger.error(&format!(
                            "? VARIABLE UPDATE failed - Serial: {}, ID: {:?}, Index: {}, Label: '{}', Value: {}, Units: '{}', Error: {}",
                            serial_number, point.id, point.index, point.full_label, point.value, derived_units, e
                        ));
                        AppError::DatabaseError(format!("Failed to update variable point: {}", e))
                    })?;

                info!(
                    "? VARIABLE point {}:{} UPDATED",
                    serial_number, point.index
                );
                if let Err(e) = crate::haystack::tags_service::auto_tag_point(
                    txn,
                    "VARIABLES",
                    serial_number,
                    point.index,
                    Some(point.full_label.as_str()),
                    point.digital_analog,
                    Some(derived_units.as_str()),
                )
                .await
                {
                    warn!(
                        "?? Failed to upsert Haystack entity for VARIABLE {}:{}: {}",
                        serial_number,
                        point.index,
                        e
                    );
                }
                Ok(())
            }
            None => {
                // INSERT new variable point
                info!(
                    "? Inserting new VARIABLE point {}:{} - ID: {:?}, Label: '{}'",
                    serial_number, point.index, point.id, point.full_label
                );

                let variable_model = variable_points::ActiveModel {
                    serial_number: Set(serial_number),
                    variable_id: Set(point.id.clone()),
                    variable_index: Set(Some(point.index.to_string())),
                    panel: Set(Some(point.pid.to_string())),
                    full_label: Set(Some(point.full_label.clone())),
                    auto_manual: Set(Some(point.auto_manual.to_string())),
                    f_value: Set(Some(point.value.to_string())),
                    units: Set(Some(derived_units.clone())),
                    range_field: Set(Some(point.range.to_string())),
                    calibration: Set(Some(point.calibration.to_string())),
                    sign: Set(Some(point.sign.to_string())),
                    filter_field: Set(point.filter.map(|f| f.to_string())),
                    status: Set(Some(point.status.to_string())),
                    digital_analog: Set(point.digital_analog.map(|da| da.to_string())),
                    label: Set(point.label.clone()),
                    type_field: Set(point.command.clone()),
                    calibration_h: Set(point.calibration_h.map(|v| v.to_string())),
                    calibration_l: Set(point.calibration_l.map(|v| v.to_string())),
                    calibration_sign: Set(Some(point.sign.to_string())),
                    control: Set(point.control.map(|c| c.to_string())),
                };

                let _insert_result = variable_points::Entity::insert(variable_model)
                    .exec(txn).await
                    .map_err(|e| {
                        sync_logger.error(&format!(
                            "? VARIABLE INSERT failed - Serial: {}, ID: {:?}, Index: {}, Label: '{}', Value: {}, Units: '{}', Error: {}",
                            serial_number, point.id, point.index, point.full_label, point.value, derived_units, e
                        ));
                        AppError::DatabaseError(format!("Failed to insert variable point: {}", e))
                    })?;

                info!(
                    "? VARIABLE point {}:{} INSERTED",
                    serial_number, point.index
                );
                if let Err(e) = crate::haystack::tags_service::auto_tag_point(
                    txn,
                    "VARIABLES",
                    serial_number,
                    point.index,
                    Some(point.full_label.as_str()),
                    point.digital_analog,
                    Some(derived_units.as_str()),
                )
                .await
                {
                    warn!(
                        "?? Failed to upsert Haystack entity for VARIABLE {}:{}: {}",
                        serial_number,
                        point.index,
                        e
                    );
                }
                Ok(())
            }
        }
    }

}
