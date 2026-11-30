//! Rule evaluation: confirm streaks, fan mismatch, economizer and supply-temp checks.

use serde_json::{json, Value};
use t3_webview_api::fdd::evaluator::eval_rule;
use t3_webview_api::fdd::rules::Rule;
use t3_webview_api::fdd::series::Sample;

    use std::collections::HashMap;

    fn sample(ts: &str, pairs: &[(&str, f64)]) -> Sample {
        let mut values = HashMap::new();
        for (k, v) in pairs {
            values.insert(k.to_string(), *v);
        }
        Sample {
            ts: ts.to_string(),
            values,
        }
    }

    fn rule(kind: &str, params: Value, required: &[&str]) -> Rule {
        Rule {
            rule_id: "T".into(),
            rule_name: "test".into(),
            category: "test".into(),
            description: None,
            rule_kind: kind.into(),
            required_roles: required.iter().map(|s| s.to_string()).collect(),
            params,
            severity: "warning".into(),
            enabled: true,
        }
    }

    #[test]
    fn confirm_streak_requires_consecutive_samples() {
        // 4 samples, only 3 consecutive faults → 0 hours (confirm_rows = 4).
        let series = vec![
            sample("00:00", &[("sat", 101.0)]),
            sample("00:01", &[("sat", 102.0)]),
            sample("00:02", &[("sat", 103.0)]),
            sample("00:03", &[("sat", 99.0)]), // healthy break
        ];
        let r = rule(
            "ThresholdAbove",
            json!({"field":"sat","limit":100,"confirm_rows":4,"poll_seconds":300}),
            &["sat"],
        );
        let f = eval_rule(&r, &series);
        assert_eq!(f.fault_hours, 0.0);
    }

    #[test]
    fn confirm_streak_counts_fault_hours() {
        // 5 consecutive faults with poll 300s → 300/3600 hours.
        let series = vec![
            sample("00:00", &[("sat", 101.0)]),
            sample("00:01", &[("sat", 102.0)]),
            sample("00:02", &[("sat", 103.0)]),
            sample("00:03", &[("sat", 104.0)]),
            sample("00:04", &[("sat", 105.0)]),
        ];
        let r = rule(
            "ThresholdAbove",
            json!({"field":"sat","limit":100,"confirm_rows":4,"poll_seconds":300}),
            &["sat"],
        );
        let f = eval_rule(&r, &series);
        assert!((f.fault_hours - (300.0 / 3600.0)).abs() < 1e-9, "got {}", f.fault_hours);
    }

    #[test]
    fn fan_mismatch_detects_cmd_vs_status() {
        // Fan commanded on (80 → 0.8) but status off (0) → fault.
        let series = vec![
            sample("00:00", &[("fan_cmd", 80.0), ("fan_status", 0.0)]),
            sample("00:01", &[("fan_cmd", 80.0), ("fan_status", 0.0)]),
            sample("00:02", &[("fan_cmd", 80.0), ("fan_status", 0.0)]),
            sample("00:03", &[("fan_cmd", 80.0), ("fan_status", 0.0)]),
        ];
        let r = rule(
            "FanMismatch",
            json!({"confirm_rows":4,"poll_seconds":300}),
            &["fan_cmd", "fan_status"],
        );
        let f = eval_rule(&r, &series);
        assert!(f.fault_hours > 0.0, "expected fault, got {}", f.fault_hours);
    }

    #[test]
    fn econ4_healthy_when_oa_fraction_high() {
        // mat pulled toward cool oa_t → high OA fraction → no fault.
        let series = vec![
            sample("00:00", &[("mat", 60.0), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
            sample("00:01", &[("mat", 61.0), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
            sample("00:02", &[("mat", 60.0), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
            sample("00:03", &[("mat", 61.0), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
        ];
        // frac = (60-74)/(55-74) = 73.7% > 15% → healthy
        let r = rule(
            "EconomizerOaFraction",
            json!({"oa_min_pct":15,"confirm_rows":4,"poll_seconds":300}),
            &["mat", "rat", "oa_t", "fan_cmd"],
        );
        let f = eval_rule(&r, &series);
        assert_eq!(f.fault_hours, 0.0);
    }

    #[test]
    fn econ4_fault_when_oa_fraction_low() {
        // mat ≈ rat (little OA mixing) → fraction near 0 → fault.
        let series = vec![
            sample("00:00", &[("mat", 73.5), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
            sample("00:01", &[("mat", 73.5), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
            sample("00:02", &[("mat", 73.5), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
            sample("00:03", &[("mat", 73.5), ("rat", 74.0), ("oa_t", 55.0), ("fan_cmd", 80.0)]),
        ];
        let r = rule(
            "EconomizerOaFraction",
            json!({"oa_min_pct":15,"confirm_rows":4,"poll_seconds":300}),
            &["mat", "rat", "oa_t", "fan_cmd"],
        );
        let f = eval_rule(&r, &series);
        assert!(f.fault_hours > 0.0, "expected fault, got {}", f.fault_hours);
    }

    #[test]
    fn range_band_detects_out_of_band() {
        let series = vec![
            sample("00:00", &[("zone_t", 68.0)]),
            sample("00:01", &[("zone_t", 68.0)]),
            sample("00:02", &[("zone_t", 68.0)]),
            sample("00:03", &[("zone_t", 68.0)]),
        ];
        let r = rule(
            "RangeBand",
            json!({"field":"zone_t","lo":70,"hi":75,"confirm_rows":4,"poll_seconds":300}),
            &["zone_t"],
        );
        let f = eval_rule(&r, &series);
        assert!(f.fault_hours > 0.0, "expected fault, got {}", f.fault_hours);
    }

    #[test]
    fn range_band_healthy_inside_band() {
        let series = vec![
            sample("00:00", &[("zone_t", 72.0)]),
            sample("00:01", &[("zone_t", 72.0)]),
            sample("00:02", &[("zone_t", 72.0)]),
            sample("00:03", &[("zone_t", 72.0)]),
        ];
        let r = rule(
            "RangeBand",
            json!({"field":"zone_t","lo":70,"hi":75,"confirm_rows":4,"poll_seconds":300}),
            &["zone_t"],
        );
        let f = eval_rule(&r, &series);
        assert_eq!(f.fault_hours, 0.0);
    }

    #[test]
    fn stuck_value_detects_frozen_sensor() {
        // 12 identical samples → stuck window → fault.
        let mut series = Vec::new();
        for i in 0..12 {
            series.push(sample(&format!("{:02}:00", i), &[("sat", 70.0)]));
        }
        let r = rule(
            "StuckValue",
            json!({"field":"sat","deadband":0.1,"window_rows":12,"poll_seconds":300}),
            &["sat"],
        );
        let f = eval_rule(&r, &series);
        assert!(f.fault_hours > 0.0, "expected fault, got {}", f.fault_hours);
    }

    #[test]
    fn stuck_value_ok_when_varying() {
        let mut series = Vec::new();
        for i in 0..12 {
            series.push(sample(&format!("{:02}:00", i), &[("sat", 70.0 + i as f64)]));
        }
        let r = rule(
            "StuckValue",
            json!({"field":"sat","deadband":0.1,"window_rows":12,"poll_seconds":300}),
            &["sat"],
        );
        let f = eval_rule(&r, &series);
        assert_eq!(f.fault_hours, 0.0);
    }

    #[test]
    fn chw_low_delta_t_detects_bypass() {
        let series = vec![
            sample("00:00", &[("chw_s", 44.0), ("chw_r", 46.0)]),
            sample("00:01", &[("chw_s", 44.0), ("chw_r", 46.0)]),
            sample("00:02", &[("chw_s", 44.0), ("chw_r", 46.0)]),
            sample("00:03", &[("chw_s", 44.0), ("chw_r", 46.0)]),
        ];
        let r = rule(
            "ChwLowDeltaT",
            json!({"min_dt":5,"confirm_rows":4,"poll_seconds":300}),
            &["chw_s", "chw_r"],
        );
        let f = eval_rule(&r, &series);
        assert!(f.fault_hours > 0.0, "expected fault, got {}", f.fault_hours);
    }

    #[test]
    fn supply_temp_deviation_detects_drift() {
        let series = vec![
            sample("00:00", &[("sat", 78.0), ("sat_sp", 72.0)]),
            sample("00:01", &[("sat", 78.0), ("sat_sp", 72.0)]),
            sample("00:02", &[("sat", 78.0), ("sat_sp", 72.0)]),
            sample("00:03", &[("sat", 78.0), ("sat_sp", 72.0)]),
        ];
        let r = rule(
            "SupplyTempDeviation",
            json!({"max_dev":5,"confirm_rows":4,"poll_seconds":300}),
            &["sat", "sat_sp"],
        );
        let f = eval_rule(&r, &series);
        assert!(f.fault_hours > 0.0, "expected fault, got {}", f.fault_hours);
    }

    #[test]
    fn econ1_stuck_closed_when_fan_running() {
        let series = vec![
            sample("00:00", &[("damper_pct", 0.0), ("oa_t", 55.0), ("mat", 74.0), ("fan_cmd", 80.0)]),
            sample("00:01", &[("damper_pct", 0.0), ("oa_t", 55.0), ("mat", 74.0), ("fan_cmd", 80.0)]),
            sample("00:02", &[("damper_pct", 0.0), ("oa_t", 55.0), ("mat", 74.0), ("fan_cmd", 80.0)]),
            sample("00:03", &[("damper_pct", 0.0), ("oa_t", 55.0), ("mat", 74.0), ("fan_cmd", 80.0)]),
        ];
        let r = rule(
            "EconomizerStuckClosed",
            json!({"confirm_rows":4,"poll_seconds":300}),
            &["oa_t", "mat", "fan_cmd", "damper_pct"],
        );
        let f = eval_rule(&r, &series);
        assert!(f.fault_hours > 0.0, "expected fault, got {}", f.fault_hours);
    }
