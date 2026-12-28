//! The wake flow (SPEC §5.6): from the trigger at application start to the classified outcome.
//!
//! The rules are `aq_core::wake`, the rows and the send boundary are `aq_store`, the request is
//! `aq_providers::wake`; this module only orders them. It uses the reads the coordinator publishes
//! anyway:
//!
//! 1. [`Runtime::wake_begin`], once per application start, lists the units that may be woken.
//! 2. Every published read of a listed unit goes through [`Runtime::wake_on_read`]: two reads that
//!    confirm idle claim the gate (G1); one that shows a running window ends the unit's turn.
//! 3. A read-only check of the profile runs while the row is `claimed`; then W6 step 3 is checked
//!    again and the request is sent inside an admission, after `dispatched` is committed.
//! 4. The child's result and up to two reads give the outcome (G3, G4 or G5).
//!
//! One request is under way at a time: if a version turns out not to start a window, no second
//! account pays for finding out. The same reads reopen a `blocked` gate (G6) or suspend it (G7),
//! whether or not the unit is listed.

use crate::model::{Unit, provider_name};
use crate::runtime::Runtime;
use aq_core::eligibility::{self, RoutingAction};
use aq_core::freshness::BinaryId;
use aq_core::idle::IdleVerdict;
use aq_core::model::{Epoch, Provider};
use aq_core::wake::{
    self as rules, ChildResult, CompletionSignal, DRIFT_LOG_SECS, GateState, IdleEffect, Instant,
    PostRead, Recheck, SuspendReason, TriggerInput, WakeAction, WakeGate, WakeRowState,
};
use aq_providers::agy::AgyTarget;
use aq_providers::capabilities::{Cli, Matrix, Override, OverrideEntry};
use aq_providers::codex::CodexTarget;
use aq_providers::wake::{self as request, AGY_GROUP, Ready, WakeCommand};
use aq_providers::{Cancel, ReadError};
use aq_store::Result;
use aq_store::actions::{Claim, GateRow, WakeOutcome};
use aq_store::admission::{Dispatch, dispatch_wake};
use aq_store::log::LogEntry;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;

/// Between the two reads that confirm idle: the rule asks for at least 10 s (§3.1).
const CONFIRM_GAP: Duration = Duration::from_secs(12);
/// Confirming reads per unit and start, before it waits for the next start.
const MAX_CONFIRMS: u8 = 3;

/// A unit as the store keys it: (account, group).
type Key = (String, String);

/// The one group of a provider that can be woken (OD-2: Gemini only).
pub fn group(p: Provider) -> &'static str {
    match p {
        Provider::Codex => "",
        Provider::Antigravity => AGY_GROUP,
    }
}

pub(crate) fn cli(p: Provider) -> Cli {
    match p {
        Provider::Codex => Cli::Codex,
        Provider::Antigravity => Cli::Agy,
    }
}

/// Whether wake can be offered for `p` at the version seen: idle detection and wake are both on.
pub fn offered(matrix: &Matrix, p: Provider, version: Option<&str>) -> bool {
    version.is_some_and(|v| {
        let c = matrix.lookup(cli(p), v);
        c.idle && c.wake
    })
}

/// What one successful read said about a unit's 5h window.
#[derive(Debug, Clone)]
pub(crate) struct IdleNote {
    pub key: Key,
    /// `None`: the read failed, or has no 5h window to judge.
    pub verdict: Option<IdleVerdict>,
    /// Wall times of the two reads compared; the same time twice when there was only one.
    pub reads: [Epoch; 2],
}

/// What was claimed, carried to the outcome.
#[derive(Debug, Clone)]
pub struct Attempt {
    id: String,
    key: Key,
    provider: Provider,
    version: String,
    identity: String,
    generation: u32,
    binary: BinaryId,
    signal: CompletionSignal,
}

#[derive(Debug)]
pub enum WakeEvent {
    /// The gap before a confirming read has passed.
    ConfirmDue(Key),
    /// The read-only check of the profile ended; the row is still `claimed`.
    Prepared(Box<Attempt>, std::result::Result<Ready, ReadError>),
    /// The request ended, with the reads after it.
    Finished {
        attempt: Box<Attempt>,
        child: ChildResult,
        /// The profile still reported the claimed identity afterwards.
        same_identity: bool,
        reads: Vec<PostRead>,
    },
}

