//! Rule evaluator — one reusable confirm-streak engine + `rule_kind` dispatch.
//!
//! Every rule is: a per-sample condition + a confirm streak + a sample interval
//! → fault hours. Rules are configured in the DB (`FDD_RULES`), the logic lives
//! here.

use serde_json::{json, Value};
use std::collections::VecDeque;

use super::rules::Rule;
use super::series::Sample;

/// Result of evaluating one rule.
pub struct Finding {
    pub severity: String,
    pub fault_hours: f64,
    pub evidence: Value,
}

fn field(s: &Sample, name: &str) -> Option<f64> {
    s.values.get(name).copied()
}

/// Confirm-window evaluator: only count a fault after N consecutive samples.
fn fault_hours<F>(series: &[Sample], mut raw_fault: F, confirm_rows: u32, poll_seconds: u64) -> f64
where
    F: FnMut(&Sample) -> bool,
{
    let mut streak = 0u32;
    let mut hours = 0.0;
    for s in series {
        streak = if raw_fault(s) { streak + 1 } else { 0 };
        if streak >= confirm_rows {
            hours += poll_seconds as f64 / 3600.0;
            streak = 0;
        }
    }
    hours
}

/// Detect a frozen/stuck value: no change beyond `deadband` across a sliding
/// window of `window_rows` consecutive samples. Counts each qualifying window.
fn stuck_hours(
    series: &[Sample],
    field_name: &str,
    deadband: f64,
    window_rows: usize,
    poll_seconds: u64,
) -> f64 {
    let mut vals: VecDeque<f64> = VecDeque::new();
    let mut hours = 0.0;
    for s in series {
        if let Some(v) = field(s, field_name) {
            vals.push_back(v);
            if vals.len() > window_rows {
                vals.pop_front();
            }
            if vals.len() == window_rows {
                let min = vals.iter().cloned().fold(f64::MAX, f64::min);
                let max = vals.iter().cloned().fold(f64::MIN, f64::max);
                if max - min <= deadband {
                    hours += poll_seconds as f64 / 3600.0;
                    vals.clear();
                }
            }
        }
    }
    hours
}

