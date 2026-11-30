//! Range/unit lookups for INPUT, OUTPUT and VARIABLE codes.

use serde_json::Value;
use t3_webview_api::mcp::range_tables::{is_valid_range_code, range_field, range_text};


    #[test]
    fn input_codes_keep_sensor_and_unit_separate() {
        assert_eq!(range_text("INPUT", 3, false), Some(("10K Type2", "Deg.C")));
    }

    #[test]
    fn variable_codes_are_engineering_units() {
        // Firmware truth: `Variable_Analog_Units_Array[range]` — 1 = °C, 2 = °F.
        assert_eq!(range_text("VARIABLE", 1, false), Some(("°C", "°C")));
        assert_eq!(range_text("VARIABLE", 2, false), Some(("°F", "°F")));
        assert_eq!(range_text("VARIABLE", 33, false), Some(("m³/h", "m³/h")));
        // …while the same code means something else for an input.
        assert_eq!(range_text("INPUT", 2, false), Some(("Y3K -40 to 300", "Deg.F")));
    }

    #[test]
    fn output_codes_are_output_ranges() {
        assert_eq!(range_text("OUTPUT", 1, false), Some(("0.0 -> 10   Volts", "0.0 -> 10   Volts")));
        assert_eq!(range_text("OUTPUT", 8, false), Some(("2   -> 10   Volts", "2   -> 10   Volts")));
    }

    #[test]
    fn digital_states_share_one_table() {
        assert_eq!(range_text("VARIABLE", 9, true), Some(("Cool/Heat", "")));
        assert_eq!(range_text("OUTPUT", 20, true), Some(("Heat/Cool", "")));
        assert_eq!(range_text("INPUT", 104, true), Some(("MSV 4", "")));
    }

    #[test]
    fn unknown_or_cross_table_codes_stay_null() {
        assert_eq!(range_text("VARIABLE", 45, false), None, "45 is past the variable table");
        assert_eq!(range_field("VARIABLE", Some(45), false)["units"], Value::Null);
        assert!(!is_valid_range_code("OUTPUT", 33, false), "33 is a variable unit");
        assert!(is_valid_range_code("VARIABLE", 33, false));
    }