#[derive(Debug, Default)]
struct Pending {
    confirms: u8,
    /// A confirming read is already scheduled.
    waiting: bool,
}

/// State of the flow in this process. Everything that must survive is in the store.
#[derive(Debug, Default)]
pub struct Flow {
    /// `wake_begin` ran: this runtime belongs to the GUI, the only one that wakes.
    started: bool,
    /// A dialog or a sign-in is open (§6.2): nothing is read, claimed or sent.
    paused: bool,
    pending: BTreeMap<Key, Pending>,
    active: Option<Key>,
    pub(crate) tasks: JoinSet<WakeEvent>,
    drift_logged: HashSet<String>,
}

fn gate_of(g: &GateRow) -> WakeGate {
    let parse = |s: &str| serde_json::Value::String(s.into());
    WakeGate {
        // An unknown state or reason is from a later build: treat it as suspended.
        state: serde_json::from_value(parse(&g.state)).unwrap_or(GateState::Suspended),
        attempt_id: g.attempt_id.clone(),
        window_end: g.window_end,
        dispatch_boot_id: g.dispatch_boot_id.clone(),
        dispatch_tick: g.dispatch_tick,
        suspend_reason: g
            .suspend_reason
            .as_deref()
            .and_then(|r| serde_json::from_value(parse(r)).ok()),
    }
}

/// Why wake is paused for a gate (W8), or `None` when it is not suspended.
pub fn paused_reason(g: &GateRow) -> Option<SuspendReason> {
    let g = gate_of(g);
    (g.state == GateState::Suspended)
        .then(|| g.suspend_reason.unwrap_or(SuspendReason::UnresolvedOutcome))
}

fn binary_text(b: &BinaryId) -> String {
    serde_json::to_string(b).unwrap_or_default()
}

