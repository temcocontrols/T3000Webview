// T3000 ALARM_LOG Entity - the 16-record alarm log mirrored from the panel
// (C++ Alarm_point / Str_alarm_DB). Kept separate from ALARMS, which holds the
// alarm settings/notification list used by the MCP alarm tools.
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "ALARM_LOG")]
#[serde(rename_all = "camelCase")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false, column_name = "SerialNumber")]
    pub serial_number: i32,                     // C++ SerialNumber (FK to DEVICES.SerialNumber)

    #[sea_orm(column_name = "Alarm_index")]
    pub alarm_index: Option<String>,            // 0-based row index (desktop NUM = index + 1)
    #[sea_orm(column_name = "Alarm")]
    pub alarm: Option<String>,                  // C++ alarm (1 = active row)
    #[sea_orm(column_name = "Panel")]
    pub panel: Option<String>,                  // C++ alarm_panel
    #[sea_orm(column_name = "Message")]
    pub message: Option<String>,                // C++ alarm_message
    #[sea_orm(column_name = "Alarm_time")]
    pub alarm_time: Option<String>,             // C++ alarm_time (unix seconds)
    #[sea_orm(column_name = "Acknowledged")]
    pub acknowledged: Option<String>,           // C++ acknowledged (0/1)
    #[sea_orm(column_name = "Restored")]
    pub restored: Option<String>,               // C++ restored (0/1)
    #[sea_orm(column_name = "Ddelete")]
    pub ddelete: Option<String>,                // C++ ddelete (0/1)
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
