//! Wake gate state machine (SPEC 5.1 §5.6 W1–W9). Pure: the store (M3) persists each
//! transition as one conditional SQL statement; this module decides which transition applies.
//! The capability stays disabled until V3–V5 pass (§0); nothing here sends anything.

use crate::model::Epoch;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateState {
    Open,
    InFlight,
    Blocked,
    Suspended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuspendReason {
    UnresolvedOutcome,
    Ineffective,
    ProviderContradiction,
    RecoveryIncomplete,
    RecoveryInFlight,
    RecoveryReconfirm,
}

impl SuspendReason {
    pub fn is_recovery(&self) -> bool {
        matches!(
            self,
            Self::RecoveryIncomplete | Self::RecoveryInFlight | Self::RecoveryReconfirm
        )
    }
}

/// The `wake_gate` row (W3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeGate {
    pub state: GateState,
    pub attempt_id: Option<String>,
    pub window_end: Option<Epoch>,
    pub dispatch_boot_id: Option<String>,
    /// `GetTickCount64` at the send boundary, in milliseconds.
    pub dispatch_tick: Option<u64>,
    pub suspend_reason: Option<SuspendReason>,
}

impl WakeGate {
    /// Created `open` when the unit is added.
    pub fn new() -> Self {
        Self {
            state: GateState::Open,
            attempt_id: None,
            window_end: None,
            dispatch_boot_id: None,
            dispatch_tick: None,
            suspend_reason: None,
        }
    }
}

impl Default for WakeGate {
    fn default() -> Self {
        Self::new()
    }
}

/// Wake `action` row states (§6.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeRowState {
    Claimed,
    Dispatched,
    Done,
    Ineffective,
    Unknown,
    Aborted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Transition {
    G1,
    G2,
    G3,
    G4,
    G5,
    G6,
    G7,
    G8,
    G9,
}

/// A transition whose conditional statement would change no row: the step stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoRowChanged {
    pub transition: Transition,
    pub gate: GateState,
}

/// Instant on both clocks (W7). `tick_ms` is `GetTickCount64`, valid only within `boot_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instant {
    pub wall: Epoch,
    pub boot_id: String,
    pub tick_ms: u64,
}

fn require(gate: &WakeGate, from: GateState, t: Transition) -> Result<(), NoRowChanged> {
    if gate.state == from {
        Ok(())
    } else {
        Err(NoRowChanged {
            transition: t,
            gate: gate.state,
        })
    }
}

fn require_row(
    row: WakeRowState,
    from: WakeRowState,
    gate: &WakeGate,
    t: Transition,
) -> Result<(), NoRowChanged> {
    if row == from {
        Ok(())
    } else {
        Err(NoRowChanged {
            transition: t,
            gate: gate.state,
        })
    }
}

/// The wake `action` row fields this machine owns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeAction {
    pub id: String,
    pub unit: String,
    pub state: WakeRowState,
    pub generation: u32,
    pub identity: String,
    pub binary_id: String,
    pub cli_version: String,
}

/// W6 step 2: G1 together with inserting the `claimed` row, in one transaction.
pub fn claim(gate: &mut WakeGate, action: WakeAction) -> Result<WakeAction, NoRowChanged> {
    require(gate, GateState::Open, Transition::G1)?;
    gate.state = GateState::InFlight;
    gate.attempt_id = Some(action.id.clone());
    Ok(WakeAction {
        state: WakeRowState::Claimed,
        ..action
    })
}

/// G2: a `claimed` row ends `aborted`; nothing was sent (send boundary).
pub fn abort_claimed(gate: &mut WakeGate, action: &mut WakeAction) -> Result<(), NoRowChanged> {
    require(gate, GateState::InFlight, Transition::G2)?;
    require_row(action.state, WakeRowState::Claimed, gate, Transition::G2)?;
    action.state = WakeRowState::Aborted;
    gate.state = GateState::Open;
    Ok(())
}

/// W6 step 4 send boundary: commit `dispatched` with boot id and tick **before** the spawn.
pub fn mark_dispatched(
    gate: &mut WakeGate,
    action: &mut WakeAction,
    at: &Instant,
) -> Result<(), NoRowChanged> {
    require(gate, GateState::InFlight, Transition::G1)?;
    require_row(action.state, WakeRowState::Claimed, gate, Transition::G1)?;
    action.state = WakeRowState::Dispatched;
    gate.dispatch_boot_id = Some(at.boot_id.clone());
    gate.dispatch_tick = Some(at.tick_ms);
    Ok(())
}

/// Recorded completion signal of one CLI version (W2): exit code 0 plus a non-empty final
/// assistant message in the recorded format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionSignal {
    pub exit_code: i32,
    /// Prefix the final message must start with ("" = any non-empty message).
    pub final_message_prefix: String,
}

/// What the child did, as the runtime observed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildResult {
    /// `None` when killed (hard timeout) or crashed.
    pub exit_code: Option<i32>,
    pub killed: bool,
    pub final_message: Option<String>,
}

