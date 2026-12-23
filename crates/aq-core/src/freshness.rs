//! The one freshness rule every process uses (SPEC 5.1 §3.5).

use crate::model::{Epoch, Window};
use serde::{Deserialize, Serialize};

/// Outcome of the latest read attempt of a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttemptStatus {
    Ok,
    Timeout,
    Error,
    Malformed,
    AuthFailure,
    /// The observed `agy` version is not isolation-verified: the profile was not read (A2, §3.2).
    #[serde(rename = "isolation_unverified")]
    IsolationUnverified,
    /// The identity bracket differed from itself or from the bound key: discarded (A2, §3.2).
    #[serde(rename = "identity_changed")]
    IdentityChanged,
}

/// The CLI binary used for a read: path + size + mtime (§3.5).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BinaryId {
    pub path: String,
    pub size: u64,
    pub mtime: i64,
}

/// Values carried by a published row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitValues {
    pub five_hour: Window,
    pub weekly: Window,
}

/// A published `unit_state` row (§3.5, §6.6). Every field is optional here because a reader
/// must treat a missing or malformed field as stale rather than fail.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PublishedUnitState {
    pub observed_at: Option<Epoch>,
    pub attempt_at: Option<Epoch>,
    pub attempt_status: Option<AttemptStatus>,
    pub ttl_seconds: Option<i64>,
    pub generation: Option<u32>,
    pub catalog_revision: Option<u64>,
    pub cli_version: Option<String>,
    pub binary_id: Option<BinaryId>,
    pub producer_epoch: Option<Epoch>,
    pub values: Option<UnitValues>,
}

/// What the reader knows about the catalog and recovery at its own `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreshnessContext {
    pub active_generation: u32,
    pub catalog_revision: u64,
    pub recovery_ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StaleReason {
    NoRow,
    MissingField(String),
    LatestAttemptFailed(AttemptStatus),
    Expired,
    ObservedInFuture,
    GenerationChanged,
    RevisionChanged,
    ResetPassed,
    RecoveryPending,
}

impl StaleReason {
    /// Stable code used in `staleReason` of the CLI contract (§6.5).
    pub fn code(&self) -> &'static str {
        match self {
            StaleReason::NoRow => "no_row",
            StaleReason::MissingField(_) => "missing_field",
            StaleReason::LatestAttemptFailed(_) => "attempt_failed",
            StaleReason::Expired => "expired",
            StaleReason::ObservedInFuture => "observed_in_future",
            StaleReason::GenerationChanged => "generation_changed",
            StaleReason::RevisionChanged => "revision_changed",
            StaleReason::ResetPassed => "reset_passed",
            StaleReason::RecoveryPending => "recovery_pending",
        }
    }
}

/// Clock skew allowed for `observedAt` in the future (§3.5 rule 3).
pub const FUTURE_SKEW_SECS: i64 = 60;

/// `ttlSeconds = 2 × interval_u + timeout_u` (§3.5).
pub fn ttl_seconds(interval_secs: i64, timeout_secs: i64) -> i64 {
    2 * interval_secs + timeout_secs
}

/// §3.5 rules 1–6, in order. `Ok(())` = fresh.
pub fn evaluate(
    row: Option<&PublishedUnitState>,
    ctx: &FreshnessContext,
    now: Epoch,
) -> Result<(), StaleReason> {
    let row = row.ok_or(StaleReason::NoRow)?;
    let missing = |f: &str| StaleReason::MissingField(f.to_string());
    let observed_at = row.observed_at.ok_or_else(|| missing("observedAt"))?;
    row.attempt_at.ok_or_else(|| missing("attemptAt"))?;
    let status = row.attempt_status.ok_or_else(|| missing("attemptStatus"))?;
    let ttl = row
        .ttl_seconds
        .filter(|t| *t > 0)
        .ok_or_else(|| missing("ttlSeconds"))?;
    let generation = row.generation.ok_or_else(|| missing("generation"))?;
    let revision = row
        .catalog_revision
        .ok_or_else(|| missing("catalogRevision"))?;
    row.cli_version
        .as_ref()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| missing("cliVersion"))?;
    row.binary_id.as_ref().ok_or_else(|| missing("binaryId"))?;
    row.producer_epoch.ok_or_else(|| missing("producerEpoch"))?;
    let values = row.values.as_ref().ok_or_else(|| missing("values"))?;
    // 2
    if status != AttemptStatus::Ok {
        return Err(StaleReason::LatestAttemptFailed(status));
    }
    // 3
    if observed_at > now + FUTURE_SKEW_SECS {
        return Err(StaleReason::ObservedInFuture);
    }
    if now - observed_at > ttl {
        return Err(StaleReason::Expired);
    }
    // 4
    if generation != ctx.active_generation {
        return Err(StaleReason::GenerationChanged);
    }
    if revision != ctx.catalog_revision {
        return Err(StaleReason::RevisionChanged);
    }
    // 5
    let passed = |w: &Window| w.resets_at.is_some_and(|r| r < now);
    if passed(&values.five_hour) || passed(&values.weekly) {
        return Err(StaleReason::ResetPassed);
    }
    // 6
    if !ctx.recovery_ok {
        return Err(StaleReason::RecoveryPending);
    }
    Ok(())
}
