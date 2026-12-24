//! Routing target decision table (SPEC 5.1 §4.3). Pure: the GUI coordinator (M4/M6a) applies
//! the returned target and log event.

use crate::eligibility::{self, RoutingAction};
use crate::model::{Epoch, Settings, UnitView};
use crate::ranking;
use serde::{Deserialize, Serialize};

/// Validity horizon of a renewal (§4.3).
pub const VALID_FOR_SECS: i64 = 30 * 60;

/// The `shim_target` row (§4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShimTarget {
    pub account_ref: String,
    pub stable_identity: String,
    pub generation: u32,
    pub catalog_revision: u64,
    pub last_switched_at: Epoch,
    pub renewed_at: Epoch,
    pub valid_until: Epoch,
    pub reason: String,
}

/// Why the current target is revoked (row 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revocation {
    OptOut,
    Hidden,
    Removed,
    GenerationChanged,
    IdentityUnverified,
    AutomationSuspended,
}

/// A routing candidate: its view plus the binding the target row would record.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub view: UnitView,
    pub stable_identity: String,
    pub generation: u32,
}

/// The current target as the coordinator sees it now.
#[derive(Debug, Clone, PartialEq)]
pub struct Current<'a> {
    pub target: &'a ShimTarget,
    /// `Some` when row 1 applies.
    pub revoked: Option<Revocation>,
    /// The target's unit; `fresh` is the §3.5 verdict, including the latest attempt.
    pub view: &'a UnitView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Revoked = 1,
    Stale = 2,
    HardBlocked = 3,
    LowDwellElapsed = 4,
    LowWithinDwell = 5,
    Healthy = 6,
    /// No target and at least one routing-eligible unit.
    Set = 7,
    /// No target and no routing-eligible unit.
    Idle = 8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub row: Row,
    /// The new `shim_target` row, or `None` = clear.
    pub target: Option<ShimTarget>,
    /// Log event (`switch.revoked`, `switch.stale`, `switch.blocked`, `switch.low`, `switch.set`).
    pub log: Option<&'static str>,
}

/// §4.3 hard-blocked: 5h == 0, rate limit, usage false or null, weekly ≤ floor.
pub fn hard_blocked(u: &UnitView, s: &Settings) -> bool {
    let r = &u.restrictions;
    u.five_hour.valid_remaining().is_some_and(|f| f <= 0.0)
        || r.rate_limit_reached_type.is_some()
        || (u.provider == crate::model::Provider::Codex && r.ordinary_usage_allowed != Some(true))
        || u.weekly
            .valid_remaining()
            .is_some_and(|w| w <= s.weekly_floor)
}

/// Best routing-eligible candidate by the §4.2 order.
pub fn rank_spec<'c>(cands: &[&'c Candidate], now: Epoch, s: &Settings) -> Option<&'c Candidate> {
    let views: Vec<&UnitView> = cands.iter().map(|c| &c.view).collect();
    let first = ranking::rank(&views, now, s).into_iter().next()?;
    cands.iter().find(|c| c.view.id == first.id).copied()
}

/// Decision with the §4.2 ranking.
pub fn decide(
    current: Option<Current<'_>>,
    candidates: &[Candidate],
    catalog_revision: u64,
    now: Epoch,
    s: &Settings,
) -> Decision {
    decide_with(current, candidates, catalog_revision, now, s, rank_spec)
}

/// Decision table, evaluated top-down; the first matching row wins. `best` picks among
/// routing-eligible candidates (the V8 harness passes a baseline ranking here).
pub fn decide_with<F>(
    current: Option<Current<'_>>,
    candidates: &[Candidate],
    catalog_revision: u64,
    now: Epoch,
    s: &Settings,
    best: F,
) -> Decision
where
    F: for<'c> Fn(&[&'c Candidate], Epoch, &Settings) -> Option<&'c Candidate>,
{
    let eligible: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| eligibility::routing(&c.view, s, RoutingAction::AutoSwitch).is_ok())
        .collect();
    let make = |c: &Candidate, prev: Option<&ShimTarget>, reason: &str| {
        let last_switched_at = match prev {
            Some(p) if p.account_ref == c.view.id => p.last_switched_at,
            _ => now,
        };
        ShimTarget {
            account_ref: c.view.id.clone(),
            stable_identity: c.stable_identity.clone(),
            generation: c.generation,
            catalog_revision,
            last_switched_at,
            renewed_at: now,
            valid_until: now + VALID_FOR_SECS,
            reason: reason.to_string(),
        }
    };
    let Some(cur) = current else {
        return match best(&eligible, now, s) {
            Some(c) => Decision {
                row: Row::Set,
                target: Some(make(c, None, "set")),
                log: Some("switch.set"),
            },
            None => Decision {
                row: Row::Idle,
                target: None,
                log: None,
            },
        };
    };
    let renew = |row: Row| {
        let mut t = cur.target.clone();
        // A renewal re-binds the row to the catalog it was decided on; the shim requires
        // `shim_target.catalogRevision == catalog.revision` (§4.3). `lastSwitchedAt` is kept.
        t.catalog_revision = catalog_revision;
        t.renewed_at = now;
        t.valid_until = now + VALID_FOR_SECS;
        Decision {
            row,
            target: Some(t),
            log: None,
        }
    };
    let replace = |row: Row, log: &'static str, pool: &[&Candidate]| Decision {
        row,
        target: best(pool, now, s).map(|c| make(c, Some(cur.target), log)),
        log: Some(log),
    };
    if cur.revoked.is_some() {
        return replace(Row::Revoked, "switch.revoked", &eligible);
    }
    if !cur.view.fresh {
        return replace(Row::Stale, "switch.stale", &eligible);
    }
    if hard_blocked(cur.view, s) {
        return replace(Row::HardBlocked, "switch.blocked", &eligible);
    }
    let low = cur
        .view
        .five_hour
        .valid_remaining()
        .is_some_and(|f| f > 0.0 && f <= s.switch_floor);
    if low {
        if now - cur.target.last_switched_at >= s.dwell_secs {
            let others: Vec<&Candidate> = eligible
                .iter()
                .filter(|c| c.view.id != cur.target.account_ref)
                .copied()
                .collect();
            if let Some(c) = best(&others, now, s) {
                return Decision {
                    row: Row::LowDwellElapsed,
                    target: Some(make(c, Some(cur.target), "switch.low")),
                    log: Some("switch.low"),
                };
            }
            return renew(Row::LowDwellElapsed);
        }
        return renew(Row::LowWithinDwell);
    }
    renew(Row::Healthy)
}