impl CompletionSignal {
    pub fn present_in(&self, r: &ChildResult) -> bool {
        !r.killed
            && r.exit_code == Some(self.exit_code)
            && r.final_message.as_deref().is_some_and(|m| {
                !m.trim().is_empty() && m.starts_with(self.final_message_prefix.as_str())
            })
    }
}

/// Post-wake reads (up to two, 30 s apart).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostRead {
    /// Window active with this provider-reported end (`resetsAt` / `reset_time`).
    Active {
        window_end: Epoch,
    },
    StillIdle,
    /// The read failed or could not tell.
    Unreadable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeOutcome {
    Done { window_end: Epoch },
    Ineffective,
    Unknown,
}

/// W5. A missing signal (any reason) → `unknown`. With the signal: the first read that shows
/// the window active → `done`; both still idle → `ineffective`. Reads that cannot tell leave
/// the outcome `unknown` (Owner decision D2/Q3, docs/review/evidence/M1-owner-decisions.md).
pub fn classify(
    signal: Option<&CompletionSignal>,
    child: &ChildResult,
    reads: &[PostRead],
) -> WakeOutcome {
    let Some(sig) = signal else {
        return WakeOutcome::Unknown;
    };
    if !sig.present_in(child) {
        return WakeOutcome::Unknown;
    }
    let reads = &reads[..reads.len().min(2)];
    if let Some(PostRead::Active { window_end }) =
        reads.iter().find(|r| matches!(r, PostRead::Active { .. }))
    {
        return WakeOutcome::Done {
            window_end: *window_end,
        };
    }
    if !reads.is_empty() && reads.iter().all(|r| *r == PostRead::StillIdle) {
        return WakeOutcome::Ineffective;
    }
    WakeOutcome::Unknown
}

/// Side effect the caller must apply after a completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    /// W5: turn wake off for this CLI version in the local capability overrides; log it.
    DisableWakeForVersion,
}

/// W6 step 5: G3, G4 or G5 with the row's final state.
pub fn complete(
    gate: &mut WakeGate,
    action: &mut WakeAction,
    outcome: WakeOutcome,
) -> Result<Effect, NoRowChanged> {
    let t = match outcome {
        WakeOutcome::Done { .. } => Transition::G3,
        WakeOutcome::Unknown => Transition::G4,
        WakeOutcome::Ineffective => Transition::G5,
    };
    require(gate, GateState::InFlight, t)?;
    require_row(action.state, WakeRowState::Dispatched, gate, t)?;
    Ok(match outcome {
        WakeOutcome::Done { window_end } => {
            action.state = WakeRowState::Done;
            gate.state = GateState::Blocked;
            gate.window_end = Some(window_end);
            Effect::None
        }
        WakeOutcome::Unknown => {
            action.state = WakeRowState::Unknown;
            gate.state = GateState::Suspended;
            gate.suspend_reason = Some(SuspendReason::UnresolvedOutcome);
            Effect::None
        }
        WakeOutcome::Ineffective => {
            action.state = WakeRowState::Ineffective;
            gate.state = GateState::Suspended;
            gate.suspend_reason = Some(SuspendReason::Ineffective);
            Effect::DisableWakeForVersion
        }
    })
}

/// W6 step 6, at restart: `claimed` → `aborted` + G2; `dispatched` → `unknown` + G4.
pub fn restart(gate: &mut WakeGate, action: &mut WakeAction) -> Result<(), NoRowChanged> {
    match action.state {
        WakeRowState::Claimed => abort_claimed(gate, action),
        WakeRowState::Dispatched => complete(gate, action, WakeOutcome::Unknown).map(|_| ()),
        _ => Ok(()),
    }
}

pub const MIN_WINDOW_TICK_MS: u64 = 290 * 60 * 1000;
pub const WINDOW_END_SLACK_SECS: i64 = 120;
pub const DRIFT_LOG_SECS: i64 = 120;

/// What a fresh two-read idle confirmation does to a `blocked` gate (G6/G7, W7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleEffect {
    /// G6: the gate opens.
    Opened,
    /// G7: `suspended` (`provider_contradiction`).
    Contradiction,
    /// Neither: the wall clock says the window cannot have ended yet; nothing changes.
    NoChange,
}