impl Runtime {
    pub(crate) fn wake_log(&self, event: &str, key: &Key, attempt: Option<&str>, outcome: &str) {
        let _ = self.store.log(&LogEntry {
            ts: self.now(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            component: "wake".into(),
            event: event.into(),
            unit: Some(if key.1.is_empty() {
                key.0.clone()
            } else {
                format!("{} / {}", key.0, key.1)
            }),
            stage: Some("wake".into()),
            outcome: Some(outcome.into()),
            attempt: attempt.map(Into::into),
            ..LogEntry::default()
        });
    }

    fn in_working_hours(&self, now: Epoch) -> bool {
        let s = &self.settings;
        self.cfg
            .clock
            .local_hour(now)
            .is_some_and(|h| s.working_hours_start <= h && h < s.working_hours_end)
    }

    /// W6 step 1: application start. Lists the opted-in units; the rest of the trigger needs
    /// their reads, which the caller starts next.
    pub fn wake_begin(&mut self) -> Result<()> {
        self.wake.started = true;
        if !self.in_working_hours(self.now()) {
            return Ok(());
        }
        for a in self.store.accounts()? {
            let Some(p) = crate::model::parse_provider(&a.provider) else {
                continue;
            };
            let grp = group(p);
            if a.kind == "managed" && !a.hidden && self.store.optin(&a.id, grp, "wake")? {
                self.wake
                    .pending
                    .insert((a.id, grp.into()), Pending::default());
            }
        }
        Ok(())
    }

    /// The account was deleted. It has no claimed or dispatched row (D72).
    pub(crate) fn wake_forget(&mut self, id: &str) {
        self.wake.pending.retain(|k, _| k.0 != id);
    }

    /// Whether the flow still waits for something in this process.
    pub fn wake_idle(&self) -> bool {
        self.wake.tasks.is_empty()
    }

    /// Scheduling paused or resumed (§6.2). What was held goes on with a new read.
    pub fn set_paused(&mut self, paused: bool) {
        let resumed = self.wake.paused && !paused;
        self.wake.paused = paused;
        if resumed {
            self.wake_resume();
        }
    }

    /// Whether an idle check has begun or a wake is under way.
    pub(crate) fn wake_checking(&self) -> bool {
        self.wake.active.is_some() || self.wake.pending.values().any(|p| p.confirms > 0)
    }

    /// New reads for the units that wait for their turn.
    fn wake_resume(&mut self) {
        if self.wake.paused || self.wake.active.is_some() {
            return;
        }
        let units: Vec<String> = self
            .wake
            .pending
            .iter()
            .filter(|(_, p)| !p.waiting)
            .map(|(k, _)| k.0.clone())
            .collect();
        for u in units {
            self.refresh_unit(&u);
        }
    }

    fn unit(&self, key: &Key) -> Option<Unit> {
        self.model
            .units
            .iter()
            .find(|u| u.unit == key.0 && u.grp == key.1 && u.account.is_some())
            .cloned()
    }

    /// After a read of the unit was published.
    pub(crate) fn wake_on_read(&mut self, note: &IdleNote) -> Result<()> {
        if !self.wake.started {
            return Ok(());
        }
        let Some(u) = self.unit(&note.key) else {
            return Ok(());
        };
        if note.key.1 != group(u.provider) {
            return Ok(());
        }
        let now = self.cfg.clock.instant();
        let version = u.row.as_ref().and_then(|r| r.cli_version.clone());
        let idle_on = version
            .as_deref()
            .is_some_and(|v| self.cfg.matrix.lookup(cli(u.provider), v).idle);
        if let Ok(g) = self.store.wake_gate(&note.key.0, &note.key.1) {
            self.log_drift(&note.key, &g, &now);
            if note.verdict == Some(IdleVerdict::Idle) && idle_on && g.state == "blocked" {
                self.idle_while_blocked(note, &g, &now)?;
            }
        }
        if !self.wake.pending.contains_key(&note.key)
            || self.wake.active.as_ref() == Some(&note.key)
        {
            return Ok(());
        }
        match note.verdict {
            Some(IdleVerdict::Idle) if idle_on => self.try_claim(&u, note, &now),
            Some(IdleVerdict::PossiblyIdle | IdleVerdict::NoDecision) if idle_on => {
                self.schedule_confirm(&note.key);
                Ok(())
            }
            // Active, unreadable, or a version whose idle detection is off: not at this start.
            _ => {
                self.wake.pending.remove(&note.key);
                Ok(())
            }
        }
    }

    fn schedule_confirm(&mut self, key: &Key) {
        let Some(p) = self.wake.pending.get_mut(key) else {
            return;
        };
        if p.waiting {
            return;
        }
        if p.confirms >= MAX_CONFIRMS {
            self.wake.pending.remove(key);
            return;
        }
        p.confirms += 1;
        p.waiting = true;
        let (clock, key) = (self.cfg.clock.clone(), key.clone());
        self.wake.tasks.spawn(async move {
            clock.sleep(CONFIRM_GAP).await;
            WakeEvent::ConfirmDue(key)
        });
    }

    /// W7: a clock that was set within the boot of the last dispatch is logged, nothing more.
    fn log_drift(&mut self, key: &Key, g: &GateRow, now: &Instant) {
        let (Some(id), Some(wall), Some(boot_id), Some(tick_ms)) = (
            &g.attempt_id,
            g.dispatched_at,
            &g.dispatch_boot_id,
            g.dispatch_tick,
        ) else {
            return;
        };
        let sent = Instant {
            wall,
            boot_id: boot_id.clone(),
            tick_ms,
        };
        if let Some(d) = rules::clock_drift(&sent, now).filter(|d| d.abs() > DRIFT_LOG_SECS)
            && self.wake.drift_logged.insert(id.clone())
        {
            self.wake_log("wake.clock_drift", key, Some(id), &format!("{d} s"));
        }
    }

    /// G6 or G7 on a two-read idle.
    fn idle_while_blocked(&mut self, note: &IdleNote, g: &GateRow, now: &Instant) -> Result<()> {
        if now.boot_id.is_empty() {
            return Ok(());
        }
        let (unit, grp) = (&note.key.0, &note.key.1);
        let attempt = g.attempt_id.as_deref();
        match rules::on_idle_confirmed(&mut gate_of(g), note.reads, now) {
            Ok(IdleEffect::Opened) => {
                self.store.reopen_wake(unit, grp, now.wall)?;
                self.wake_log("wake.gate", &note.key, attempt, "open: window ended");
            }
            Ok(IdleEffect::Contradiction) => {
                self.store.contradict_wake(unit, grp, now.wall)?;
                self.wake_log(
                    "wake.gate",
                    &note.key,
                    attempt,
                    "suspended: provider_contradiction",
                );
            }
            Ok(IdleEffect::NoChange) | Err(_) => return Ok(()),
        }
        self.reload()
    }

    fn routing_eligible(&self, u: &Unit, now: Epoch) -> bool {
        let view = self.model.view(u, &self.cfg, now);
        let s = crate::docs::rules(&self.settings);
        eligibility::routing(&view, &s, RoutingAction::Wake).is_ok()
            && self
                .store
                .gates()
                .is_ok_and(|g| g.recovery_ok && !g.automation_suspended)
    }

    /// W6 step 1, now that the unit has been read, and step 2.
    fn try_claim(&mut self, u: &Unit, note: &IdleNote, now: &Instant) -> Result<()> {
        if self.wake.paused || self.wake.active.is_some() {
            return Ok(()); // stays listed; `wake_resume` reads it again
        }
        self.wake.pending.remove(&note.key);
        let Some(row) = &u.row else { return Ok(()) };
        let (Some(version), Some(binary), Some(identity)) =
            (&row.cli_version, &row.binary_id, &u.info.identity)
        else {
            return Ok(());
        };
        let signal = self
            .cfg
            .matrix
            .entry(cli(u.provider), version)
            .and_then(|e| e.signal());
        let gate = gate_of(&self.store.wake_gate(&note.key.0, &note.key.1)?);
        let trigger = TriggerInput {
            at_app_start: true,
            local_hour: self.cfg.clock.local_hour(now.wall).unwrap_or(u8::MAX),
            working_hours: (
                self.settings.working_hours_start,
                self.settings.working_hours_end,
            ),
            opted_in: u.opted_in_wake,
            routing_eligible: self.routing_eligible(u, now.wall),
            weekly_remaining: u.windows().1.valid_remaining(),
            gate: gate.state,
            has_completion_signal: signal.is_some(),
            wake_enabled_for_version: offered(&self.cfg.matrix, u.provider, Some(version)),
        };
        let (true, Some(signal)) = (rules::should_trigger(&trigger), signal) else {
            return Ok(());
        };
        let attempt = Attempt {
            id: aq_store::new_action_id("wake"),
            key: note.key.clone(),
            provider: u.provider,
            version: version.clone(),
            identity: identity.clone(),
            generation: u.generation,
            binary: binary.clone(),
            signal,
        };
        let claimed = self.store.claim_wake(
            &Claim {
                id: attempt.id.clone(),
                unit: note.key.0.clone(),
                grp: note.key.1.clone(),
                identity: attempt.identity.clone(),
                generation: attempt.generation,
                binary_id: Some(binary_text(&attempt.binary)),
                cli_version: Some(attempt.version.clone()),
                observed: Some(serde_json::json!({ "reads": note.reads }).to_string()),
                correlation_id: None,
            },
            now.wall,
        );
        match claimed {
            Ok(()) => {}
            // Someone else holds the gate: stop, nothing was sent.
            Err(aq_store::Error::NoRowChanged(_)) => return Ok(()),
            Err(e) => return Err(e),
        }
        self.wake_log("wake.claimed", &note.key, Some(&attempt.id), "claimed");
        self.wake.active = Some(note.key.clone());
        if let Err(e) = self.spawn_prepare(attempt.clone()) {
            self.abort(&attempt, &e)?;
        }
        Ok(())
    }

    fn target(&self, a: &Attempt) -> std::result::Result<Target, String> {
        let row = self.store.account(&a.key.0).map_err(|e| e.to_string())?;
        let dir = self.profile_dir(&row).map_err(|_| "profile folder")?;
        Ok(match a.provider {
            Provider::Codex => Target::Codex(CodexTarget {
                binary: self.cfg.codex.clone().ok_or("codex was not found")?,
                codex_home: dir,
            }),
            Provider::Antigravity => Target::Agy(AgyTarget::profile(
                self.cfg.agy.clone().ok_or("agy was not found")?,
                dir,
                Some(row.stable_identity),
            )),
        })
    }

    /// The read-only check before the send, off the engine thread.
    fn spawn_prepare(&mut self, a: Attempt) -> std::result::Result<(), String> {
        let model = self
            .cfg
            .matrix
            .entry(cli(a.provider), &a.version)
            .and_then(|e| e.wake_model.clone())
            .ok_or("no wake model recorded")?;
        let target = self.target(&a)?;
        let (codex, agy, cancel) = (self.codex.clone(), self.agy.clone(), self.cancel.clone());
        self.wake.tasks.spawn(async move {
            let r = match &target {
                Target::Codex(t) => request::codex_ready(&codex, t, &model, &cancel).await,
                Target::Agy(t) => request::agy_ready(&agy, t, &model, &cancel).await,
            };
            WakeEvent::Prepared(Box::new(a), r)
        });
        Ok(())
    }

    /// `aborted` + G2: nothing was sent.
    fn abort(&mut self, a: &Attempt, reason: &str) -> Result<()> {
        self.store.abort_wake(&a.id, reason, self.now())?;
        self.wake_log(
            "wake.aborted",
            &a.key,
            Some(&a.id),
            &format!("aborted: {reason}"),
        );
        self.wake_over()
    }

    /// The attempt has its final state: the next unit's turn.
    fn wake_over(&mut self) -> Result<()> {
        self.wake.active = None;
        self.reload()?;
        self.wake_resume();
        Ok(())
    }

    pub fn on_wake(&mut self, e: WakeEvent) -> Result<()> {
        let r = self.wake_step(e);
        if r.is_err() {
            // The row keeps the state it reached; this process does not try it again.
            self.wake.active = None;
        }
        r
    }

    fn wake_step(&mut self, e: WakeEvent) -> Result<()> {
        match e {
            WakeEvent::ConfirmDue(key) => {
                if let Some(p) = self.wake.pending.get_mut(&key) {
                    p.waiting = false;
                    if !self.wake.paused {
                        self.refresh_unit(&key.0);
                    }
                }
                Ok(())
            }
            WakeEvent::Prepared(a, ready) => self.send(*a, ready),
            WakeEvent::Finished {
                attempt,
                child,
                same_identity,
                reads,
            } => self.finish(&attempt, &child, same_identity, &reads),
        }
    }

    /// W6 step 3: everything the claim was based on still holds.
    fn recheck(&self, a: &Attempt, r: &Ready, now: Epoch) -> std::result::Result<(), &'static str> {
        let u = self.unit(&a.key).ok_or("the account is gone")?;
        let bin = match a.provider {
            Provider::Codex => &self.cfg.codex,
            Provider::Antigravity => &self.cfg.agy,
        };
        // The file as it is now, not as the version cache or the check saw it.
        let on_disk = bin
            .as_deref()
            .and_then(|b| aq_providers::version::binary_id(b).ok())
            .ok_or("the CLI is gone")?;
        let claimed = WakeAction {
            id: a.id.clone(),
            unit: a.key.0.clone(),
            state: WakeRowState::Claimed,
            generation: a.generation,
            identity: a.identity.clone(),
            binary_id: binary_text(&a.binary),
            cli_version: a.version.clone(),
        };
        let check = Recheck {
            routing_eligible: self.routing_eligible(&u, now),
            opted_in: u.opted_in_wake,
            in_working_hours: self.in_working_hours(now),
            fresh: self.model.freshness(&u, now).is_ok(),
            generation: u.generation,
            identity: r.identity.clone(),
            binary_id: binary_text(&on_disk),
            capability: offered(&self.cfg.matrix, a.provider, Some(&a.version)),
        };
        if check.binary_id != claimed.binary_id || r.binary_id != a.binary || r.version != a.version
        {
            return Err("the CLI changed");
        }
        if check.identity != claimed.identity || check.generation != claimed.generation {
            return Err("the login changed");
        }
        rules::recheck_passes(&claimed, &check)
            .then_some(())
            .ok_or("no longer eligible")
    }

