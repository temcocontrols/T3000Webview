// T3000 EMAIL_ALARMS Entity
//
// The columns are the ones T3000 itself creates for `Str_Email_point` (CM5/ud_str.h):
//   SMTP_Type (0 = SMTP_IP holds the server, 1 = SMTP_Domain does), SMTP_IP, SMTP_Domain,
//   SMTP_Port, Email_Address, User_Name, Password, Secure_Connection_Type,
//   To1_Addr, To2_Addr, Error_Code.
// SeaORM selects every declared column by name, so the names below must stay exactly the
// table's - a "SMTP_Server"/"To3_Addr"/"Enable" that the table does not have fails every query.
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "EMAIL_ALARMS")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false, column_name = "SerialNumber")]
    #[serde(rename = "SerialNumber")]
    pub serial_number: i32,

    #[sea_orm(column_name = "Email_ID")]
    #[serde(rename = "Email_ID")]
    pub email_id: Option<String>,
    #[sea_orm(column_name = "Panel")]
    #[serde(rename = "Panel")]
    pub panel: Option<String>,
    /// C++ `smtp_type`: 0 = `SMTP_IP` holds the server, 1 = `SMTP_Domain` does.
    #[sea_orm(column_name = "SMTP_Type")]
    #[serde(rename = "SMTP_Type")]
    pub smtp_type: Option<i32>,
    #[sea_orm(column_name = "SMTP_IP")]
    #[serde(rename = "SMTP_IP")]
    pub smtp_ip: Option<String>,
    #[sea_orm(column_name = "SMTP_Domain")]
    #[serde(rename = "SMTP_Domain")]
    pub smtp_domain: Option<String>,
    #[sea_orm(column_name = "SMTP_Port")]
    #[serde(rename = "SMTP_Port")]
    pub smtp_port: Option<i32>,
    #[sea_orm(column_name = "Email_Address")]
    #[serde(rename = "Email_Address")]
    pub email_address: Option<String>,
    #[sea_orm(column_name = "User_Name")]
    #[serde(rename = "User_Name")]
    pub user_name: Option<String>,
    // Write-only: never returned to API clients.
    #[sea_orm(column_name = "Password")]
    #[serde(skip_serializing)]
    pub password: Option<String>,
    #[sea_orm(column_name = "Secure_Connection_Type")]
    #[serde(rename = "Secure_Connection_Type")]
    pub secure_connection_type: Option<i32>,
    #[sea_orm(column_name = "To1_Addr")]
    #[serde(rename = "To1_Addr")]
    pub to1_addr: Option<String>,
    #[sea_orm(column_name = "To2_Addr")]
    #[serde(rename = "To2_Addr")]
    pub to2_addr: Option<String>,
    #[sea_orm(column_name = "Error_Code")]
    #[serde(rename = "Error_Code")]
    pub error_code: Option<i32>,
    #[sea_orm(column_name = "Status")]
    #[serde(rename = "Status")]
    pub status: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
