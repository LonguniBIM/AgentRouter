//! Pure refresh-coordinator machine (SPEC 5.1 §6.2, §3.5): per-unit reads with coalescing,
//! the revision guard, concurrency limits, timeouts, cadence and publication of every attempt.
//! The GUI runtime (M4) and `aq read --refresh` drive it with a clock and real adapters; it
//! performs no I/O and holds no time of its own.

use crate::freshness::{
    self, AttemptStatus, BinaryId, FreshnessContext, PublishedUnitState, StaleReason, UnitValues,
};
use crate::model::{Epoch, Provider};
use std::collections::{BTreeMap, VecDeque};

pub const CODEX_CONCURRENCY: usize = 4;
pub const ANTIGRAVITY_CONCURRENCY: usize = 2;
pub const CODEX_TIMEOUT_SECS: i64 = 15;
pub const ANTIGRAVITY_TIMEOUT_SECS: i64 = 20;

pub fn timeout_secs(p: Provider) -> i64 {
    match p {
        Provider::Codex => CODEX_TIMEOUT_SECS,
        Provider::Antigravity => ANTIGRAVITY_TIMEOUT_SECS,
    }
}

pub fn concurrency(p: Provider) -> usize {
    match p {
        Provider::Codex => CODEX_CONCURRENCY,
        Provider::Antigravity => ANTIGRAVITY_CONCURRENCY,
    }
}

/// A read the runtime must start now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRequest {
    pub token: u64,
    pub unit: String,
    pub provider: Provider,
    pub generation: u32,
    pub revision: u64,
    pub started_at: Epoch,
    pub deadline: Epoch,
}

/// What a finished read returned.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadOutcome {
    Ok {
        values: UnitValues,
        cli_version: String,
        binary_id: BinaryId,
    },
    Failed(AttemptStatus),
}

/// What happened to a result handed to [`Coordinator::on_result`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Published,
    /// Revision or generation changed while in flight: discarded and re-queued.
    DiscardedRevision,
    /// The unit was hidden while in flight: discarded, not re-queued (SPEC 5.4 §6.2, A3 D8).
    DiscardedHidden,
    /// No such in-flight read (already timed out, or unknown token).
    DiscardedUnknown,
}

#[derive(Debug, Clone)]
struct Slot {
    provider: Provider,
    generation: u32,
    hidden: bool,
    interval_secs: i64,
    in_flight: Option<ReadRequest>,
    again: bool,
    queued: bool,
    published: Option<PublishedUnitState>,
    last_attempt_at: Option<Epoch>,
    /// The cadence the last attempt was published with: its TTL still follows from it.
    last_interval_secs: i64,
    /// A read right after this time: the unit's own reset (§6.2, D46).
    read_at: Option<Epoch>,
}

/// The seconds after a reset at which the unit is read again.
pub const AFTER_RESET_SECS: i64 = 1;
const TARGET_LOW_SECS: i64 = 60;
const TARGET_SECS: i64 = 5 * 60;
const BACKGROUND_SECS: i64 = 15 * 60;
const TARGET_LOW_BELOW: f64 = 25.0;

/// `interval_u` (§6.2 Cadence, D46): the user's interval for every unit; with any auto-switch
/// opt-in, the target 1 min while its 5h is below 25 % and 5 min otherwise, other units 15 min.
pub fn cadence_secs(
    user_secs: i64,
    any_auto_switch: bool,
    is_target: bool,
    five_hour_remaining: Option<f64>,
) -> i64 {
    match (any_auto_switch, is_target) {
        (false, _) => user_secs,
        (true, false) => BACKGROUND_SECS,
        (true, true) if five_hour_remaining.is_some_and(|r| r < TARGET_LOW_BELOW) => {
            TARGET_LOW_SECS
        }
        (true, true) => TARGET_SECS,
    }
}