    /// W6 steps 3 and 4.
    fn send(&mut self, a: Attempt, ready: std::result::Result<Ready, ReadError>) -> Result<()> {
        let now = self.cfg.clock.instant();
        if self.wake.paused {
            // A dialog or a sign-in opened since the claim. It starts over when that closes.
            self.wake.pending.insert(a.key.clone(), Pending::default());
            return self.abort(&a, "paused");
        }
        let ready = match ready {
            Ok(r) => r,
            Err(e) => return self.abort(&a, &format!("check failed: {}", e.kind())),
        };
        if let Err(why) = self.recheck(&a, &ready, now.wall) {
            return self.abort(&a, why);
        }
        if now.boot_id.is_empty() {
            return self.abort(&a, "boot id unknown");
        }
        let command = self.target(&a).and_then(|t| {
            let c = match &t {
                Target::Codex(t) => WakeCommand::codex(&a.id, t, &ready.model),
                Target::Agy(t) => WakeCommand::agy(&a.id, t, &ready.model),
            };
            c.map(|c| (t, c)).map_err(|_| "temp folder".into())
        });
        let (target, command) = match command {
            Ok(x) => x,
            Err(e) => return self.abort(&a, &e),
        };
        let sent = dispatch_wake(
            &self.store,
            &a.id,
            &now.boot_id,
            now.tick_ms,
            now.wall,
            || command.spawn(),
        )?;
        let child = match sent {
            Dispatch::Aborted(refusal) => {
                // The store has already applied G2.
                self.wake_log(
                    "wake.aborted",
                    &a.key,
                    Some(&a.id),
                    &format!("aborted: admission {refusal:?}"),
                );
                return self.wake_over();
            }
            // After the boundary there is no way back to `open`, even when the spawn failed.
            Dispatch::Sent(Err(_)) => {
                let none = ChildResult {
                    exit_code: None,
                    killed: false,
                    final_message: None,
                };
                return self.finish(&a, &none, true, &[]);
            }
            Dispatch::Sent(Ok(c)) => c,
        };
        self.wake_log("wake.dispatched", &a.key, Some(&a.id), "dispatched");
        self.reload()?;
        let (codex, agy) = (self.codex.clone(), self.agy.clone());
        let (cancel, clock): (Cancel, _) = (self.cancel.clone(), self.cfg.clock.clone());
        let timeout = self.cfg.wake_timeout;
        self.wake.tasks.spawn(async move {
            let child = child.wait(tokio::time::sleep(timeout)).await;
            let same_identity = match &target {
                Target::Codex(_) => true, // each read after it checks the identity
                Target::Agy(t) => request::agy_identity_after(&agy, t, &cancel)
                    .await
                    .is_ok_and(|k| k == a.identity),
            };
            let reads = if same_identity && a.signal.present_in(&child) {
                let gap = clock.sleep(request::POST_READ_GAP);
                let now = || clock.instant().wall;
                match &target {
                    Target::Codex(t) => {
                        request::codex_post_reads(&codex, t, &a.identity, now, gap, &cancel).await
                    }
                    Target::Agy(t) => {
                        request::agy_post_reads(&agy, t, &a.key.1, now, gap, &cancel).await
                    }
                }
            } else {
                Vec::new()
            };
            WakeEvent::Finished {
                attempt: Box::new(a),
                child,
                same_identity,
                reads,
            }
        });
        Ok(())
    }

