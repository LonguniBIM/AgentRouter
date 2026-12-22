//! Pure domain rules for AI Quota (SPEC-AI-Quota-5.0 §3–§4). No I/O; callers pass the clock.

use serde::{Deserialize, Serialize};

/// JSON contract version for `aq` output (SPEC §6).
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Codex,
    Antigravity,
}

/// One quota window, expressed as percent remaining (0–100). `None` fields mean N/A.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Window {
    pub remaining: Option<f64>,
    /// Unix seconds.
    pub resets_at: Option<i64>,
    /// The window has not started yet (SPEC §3 idle rules).
    pub idle: bool,
}

/// Weekly urgency: percent of weekly quota that must be used per hour to exhaust it before reset
/// (SPEC §4). Hours are floored at 0.25 so a reset that is due now does not divide by ~0.
pub fn weekly_urgency(weekly_remaining: f64, now: i64, weekly_resets_at: i64) -> f64 {
    let hours = ((weekly_resets_at - now) as f64 / 3600.0).max(0.25);
    weekly_remaining / hours
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SPEC §4 example: A (40% in 6 h) is more urgent than B (70% in 120 h).
    #[test]
    fn spec_example_prefers_perishable_weekly_quota() {
        let now = 0;
        let a = weekly_urgency(40.0, now, 6 * 3600);
        let b = weekly_urgency(70.0, now, 120 * 3600);
        assert!((a - 6.666).abs() < 0.01, "a = {a}");
        assert!(a > b);
    }

    #[test]
    fn urgency_floors_hours_near_reset() {
        assert_eq!(weekly_urgency(10.0, 100, 100), 40.0);
    }
}
