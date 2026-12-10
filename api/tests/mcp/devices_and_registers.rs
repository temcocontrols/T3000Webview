//! Tests for the MCP tools added for the Tstat10 feedback:
//! `t3000_device_compare`, `t3000_modbus_register_list`, and the `full_source`
//! option of `t3000_program_read`.
//!
//! The tools are exercised through `execute_tool` against an in-memory SQLite
//! database that carries only the columns those tools read, so the tests pin the
//! behaviour (mapping, diffing, error messages) without needing a real device.

use sea_orm::ConnectionTrait;
use serde_json::json;

use crate::mcp::common;

const SCHEMA: &str = "\
CREATE TABLE DEVICES (SerialNumber INTEGER PRIMARY KEY, Product_ID INTEGER, Product_Class_ID INTEGER, Product_Name TEXT);
CREATE TABLE INPUTS (SerialNumber INTEGER, Input_Index TEXT, Label TEXT, Full_Label TEXT, Units TEXT, \
    Range_Field TEXT, Digital_Analog TEXT, Auto_Manual TEXT, fValue TEXT);
CREATE TABLE OUTPUTS (SerialNumber INTEGER, Output_Index TEXT, Label TEXT, Full_Label TEXT, Units TEXT, \
    Range_Field TEXT, Digital_Analog TEXT, Auto_Manual TEXT, fValue TEXT);
CREATE TABLE VARIABLES (SerialNumber INTEGER, Variable_Index TEXT, Label TEXT, Full_Label TEXT, Units TEXT, \
    Range_Field TEXT, Digital_Analog TEXT, Auto_Manual TEXT, fValue TEXT);
CREATE TABLE modbus_register (id INTEGER PRIMARY KEY, register_address INTEGER, operation TEXT, \
    register_length INTEGER, register_name TEXT, data_format TEXT, description TEXT, device_id INTEGER, unit TEXT);
CREATE TABLE modbus_register_devices (id INTEGER PRIMARY KEY, remote_id INTEGER, name TEXT);
CREATE TABLE modbus_register_product_device_mapping (product_id INTEGER, device_id INTEGER);
CREATE TABLE PROGRAMS (SerialNumber INTEGER, Program_ID TEXT, Program_Label TEXT, Program_List TEXT, \
    Program_Status TEXT, Auto_Manual TEXT, Program_Size TEXT, Switch_Node TEXT, Program_Pointer TEXT);
";

/// Two devices of the same product, plus a register catalog for that product.
async fn fixture() -> Option<sea_orm::DatabaseConnection> {
    let db = common::memory_db().await?;

    for statement in SCHEMA.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        db.execute(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            statement.to_string(),
        ))
        .await
        .ok()?;
    }

    let data = "\
INSERT INTO DEVICES (SerialNumber, Product_ID, Product_Class_ID, Product_Name) VALUES (1, 100, 88, 'Tstat10');
INSERT INTO DEVICES (SerialNumber, Product_ID, Product_Class_ID, Product_Name) VALUES (2, 100, 88, 'TSTAT11-2(VD)');
INSERT INTO DEVICES (SerialNumber, Product_ID, Product_Class_ID, Product_Name) VALUES (3, NULL, NULL, 'DewPoint_Module');

INSERT INTO VARIABLES (SerialNumber, Variable_Index, Label, Full_Label, Units, Range_Field, Digital_Analog, Auto_Manual, fValue)
    VALUES (1, '0', 'HPCIRCRN', 'HP1 SOLAR WINDOW', '2', '2', '1', '1', '3000');
INSERT INTO VARIABLES (SerialNumber, Variable_Index, Label, Full_Label, Units, Range_Field, Digital_Analog, Auto_Manual, fValue)
    VALUES (2, '0', 'HPCIRCRN', 'HP1 SOLAR WINDOW', '2', '2', '1', '1', '3000');
INSERT INTO VARIABLES (SerialNumber, Variable_Index, Label, Full_Label, Units, Range_Field, Digital_Analog, Auto_Manual, fValue)
    VALUES (2, '1', 'HPDAY', 'HP1 DAY', '2', '2', '1', '0', '0');