    /// W6 step 5.
    fn finish(
        &mut self,
        a: &Attempt,
        child: &ChildResult,
        same_identity: bool,
        reads: &[PostRead],
    ) -> Result<()> {
        let outcome = if same_identity {
            rules::classify(Some(&a.signal), child, reads)
        } else {
            rules::WakeOutcome::Unknown
        };
        let (stored, text) = match outcome {
            rules::WakeOutcome::Done { window_end } => (WakeOutcome::Done { window_end }, "done"),
            rules::WakeOutcome::Ineffective => (WakeOutcome::Ineffective, "ineffective"),
            rules::WakeOutcome::Unknown => (WakeOutcome::Unknown, "unknown"),
        };
        // First the version, then the row: a crash in between leaves the row `dispatched`, which
        // the next start turns into `unknown`. The other order could wake another account.
        if stored == WakeOutcome::Ineffective {
            self.turn_wake_off(a);
        }
        self.store.finish_wake(&a.id, stored, self.now())?;
        // What the child did, never what it said.
        self.wake_log(
            "wake.finished",
            &a.key,
            Some(&a.id),
            &format!(
                "{text}: exit {} killed {} message {} sameLogin {same_identity} reads {}",
                child.exit_code.map_or("none".into(), |c| c.to_string()),
                child.killed,
                child.final_message.is_some(),
                reads.len()
            ),
        );
        self.wake_over()?;
        self.refresh_unit(&a.key.0);
        Ok(())
    }

