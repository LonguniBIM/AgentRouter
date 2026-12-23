//! Runway estimate at the learned pace (SPEC 5.1 §4.4). Not a lower bound.

use crate::learning::{BURN_MIN_PAIRS, Estimate};
use crate::model::{Epoch, Settings, UnitView};
use serde::{Deserialize, Serialize};

/// One advisory-eligible unit with its learned values.
#[derive(Debug, Clone, PartialEq)]
pub struct RunwayInput<'a> {
    pub view: &'a UnitView,
    pub burn: Estimate,
    pub k: Estimate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Assumption {
    #[serde(rename = "pooled pace")]
    PooledPace,
    #[serde(rename = "weekly cap not applied")]
    WeeklyCapNotApplied,
    #[serde(rename = "weekly unknown")]
    WeeklyUnknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitRunway {
    pub id: String,
    pub usable: f64,
    pub burn: Option<f64>,
    pub burn_confident: bool,
    pub k: Option<f64>,
    pub k_confident: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Runway {
    pub minutes: Option<f64>,
    /// `learning n/8` or `no 5h window` when `minutes` is `None`.
    pub reason: Option<String>,
    pub assumptions: Vec<Assumption>,
    pub units: Vec<UnitRunway>,
    pub next_five_hour_reset: Option<(Epoch, String)>,
    /// The runway ends before the next 5h reset among the eligible units.
    pub ends_before_next_reset: bool,
}

/// `runway = Σ usable_u / burn_u` over the given units that have a valid 5h window.
pub fn runway(
    units: &[RunwayInput<'_>],
    pooled_burn: Estimate,
    now: Epoch,
    s: &Settings,
) -> Runway {
    let with_5h: Vec<&RunwayInput<'_>> = units
        .iter()
        .filter(|u| u.view.five_hour.is_valid())
        .collect();
    let mut assumptions = Vec::new();
    let mut per = Vec::new();
    let mut hours = 0.0;
    let mut lacking = false;
    for u in &with_5h {
        let five = u.view.five_hour.remaining.unwrap_or(0.0);
        let mut usable = (five - s.switch_floor).max(0.0);
        let k = u.k.confident_value();
        match (k, u.view.weekly.valid_remaining()) {
            (Some(k), Some(w)) if k > 0.0 => {
                usable = usable.min((w - s.weekly_floor).max(0.0) * 100.0 / k);
            }
            (_, None) => assumptions.push(Assumption::WeeklyUnknown),
            _ => {}
        }
        if k.is_none() {
            assumptions.push(Assumption::WeeklyCapNotApplied);
        }
        let burn = match (u.burn.confident_value(), pooled_burn.confident_value()) {
            (Some(b), _) => Some(b),
            (None, Some(p)) => {
                assumptions.push(Assumption::PooledPace);
                Some(p)
            }
            (None, None) => None,
        };
        match burn {
            Some(b) if b > 0.0 => hours += usable / b,
            _ => lacking = true,
        }
        per.push(UnitRunway {
            id: u.view.id.clone(),
            usable,
            burn,
            burn_confident: u.burn.confident,
            k: u.k.value,
            k_confident: u.k.confident,
        });
    }
    assumptions.sort();
    assumptions.dedup();
    let next_five_hour_reset = with_5h
        .iter()
        .filter_map(|u| {
            u.view
                .five_hour
                .resets_at
                .filter(|r| *r > now)
                .map(|r| (r, u.view.id.clone()))
        })
        .min();
    let (minutes, reason) = if with_5h.is_empty() {
        (None, Some("no 5h window".to_string()))
    } else if lacking {
        let n = pooled_burn.samples.min(BURN_MIN_PAIRS);
        (None, Some(format!("learning {n}/{BURN_MIN_PAIRS}")))
    } else {
        (Some(hours * 60.0), None)
    };
    let ends_before_next_reset = match (minutes, &next_five_hour_reset) {
        (Some(m), Some((r, _))) => now as f64 + m * 60.0 < *r as f64,
        _ => false,
    };
    Runway {
        minutes,
        reason,
        assumptions,
        units: per,
        next_five_hour_reset,
        ends_before_next_reset,
    }
}