impl Slot {
    /// When the next scheduled read is due; `None` while hidden, queued or being read. After a
    /// slower cadence was set, the first read still comes before the published row expires.
    fn due_at(&self, now: Epoch) -> Option<Epoch> {
        if self.hidden || self.queued || self.in_flight.is_some() {
            return None;
        }
        // Never attempted, or the clock went backwards: now.
        let Some(last) = self.last_attempt_at.filter(|l| *l <= now) else {
            return Some(now);
        };
        let regular = last + self.interval_secs.min(2 * self.last_interval_secs);
        Some(match self.read_at.filter(|r| *r > last) {
            Some(r) => regular.min(r),
            None => regular,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Coordinator {
    revision: u64,
    producer_epoch: Epoch,
    next_token: u64,
    slots: BTreeMap<String, Slot>,
    queue: VecDeque<String>,
}

impl Coordinator {
    pub fn new(producer_epoch: Epoch, catalog_revision: u64) -> Self {
        Self {
            revision: catalog_revision,
            producer_epoch,
            next_token: 1,
            slots: BTreeMap::new(),
            queue: VecDeque::new(),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Registers a unit as loaded from the catalog (no revision change).
    pub fn load_unit(
        &mut self,
        unit: &str,
        provider: Provider,
        generation: u32,
        interval_secs: i64,
        published: Option<PublishedUnitState>,
    ) {
        self.slots.insert(
            unit.to_string(),
            Slot {
                provider,
                generation,
                hidden: false,
                interval_secs,
                in_flight: None,
                again: false,
                queued: false,
                published,
                last_attempt_at: None,
                last_interval_secs: interval_secs,
                read_at: None,
            },
        );
    }

    /// Changes a unit's cadence (§6.2), e.g. when auto-switch makes it the target.
    pub fn set_interval(&mut self, unit: &str, interval_secs: i64) {
        if let Some(s) = self.slots.get_mut(unit) {
            s.interval_secs = interval_secs;
        }
    }

    pub fn interval(&self, unit: &str) -> Option<i64> {
        self.slots.get(unit).map(|s| s.interval_secs)
    }

    /// The unit's own next reset; it is read [`AFTER_RESET_SECS`] after it. `None` = no extra read.
    pub fn set_reset_at(&mut self, unit: &str, reset: Option<Epoch>) {
        if let Some(s) = self.slots.get_mut(unit) {
            s.read_at = reset.map(|r| r + AFTER_RESET_SECS);
        }
    }

    pub fn last_attempt_at(&self, unit: &str) -> Option<Epoch> {
        self.slots.get(unit).and_then(|s| s.last_attempt_at)
    }

    /// When the earliest scheduled read is due.
    pub fn next_due(&self, now: Epoch) -> Option<Epoch> {
        self.slots.values().filter_map(|s| s.due_at(now)).min()
    }

    /// Starts the reads whose cadence is due, and no others. Unlike [`Coordinator::tick`] it does
    /// not time out reads in flight: a runtime whose adapters end by themselves publishes those.
    pub fn refresh_due(&mut self, now: Epoch) -> Vec<ReadRequest> {
        let due: Vec<String> = self
            .slots
            .iter()
            .filter(|(_, s)| s.due_at(now).is_some_and(|d| d <= now))
            .map(|(k, _)| k.clone())
            .collect();
        for u in due {
            self.enqueue(&u);
        }
        self.dispatch(now)
    }

    /// A structural catalog change (§6.2 revision guard): an account was added or removed. Reads in
    /// flight carry the old revision, so their results are discarded and the units re-queued.
    pub fn set_revision(&mut self, revision: u64) {
        self.revision = revision;
    }

    /// Restore a hidden unit; the caller requests its read.
    pub fn unhide(&mut self, unit: &str) {
        if let Some(s) = self.slots.get_mut(unit) {
            s.hidden = false;
        }
    }

    pub fn any_in_flight(&self) -> bool {
        !self.queue.is_empty() || self.slots.values().any(|s| s.in_flight.is_some())
    }

    /// Hide: a display change, so the revision does not change (SPEC 5.4 §5 item 5 and §6.2,
    /// A3 D8). A hidden unit is never read again; a read in flight is discarded on return.
    pub fn hide(&mut self, unit: &str) {
        if let Some(s) = self.slots.get_mut(unit) {
            s.hidden = true;
            s.again = false;
        }
        self.queue.retain(|u| u != unit);
    }

    /// The account was deleted (SPEC 5.12 §5.10): its slot and a queued read go, and the result of
    /// a read still in flight is unknown.
    pub fn remove_unit(&mut self, unit: &str) {
        self.slots.remove(unit);
        self.queue.retain(|u| u != unit);
    }

    /// Promotion of a new generation (re-login): revision + 1, and the unit is re-read.
    pub fn promote_generation(&mut self, unit: &str, generation: u32) {
        if let Some(s) = self.slots.get_mut(unit) {
            s.generation = generation;
            self.revision += 1;
        }
        self.enqueue(unit);
    }

    fn enqueue(&mut self, unit: &str) {
        let Some(s) = self.slots.get_mut(unit) else {
            return;
        };
        if s.hidden {
            return;
        }
        if s.in_flight.is_some() {
            s.again = true; // coalescing: one read in flight, "again on completion"
        } else if !s.queued {
            s.queued = true;
            self.queue.push_back(unit.to_string());
        }
    }

    /// A refresh request (F5, Refresh button, timer) for some units.
    pub fn request_refresh(&mut self, units: &[&str], now: Epoch) -> Vec<ReadRequest> {
        for u in units {
            self.enqueue(u);
        }
        self.dispatch(now)
    }

    /// Refresh every visible unit.
    pub fn request_refresh_all(&mut self, now: Epoch) -> Vec<ReadRequest> {
        let keys: Vec<String> = self
            .slots
            .iter()
            .filter(|(_, s)| !s.hidden)
            .map(|(k, _)| k.clone())
            .collect();
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        self.request_refresh(&refs, now)
    }

    /// Clock tick: time out overdue reads (published as `timeout`), queue units whose cadence
    /// is due, start reads within the concurrency limits.
    pub fn tick(&mut self, now: Epoch) -> Vec<ReadRequest> {
        let overdue: Vec<u64> = self
            .slots
            .values()
            .filter_map(|s| {
                s.in_flight
                    .as_ref()
                    .filter(|r| now >= r.deadline)
                    .map(|r| r.token)
            })
            .collect();
        for t in overdue {
            self.on_result(t, ReadOutcome::Failed(AttemptStatus::Timeout), now);
        }
        let due: Vec<String> = self
            .slots
            .iter()
            .filter(|(_, s)| {
                !s.hidden
                    && s.in_flight.is_none()
                    && s.last_attempt_at.is_none_or(|a| now - a >= s.interval_secs)
            })
            .map(|(k, _)| k.clone())
            .collect();
        for u in due {
            self.enqueue(&u);
        }
        self.dispatch(now)
    }

    fn dispatch(&mut self, now: Epoch) -> Vec<ReadRequest> {
        let mut started = Vec::new();
        let mut waiting = VecDeque::new();
        while let Some(unit) = self.queue.pop_front() {
            let provider = self.slots[&unit].provider;
            let busy = self
                .slots
                .values()
                .filter(|s| s.provider == provider && s.in_flight.is_some())
                .count();
            if busy >= concurrency(provider) {
                waiting.push_back(unit);
                continue;
            }
            let token = self.next_token;
            self.next_token += 1;
            let revision = self.revision;
            let s = self.slots.get_mut(&unit).expect("queued unit exists");
            s.queued = false;
            let req = ReadRequest {
                token,
                unit: unit.clone(),
                provider,
                generation: s.generation,
                revision,
                started_at: now,
                deadline: now + timeout_secs(provider),
            };
            s.in_flight = Some(req.clone());
            started.push(req);
        }
        self.queue = waiting;
        started
    }

    /// Applies a finished read and returns the reads to start next.
    pub fn on_result(
        &mut self,
        token: u64,
        outcome: ReadOutcome,
        now: Epoch,
    ) -> (Applied, Vec<ReadRequest>) {
        let Some((unit, req)) = self.slots.iter().find_map(|(k, s)| {
            s.in_flight
                .as_ref()
                .filter(|r| r.token == token)
                .map(|r| (k.clone(), r.clone()))
        }) else {
            return (Applied::DiscardedUnknown, self.dispatch(now));
        };
        let revision = self.revision;
        let producer_epoch = self.producer_epoch;
        let s = self.slots.get_mut(&unit).expect("slot exists");
        s.in_flight = None;
        // A unit hidden since the request started: discarded by the flag (A3 D8).
        if s.hidden {
            s.again = false;
            return (Applied::DiscardedHidden, self.dispatch(now));
        }
        // Revision guard (§6.2).
        if req.revision != revision || req.generation != s.generation {
            s.again = false;
            self.enqueue(&unit);
            return (Applied::DiscardedRevision, self.dispatch(now));
        }
        s.last_attempt_at = Some(now);
        s.last_interval_secs = s.interval_secs;
        let ttl = freshness::ttl_seconds(s.interval_secs, timeout_secs(s.provider));
        let row = s.published.get_or_insert_with(PublishedUnitState::default);
        row.attempt_at = Some(now);
        row.producer_epoch = Some(producer_epoch);
        match outcome {
            ReadOutcome::Ok {
                values,
                cli_version,
                binary_id,
            } => {
                row.observed_at = Some(now);
                row.attempt_status = Some(AttemptStatus::Ok);
                row.ttl_seconds = Some(ttl);
                row.generation = Some(req.generation);
                row.catalog_revision = Some(req.revision);
                row.cli_version = Some(cli_version);
                row.binary_id = Some(binary_id);
                row.values = Some(values);
            }
            // A failed attempt updates attemptAt/attemptStatus and keeps the previous values.
            ReadOutcome::Failed(status) => row.attempt_status = Some(status),
        }
        if std::mem::take(&mut s.again) {
            self.enqueue(&unit);
        }
        (Applied::Published, self.dispatch(now))
    }

    /// The published row of a unit (what the store would hold).
    pub fn published(&self, unit: &str) -> Option<&PublishedUnitState> {
        self.slots.get(unit).and_then(|s| s.published.as_ref())
    }

    pub fn in_flight(&self, unit: &str) -> Option<&ReadRequest> {
        self.slots.get(unit).and_then(|s| s.in_flight.as_ref())
    }

    pub fn is_hidden(&self, unit: &str) -> bool {
        self.slots.get(unit).is_some_and(|s| s.hidden)
    }

    /// §3.5 at `now`.
    pub fn freshness(&self, unit: &str, now: Epoch, recovery_ok: bool) -> Result<(), StaleReason> {
        let s = self.slots.get(unit).ok_or(StaleReason::NoRow)?;
        let ctx = FreshnessContext {
            active_generation: s.generation,
            catalog_revision: self.revision,
            recovery_ok,
        };
        freshness::evaluate(s.published.as_ref(), &ctx, now)
    }

    /// Provider "last success" = newest `observedAt` (§6.2).
    pub fn last_success(&self, provider: Provider) -> Option<Epoch> {
        self.slots
            .values()
            .filter(|s| s.provider == provider)
            .filter_map(|s| s.published.as_ref()?.observed_at)
            .max()
    }

    /// Footer: number of units whose latest attempt failed.
    pub fn failed_count(&self, provider: Provider) -> usize {
        self.slots
            .values()
            .filter(|s| s.provider == provider && !s.hidden)
            .filter(|s| {
                s.published
                    .as_ref()
                    .and_then(|p| p.attempt_status)
                    .is_some_and(|a| a != AttemptStatus::Ok)
            })
            .count()
    }
}
