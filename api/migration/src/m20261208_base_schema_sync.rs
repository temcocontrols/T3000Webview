//! Catch-up for installations whose `webview_t3_device.db` predates these objects.
//!
//! The base schema (`migration/sql/webview_t3_device_schema.sql`) is executed **only
//! when the database file is created**. Objects added to it later therefore never
//! reach an installation that keeps its existing file - that is how a device ended up
//! without `PROTOCOL_SETTINGS` and without `GRAPHICS.Graphic_Full_Label`, which broke
//! device refresh, the Inputs/Outputs views and the Virtual device workflow.
//!
//! `T3DeviceMigrator` runs on every startup (the tracking table is dropped on
//! purpose), so every statement here must be safe to repeat. Each one is executed
//! with the error ignored, the same convention as `m20260403_add_raw_calibration_fields`:
//! "table already exists", "duplicate column name" and "index already exists" are
//! the expected outcomes on a database that is already current.

use sea_orm_migration::{async_trait::async_trait, prelude::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Every statement this migration applies, in order. Public so a test can apply
/// them to an empty database and prove they are valid SQL.
pub const STATEMENTS: &[&str] = &[
    // ARRAYS
    r#"CREATE TABLE IF NOT EXISTS ARRAYS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Array_ID TEXT,                             -- C++ Array_ID (e.g., "AR1", "AR2")
    Array_Index TEXT,                          -- C++ Array_Index
    Panel TEXT,                                -- C++ Panel
    Label TEXT,                                -- C++ Label (9 bytes; array name)
    Array_Size INTEGER,                        -- C++ array_size (0-65535)
    Status TEXT                                -- C++ Status
);"#,

    // CONVERSION_TABLES
    r#"CREATE TABLE IF NOT EXISTS CONVERSION_TABLES (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Table_ID TEXT,                             -- C++ Table_ID (e.g., "TBL1", "TBL2")
    Table_Index TEXT,                          -- C++ Table_Index
    Panel TEXT,                                -- C++ Panel
    Table_Name TEXT,                           -- C++ table_name (9 bytes)
    Table_Data TEXT,                           -- C++ dat[16] stored as JSON array of {volts, value} pairs
    Status TEXT                                -- C++ Status
);"#,

    // CUSTOM_UNITS
    r#"CREATE TABLE IF NOT EXISTS CUSTOM_UNITS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Unit_ID TEXT,                              -- C++ Unit_ID (e.g., "UNIT1", "UNIT2")
    Unit_Index TEXT,                           -- C++ Unit_Index
    Panel TEXT,                                -- C++ Panel
    Unit_Type TEXT,                            -- Type: 'DIGITAL' or 'ANALOG'
    Direct INTEGER,                            -- C++ direct (0 or 1)
    Digital_Units_Off TEXT,                    -- C++ digital_units_off (12 bytes)
    Digital_Units_On TEXT,                     -- C++ digital_units_on (12 bytes)
    Analog_Unit_Name TEXT,                     -- Custom analog unit name
    Status TEXT                                -- C++ Status
);"#,

    // VARIABLE_UNITS
    r#"CREATE TABLE IF NOT EXISTS VARIABLE_UNITS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Variable_ID TEXT,                          -- C++ Variable_ID (e.g., "VAR1", "VAR2")
    Variable_Index TEXT,                       -- C++ Variable_Index
    Panel TEXT,                                -- C++ Panel
    Variable_Cus_Unite TEXT,                   -- C++ variable_cus_unite (20 bytes)
    Status TEXT                                -- C++ Status
);"#,

    // USERS
    r#"CREATE TABLE IF NOT EXISTS USERS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    User_ID TEXT,                              -- C++ User_ID (e.g., "USER1", "USER2")
    User_Index TEXT,                           -- C++ User_Index
    Panel TEXT,                                -- C++ Panel
    Name TEXT,                                 -- C++ name (16 bytes)
    Password TEXT,                             -- C++ password (9 bytes) - should be hashed
    Access_Level INTEGER,                      -- C++ access_level (0-255)
    Rights_Access INTEGER,                     -- C++ rights_access (bitfield)
    Default_Panel INTEGER,                     -- C++ default_panel
    Default_Group INTEGER,                     -- C++ default_group
    Screen_Right TEXT,                         -- C++ screen_right[8] (bitfield as TEXT)
    Program_Right TEXT,                        -- C++ program_right[8] (bitfield as TEXT)
    Status TEXT                                -- C++ Status
);"#,

    // REMOTE_POINTS
    r#"CREATE TABLE IF NOT EXISTS REMOTE_POINTS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Remote_ID TEXT,                            -- C++ Remote_ID (e.g., "REM1", "REM2")
    Remote_Index TEXT,                         -- C++ Remote_Index
    Panel TEXT,                                -- C++ Panel
    Point_Number INTEGER,                      -- C++ point.number
    Point_Type INTEGER,                        -- C++ point.point_type
    Point_Panel INTEGER,                       -- C++ point.panel
    Sub_Panel INTEGER,                         -- C++ point.sub_panel
    Network INTEGER,                           -- C++ point.network
    Point_Value INTEGER,                       -- C++ point_value
    Auto_Manual INTEGER,                       -- C++ auto_manual
    Digital_Analog INTEGER,                    -- C++ digital_analog
    Device_Online INTEGER,                     -- C++ device_online
    Product_ID INTEGER,                        -- C++ product_id
    Count_Field INTEGER,                       -- C++ count
    Read_Write INTEGER,                        -- C++ read_write (0=read only, 1=written)
    Time_Remaining INTEGER,                    -- C++ time_remaining
    Object_Instance INTEGER,                   -- C++ object_instance
    Status TEXT                                -- C++ Status
);"#,

    // EMAIL_ALARMS
    r#"CREATE TABLE IF NOT EXISTS EMAIL_ALARMS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Email_ID TEXT,                             -- C++ Email_ID
    Panel TEXT,                                -- C++ Panel
    SMTP_Type INTEGER,                         -- C++ smtp_type (0=IP, 1=domain)
    SMTP_IP TEXT,                              -- C++ smtp_ip[4] (stored as "192.168.1.1")
    SMTP_Domain TEXT,                          -- C++ smtp_domain (40 bytes)
    SMTP_Port INTEGER,                         -- C++ smtp_port
    Email_Address TEXT,                        -- C++ email_address (60 bytes)
    User_Name TEXT,                            -- C++ user_name (60 bytes)
    Password TEXT,                             -- C++ password (20 bytes)
    Secure_Connection_Type INTEGER,            -- C++ secure_connection_type (0=NULL, 1=SSL, 2=TLS)
    To1_Addr TEXT,                             -- C++ To1Addr (60 bytes)
    To2_Addr TEXT,                             -- C++ To2Addr (60 bytes)
    Error_Code INTEGER,                        -- C++ error_code
    Status TEXT                                -- C++ Status
);"#,

    // EXTIO_DEVICES
    r#"CREATE TABLE IF NOT EXISTS EXTIO_DEVICES (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (parent device)
    ExtIO_ID TEXT,                             -- ExtIO device ID
    ExtIO_Index TEXT,                          -- ExtIO Index
    Panel TEXT,                                -- C++ Panel
    Product_ID INTEGER,                        -- C++ product_id
    Port INTEGER,                              -- C++ port (0=sub, 1=zigbee, 2=main)
    Modbus_ID INTEGER,                         -- C++ modbus_id
    Last_Contact_Time INTEGER,                 -- C++ last_contact_time (Unix timestamp)
    Input_Start INTEGER,                       -- C++ input_start
    Input_End INTEGER,                         -- C++ input_end
    Output_Start INTEGER,                      -- C++ output_start
    Output_End INTEGER,                        -- C++ output_end
    ExtIO_SerialNumber INTEGER,                -- C++ serialnumber (ExtIO device serial)
    Status TEXT                                -- Status
);"#,

    // TSTAT_SCHEDULES
    r#"CREATE TABLE IF NOT EXISTS TSTAT_SCHEDULES (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Tstat_ID TEXT,                             -- Thermostat ID
    Tstat_Index TEXT,                          -- Thermostat Index
    Panel TEXT,                                -- C++ Panel
    Schedule_ID INTEGER,                       -- C++ id
    Schedule INTEGER,                          -- C++ schedule
    Flag INTEGER,                              -- C++ flag
    Online_Status INTEGER,                     -- C++ on_line (0=offline, 1=online)
    Name TEXT,                                 -- C++ name (15 bytes)
    Day_Setpoint INTEGER,                      -- C++ daysetpoint
    Night_Setpoint INTEGER,                    -- C++ nightsetpoint
    Awake_Setpoint INTEGER,                    -- C++ awakesetpoint
    Sleep_Setpoint INTEGER,                    -- C++ sleepsetpoint
    Status TEXT                                -- Status
);"#,

    // GRAPHIC_LABELS
    r#"CREATE TABLE IF NOT EXISTS GRAPHIC_LABELS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (nSerialNum)
    Label_ID TEXT,                             -- Label ID
    Label_Index INTEGER,                       -- C++ nLabel_index
    Panel TEXT,                                -- Panel
    Label_Status INTEGER,                      -- C++ label_status
    Screen_Index INTEGER,                      -- C++ nScreen_index
    Main_Panel INTEGER,                        -- C++ nMain_Panel
    Sub_Panel INTEGER,                         -- C++ nSub_Panel
    Point_Type INTEGER,                        -- C++ nPoint_type
    Point_Number INTEGER,                      -- C++ nPoint_number
    Point_X INTEGER,                           -- C++ nPoint_x
    Point_Y INTEGER,                           -- C++ nPoint_y
    Text_Color INTEGER,                        -- C++ nclrTxt (color as integer)
    Display_Type INTEGER,                      -- C++ nDisplay_Type
    Icon_Size INTEGER,                         -- C++ nIcon_size
    Icon_Place INTEGER,                        -- C++ nIcon_place
    Icon_Name_1 TEXT,                          -- C++ icon_name_1 (20 bytes)
    Icon_Name_2 TEXT,                          -- C++ icon_name_2 (20 bytes)
    Network INTEGER,                           -- C++ network
    Status TEXT                                -- Status
);"#,

    // MSV_DATA
    r#"CREATE TABLE IF NOT EXISTS MSV_DATA (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    MSV_ID TEXT,                               -- MSV ID
    MSV_Index INTEGER,                         -- MSV Index (0-7)
    Panel TEXT,                                -- C++ Panel
    Status_Field INTEGER,                      -- C++ status
    MSV_Name TEXT,                             -- C++ msv_name (20 bytes)
    MSV_Value INTEGER,                         -- C++ msv_value
    Status TEXT                                -- Status
);"#,

    // ALARM_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS ALARM_SETTINGS (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (references DEVICES.SerialNumber)
    Alarm_Setting_ID TEXT,                     -- Alarm Setting ID
    Alarm_Setting_Index TEXT,                  -- Alarm Setting Index
    Panel TEXT,                                -- Panel
    Point_Number INTEGER,                      -- C++ point.number
    Point_Type INTEGER,                        -- C++ point.point_type
    Point_Panel INTEGER,                       -- C++ point.panel
    Point1_Number INTEGER,                     -- C++ point1.number
    Point1_Type INTEGER,                       -- C++ point1.point_type
    Point1_Panel INTEGER,                      -- C++ point1.panel
    Condition INTEGER,                         -- C++ cond1
    Way_Low INTEGER,                           -- C++ waylow
    Low INTEGER,                               -- C++ low
    Normal INTEGER,                            -- C++ normal
    High INTEGER,                              -- C++ hi
    Way_High INTEGER,                          -- C++ wayhi
    Time_Field INTEGER,                        -- C++ time
    Message_Count INTEGER,                     -- C++ nrmes
    Count_Field INTEGER,                       -- C++ count
    Status TEXT                                -- Status
);"#,

    // NETWORK_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS NETWORK_SETTINGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    IP_Address TEXT,                           -- C++ ip_addr[4] (stored as "192.168.1.100")
    Subnet TEXT,                               -- C++ subnet[4] (stored as "255.255.255.0")
    Gateway TEXT,                              -- C++ gate_addr[4]
    MAC_Address TEXT,                          -- C++ mac_addr[6] (stored as "00:11:22:33:44:55")
    TCP_Type INTEGER,                          -- C++ tcp_type (0=DHCP, 1=Static)
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // COMMUNICATION_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS COMMUNICATION_SETTINGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    COM0_Config INTEGER,                       -- C++ com0_config
    COM1_Config INTEGER,                       -- C++ com1_config
    COM2_Config INTEGER,                       -- C++ com2_config
    COM_Baudrate0 INTEGER,                     -- C++ com_baudrate0
    COM_Baudrate1 INTEGER,                     -- C++ com_baudrate1
    COM_Baudrate2 INTEGER,                     -- C++ com_baudrate2
    UART_Parity0 INTEGER,                      -- C++ uart_parity[0]
    UART_Parity1 INTEGER,                      -- C++ uart_parity[1]
    UART_Parity2 INTEGER,                      -- C++ uart_parity[2]
    UART_Stopbit0 INTEGER,                     -- C++ uart_stopbit[0]
    UART_Stopbit1 INTEGER,                     -- C++ uart_stopbit[1]
    UART_Stopbit2 INTEGER,                     -- C++ uart_stopbit[2]
    Fix_COM_Config INTEGER,                    -- C++ fix_com_config (0=auto, non-0=fixed)
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // PROTOCOL_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS PROTOCOL_SETTINGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    Modbus_ID INTEGER,                         -- C++ modbus_id
    Modbus_Port INTEGER,                       -- C++ modbus_port
    MSTP_ID INTEGER,                           -- C++ mstp_id
    MSTP_Network_Number INTEGER,               -- C++ mstp_network_number
    Max_Master INTEGER,                        -- C++ max_master (max 245)
    Object_Instance INTEGER,                   -- C++ object_instance (BACnet)
    BBMD_Enable INTEGER,                       -- C++ BBMD_EN (0=disabled, 1=enabled)
    Network_Number INTEGER,                    -- C++ network_number
    Network_Number_Hi INTEGER,                 -- C++ network_number_hi (high byte)
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // TIME_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS TIME_SETTINGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    Time_Zone INTEGER,                         -- C++ time_zone (signed short)
    Time_Zone_Summer_Daytime INTEGER,          -- C++ time_zone_summer_daytime (DST flag)
    Time_Update_Since_1970 INTEGER,            -- C++ time_update_since_1970 (Unix timestamp)
    Enable_SNTP INTEGER,                       -- C++ en_sntp (0=no, 1=disable, 2=enable)
    SNTP_Server TEXT,                          -- C++ sntp_server (30 bytes)
    Flag_Time_Sync_PC INTEGER,                 -- C++ flag_time_sync_pc (0=no sync, 1=sync)
    Time_Sync_Auto_Manual INTEGER,             -- C++ time_sync_auto_manual (0=SNTP, 1=PC)
    Sync_Time_Results INTEGER,                 -- C++ sync_time_results (0=failed, 1=success)
    Start_Month INTEGER,                       -- C++ start_month (DST start)
    Start_Day INTEGER,                         -- C++ start_day
    End_Month INTEGER,                         -- C++ end_month (DST end)
    End_Day INTEGER,                           -- C++ end_day
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // DYNDNS_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS DYNDNS_SETTINGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    Enable_DynDNS INTEGER,                     -- C++ en_dyndns (0=no, 1=disable, 2=enable)
    DynDNS_Provider INTEGER,                   -- C++ dyndns_provider (0=3322.org, 1=dyndns.com, 2=no-ip.com)
    DynDNS_User TEXT,                          -- C++ dyndns_user (32 bytes)
    DynDNS_Pass TEXT,                          -- C++ dyndns_pass (32 bytes)
    DynDNS_Domain TEXT,                        -- C++ dyndns_domain (32 bytes)
    DynDNS_Update_Time INTEGER,                -- C++ dyndns_update_time (minutes)
    Update_DynDNS_Time TEXT,                   -- C++ update_dyndns (timestamp as TEXT)
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // HARDWARE_INFO
    r#"CREATE TABLE IF NOT EXISTS HARDWARE_INFO (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    Hardware_Rev INTEGER,                      -- C++ pro_info.harware_rev
    Firmware0_Rev_Main INTEGER,                -- C++ pro_info.firmware0_rev_main
    Firmware0_Rev_Sub INTEGER,                 -- C++ pro_info.firmware0_rev_sub
    Firmware1_Rev INTEGER,                     -- C++ pro_info.frimware1_rev (PIC)
    Firmware2_Rev INTEGER,                     -- C++ pro_info.frimware2_rev (C8051)
    Firmware3_Rev INTEGER,                     -- C++ pro_info.frimware3_rev (SM5964)
    Bootloader_Rev INTEGER,                    -- C++ pro_info.bootloader_rev
    Mini_Type INTEGER,                         -- C++ mini_type
    Panel_Type INTEGER,                        -- C++ panel_type
    USB_Mode INTEGER,                          -- C++ usb_mode (0=device, 1=host)
    SD_Exist INTEGER,                          -- C++ sd_exist (1=no, 2=yes, 3=file system ready)
    Zigbee_Exist INTEGER,                      -- C++ zegbee_exsit
    Zigbee_PanID INTEGER,                      -- C++ zigbee_panid
    Special_Flag INTEGER,                      -- C++ special_flag (bitfield: bit0=PT1K, bit1=PT100)
    Max_Var INTEGER,                           -- C++ max_var (ESP32 only, ST fixed at 128)
    Max_In INTEGER,                            -- C++ max_in (ESP32 only, ST fixed at 64)
    Max_Out INTEGER,                           -- C++ max_out (ESP32 only, ST fixed at 64)
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // FEATURE_FLAGS
    r#"CREATE TABLE IF NOT EXISTS FEATURE_FLAGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    User_Name_Enable INTEGER,                  -- C++ user_name (0=no, 1=disable, 2=enable)
    Customer_Unite_Enable INTEGER,             -- C++ custmer_unite (0=no, 1=enable)
    Enable_Panel_Name INTEGER,                 -- C++ en_panel_name (0=disabled, 1=enabled)
    LCD_Display INTEGER,                       -- C++ LCD_Display (0=hide, 1=show)
    LCD_Display_Type INTEGER,                  -- C++ display_lcd.display_type
    LCD_Point_Type INTEGER,                    -- C++ display_lcd.lcd_mod_reg.npoint.point_type or lcd_bac_reg.point_type
    LCD_Point_Number INTEGER,                  -- C++ display_lcd.lcd_mod_reg.npoint.number or lcd_bac_reg.point_number
    LCD_BACnet_Instance INTEGER,              -- C++ display_lcd.lcd_bac_reg.obj_instance
    Enable_Plug_N_Play INTEGER,               -- C++ en_plug_n_play
    Refresh_Flash_Timer INTEGER,              -- C++ refresh_flash_timer
    Reset_Default INTEGER,                     -- C++ reset_default (write 88=reset defaults, 77=restore)
    Debug INTEGER,                             -- C++ debug
    Webview_JSON_Flash INTEGER,               -- C++ webview_json_flash (0=old way, 2=new JSON way)
    Write_Flash INTEGER,                       -- C++ write_flash (0=disabled, non-0=enabled)
    LCD_Mode INTEGER DEFAULT 0,                -- LCD display mode (0=Always On, 1=Off, 2=Delay)
    LCD_Delay_Seconds INTEGER DEFAULT 30,      -- LCD delay time in seconds when LCD_Mode=2
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // WIFI_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS WIFI_SETTINGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    Wifi_Enable INTEGER,                       -- C++ Wifi_Enable
    IP_Auto_Manual INTEGER,                    -- C++ IP_Auto_Manual (0=DHCP, 1=static)
    IP_Wifi_Status INTEGER,                    -- C++ IP_Wifi_Status
    Load_Default INTEGER,                      -- C++ LoadDefault
    Modbus_Port INTEGER,                       -- C++ modbus_port
    BACnet_Port INTEGER,                       -- C++ bacnet_port
    Software_Version INTEGER,                  -- C++ software_version
    Username TEXT,                             -- C++ username (64 bytes, WiFi SSID)
    Password TEXT,                             -- C++ password (32 bytes, WiFi password)
    IP_Address TEXT,                           -- C++ ip_addr[4]
    Net_Mask TEXT,                             -- C++ net_mask[4]
    Gateway TEXT,                              -- C++ getway[4]
    Wifi_MAC TEXT,                             -- C++ wifi_mac[6] (read-only)
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // MISC_SETTINGS
    r#"CREATE TABLE IF NOT EXISTS MISC_SETTINGS (
    SerialNumber INTEGER PRIMARY KEY,          -- C++ SerialNumber (one-to-one with DEVICES)
    Flag1 INTEGER,                             -- C++ flag[0] (version check)
    Flag2 INTEGER,                             -- C++ flag[1] (version check, should be 0x55ff)
    Monitor_Analog_Block_0 INTEGER,            -- C++ monitor_analog_block_num[0]
    Monitor_Analog_Block_1 INTEGER,            -- C++ monitor_analog_block_num[1]
    Monitor_Analog_Block_2 INTEGER,            -- C++ monitor_analog_block_num[2]
    Monitor_Analog_Block_3 INTEGER,            -- C++ monitor_analog_block_num[3]
    Monitor_Analog_Block_4 INTEGER,            -- C++ monitor_analog_block_num[4]
    Monitor_Analog_Block_5 INTEGER,            -- C++ monitor_analog_block_num[5]
    Monitor_Analog_Block_6 INTEGER,            -- C++ monitor_analog_block_num[6]
    Monitor_Analog_Block_7 INTEGER,            -- C++ monitor_analog_block_num[7]
    Monitor_Analog_Block_8 INTEGER,            -- C++ monitor_analog_block_num[8]
    Monitor_Analog_Block_9 INTEGER,            -- C++ monitor_analog_block_num[9]
    Monitor_Analog_Block_10 INTEGER,           -- C++ monitor_analog_block_num[10]
    Monitor_Analog_Block_11 INTEGER,           -- C++ monitor_analog_block_num[11]
    Monitor_Digital_Block_0 INTEGER,           -- C++ monitor_digital_block_num[0]
    Monitor_Digital_Block_1 INTEGER,           -- C++ monitor_digital_block_num[1]
    Monitor_Digital_Block_2 INTEGER,           -- C++ monitor_digital_block_num[2]
    Monitor_Digital_Block_3 INTEGER,           -- C++ monitor_digital_block_num[3]
    Monitor_Digital_Block_4 INTEGER,           -- C++ monitor_digital_block_num[4]
    Monitor_Digital_Block_5 INTEGER,           -- C++ monitor_digital_block_num[5]
    Monitor_Digital_Block_6 INTEGER,           -- C++ monitor_digital_block_num[6]
    Monitor_Digital_Block_7 INTEGER,           -- C++ monitor_digital_block_num[7]
    Monitor_Digital_Block_8 INTEGER,           -- C++ monitor_digital_block_num[8]
    Monitor_Digital_Block_9 INTEGER,           -- C++ monitor_digital_block_num[9]
    Monitor_Digital_Block_10 INTEGER,          -- C++ monitor_digital_block_num[10]
    Monitor_Digital_Block_11 INTEGER,          -- C++ monitor_digital_block_num[11]
    Operation_Time_0 INTEGER,                  -- C++ operation_time[0]
    Operation_Time_1 INTEGER,                  -- C++ operation_time[1]
    Operation_Time_2 INTEGER,                  -- C++ operation_time[2]
    Operation_Time_3 INTEGER,                  -- C++ operation_time[3]
    Operation_Time_4 INTEGER,                  -- C++ operation_time[4]
    Operation_Time_5 INTEGER,                  -- C++ operation_time[5]
    Operation_Time_6 INTEGER,                  -- C++ operation_time[6]
    Operation_Time_7 INTEGER,                  -- C++ operation_time[7]
    Operation_Time_8 INTEGER,                  -- C++ operation_time[8]
    Operation_Time_9 INTEGER,                  -- C++ operation_time[9]
    Operation_Time_10 INTEGER,                 -- C++ operation_time[10]
    Operation_Time_11 INTEGER,                 -- C++ operation_time[11]
    Network_Health_Flag INTEGER,              -- C++ flag1 (0x55 for network health)
    COM_RX_0 INTEGER,                          -- C++ com_rx[0]
    COM_RX_1 INTEGER,                          -- C++ com_rx[1]
    COM_RX_2 INTEGER,                          -- C++ com_rx[2]
    COM_TX_0 INTEGER,                          -- C++ com_tx[0]
    COM_TX_1 INTEGER,                          -- C++ com_tx[1]
    COM_TX_2 INTEGER,                          -- C++ com_tx[2]
    Collision_0 INTEGER,                       -- C++ collision[0]
    Collision_1 INTEGER,                       -- C++ collision[1]
    Collision_2 INTEGER,                       -- C++ collision[2]
    Packet_Error_0 INTEGER,                    -- C++ packet_error[0]
    Packet_Error_1 INTEGER,                    -- C++ packet_error[1]
    Packet_Error_2 INTEGER,                    -- C++ packet_error[2]
    Timeout_0 INTEGER,                         -- C++ timeout[0]
    Timeout_1 INTEGER,                         -- C++ timeout[1]
    Timeout_2 INTEGER,                         -- C++ timeout[2]
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);"#,

    // REMOTE_TSTAT_DB
    r#"CREATE TABLE IF NOT EXISTS REMOTE_TSTAT_DB (
    SerialNumber INTEGER NOT NULL,             -- C++ SerialNumber (parent device)
    Remote_Tstat_ID TEXT,                      -- Remote thermostat ID
    Remote_Index INTEGER,                      -- Index (0-63)
    Panel TEXT,                                -- Panel
    Protocol INTEGER,                          -- C++ protocal (0=modbus, 1=bacnet)
    Modbus_ID INTEGER,                         -- C++ modbus_id
    BACnet_Instance INTEGER,                   -- C++ instance
    Status TEXT                                -- Status
);"#,

    // index IDX_ARRAYS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_ARRAYS_SERIAL ON ARRAYS(SerialNumber);"#,

    // index IDX_ARRAYS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_ARRAYS_ID ON ARRAYS(Array_ID);"#,

    // index IDX_CONVERSION_TABLES_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_CONVERSION_TABLES_SERIAL ON CONVERSION_TABLES(SerialNumber);"#,

    // index IDX_CONVERSION_TABLES_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_CONVERSION_TABLES_ID ON CONVERSION_TABLES(Table_ID);"#,

    // index IDX_CUSTOM_UNITS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_CUSTOM_UNITS_SERIAL ON CUSTOM_UNITS(SerialNumber);"#,

    // index IDX_CUSTOM_UNITS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_CUSTOM_UNITS_ID ON CUSTOM_UNITS(Unit_ID);"#,

    // index IDX_CUSTOM_UNITS_TYPE
    r#"CREATE INDEX IF NOT EXISTS IDX_CUSTOM_UNITS_TYPE ON CUSTOM_UNITS(Unit_Type);"#,

    // index IDX_VARIABLE_UNITS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_VARIABLE_UNITS_SERIAL ON VARIABLE_UNITS(SerialNumber);"#,

    // index IDX_VARIABLE_UNITS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_VARIABLE_UNITS_ID ON VARIABLE_UNITS(Variable_ID);"#,

    // index IDX_USERS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_USERS_SERIAL ON USERS(SerialNumber);"#,

    // index IDX_USERS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_USERS_ID ON USERS(User_ID);"#,

    // index IDX_USERS_NAME
    r#"CREATE INDEX IF NOT EXISTS IDX_USERS_NAME ON USERS(Name);"#,

    // index IDX_USERS_ACCESS_LEVEL
    r#"CREATE INDEX IF NOT EXISTS IDX_USERS_ACCESS_LEVEL ON USERS(Access_Level);"#,

    // index IDX_REMOTE_POINTS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_REMOTE_POINTS_SERIAL ON REMOTE_POINTS(SerialNumber);"#,

    // index IDX_REMOTE_POINTS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_REMOTE_POINTS_ID ON REMOTE_POINTS(Remote_ID);"#,

    // index IDX_REMOTE_POINTS_OBJECT_INSTANCE
    r#"CREATE INDEX IF NOT EXISTS IDX_REMOTE_POINTS_OBJECT_INSTANCE ON REMOTE_POINTS(Object_Instance);"#,

    // index IDX_EMAIL_ALARMS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_EMAIL_ALARMS_SERIAL ON EMAIL_ALARMS(SerialNumber);"#,

    // index IDX_EMAIL_ALARMS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_EMAIL_ALARMS_ID ON EMAIL_ALARMS(Email_ID);"#,

    // index IDX_EXTIO_DEVICES_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_EXTIO_DEVICES_SERIAL ON EXTIO_DEVICES(SerialNumber);"#,

    // index IDX_EXTIO_DEVICES_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_EXTIO_DEVICES_ID ON EXTIO_DEVICES(ExtIO_ID);"#,

    // index IDX_EXTIO_DEVICES_EXTIO_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_EXTIO_DEVICES_EXTIO_SERIAL ON EXTIO_DEVICES(ExtIO_SerialNumber);"#,

    // index IDX_TSTAT_SCHEDULES_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_TSTAT_SCHEDULES_SERIAL ON TSTAT_SCHEDULES(SerialNumber);"#,

    // index IDX_TSTAT_SCHEDULES_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_TSTAT_SCHEDULES_ID ON TSTAT_SCHEDULES(Tstat_ID);"#,

    // index IDX_GRAPHIC_LABELS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_GRAPHIC_LABELS_SERIAL ON GRAPHIC_LABELS(SerialNumber);"#,

    // index IDX_GRAPHIC_LABELS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_GRAPHIC_LABELS_ID ON GRAPHIC_LABELS(Label_ID);"#,

    // index IDX_GRAPHIC_LABELS_SCREEN
    r#"CREATE INDEX IF NOT EXISTS IDX_GRAPHIC_LABELS_SCREEN ON GRAPHIC_LABELS(Screen_Index);"#,

    // index IDX_MSV_DATA_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_MSV_DATA_SERIAL ON MSV_DATA(SerialNumber);"#,

    // index IDX_MSV_DATA_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_MSV_DATA_ID ON MSV_DATA(MSV_ID);"#,

    // index IDX_ALARM_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_ALARM_SETTINGS_SERIAL ON ALARM_SETTINGS(SerialNumber);"#,

    // index IDX_ALARM_SETTINGS_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_ALARM_SETTINGS_ID ON ALARM_SETTINGS(Alarm_Setting_ID);"#,

    // index IDX_NETWORK_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_NETWORK_SETTINGS_SERIAL ON NETWORK_SETTINGS(SerialNumber);"#,

    // index IDX_COMMUNICATION_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_COMMUNICATION_SETTINGS_SERIAL ON COMMUNICATION_SETTINGS(SerialNumber);"#,

    // index IDX_PROTOCOL_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_PROTOCOL_SETTINGS_SERIAL ON PROTOCOL_SETTINGS(SerialNumber);"#,

    // index IDX_TIME_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_TIME_SETTINGS_SERIAL ON TIME_SETTINGS(SerialNumber);"#,

    // index IDX_DYNDNS_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_DYNDNS_SETTINGS_SERIAL ON DYNDNS_SETTINGS(SerialNumber);"#,

    // index IDX_HARDWARE_INFO_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_HARDWARE_INFO_SERIAL ON HARDWARE_INFO(SerialNumber);"#,

    // index IDX_FEATURE_FLAGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_FEATURE_FLAGS_SERIAL ON FEATURE_FLAGS(SerialNumber);"#,

    // index IDX_WIFI_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_WIFI_SETTINGS_SERIAL ON WIFI_SETTINGS(SerialNumber);"#,

    // index IDX_MISC_SETTINGS_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_MISC_SETTINGS_SERIAL ON MISC_SETTINGS(SerialNumber);"#,

    // index IDX_REMOTE_TSTAT_DB_SERIAL
    r#"CREATE INDEX IF NOT EXISTS IDX_REMOTE_TSTAT_DB_SERIAL ON REMOTE_TSTAT_DB(SerialNumber);"#,

    // index IDX_REMOTE_TSTAT_DB_ID
    r#"CREATE INDEX IF NOT EXISTS IDX_REMOTE_TSTAT_DB_ID ON REMOTE_TSTAT_DB(Remote_Tstat_ID);"#,

    // GRAPHICS.Graphic_Label
    r#"ALTER TABLE GRAPHICS ADD COLUMN Graphic_Label TEXT"#,

    // GRAPHICS.Graphic_Full_Label
    r#"ALTER TABLE GRAPHICS ADD COLUMN Graphic_Full_Label TEXT"#,

];

#[async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        for statement in STATEMENTS {
            // Already-present object -> SQLite error -> nothing to do.
            let _ = db.execute_unprepared(statement).await;
        }

        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // Additive only: dropping tables or columns would destroy device data.
        Ok(())
    }
}
