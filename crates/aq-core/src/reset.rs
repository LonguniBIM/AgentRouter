//! Codex reset ledger (SPEC 5.1 §5.8, §4.1 claimable/dispatchable, §6.6 reset states). Pure:
//! the store (M3/M7) enforces the same rules with constraints; nothing here calls a provider.
//! Reset stays disabled until V7 passes.

use crate::model::{Credit, Epoch};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetState {
    Claimed,
    Dispatched,
    Done,
    DoneNoDebit,
    Quarantined,
    Acknowledged,
    Aborted,
}

impl ResetState {
    /// States that block a new claim for the identity (§4.1 claimable).
    pub fn blocks_claim(&self) -> bool {
        matches!(self, Self::Claimed | Self::Dispatched | Self::Quarantined)
    }
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Done | Self::DoneNoDebit | Self::Acknowledged | Self::Aborted
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderOutcome {
    Reset,
    AlreadyRedeemed,
    NoCredit,
    NothingToReset,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OperatorAssertion {
    #[serde(rename = "believe used")]
    BelieveUsed,
    #[serde(rename = "believe not used")]
    BelieveNotUsed,
    #[serde(rename = "don't know")]
    DontKnow,
}

/// Snapshot S (step 1): what the dialog was built from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub available_count: u64,
    pub credits: Vec<Credit>,
    /// Whole percent shown in the dialog.
    pub five_hour_pct: Option<i64>,
    pub weekly_pct: Option<i64>,
    pub five_hour_resets_at: Option<Epoch>,
    pub weekly_resets_at: Option<Epoch>,
    pub identity: String,
    pub generation: u32,
    pub binary_id: String,
    pub cli_version: String,
    pub capability: bool,
    pub observed_at: Epoch,
}

impl Snapshot {
    /// Step 4: S′ must equal S on every compared field (not `observedAt`).
    pub fn matches(&self, other: &Snapshot) -> bool {
        self.available_count == other.available_count
            && self.credits == other.credits
            && self.five_hour_pct == other.five_hour_pct
            && self.weekly_pct == other.weekly_pct
            && self.five_hour_resets_at == other.five_hour_resets_at
            && self.weekly_resets_at == other.weekly_resets_at
            && self.identity == other.identity
            && self.generation == other.generation
            && self.binary_id == other.binary_id
            && self.cli_version == other.cli_version
            && self.capability == other.capability
    }
}

/// A reset `action` row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResetRow {
    pub id: String,
    pub identity: String,
    pub generation: u32,
    pub idempotency_key: String,
    pub credit_id: Option<String>,
    pub observed: Snapshot,
    pub creator_epoch: Epoch,
    pub confirmation_token: String,
    pub state: ResetState,
    pub provider_outcome: Option<ProviderOutcome>,
    pub operator_assertion: Option<OperatorAssertion>,
    pub created_at: Epoch,
    pub dispatched_at: Option<Epoch>,
    pub updated_at: Epoch,
    /// The intent follows an acknowledged unknown; its dialog needed the extra checkbox.
    pub after_acknowledged_unknown: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Base predicate B failed.
    BaseFailed,
    /// The identity has a row in `claimed`, `dispatched` or `quarantined`.
    NotClaimable,
    /// A terminal row exists and S was observed before it completed (step 11).
    NeedsFreshRead,
    /// After an acknowledged unknown the extra checkbox was not ticked (step 10).
    ExtraConfirmationMissing,
    /// The guarded update would change no row.
    NotDispatchable,
    /// S′ differs from S (step 4): `aborted`, confirm again from S′.
    SnapshotChanged,
    /// Admission journal check failed: `aborted`, nothing sent.
    AdmissionFailed,
    /// The row is not in a state that allows the step.
    WrongState,
}

/// §4.1 claimable(identity) = B and no row in `claimed`, `dispatched` or `quarantined`.
pub fn claimable(base_ok: bool, identity: &str, rows: &[ResetRow]) -> bool {
    base_ok
        && !rows
            .iter()
            .any(|r| r.identity == identity && r.state.blocks_claim())
}

/// §4.1/§5.8 step 4 dispatchable(r): B, r `claimed`, created by this process with the dialog's
/// token, and r is the identity's only row in `claimed`, `dispatched` or `quarantined`.
pub fn dispatchable(
    base_ok: bool,
    row: &ResetRow,
    rows: &[ResetRow],
    epoch: Epoch,
    token: &str,
) -> bool {
    base_ok
        && row.state == ResetState::Claimed
        && row.creator_epoch == epoch
        && row.confirmation_token == token
        && rows
            .iter()
            .filter(|r| r.identity == row.identity && r.state.blocks_claim())
            .all(|r| r.id == row.id)
}

/// Inputs of step 3 (claim). Identifiers are generated by the caller (UUIDs in M7).
#[derive(Debug, Clone, PartialEq)]
pub struct ClaimRequest {
    pub id: String,
    pub idempotency_key: String,
    pub confirmation_token: String,
    pub creator_epoch: Epoch,
    pub snapshot: Snapshot,
    pub extra_checkbox: bool,
    pub now: Epoch,
}