    /// W5: this build does not wake with that CLI version again.
    fn turn_wake_off(&mut self, a: &Attempt) {
        let row = OverrideEntry {
            cli: Some(cli(a.provider)),
            version: a.version.clone(),
            wake: Some(false),
            build: Some(env!("CARGO_PKG_VERSION").into()),
            reason: Some("a completed wake did not start a window".into()),
            ..OverrideEntry::default()
        };
        let path = self.store.root().capability_overrides();
        let saved = Override::load(&path).and_then(|mut o| {
            o.entries.push(row.clone());
            let mut b = serde_json::to_vec_pretty(&o).map_err(|e| e.to_string())?;
            b.push(b'\n');
            aq_store::fsutil::atomic_write(&path, &b).map_err(|e| e.to_string())
        });
        let mut m = (*self.cfg.matrix).clone();
        m.apply_override(&Override { entries: vec![row] });
        self.set_matrix(m);
        self.wake_log(
            "wake.version_off",
            &a.key,
            Some(&a.id),
            &format!(
                "{} {} wake off{}",
                provider_name(a.provider),
                a.version,
                if saved.is_ok() { "" } else { ", not saved" }
            ),
        );
    }

    pub(crate) fn set_matrix(&mut self, m: Matrix) {
        let m = Arc::new(m);
        self.agy.matrix = m.clone();
        self.cfg = Arc::new(crate::Config {
            matrix: m,
            ..(*self.cfg).clone()
        });
    }