INSERT INTO modbus_register_devices (id, remote_id, name) VALUES (7, 1, 'Tstat10');
INSERT INTO modbus_register_devices (id, remote_id, name) VALUES (8, 3, 'DewPoint_Module');
INSERT INTO modbus_register_product_device_mapping (product_id, device_id) VALUES (100, 7);
INSERT INTO modbus_register (id, register_address, operation, register_length, register_name, data_format, description, device_id, unit)
    VALUES (1, 40001, 'read', 2, 'Enthalpy', 'int16', 'Enthalpy of the air', 7, 'kJ/kg');
INSERT INTO modbus_register (id, register_address, operation, register_length, register_name, data_format, description, device_id, unit)
    VALUES (2, 40002, 'read', 1, 'DewPoint', 'int16', 'Dew point', 8, 'Deg.C');
";
    for statement in data.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        db.execute(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            statement.to_string(),
        ))
        .await
        .ok()?;
    }

    Some(db)
}

// ═══ t3000_device_compare ═══

#[tokio::test]
async fn device_compare_reports_points_that_exist_on_one_side_only() {
    let Some(db) = fixture().await else {
        println!("SKIP device_compare — no in-memory DB");
        return;
    };

    let result = common::execute_tool_json(
        "t3000_device_compare",
        &json!({ "serial_number_a": 1, "serial_number_b": 2 }),
        &db,
    )
    .await
    .expect("compare must succeed");

    let variable = &result["point_types"]["VARIABLE"];
    assert_eq!(variable["matched"], 1, "VAR1 matches on both sides: {}", result);
    assert_eq!(variable["only_in_b"].as_array().unwrap().len(), 1, "{}", result);
    assert_eq!(variable["only_in_b"][0]["index"], 2);
    assert_eq!(variable["only_in_b"][0]["label"], "HPDAY");
    assert!(variable["only_in_a"].as_array().unwrap().is_empty());
    assert!(variable["changed"].as_array().unwrap().is_empty());
    assert_eq!(result["summary"]["only_in_b"], 1);
    assert_eq!(result["summary"]["matched"], 1);
}

#[tokio::test]
async fn device_compare_reports_changed_fields() {
    let Some(db) = fixture().await else { return };

    db.execute(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        "UPDATE VARIABLES SET fValue = '100', Auto_Manual = '0' WHERE SerialNumber = 2 AND Variable_Index = '0'"
            .to_string(),
    ))
    .await
    .expect("update");

    let result = common::execute_tool_json(
        "t3000_device_compare",
        &json!({ "serial_number_a": 1, "serial_number_b": 2, "point_types": ["VARIABLE"] }),
        &db,
    )
    .await
    .expect("compare must succeed");

    let changed = result["point_types"]["VARIABLE"]["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 1, "{}", result);
    assert_eq!(changed[0]["index"], 1);
    assert_eq!(changed[0]["fields"]["value"]["a"], "3000");
    assert_eq!(changed[0]["fields"]["value"]["b"], "100");
    assert_eq!(changed[0]["fields"]["auto_manual"]["a"], "1");
    assert_eq!(changed[0]["fields"]["auto_manual"]["b"], "0");
}

#[tokio::test]
async fn device_compare_rejects_the_same_serial_twice() {
    let Some(db) = fixture().await else { return };

    let error = common::execute_tool(
        "t3000_device_compare",
        &json!({ "serial_number_a": 7, "serial_number_b": 7 }),
        &db,
    )
    .await
    .expect_err("comparing a device with itself is a mistake");
    assert!(error.contains("different devices"), "unexpected error: {}", error);
}

#[tokio::test]
async fn device_compare_rejects_an_unknown_point_type() {
    let Some(db) = fixture().await else { return };

    let error = common::execute_tool(
        "t3000_device_compare",
        &json!({ "serial_number_a": 1, "serial_number_b": 2, "point_types": ["SENSOR"] }),
        &db,
    )
    .await
    .expect_err("unknown point types must be rejected");
    assert!(error.contains("Invalid point type"), "unexpected error: {}", error);
}

// ═══ t3000_modbus_register_list ═══

#[tokio::test]
async fn modbus_register_list_uses_the_product_mapping() {
    let Some(db) = fixture().await else { return };

    let result = common::execute_tool_json(
        "t3000_modbus_register_list",
        &json!({ "serial_number": 1 }),
        &db,
    )
    .await
    .expect("register list must succeed");

    assert_eq!(result["product"]["product_id"], 100);
    assert_eq!(result["profile"]["device_id"], 7);
    assert_eq!(result["profile"]["name"], "Tstat10");
    assert_eq!(result["profile"]["matched_by"], "product_id", "{}", result);
    assert_eq!(result["total"], 1);
    assert_eq!(result["registers"][0]["address"], 40001);
    assert_eq!(result["registers"][0]["name"], "Enthalpy");
    assert_eq!(result["registers"][0]["unit"], "kJ/kg");
    assert!(result["note"].is_null());
}

