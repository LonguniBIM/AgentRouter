//! Recommendation and ranking (SPEC 5.1 §4.2).

use crate::eligibility::{self, Exclusion};
use crate::model::{Epoch, Settings, UnitView, Window};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// `weekly_remaining / max(hours_until_weekly_reset, 0.25)` for a `valid` weekly window with a
/// known future reset; otherwise `None` (urgency `none`).
pub fn urgency(weekly: &Window, now: Epoch) -> Option<f64> {
    let remaining = weekly.valid_remaining()?;
    let reset = weekly.resets_at.filter(|r| *r > now)?;
    let hours = ((reset - now) as f64 / 3600.0).max(0.25);
    Some(remaining / hours)
}

/// Rank keys of one unit.
#[derive(Debug, Clone, PartialEq)]
pub struct RankEntry {
    pub id: String,
    /// 1 = in band, 2 = other units with urgency, 3 = urgency `none`.
    pub tier: u8,
    pub urgency: Option<f64>,
    /// 5h remaining used for ordering; no 5h window counts as 100.
    pub five_hour: f64,
}

fn compare(a: &RankEntry, b: &RankEntry) -> Ordering {
    a.tier
        .cmp(&b.tier)
        .then_with(|| {
            if a.tier == 2 {
                // urgency descending, tier 2 only
                b.urgency
                    .unwrap_or(0.0)
                    .total_cmp(&a.urgency.unwrap_or(0.0))
            } else {
                Ordering::Equal
            }
        })
        .then_with(|| b.five_hour.total_cmp(&a.five_hour))
        .then_with(|| a.id.cmp(&b.id))
}

/// Ranks the given units, assumed advisory-eligible (or routing-eligible), best first.
pub fn rank(units: &[&UnitView], now: Epoch, s: &Settings) -> Vec<RankEntry> {
    let urg: Vec<Option<f64>> = units.iter().map(|u| urgency(&u.weekly, now)).collect();
    let max = urg
        .iter()
        .flatten()
        .copied()
        .fold(None, |m: Option<f64>, u| Some(m.map_or(u, |m| m.max(u))));
    let mut out: Vec<RankEntry> = units
        .iter()
        .zip(urg)
        .map(|(u, ug)| {
            let tier = match (ug, max) {
                (Some(x), Some(m)) if x >= s.band * m => 1,
                (Some(_), _) => 2,
                (None, _) => 3,
            };
            let five_hour = if u.five_hour.is_declared() {
                u.five_hour.valid_remaining().unwrap_or(0.0)
            } else {
                100.0
            };
            RankEntry {
                id: u.id.clone(),
                tier,
                urgency: ug,
                five_hour,
            }
        })
        .collect();
    out.sort_by(compare);
    out
}

/// Badge, next three and the no-eligible reason for one tab (§4.2 rules 3–4).
#[derive(Debug, Clone, PartialEq)]
pub struct Recommendation {
    pub badge: Option<String>,
    /// Ranks 1–3, fewer if fewer exist.
    pub next: Vec<String>,
    pub ranking: Vec<RankEntry>,
    /// Most frequent exclusion when nothing is eligible.
    pub no_eligible_reason: Option<Exclusion>,
}

pub fn recommend(units: &[UnitView], now: Epoch, s: &Settings) -> Recommendation {
    let mut eligible = Vec::new();
    let mut reasons: BTreeMap<Exclusion, usize> = BTreeMap::new();
    for u in units {
        match eligibility::advisory(u, s) {
            Ok(_) => eligible.push(u),
            Err(e) => *reasons.entry(e).or_default() += 1,
        }
    }
    let ranking = rank(&eligible, now, s);
    let no_eligible_reason = if ranking.is_empty() {
        // Most frequent; ties go to the earlier variant (BTreeMap order + strict >).
        reasons
            .iter()
            .fold(
                None,
                |best: Option<(Exclusion, usize)>, (e, n)| match best {
                    Some((_, bn)) if bn >= *n => best,
                    _ => Some((*e, *n)),
                },
            )
            .map(|(e, _)| e)
    } else {
        None
    };
    Recommendation {
        badge: ranking.first().map(|r| r.id.clone()),
        next: ranking.iter().take(3).map(|r| r.id.clone()).collect(),
        ranking,
        no_eligible_reason,
    }
}