    /// The wake opt-in of an account's unit. It takes effect at the next application start.
    pub fn set_wake(&mut self, id: &str, on: bool) -> Result<()> {
        let key = self.wake_key(id)?;
        self.store.set_wake(id, &key.1, on, self.now())?;
        self.wake_log("wake.optin", &key, None, if on { "on" } else { "off" });
        self.reload()
    }

    /// W8: the answer of the dialog that turns a suspended unit on again. The dialog's text and
    /// the choice are logged; only Yes changes anything (G8).
    pub fn reenable_wake(&mut self, id: &str, yes: bool) -> Result<()> {
        let key = self.wake_key(id)?;
        let row = self.store.wake_gate(id, &key.1)?;
        let Ok(l) = rules::reenable(&mut gate_of(&row), yes) else {
            return Ok(()); // no longer suspended
        };
        if yes {
            self.store.reenable_wake(id, &key.1, self.now())?;
            self.store.set_wake(id, &key.1, true, self.now())?;
        }
        self.wake_log(
            "wake.reenable",
            &key,
            row.attempt_id.as_deref(),
            &format!("{} | {}", if l.choice_yes { "yes" } else { "no" }, l.text),
        );
        self.reload()
    }

    fn wake_key(&self, id: &str) -> Result<Key> {
        let a = self.store.account(id)?;
        let p = crate::model::parse_provider(&a.provider)
            .ok_or_else(|| aq_store::Error::Invalid(format!("unknown provider {}", a.provider)))?;
        Ok((id.to_string(), group(p).to_string()))
    }
}

enum Target {
    Codex(CodexTarget),
    Agy(AgyTarget),
}