/// Step 3 (with steps 10 and 11). Returns the new `claimed` row.
pub fn claim(base_ok: bool, req: ClaimRequest, rows: &[ResetRow]) -> Result<ResetRow, Refusal> {
    let identity = req.snapshot.identity.clone();
    if !base_ok {
        return Err(Refusal::BaseFailed);
    }
    if !claimable(base_ok, &identity, rows) {
        return Err(Refusal::NotClaimable);
    }
    let mine = || rows.iter().filter(|r| r.identity == identity);
    // Step 11: a fresh read observed after the latest terminal row completed.
    if let Some(last) = mine()
        .filter(|r| r.state.is_terminal() && r.state != ResetState::Aborted)
        .map(|r| r.updated_at)
        .max()
        && req.snapshot.observed_at <= last
    {
        return Err(Refusal::NeedsFreshRead);
    }
    // Step 10: after an acknowledged unknown, the extra checkbox.
    let after_ack = mine().any(|r| r.state == ResetState::Acknowledged);
    if after_ack && !req.extra_checkbox {
        return Err(Refusal::ExtraConfirmationMissing);
    }
    let credit_id = req
        .snapshot
        .credits
        .iter()
        .find(|c| c.status == "available")
        .map(|c| c.id.clone());
    Ok(ResetRow {
        id: req.id,
        identity,
        generation: req.snapshot.generation,
        idempotency_key: req.idempotency_key,
        credit_id,
        observed: req.snapshot,
        creator_epoch: req.creator_epoch,
        confirmation_token: req.confirmation_token,
        state: ResetState::Claimed,
        provider_outcome: None,
        operator_assertion: None,
        created_at: req.now,
        dispatched_at: None,
        updated_at: req.now,
        after_acknowledged_unknown: after_ack,
    })
}

/// Step 4: revalidate with S′. On failure the row becomes `aborted`.
pub fn revalidate(
    row: &mut ResetRow,
    base_ok: bool,
    s_prime: &Snapshot,
    rows: &[ResetRow],
    epoch: Epoch,
    token: &str,
    now: Epoch,
) -> Result<(), Refusal> {
    let result = if !dispatchable(base_ok, row, rows, epoch, token) {
        Err(Refusal::NotDispatchable)
    } else if !row.observed.matches(s_prime) {
        Err(Refusal::SnapshotChanged)
    } else {
        Ok(())
    };
    if result.is_err() && row.state == ResetState::Claimed {
        row.state = ResetState::Aborted;
        row.updated_at = now;
    }
    result
}

/// Step 5: inside an admission. `UPDATE … SET state='dispatched' WHERE id AND state='claimed'
/// AND creatorEpoch AND confirmationToken`. Continue (send) only on `Ok`.
pub fn mark_dispatched(
    row: &mut ResetRow,
    admission_ok: bool,
    epoch: Epoch,
    token: &str,
    now: Epoch,
) -> Result<(), Refusal> {
    if row.state != ResetState::Claimed
        || row.creator_epoch != epoch
        || row.confirmation_token != token
    {
        return Err(Refusal::NotDispatchable);
    }
    if !admission_ok {
        row.state = ResetState::Aborted;
        row.updated_at = now;
        return Err(Refusal::AdmissionFailed);
    }
    row.state = ResetState::Dispatched;
    row.dispatched_at = Some(now);
    row.updated_at = now;
    Ok(())
}

/// The response to the consume call, as the adapter classified it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallResult {
    Outcome(ProviderOutcome),
    /// Timeout, transport error or malformed response.
    Ambiguous,
}

/// Steps 6 and 8: terminal outcomes come only from the response.
pub fn on_response(row: &mut ResetRow, result: CallResult, now: Epoch) -> Result<(), Refusal> {
    if row.state != ResetState::Dispatched {
        return Err(Refusal::WrongState);
    }
    let (state, outcome) = match result {
        CallResult::Outcome(o @ (ProviderOutcome::Reset | ProviderOutcome::AlreadyRedeemed)) => {
            (ResetState::Done, o)
        }
        CallResult::Outcome(o @ (ProviderOutcome::NoCredit | ProviderOutcome::NothingToReset)) => {
            (ResetState::DoneNoDebit, o)
        }
        CallResult::Outcome(ProviderOutcome::Unknown) | CallResult::Ambiguous => {
            (ResetState::Quarantined, ProviderOutcome::Unknown)
        }
    };
    row.state = state;
    row.provider_outcome = Some(outcome);
    row.updated_at = now;
    Ok(())
}

/// Step 7: at restart, `claimed` → `aborted`, `dispatched` → `quarantined` (outcome unknown).
pub fn restart(row: &mut ResetRow, now: Epoch) {
    match row.state {
        ResetState::Claimed => {
            row.state = ResetState::Aborted;
            row.updated_at = now;
        }
        ResetState::Dispatched => {
            row.state = ResetState::Quarantined;
            row.provider_outcome = Some(ProviderOutcome::Unknown);
            row.updated_at = now;
        }
        _ => {}
    }
}

/// Step 9: Acknowledge. `providerOutcome` stays `unknown`.
pub fn acknowledge(
    row: &mut ResetRow,
    assertion: OperatorAssertion,
    now: Epoch,
) -> Result<(), Refusal> {
    if row.state != ResetState::Quarantined {
        return Err(Refusal::WrongState);
    }
    row.state = ResetState::Acknowledged;
    row.operator_assertion = Some(assertion);
    row.updated_at = now;
    Ok(())
}

/// §6.6 CHECK table: allowed (`state`, `providerOutcome`, `operatorAssertion`) combinations.
pub fn row_is_consistent(row: &ResetRow) -> bool {
    use ProviderOutcome as P;
    use ResetState as S;
    let o = row.provider_outcome;
    let a_ok = (row.state == S::Acknowledged) == row.operator_assertion.is_some();
    a_ok && match row.state {
        S::Claimed | S::Dispatched | S::Aborted => o.is_none(),
        S::Done => matches!(o, Some(P::Reset | P::AlreadyRedeemed)),
        S::DoneNoDebit => matches!(o, Some(P::NoCredit | P::NothingToReset)),
        S::Quarantined | S::Acknowledged => o == Some(P::Unknown),
    }
}