/// Evaluate a rule against the loaded series.
pub fn eval_rule(rule: &Rule, series: &[Sample]) -> Finding {
    let params = &rule.params;
    let confirm = params
        .get("confirm_rows")
        .and_then(|v| v.as_u64())
        .unwrap_or(4) as u32;
    let poll = params
        .get("poll_seconds")
        .and_then(|v| v.as_u64())
        .unwrap_or(300);

    let (hours, evidence) = match rule.rule_kind.as_str() {
        "ThresholdAbove" => {
            let f = params.get("field").and_then(|v| v.as_str()).unwrap_or("");
            let limit = params.get("limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            (
                fault_hours(series, |s| field(s, f).is_some_and(|v| v > limit), confirm, poll),
                json!({ "field": f, "limit": limit }),
            )
        }
        "ThresholdBelow" => {
            let f = params.get("field").and_then(|v| v.as_str()).unwrap_or("");
            let limit = params.get("limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            (
                fault_hours(series, |s| field(s, f).is_some_and(|v| v < limit), confirm, poll),
                json!({ "field": f, "limit": limit }),
            )
        }
        "FanMismatch" => {
            let hours = fault_hours(
                series,
                |s| match (field(s, "fan_cmd"), field(s, "fan_status")) {
                    (Some(c), Some(st)) => {
                        let fan = if c > 1.0 { c / 100.0 } else { c };
                        (fan >= 0.05) != (st > 0.5)
                    }
                    _ => false,
                },
                confirm,
                poll,
            );
            (hours, json!({}))
        }
        "EconomizerOaFraction" => {
            let pct = params
                .get("oa_min_pct")
                .and_then(|v| v.as_f64())
                .unwrap_or(15.0);
            let hours = fault_hours(
                series,
                |s| {
                    let fan = field(s, "fan_cmd").unwrap_or(0.0);
                    match (field(s, "mat"), field(s, "rat"), field(s, "oa_t")) {
                        (Some(m), Some(r), Some(o)) => {
                            let f = if fan > 1.0 { fan / 100.0 } else { fan };
                            let denom = o - r;
                            f > 0.01
                                && (r - o).abs() > 2.2
                                && denom.abs() > 1e-9
                                && ((m - r) / denom) * 100.0 < pct
                        }
                        _ => false,
                    }
                },
                confirm,
                poll,
            );
            (hours, json!({ "oa_min_pct": pct }))
        }
        "EconomizerStuckClosed" => {
            let hours = fault_hours(
                series,
                |s| {
                    let fan = field(s, "fan_cmd").unwrap_or(0.0);
                    let f = if fan > 1.0 { fan / 100.0 } else { fan };
                    match (field(s, "damper_pct"), field(s, "oa_t"), field(s, "mat")) {
                        // Fan running, OA damper ~closed, and it's cool outside (should economize).
                        (Some(d), Some(o), Some(m)) => f > 0.01 && d < 5.0 && o < m,
                        _ => false,
                    }
                },
                confirm,
                poll,
            );
            (hours, json!({}))
        }
        "RangeBand" => {
            let f = params.get("field").and_then(|v| v.as_str()).unwrap_or("");
            let lo = params.get("lo").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let hi = params.get("hi").and_then(|v| v.as_f64()).unwrap_or(100.0);
            (
                fault_hours(series, |s| field(s, f).is_some_and(|v| v < lo || v > hi), confirm, poll),
                json!({ "field": f, "lo": lo, "hi": hi }),
            )
        }
        "SupplyTempDeviation" => {
            let max_dev = params.get("max_dev").and_then(|v| v.as_f64()).unwrap_or(5.0);
            let hours = fault_hours(
                series,
                |s| match (field(s, "sat"), field(s, "sat_sp")) {
                    (Some(sat), Some(sp)) => (sat - sp).abs() > max_dev,
                    _ => false,
                },
                confirm,
                poll,
            );
            (hours, json!({ "max_dev": max_dev }))
        }
        "ChwLowDeltaT" => {
            let min_dt = params.get("min_dt").and_then(|v| v.as_f64()).unwrap_or(5.0);
            let hours = fault_hours(
                series,
                |s| match (field(s, "chw_r"), field(s, "chw_s")) {
                    (Some(r), Some(sp)) => (r - sp) < min_dt,
                    _ => false,
                },
                confirm,
                poll,
            );
            (hours, json!({ "min_dt": min_dt }))
        }
        "StuckValue" => {
            let f = params.get("field").and_then(|v| v.as_str()).unwrap_or("");
            let deadband = params.get("deadband").and_then(|v| v.as_f64()).unwrap_or(0.1);
            let window = params.get("window_rows").and_then(|v| v.as_u64()).unwrap_or(12) as usize;
            (
                stuck_hours(series, f, deadband, window, poll),
                json!({ "field": f, "deadband": deadband, "window_rows": window }),
            )
        }
        // Unknown / not-yet-implemented rule kinds are skipped.
        _ => (0.0, json!({})),
    };

    Finding {
        severity: rule.severity.clone(),
        fault_hours: hours,
        evidence,
    }
}

/// Human-readable suggestion per rule (shown to the AI chat / user).
pub fn suggestion(rule_id: &str) -> &'static str {
    match rule_id {
        "ECON-1" => "Check the outdoor-air damper actuator and linkage.",
        "ECON-3" | "ECON-7" => "Verify the economizer control sequence and OA damper operation.",
        "ECON-4" => "Check the outdoor-air damper actuator and economizer control logic.",
        "ECON-6" => "Check the mixed-air sensor and preheat / frost protection.",
        "CMD-1" => "Check the fan contactor, starter feedback, and control wiring.",
        "FAN-RUNTIME" => "Metric only — no action required.",
        "SAT-HIGH" => "Check the supply-air temperature sensor, cooling coil valve, and setpoint.",
        "SAT-LOW" => "Check the supply-air temperature sensor, heating coil valve, and setpoint.",
        "SAT-DEV" => "Check supply-air setpoint tracking and cooling/heating valve control.",
        "SAT-STUCK" => "Check the supply-air temperature sensor for drift or failure.",
        "VAV-1" => "Check the VAV box, zone temperature sensor, and reheat valve.",
        "ZONE-STUCK" => "Check the zone temperature sensor for drift or failure.",
        "CHW-1" => "Check the chilled-water coil and pump/valve operation for low delta-T.",
        "CHW-2" => "Check the chilled-water supply pressure and pump operation.",
        "CHW-3" => "Check the chiller supply temperature setpoint and sensor calibration.",
        _ => "Inspect the related point and equipment.",
    }
}
