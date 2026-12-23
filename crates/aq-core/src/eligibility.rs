//! Eligibility (SPEC 5.1 §3.4 restriction table, §4.1): advisory, routing and reset.

use crate::model::{CreditList, FieldState, ProfileKind, Provider, Settings, UnitView};
use serde::{Deserialize, Serialize};

/// Why a unit is not eligible. The variant order is the tie-break for "most frequent exclusion"
/// (§4.2 rule 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exclusion {
    Stale,
    IdentityUnverified,
    Hidden,
    UsageNotAllowed,
    UsagePermissionUnknown,
    RateLimited,
    SpendCap,
    InvalidWindow,
    NoValidWindow,
    FiveHourNotAvailable,
    FiveHourAtFloor,
    WeeklyNotAvailable,
    WeeklyAtFloor,
    NotManaged,
    NotOptedIn,
}

impl Exclusion {
    pub fn text(&self) -> &'static str {
        match self {
            Exclusion::Stale => "stale",
            Exclusion::IdentityUnverified => "identity unverified",
            Exclusion::Hidden => "hidden",
            Exclusion::UsageNotAllowed => "usage not allowed",
            Exclusion::UsagePermissionUnknown => "usage permission unknown",
            Exclusion::RateLimited => "rate limited",
            Exclusion::SpendCap => "spend cap",
            Exclusion::InvalidWindow => "invalid window",
            Exclusion::NoValidWindow => "no valid window",
            Exclusion::FiveHourNotAvailable => "5h not available",
            Exclusion::FiveHourAtFloor => "5h at floor",
            Exclusion::WeeklyNotAvailable => "weekly not available",
            Exclusion::WeeklyAtFloor => "weekly at floor",
            Exclusion::NotManaged => "not managed",
            Exclusion::NotOptedIn => "not opted in",
        }
    }
}

/// Flags shown on an advisory-eligible unit (§3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdvisoryFlag {
    UsagePermissionUnknown,
    SpendCap,
}

/// §3.4 restriction table, advisory column (Codex only; Antigravity reports none).
fn advisory_restrictions(u: &UnitView) -> Result<Vec<AdvisoryFlag>, Exclusion> {
    let mut flags = Vec::new();
    if u.provider != Provider::Codex {
        return Ok(flags);
    }
    let r = &u.restrictions;
    match r.ordinary_usage_allowed {
        Some(false) => return Err(Exclusion::UsageNotAllowed),
        None => flags.push(AdvisoryFlag::UsagePermissionUnknown),
        Some(true) => {}
    }
    if r.rate_limit_reached_type.is_some() {
        return Err(Exclusion::RateLimited);
    }
    if r.spend_control_reached == Some(true) {
        if r.ordinary_usage_allowed == Some(true) {
            flags.push(AdvisoryFlag::SpendCap);
        } else {
            return Err(Exclusion::SpendCap);
        }
    }
    Ok(flags)
}

/// Advisory-eligible (badge, `aq pick`): §4.1.
///
/// A declared window must be `valid` to pass its floor: a declared-but-`na` 5h or weekly
/// window excludes the unit (T04 "C weekly N/A never badged"; Owner decision D2/Q2, docs/review/evidence/M1-owner-decisions.md).
pub fn advisory(u: &UnitView, s: &Settings) -> Result<Vec<AdvisoryFlag>, Exclusion> {
    if !u.fresh {
        return Err(Exclusion::Stale);
    }
    if !u.identity_verified {
        return Err(Exclusion::IdentityUnverified);
    }
    if u.hidden {
        return Err(Exclusion::Hidden);
    }
    let flags = advisory_restrictions(u)?;
    let wins = [&u.five_hour, &u.weekly];
    if wins.iter().any(|w| w.state == FieldState::Invalid) {
        return Err(Exclusion::InvalidWindow);
    }
    if !wins.iter().any(|w| w.is_valid()) {
        return Err(Exclusion::NoValidWindow);
    }
    if u.five_hour.is_declared() {
        match u.five_hour.valid_remaining() {
            None => return Err(Exclusion::FiveHourNotAvailable),
            Some(r) if r <= s.switch_floor => return Err(Exclusion::FiveHourAtFloor),
            Some(_) => {}
        }
    }
    if u.weekly.is_declared() {
        match u.weekly.valid_remaining() {
            None => return Err(Exclusion::WeeklyNotAvailable),
            Some(r) if r <= s.weekly_floor => return Err(Exclusion::WeeklyAtFloor),
            Some(_) => {}
        }
    }
    Ok(flags)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutingAction {
    AutoSwitch,
    Wake,
}

/// Routing-eligible (shim target, wake): §4.1 and the routing column of §3.4.
pub fn routing(u: &UnitView, s: &Settings, action: RoutingAction) -> Result<(), Exclusion> {
    advisory(u, s)?;
    if u.provider == Provider::Codex {
        match u.restrictions.ordinary_usage_allowed {
            Some(true) => {}
            Some(false) => return Err(Exclusion::UsageNotAllowed),
            None => return Err(Exclusion::UsagePermissionUnknown),
        }
    }
    if u.profile != ProfileKind::Managed {
        return Err(Exclusion::NotManaged);
    }
    let opted = match action {
        RoutingAction::AutoSwitch => u.opted_in_auto_switch,
        RoutingAction::Wake => u.opted_in_wake,
    };
    if !opted {
        return Err(Exclusion::NotOptedIn);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetExclusion {
    NotCodex,
    NotManaged,
    Hidden,
    IdentityUnverified,
    Stale,
    CliUnsupported,
    CountInvalid,
    NoCredit,
    CreditsMalformed,
    WithheldByRecovery,
}

/// Recovery facts that gate reset (§6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryGate {
    pub recovery_ok: bool,
    pub reset_withheld: bool,
}

impl RecoveryGate {
    pub const OK: Self = Self {
        recovery_ok: true,
        reset_withheld: false,
    };
}

/// Base reset predicate **B** (§4.1). Independent of windows and of the restriction fields.
pub fn reset_base(u: &UnitView, gate: RecoveryGate) -> Result<(), ResetExclusion> {
    if u.provider != Provider::Codex {
        return Err(ResetExclusion::NotCodex);
    }
    if u.profile != ProfileKind::Managed {
        return Err(ResetExclusion::NotManaged);
    }
    if u.hidden {
        return Err(ResetExclusion::Hidden);
    }
    if !u.identity_verified {
        return Err(ResetExclusion::IdentityUnverified);
    }
    if !u.fresh {
        return Err(ResetExclusion::Stale);
    }
    if !u.cli_reset_supported {
        return Err(ResetExclusion::CliUnsupported);
    }
    match u.credits.valid_count() {
        None => return Err(ResetExclusion::CountInvalid),
        Some(0) => return Err(ResetExclusion::NoCredit),
        Some(_) => {}
    }
    if u.credits.credits == CreditList::Malformed {
        return Err(ResetExclusion::CreditsMalformed);
    }
    if !gate.recovery_ok || gate.reset_withheld {
        return Err(ResetExclusion::WithheldByRecovery);
    }
    Ok(())
}