#[tokio::test]
async fn modbus_register_list_falls_back_to_the_product_name() {
    let Some(db) = fixture().await else { return };

    // Device 3 has no product id, so only its product name can select a profile.
    let result = common::execute_tool_json(
        "t3000_modbus_register_list",
        &json!({ "serial_number": 3 }),
        &db,
    )
    .await
    .expect("register list must succeed");

    assert_eq!(result["profile"]["name"], "DewPoint_Module");
    assert_eq!(result["profile"]["matched_by"], "product_name", "{}", result);
    assert_eq!(result["registers"][0]["name"], "DewPoint");
}

#[tokio::test]
async fn modbus_register_list_filters_by_query() {
    let Some(db) = fixture().await else { return };

    let hit = common::execute_tool_json(
        "t3000_modbus_register_list",
        &json!({ "serial_number": 1, "query": "enthalpy" }),
        &db,
    )
    .await
    .expect("query must succeed");
    assert_eq!(hit["total"], 1);

    let miss = common::execute_tool_json(
        "t3000_modbus_register_list",
        &json!({ "serial_number": 1, "query": "dewpoint" }),
        &db,
    )
    .await
    .expect("query must succeed");
    assert_eq!(miss["total"], 0, "{}", miss);
    assert!(
        miss["note"].as_str().unwrap().contains("No register in the"),
        "unexpected note: {}",
        miss["note"]
    );
}

#[tokio::test]
async fn modbus_register_list_explains_an_unmapped_device() {
    let Some(db) = common::memory_db().await else { return };
    for statement in SCHEMA.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        db.execute(sea_orm::Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            statement.to_string(),
        ))
        .await
        .expect("schema");
    }

    let result = common::execute_tool_json(
        "t3000_modbus_register_list",
        &json!({ "serial_number": 1 }),
        &db,
    )
    .await
    .expect("an unmapped device must not be an error");

    assert_eq!(result["total"], 0);
    assert!(result["profile"].is_null(), "nothing was matched");
    let note = result["note"].as_str().expect("a reason must be given");
    assert!(
        note.contains("No Modbus register profile is mapped"),
        "unexpected note: {}",
        note
    );
}

// ═══ t3000_program_read: full_source ═══

#[test]
fn program_read_exposes_the_full_source_option() {
    let tool = t3_webview_api::mcp::TOOLS
        .iter()
        .find(|tool| tool.name == "t3000_program_read")
        .expect("t3000_program_read must be advertised");

    let properties = &tool.input_schema["properties"];
    assert!(
        properties.get("full_source").is_some(),
        "full_source is missing from the schema: {}",
        tool.input_schema
    );
    assert_eq!(properties["full_source"]["type"], "boolean");
    assert!(tool.description.contains("full_source"));
}

#[tokio::test]
async fn program_read_returns_the_whole_source_when_asked() {
    let Some(db) = fixture().await else { return };

    let body = "LINE 1\nLINE 2\nLINE 3".repeat(200); // > 2000 chars
    db.execute(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        format!(
            "INSERT INTO PROGRAMS (SerialNumber, Program_ID, Program_Label, Program_List, Program_Status, Auto_Manual, Program_Size, Switch_Node, Program_Pointer)
             VALUES (1, 'PRG1', 'Heat pump', '{}', 'RUN', '1', '0', '0', '0')",
            body.replace('\'', "''")
        ),
    ))
    .await
    .expect("program row");

    let truncated = common::execute_tool_json(
        "t3000_program_read",
        &json!({ "serial_number": 1, "program_id": "PRG1" }),
        &db,
    )
    .await
    .expect("read");
    assert!(
        truncated["source"].as_str().unwrap().contains("truncated"),
        "default read must be truncated"
    );

    let full = common::execute_tool_json(
        "t3000_program_read",
        &json!({ "serial_number": 1, "program_id": "PRG1", "full_source": true }),
        &db,
    )
    .await
    .expect("read");
    let source = full["source"].as_str().unwrap();
    assert_eq!(source.len(), body.len(), "full source must be complete");
    assert!(!source.contains("truncated"));
    assert_eq!(full["source_length"], body.len());
}