/// G6/G7 on a provider-reported two-read idle. `reads` are the wall times of both reads; `now`
/// is the instant of the second. Within the boot of the dispatch, the tick must show ≥ 290 min
/// since dispatch, otherwise the provider contradicts A2 (G7). G6 also needs both reads at
/// `wall ≥ windowEnd − 120 s`. Across boots the tick check is skipped.
pub fn on_idle_confirmed(
    gate: &mut WakeGate,
    reads: [Epoch; 2],
    now: &Instant,
) -> Result<IdleEffect, NoRowChanged> {
    require(gate, GateState::Blocked, Transition::G6)?;
    let same_boot = gate.dispatch_boot_id.as_deref() == Some(now.boot_id.as_str());
    if same_boot {
        let since = now
            .tick_ms
            .saturating_sub(gate.dispatch_tick.unwrap_or(u64::MAX));
        if gate.dispatch_tick.is_none() || since < MIN_WINDOW_TICK_MS {
            gate.state = GateState::Suspended;
            gate.suspend_reason = Some(SuspendReason::ProviderContradiction);
            return Ok(IdleEffect::Contradiction);
        }
    }
    let end = gate.window_end.unwrap_or(i64::MAX);
    if reads
        .iter()
        .all(|w| *w >= end.saturating_sub(WINDOW_END_SLACK_SECS))
    {
        gate.state = GateState::Open;
        gate.suspend_reason = None;
        return Ok(IdleEffect::Opened);
    }
    Ok(IdleEffect::NoChange)
}

/// Wall-vs-tick drift within one boot, in seconds (logged only when > 120 s; W7).
pub fn clock_drift(a: &Instant, b: &Instant) -> Option<i64> {
    if a.boot_id != b.boot_id {
        return None;
    }
    let wall = b.wall - a.wall;
    let tick = (b.tick_ms as i64 - a.tick_ms as i64) / 1000;
    Some(wall - tick)
}

/// What the card shows after "Wake paused: " (W8).
pub fn suspend_text(reason: SuspendReason) -> &'static str {
    match reason {
        SuspendReason::UnresolvedOutcome => "outcome unknown",
        SuspendReason::Ineffective => "no window started",
        SuspendReason::ProviderContradiction => "idle too soon",
        SuspendReason::RecoveryIncomplete
        | SuspendReason::RecoveryInFlight
        | SuspendReason::RecoveryReconfirm => "state recovered",
    }
}

/// Dialog text for W8 re-enable, per reason.
pub fn reenable_dialog_text(reason: SuspendReason) -> &'static str {
    match reason {
        SuspendReason::UnresolvedOutcome
        | SuspendReason::RecoveryIncomplete
        | SuspendReason::RecoveryInFlight
        | SuspendReason::RecoveryReconfirm => {
            "A previous wake request may still be counted by the provider. Waking again can start a window at an unplanned time or use quota twice."
        }
        SuspendReason::Ineffective => "The last wake request finished but did not start a window.",
        SuspendReason::ProviderContradiction => {
            "The provider reported the window idle sooner than a window can last."
        }
    }
}

/// The record W8 logs: the dialog's text and the user's choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReenableLog {
    pub text: &'static str,
    pub choice_yes: bool,
}

/// G8: only the user turning Wake on again (dialog defaults to No). Returns the log record.
pub fn reenable(gate: &mut WakeGate, choice_yes: bool) -> Result<ReenableLog, NoRowChanged> {
    require(gate, GateState::Suspended, Transition::G8)?;
    let text = reenable_dialog_text(
        gate.suspend_reason
            .unwrap_or(SuspendReason::UnresolvedOutcome),
    );
    if choice_yes {
        gate.state = GateState::Open;
        gate.suspend_reason = None;
    }
    Ok(ReenableLog { text, choice_yes })
}

/// G9: recovery normalization (§6.7), from any state.
pub fn recovery_suspend(gate: &mut WakeGate, reason: SuspendReason) {
    debug_assert!(reason.is_recovery());
    gate.state = GateState::Suspended;
    gate.suspend_reason = Some(reason);
}

/// W6 step 1 trigger inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TriggerInput {
    pub at_app_start: bool,
    /// Local hour 0–23.
    pub local_hour: u8,
    pub working_hours: (u8, u8),
    pub opted_in: bool,
    pub routing_eligible: bool,
    pub weekly_remaining: Option<f64>,
    pub gate: GateState,
    pub has_completion_signal: bool,
    pub wake_enabled_for_version: bool,
}

/// W6 step 1 (default working hours 07–23).
pub fn should_trigger(t: &TriggerInput) -> bool {
    t.at_app_start
        && t.working_hours.0 <= t.local_hour
        && t.local_hour < t.working_hours.1
        && t.opted_in
        && t.routing_eligible
        && t.weekly_remaining.is_some_and(|w| w >= 5.0)
        && t.gate == GateState::Open
        && t.has_completion_signal
        && t.wake_enabled_for_version
}

/// W6 step 3 re-check inputs, compared with the claimed row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recheck {
    pub routing_eligible: bool,
    pub opted_in: bool,
    pub in_working_hours: bool,
    pub fresh: bool,
    pub generation: u32,
    pub identity: String,
    pub binary_id: String,
    pub capability: bool,
}

/// W6 step 3: every check must hold, else the caller aborts with G2.
pub fn recheck_passes(action: &WakeAction, r: &Recheck) -> bool {
    r.routing_eligible
        && r.opted_in
        && r.in_working_hours
        && r.fresh
        && r.generation == action.generation
        && r.identity == action.identity
        && r.binary_id == action.binary_id
        && r.capability
}
