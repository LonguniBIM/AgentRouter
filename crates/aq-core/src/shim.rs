//! The shim read-snapshot contract (SPEC §4.3), as a pure function.
//!
//! The shim (and `aq run codex`) reads one [`ShimSnapshot`] in one read-only transaction inside an
//! admission (§6.2), after the admission's journal check passed. [`admit`] then says whether it
//! may launch with the target's `CODEX_HOME`; any failure means pass-through.

use crate::freshness::{self, BinaryId, FreshnessContext, PublishedUnitState, StaleReason};
use crate::model::Epoch;
use crate::routing::ShimTarget;

/// `renewedAt ≤ now + 60 s` (§4.3).
pub const RENEWED_SKEW_SECS: i64 = 60;

/// The target's account row, as the snapshot read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShimAccount {
    pub id: String,
    pub provider: String,
    pub managed: bool,
    pub hidden: bool,
    pub stable_identity: String,
    pub active_generation: Option<u32>,
}

/// Everything the contract looks at, read in one transaction (§4.3).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShimSnapshot {
    pub recovery_ok: bool,
    pub automation_suspended: bool,
    pub catalog_revision: u64,
    pub target: Option<ShimTarget>,
    /// The account named by the target, if it is still in the catalog.
    pub account: Option<ShimAccount>,
    /// The active generation has a promoted `generation` row and its directory exists.
    pub generation_dir_exists: bool,
    /// The auto-switch opt-in of the target's unit.
    pub opted_in: bool,
    /// The target's published `unit_state` row.
    pub unit: Option<PublishedUnitState>,
    /// The identity the unit's last successful read observed (`info.identity`); `None` =
    /// unverified.
    pub observed_identity: Option<String>,
}

/// Why the shim passes through. Logged by nobody (the shim never writes); tests and
/// `AQ_SHIM_EXPLAIN` show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassReason {
    NoTarget,
    RecoveryPending,
    AutomationSuspended,
    RevisionChanged,
    AccountMissing,
    NotCodex,
    NotManaged,
    Hidden,
    NotOptedIn,
    GenerationChanged,
    GenerationMissing,
    IdentityMismatch,
    IdentityUnverified,
    Expired,
    RenewedInFuture,
    Stale(StaleReason),
    FiveHourNotPositive,
    BinaryMissing,
    BinaryChanged,
    VersionNotWrapped,
}

impl PassReason {
    pub fn code(&self) -> String {
        match self {
            PassReason::Stale(r) => format!("stale:{}", r.code()),
            other => {
                let s = format!("{other:?}");
                let mut out = String::new();
                for (i, c) in s.chars().enumerate() {
                    if c.is_ascii_uppercase() {
                        if i > 0 {
                            out.push('_');
                        }
                        out.push(c.to_ascii_lowercase());
                    } else {
                        out.push(c);
                    }
                }
                out
            }
        }
    }
}

/// Binary ids are equal when the path matches without case and size and mtime are equal.
pub fn same_binary(a: &BinaryId, b: &BinaryId) -> bool {
    a.size == b.size && a.mtime == b.mtime && a.path.eq_ignore_ascii_case(&b.path)
}

/// §4.3: the target may be used only if every condition holds. `binary` is the real binary's
/// current id (`None` when it cannot be read); `wraps(version)` is the capability matrix's
/// "Shim wraps" for that Codex version (§6.3).
pub fn admit(
    s: &ShimSnapshot,
    now: Epoch,
    binary: Option<&BinaryId>,
    wraps: impl Fn(&str) -> bool,
) -> Result<(), PassReason> {
    if !s.recovery_ok {
        return Err(PassReason::RecoveryPending);
    }
    if s.automation_suspended {
        return Err(PassReason::AutomationSuspended);
    }
    let t = s.target.as_ref().ok_or(PassReason::NoTarget)?;
    if t.catalog_revision != s.catalog_revision {
        return Err(PassReason::RevisionChanged);
    }
    let a = s.account.as_ref().ok_or(PassReason::AccountMissing)?;
    if a.id != t.account_ref {
        return Err(PassReason::AccountMissing);
    }
    if a.provider != "codex" {
        return Err(PassReason::NotCodex);
    }
    if !a.managed {
        return Err(PassReason::NotManaged);
    }
    if a.active_generation != Some(t.generation) {
        return Err(PassReason::GenerationChanged);
    }
    if !s.generation_dir_exists {
        return Err(PassReason::GenerationMissing);
    }
    if a.hidden {
        return Err(PassReason::Hidden);
    }
    if !s.opted_in {
        return Err(PassReason::NotOptedIn);
    }
    if a.stable_identity != t.stable_identity {
        return Err(PassReason::IdentityMismatch);
    }
    if s.observed_identity.as_deref() != Some(a.stable_identity.as_str()) {
        return Err(PassReason::IdentityUnverified);
    }
    if now >= t.valid_until {
        return Err(PassReason::Expired);
    }
    if t.renewed_at > now + RENEWED_SKEW_SECS {
        return Err(PassReason::RenewedInFuture);
    }
    let ctx = FreshnessContext {
        active_generation: t.generation,
        catalog_revision: s.catalog_revision,
        recovery_ok: s.recovery_ok,
    };
    freshness::evaluate(s.unit.as_ref(), &ctx, now).map_err(PassReason::Stale)?;
    let row = s.unit.as_ref().expect("fresh implies a row");
    let five = row
        .values
        .as_ref()
        .and_then(|v| v.five_hour.valid_remaining());
    if !five.is_some_and(|f| f > 0.0) {
        return Err(PassReason::FiveHourNotPositive);
    }
    let current = binary.ok_or(PassReason::BinaryMissing)?;
    let observed = row.binary_id.as_ref().expect("fresh implies a binary id");
    if !same_binary(current, observed) {
        return Err(PassReason::BinaryChanged);
    }
    let version = row.cli_version.as_deref().unwrap_or_default();
    if !wraps(version) {
        return Err(PassReason::VersionNotWrapped);
    }
    Ok(())
}
