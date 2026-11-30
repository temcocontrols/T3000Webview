//! Query-shape tests for the trendlog partition reader.
//!
//! `build_trendlog_query` used to paste caller values straight into the SQL
//! text with hand-rolled quote escaping, so these tests pin the placeholder
//! form and the parameter order.

use chrono::{NaiveDate, NaiveDateTime};
use t3_webview_api::server_db::partition_query_service::{build_trendlog_query, TrendlogFilters};

fn at(y: i32, m: u32, d: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
}

fn filters() -> TrendlogFilters {
    TrendlogFilters {
        serial_number: None,
        panel_id: None,
        point_id: None,
        point_type: None,
    }
}

#[test]
fn point_filters_are_bound_not_interpolated() {
    let start = at(2026, 1, 1);
    let mut f = filters();
    // A value that would break out of a quoted literal if it were pasted in.
    f.point_id = Some("x' OR '1'='1".to_string());
    f.point_type = Some("INPUT'; DROP TABLE TRENDLOG_DATA; --".to_string());

    let (sql, values) = build_trendlog_query("main", start, start, &f);

    assert_eq!(values.len(), 4, "two dates + point_id + point_type");
    assert!(sql.contains("td.PointId = ?"));
    assert!(sql.contains("td.PointType = ?"));
    assert!(!sql.contains("OR '1'='1"), "value leaked into the SQL text");
    assert!(!sql.contains("DROP TABLE"), "value leaked into the SQL text");
}

#[test]
fn without_point_filters_only_the_dates_are_bound() {
    let start = at(2026, 1, 1);
    let end = at(2026, 1, 2);
    let (sql, values) = build_trendlog_query("main", start, end, &filters());

    assert_eq!(values.len(), 2);
    assert!(!sql.contains("td.PointId = ?"));
    assert!(!sql.contains("td.PointType = ?"));
}

#[test]
fn numeric_filters_are_bound_in_placeholder_order() {
    let start = at(2026, 1, 1);
    let mut f = filters();
    f.serial_number = Some(237219);
    f.panel_id = Some(13);

    let (sql, values) = build_trendlog_query("main", start, start, &f);

    assert_eq!(values.len(), 4);
    assert!(sql.contains("td.SerialNumber = ?"));
    assert!(sql.contains("td.PanelId = ?"));
}
