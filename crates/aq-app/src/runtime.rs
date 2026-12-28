//! The refresh runtime (SPEC §3.5, §6.2): starts the reads the pure coordinator asks for, applies
//! its revision guard, and publishes every attempt to `state.db` as soon as it finishes. The GUI
//! engine and `aq read --refresh` use the same code; both hold the writer lock.
//!
//! One coordinator unit is one **read**: a default login or a catalog profile. An Antigravity read
//! returns every model group of the profile (Q11), so it publishes one row per group.

use crate::config::Config;
use crate::model::{AGY_DESKTOP, CODEX_DESKTOP, Info, LearnCache, Model, provider_name};
use crate::wake::{Flow, IdleNote, WakeEvent};
use aq_core::coordinator::{
    Applied, Coordinator, ReadOutcome, ReadRequest, cadence_secs, timeout_secs,
};
use aq_core::freshness::{AttemptStatus, BinaryId, UnitValues, ttl_seconds};
use aq_core::idle::{self, AgyIdleRead, CodexIdleRead, IdleVerdict};
use aq_core::learning::LearnRead;
use aq_core::model::{Epoch, Provider, Window};
use aq_providers::agy::{AgyObservation, AgyReader, AgyTarget};
use aq_providers::capabilities::Cli;
use aq_providers::codex::{CodexIdentity, CodexObservation, CodexReader};
use aq_providers::job::Job;
use aq_providers::version::VersionCache;
use aq_providers::{Cancel, ReadError};
use aq_store::log::LogEntry;
use aq_store::settings::Settings;
use aq_store::store::AccountRow;
use aq_store::unit_state::Attempt;
use aq_store::{Result, Store};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::task::JoinSet;

/// Coordinator names of the default logins (catalog ids never contain `:`).
pub const DEFAULT_CODEX: &str = "default:codex";
pub const DEFAULT_AGY: &str = "default:antigravity";

#[allow(clippy::large_enum_variant)] // one per finished read
#[derive(Debug, Clone)]
enum Observation {
    Codex(CodexObservation),
    Agy(AgyObservation),
}

#[derive(Debug)]
pub struct Finished {
    token: u64,
    unit: String,
    provider: Provider,
    /// When the read ended. The two-read rule compares it with a sliding reset time, so the wait
    /// until the result is applied must not count.
    read_at: Epoch,
    /// The CLI's version, also when the read failed.
    version: Option<String>,
    result: std::result::Result<(Observation, BinaryId), ReadError>,
}

/// One refresh cycle, for the performance budget (V9).
#[derive(Debug, Clone)]
struct Cycle {
    /// Correlation id of the cycle's log rows (§6.6).
    id: String,
    started: Instant,
    first_ms: Option<u128>,
    applied: usize,
    failed: usize,
    /// When the last read of Codex and of Antigravity ended.
    last_ms: [u128; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum IdleRead {
    Codex(CodexIdleRead),
    Agy(AgyIdleRead),
}

/// The read before, for the two-read idle rule (§3.1, §3.2).
#[derive(Debug, Clone, PartialEq)]
struct IdlePrev {
    read: IdleRead,
    at: Epoch,
    /// Two reads by different binaries or of different logins confirm nothing (§5.6 W6 step 2).
    binary: BinaryId,
    identity: Option<String>,
}

/// What ended in the background: a read, or a step of the wake flow.
#[derive(Debug)]
pub enum Event {
    Read(Box<Finished>),
    Wake(WakeEvent),
}

pub struct Runtime {
    pub cfg: Arc<Config>,
    pub store: Store,
    pub settings: Settings,
    pub model: Model,
    pub job: Arc<Job>,
    pub codex: CodexReader,
    pub agy: AgyReader,
    coord: Coordinator,
    tasks: JoinSet<Finished>,
    pub cancel: Cancel,
    cache: LearnCache,
    /// The unit of each default login, once known (§3.2: the card follows the current key).
    current: HashMap<Provider, String>,
    prev_idle: HashMap<(String, String), IdlePrev>,
    /// What the last published read said about idle, until the wake flow has looked at it.
    notes: Vec<IdleNote>,
    pub(crate) wake: Flow,
    /// The CLI versions seen by the latest reads.
    pub versions: HashMap<Provider, String>,
    cycle: Option<Cycle>,
    cycles: u64,
    /// Accounts whose last successful look at the folder found another account (§5.4).
    foreign: BTreeSet<String>,
    /// Scheduler units whose latest read said that the account must be verified.
    unverified: BTreeSet<String>,
    /// The GUI coordinator writes the routing target (§4.3); a headless producer does not.
    pub routing: bool,
}

pub fn now_epoch() -> Epoch {
    aq_store::now_epoch()
}

fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

impl Runtime {
    pub fn new(cfg: Arc<Config>, store: Store, settings: Settings) -> Result<Runtime> {
        // §6.3: the local overrides, which only turn capabilities off.
        let (matrix, unreadable) = cfg.matrix.with_override_file(
            &store.root().capability_overrides(),
            env!("CARGO_PKG_VERSION"),
        );
        let cfg = Arc::new(Config {
            matrix: Arc::new(matrix),
            ..(*cfg).clone()
        });
        let job = Arc::new(Job::new()?);
        let versions = Arc::new(VersionCache::new());
        let mut codex = CodexReader::new(job.clone(), versions.clone());
        codex.timeout = cfg.codex_timeout;
        let mut agy = AgyReader::new(job.clone(), versions);
        agy.timeout = cfg.agy_timeout;
        agy.matrix = cfg.matrix.clone();
        let now = cfg.clock.instant().wall;
        let mut cache = LearnCache::default();
        let model = Model::load(&store, now, &mut cache, &HashMap::new())?;
        let mut current = HashMap::new();
        let mut versions = HashMap::new();
        for p in [Provider::Codex, Provider::Antigravity] {
            if let Some(u) = model.default_login(p) {
                current.insert(p, u.unit.clone());
                if let Some(v) = u.row.as_ref().and_then(|r| r.cli_version.clone()) {
                    versions.insert(p, v);
                }
            }
        }
        let revision = store.gates()?.catalog_revision;
        let mut rt = Runtime {
            coord: Coordinator::new(store.producer_epoch().unwrap_or(now), revision),
            cfg,
            store,
            settings,
            model,
            job,
            codex,
            agy,
            tasks: JoinSet::new(),
            cancel: Cancel::new(),
            cache,
            current,
            prev_idle: HashMap::new(),
            notes: Vec::new(),
            wake: Flow::default(),
            versions,
            cycle: None,
            cycles: 0,
            foreign: BTreeSet::new(),
            unverified: BTreeSet::new(),
            routing: false,
        };
        let interval = rt.interval();
        rt.coord
            .load_unit(DEFAULT_CODEX, Provider::Codex, 0, interval, None);
        rt.coord
            .load_unit(DEFAULT_AGY, Provider::Antigravity, 0, interval, None);
        for a in rt.store.accounts()? {
            rt.load_account(&a);
        }
        rt.recadence();
        if unreadable.is_some() {
            // The kind only; the text can quote the file.
            rt.wake_log(
                "wake.overrides",
                &Default::default(),
                None,
                "capability-overrides.json not readable: idle and wake off",
            );
        }
        Ok(rt)
    }

    /// Wall time of the injected clock.
    pub fn now(&self) -> Epoch {
        self.cfg.clock.instant().wall
    }

    /// Whether any account that can be routed to has opted in to auto-switch (§6.2, D46): then
    /// each unit has its own cadence instead of the user's interval.
    pub fn cadenced(&self) -> bool {
        self.model
            .units
            .iter()
            .any(|u| u.opted_in_auto_switch && !u.hidden())
    }

    /// §6.2 Cadence: `interval_u` of every unit from the opt-ins, the target and its 5h, and for
    /// the other units their own next reset.
    pub(crate) fn recadence(&mut self) {
        let any = self.cadenced();
        let target = self
            .store
            .shim_target()
            .ok()
            .flatten()
            .map(|t| t.account_ref);
        let user = self.interval();
        for name in self.read_units() {
            let unit = match name.as_str() {
                DEFAULT_CODEX => self.default_unit(Provider::Codex),
                DEFAULT_AGY => self.default_unit(Provider::Antigravity),
                _ => name.clone(),
            };
            let is_target = target.as_ref() == Some(&unit);
            let windows: Vec<Window> = self
                .model
                .units
                .iter()
                .filter(|u| u.unit == unit)
                .flat_map(|u| <[Window; 2]>::from(u.windows()))
                .collect();
            let five = windows.first().and_then(Window::valid_remaining);
            self.coord
                .set_interval(&name, cadence_secs(user, any, is_target, five));
            let since = self.coord.last_attempt_at(&name);
            let reset = windows
                .iter()
                .filter_map(|w| w.resets_at)
                .filter(|r| since.is_some_and(|s| *r > s))
                .min();
            self.coord
                .set_reset_at(&name, reset.filter(|_| any && !is_target));
        }
    }

    /// When the next read of any unit is due.
    pub fn next_due(&self) -> Option<Epoch> {
        self.coord.next_due(self.now())
    }

    /// The reads whose own cadence is due.
    pub fn refresh_due(&mut self) {
        let now = self.now();
        let reqs = self.coord.refresh_due(now);
        if !reqs.is_empty() {
            self.begin_cycle(now);
            self.start(reqs);
        }
    }

    /// One unit, coalesced with a read in flight.
    pub(crate) fn refresh_unit(&mut self, id: &str) {
        let reqs = self.coord.request_refresh(&[id], self.now());
        self.start(reqs);
    }

    pub fn interval(&self) -> i64 {
        i64::from(self.settings.interval_minutes) * 60
    }

    fn load_account(&mut self, a: &AccountRow) {
        let Some(p) = crate::model::parse_provider(&a.provider) else {
            return;
        };
        let interval = self.interval();
        self.coord
            .load_unit(&a.id, p, a.active_generation.unwrap_or(0), interval, None);
        if a.hidden {
            self.coord.hide(&a.id);
        }
    }

    pub fn reload(&mut self) -> Result<()> {
        self.model = Model::load(&self.store, self.now(), &mut self.cache, &self.current)?;
        for u in &mut self.model.units {
            let key = match (&u.account, u.provider) {
                (Some(_), _) => u.unit.as_str(),
                (None, Provider::Codex) => DEFAULT_CODEX,
                (None, Provider::Antigravity) => DEFAULT_AGY,
            };
            u.asks_verification = self.unverified.contains(key);
        }
        Ok(())
    }

    /// §4.3: re-decide the routing target, when this runtime is the routing writer.
    pub fn route(&mut self, now: Epoch) -> Result<Option<crate::routing::Routed>> {
        let r = if self.routing {
            let rules = crate::docs::rules(&self.settings);
            Some(crate::routing::route(
                &self.store,
                &self.model,
                &self.cfg,
                &rules,
                now,
            )?)
        } else {
            None
        };
        // The row just written, so the window marks the card without waiting for a reload.
        if let Some(r) = &r {
            self.model.shim_target = r.target.clone();
        }
        self.recadence();
        Ok(r)
    }

    /// The auto-switch opt-in of a Codex account (§4.1). Turning one on also lifts the
    /// suspension an activation or recovery left (§6.7 step 8); then the target is re-decided.
    pub fn set_auto_switch(&mut self, id: &str, on: bool) -> Result<()> {
        let now = self.now();
        self.store.set_auto_switch(id, on, now)?;
        self.reload()?;
        self.route(now)?;
        Ok(())
    }

    /// After an account was added: the catalog revision changed, so every unit is read again and
    /// results of reads in flight are discarded (§6.2 revision guard).
    pub fn account_added(&mut self, id: &str) -> Result<()> {
        self.coord
            .set_revision(self.store.gates()?.catalog_revision);
        let a = self.store.account(id)?;
        self.load_account(&a);
        self.reload()?;
        self.recadence();
        self.refresh_all(None);
        Ok(())
    }

    /// After a re-login promoted `g<n>` (§5.4): the catalog revision changed, so results of reads
    /// in flight are discarded, and the unit is read again in its new generation.
    pub fn generation_promoted(&mut self, id: &str, n: u32) -> Result<()> {
        self.coord.promote_generation(id, n);
        self.coord
            .set_revision(self.store.gates()?.catalog_revision);
        self.reload()?;
        // The target's generation changed: revoked at once (§4.3 row 1).
        self.route(self.now())?;
        let reqs = self.coord.request_refresh(&[id], self.now());
        self.start(reqs);
        Ok(())
    }

    /// Hide or restore (§5.5). A read in flight for a hidden account is discarded on return.
    pub fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<()> {
        self.store.set_hidden(id, hidden, self.now())?;
        if hidden {
            self.coord.hide(id);
        } else {
            self.coord.unhide(id);
            let reqs = self.coord.request_refresh(&[id], self.now());
            self.start(reqs);
        }
        self.reload()?;
        // A hidden target is revoked at once (§4.3 row 1).
        self.route(self.now())?;
        Ok(())
    }

    /// §5.10 step 1: no new read of the account is scheduled, and the result of one in flight is
    /// dropped. [`Runtime::release`] ends it.
    pub fn hold(&mut self, id: &str) {
        self.coord.hide(id);
    }

    pub fn reading(&self, id: &str) -> bool {
        self.coord.in_flight(id).is_some()
    }

    /// The account was not deleted: it is read again.
    pub fn release(&mut self, id: &str) -> Result<()> {
        self.reload()?;
        if self.store.account(id).is_ok_and(|a| !a.hidden) {
            self.coord.unhide(id);
            let reqs = self.coord.request_refresh(&[id], self.now());
            self.start(reqs);
        }
        Ok(())
    }

    /// §5.10 step 5: the account leaves the scheduler and every view, the routing is decided
    /// again if the target was this account, and the normal refresh starts.
    pub fn account_deleted(&mut self, id: &str) -> Result<()> {
        self.coord.remove_unit(id);
        self.coord
            .set_revision(self.store.gates()?.catalog_revision);
        self.foreign.remove(id);
        self.unverified.remove(id);
        self.prev_idle.retain(|k, _| k.0 != id);
        self.notes.retain(|n| n.key.0 != id);
        self.wake_forget(id);
        self.cache.forget(id);
        self.reload()?;
        // D71: a target on another account stays. It is stale until the reads publish, and a
        // decision before them would clear it.
        if self.store.shim_target()?.is_none() {
            self.route(self.now())?;
        }
        self.refresh_all(None);
        Ok(())
    }

    pub fn set_settings(&mut self, s: Settings) {
        self.settings = s;
        self.recadence();
    }

    fn read_units(&self) -> Vec<String> {
        let mut v = vec![DEFAULT_CODEX.to_string(), DEFAULT_AGY.to_string()];
        v.extend(
            self.store
                .accounts()
                .unwrap_or_default()
                .into_iter()
                .map(|a| a.id),
        );
        v
    }

    /// F5, the Refresh button, or the timer: every visible unit, coalesced with reads in flight.
    pub fn refresh_all(&mut self, provider: Option<Provider>) {
        let now = self.now();
        self.begin_cycle(now);
        let reqs = match provider {
            None => self.coord.request_refresh_all(now),
            Some(p) => {
                let units: Vec<String> = self
                    .read_units()
                    .into_iter()
                    .filter(|u| match u.as_str() {
                        DEFAULT_CODEX => p == Provider::Codex,
                        DEFAULT_AGY => p == Provider::Antigravity,
                        id => self
                            .store
                            .account(id)
                            .is_ok_and(|a| a.provider == provider_name(p)),
                    })
                    .collect();
                let refs: Vec<&str> = units.iter().map(String::as_str).collect();
                self.coord.request_refresh(&refs, now)
            }
        };
        self.start(reqs);
    }

    fn begin_cycle(&mut self, now: Epoch) {
        if self.cycle.is_none() {
            self.cycles += 1;
            self.cycle = Some(Cycle {
                id: format!("refresh-{now:x}-{:x}", self.cycles),
                started: Instant::now(),
                first_ms: None,
                applied: 0,
                failed: 0,
                last_ms: [0; 2],
            });
        }
    }

    pub fn idle(&self) -> bool {
        self.tasks.is_empty()
    }

    /// Names of the units (as in the model) whose read is in flight.
    pub fn in_flight(&self) -> BTreeSet<String> {
        self.read_units()
            .into_iter()
            .filter(|u| self.coord.in_flight(u).is_some())
            .map(|u| match u.as_str() {
                DEFAULT_CODEX => self.default_unit(Provider::Codex),
                DEFAULT_AGY => self.default_unit(Provider::Antigravity),
                _ => u,
            })
            .collect()
    }

    fn default_unit(&self, p: Provider) -> String {
        self.current.get(&p).cloned().unwrap_or_else(|| {
            match p {
                Provider::Codex => CODEX_DESKTOP,
                Provider::Antigravity => AGY_DESKTOP,
            }
            .to_string()
        })
    }

    /// Whether the account's login folder holds another account, by its last read (§5.4). A later
    /// read that fails for another reason does not change the answer.
    pub fn foreign(&self, id: &str) -> bool {
        self.foreign.contains(id)
            || attempt_of(&self.model, id) == Some(AttemptStatus::IdentityChanged)
    }

    /// What a finished read of an account says about its login folder (§5.4): whose login it is,
    /// and for a folder of an older build the owner mark.
    fn note_owner(&mut self, f: &Finished, generation: u32) {
        let read = match &f.result {
            Err(ReadError::IdentityChanged) => {
                self.foreign.insert(f.unit.clone());
                return;
            }
            Err(ReadError::Auth(_)) => {
                self.foreign.remove(&f.unit); // no login at all: Re-login makes a new one
                return;
            }
            Err(_) => return,
            Ok((Observation::Codex(o), _)) => o.account.identity.stable().map(|s| s.key()),
            Ok((Observation::Agy(o), _)) => Some(o.key()),
        };
        let Ok(a) = self.store.account(&f.unit) else {
            return; // a default login
        };
        if read.as_ref() == Some(&a.stable_identity) {
            self.foreign.remove(&f.unit);
            // A failure is tried again after the next read.
            let _ = self.store.mark_after_read(&f.unit, generation);
        }
    }

    /// The folder of a catalog profile, validated at every use (§6.4).
    pub(crate) fn profile_dir(&self, a: &AccountRow) -> std::result::Result<PathBuf, ReadError> {
        match (&a.external_path, a.active_generation) {
            (Some(p), _) => self
                .store
                .root()
                .validate_external_dir(std::path::Path::new(p))
                .map_err(|e| ReadError::Provider(format!("registered folder: {e}"))),
            (None, Some(g)) => {
                let d = self
                    .store
                    .generation_dir(&a.id, g)
                    .map_err(|e| ReadError::Provider(e.to_string()))?;
                if d.is_dir() {
                    Ok(d)
                } else {
                    Err(ReadError::Auth("the login folder is missing".into()))
                }
            }
            (None, None) => Err(ReadError::Provider("no active generation".into())),
        }
    }

    /// D81: a `codex` that an update of Codex Desktop moved is found again, but not during an idle
    /// check or a wake: those end on a binary that is gone.
    fn follow_codex(&mut self) {
        if !self.wake_checking()
            && let Some(c) = self.cfg.follow_codex()
        {
            self.cfg = Arc::new(c);
        }
    }

    fn start(&mut self, reqs: Vec<ReadRequest>) {
        if reqs.iter().any(|r| r.provider == Provider::Codex) {
            self.follow_codex();
        }
        for r in reqs {
            let work = self.prepare(&r.unit, r.provider);
            let (token, unit, provider) = (r.token, r.unit, r.provider);
            let bin = match provider {
                Provider::Codex => self.cfg.codex.clone(),
                Provider::Antigravity => self.cfg.agy.clone(),
            };
            let (versions, job) = (self.codex.versions.clone(), self.job.clone());
            let cancel = self.cancel.clone();
            let clock = self.cfg.clock.clone();
            self.tasks.spawn(async move {
                let result = match work {
                    Ok(f) => f.await,
                    Err(e) => Err(e),
                };
                let read_at = clock.instant().wall;
                // From the cache of this read, so it costs a process only when the read did not
                // get that far.
                let version = match &bin {
                    Some(b) => versions
                        .version_of(b, &job, &cancel)
                        .await
                        .ok()
                        .map(|v| v.0),
                    None => None,
                };
                Finished {
                    token,
                    unit,
                    provider,
                    read_at,
                    version,
                    result,
                }
            });
        }
    }

    #[allow(clippy::type_complexity)]
    fn prepare(
        &self,
        unit: &str,
        provider: Provider,
    ) -> std::result::Result<
        std::pin::Pin<
            Box<
                dyn Future<Output = std::result::Result<(Observation, BinaryId), ReadError>> + Send,
            >,
        >,
        ReadError,
    > {
        let account = match unit {
            DEFAULT_CODEX | DEFAULT_AGY => None,
            id => Some(
                self.store
                    .account(id)
                    .map_err(|e| ReadError::Provider(e.to_string()))?,
            ),
        };
        let cancel = self.cancel.clone();
        let missing = |n: &str| ReadError::Spawn(format!("{n} was not found"));
        match provider {
            Provider::Codex => {
                let bin = self.cfg.codex.clone().ok_or_else(|| missing("codex"))?;
                let (home, bound) = match &account {
                    Some(a) => (self.profile_dir(a)?, Some(a.stable_identity.clone())),
                    None if self.cfg.codex_home.is_dir() => (self.cfg.codex_home.clone(), None),
                    // Never let the CLI create the default home: that is the user's.
                    None => return Err(ReadError::Auth("no default Codex login".into())),
                };
                let reader = self.codex.clone();
                Ok(Box::pin(async move {
                    let r = reader.read(&bin, &home, &cancel).await?;
                    if let (Some(b), CodexIdentity::Verified(id)) =
                        (&bound, &r.observation.account.identity)
                        && id.key() != *b
                    {
                        return Err(ReadError::IdentityChanged);
                    }
                    Ok((Observation::Codex(r.observation), r.binary_id))
                }))
            }
            Provider::Antigravity => {
                let bin = self.cfg.agy.clone().ok_or_else(|| missing("agy"))?;
                let target = match &account {
                    Some(a) => AgyTarget::profile(
                        bin,
                        self.profile_dir(a)?,
                        Some(a.stable_identity.clone()),
                    ),
                    None => AgyTarget::default_login(bin, &self.cfg.user_home),
                };
                let reader = self.agy.clone();
                Ok(Box::pin(async move {
                    let r = reader.read(&target, &cancel).await?;
                    Ok((Observation::Agy(r.observation), r.binary_id))
                }))
            }
        }
    }

    /// The next finished read; pends forever while none is running.
    pub async fn next_finished(&mut self) -> Option<Finished> {
        match self.tasks.join_next().await {
            Some(r) => r.ok(),
            None => std::future::pending().await,
        }
    }

    /// The next finished read or wake step; pends forever while nothing runs.
    pub async fn next_event(&mut self) -> Event {
        let (reads, wake) = (&mut self.tasks, &mut self.wake.tasks);
        loop {
            tokio::select! {
                Some(r) = reads.join_next() => if let Ok(f) = r {
                    return Event::Read(Box::new(f));
                },
                // A step that panicked leaves its row as it is: the next start settles it.
                Some(r) = wake.join_next() => if let Ok(e) = r {
                    return Event::Wake(e);
                },
                else => std::future::pending().await,
            }
        }
    }

    pub fn handle(&mut self, e: Event) -> Result<()> {
        match e {
            Event::Read(f) => self.apply(*f).map(|_| ()),
            Event::Wake(e) => self.on_wake(e),
        }
    }

    /// Applies one finished read: revision guard, publication, follow-up reads.
    pub fn apply(&mut self, f: Finished) -> Result<Applied> {
        if matches!(f.result, Err(ReadError::Cancelled)) {
            return Ok(Applied::DiscardedUnknown);
        }
        let now = self.now();
        if let Some(v) = &f.version {
            self.versions.insert(f.provider, v.clone());
        }
        let outcome = match &f.result {
            Ok((o, binary_id)) => {
                let (values, cli_version) = match o {
                    Observation::Codex(o) => (o.values(), o.cli_version.clone()),
                    Observation::Agy(o) => (
                        o.groups.first().map_or(
                            UnitValues {
                                five_hour: Window::absent(),
                                weekly: Window::absent(),
                            },
                            |g| g.values(),
                        ),
                        o.cli_version.clone(),
                    ),
                };
                ReadOutcome::Ok {
                    values,
                    cli_version,
                    binary_id: binary_id.clone(),
                }
            }
            Err(e) => ReadOutcome::Failed(e.attempt_status()),
        };
        let generation = self.coord.in_flight(&f.unit).map_or(0, |r| r.generation);
        let (applied, next) = self.coord.on_result(f.token, outcome, now);
        self.start(next);
        if applied == Applied::Published {
            if let Some(c) = &mut self.cycle {
                c.first_ms.get_or_insert(c.started.elapsed().as_millis());
                c.applied += 1;
                c.last_ms[usize::from(f.provider == Provider::Antigravity)] =
                    c.started.elapsed().as_millis();
                c.failed += usize::from(f.result.is_err());
            }
            self.note_owner(&f, generation);
            if matches!(f.result, Err(ReadError::VerificationRequired)) {
                self.unverified.insert(f.unit.clone());
            } else {
                self.unverified.remove(&f.unit);
            }
            self.publish(&f, generation, now)?;
            self.reload()?;
            self.route(now)?;
            for n in std::mem::take(&mut self.notes) {
                self.wake_on_read(&n)?;
            }
        }
        if self.tasks.is_empty()
            && let Some(c) = self.cycle.take()
        {
            self.log_cycle(&c, now);
        }
        Ok(applied)
    }

    fn log_cycle(&self, c: &Cycle, now: Epoch) {
        let _ = self.store.log(&LogEntry {
            ts: now,
            app_version: app_version(),
            correlation_id: Some(c.id.clone()),
            component: "coordinator".into(),
            event: "refresh.cycle".into(),
            stage: Some("refresh".into()),
            outcome: Some(format!(
                "applied {} failed {} firstMs {} makespanMs {} codexMs {} agyMs {}",
                c.applied,
                c.failed,
                c.first_ms.unwrap_or(0),
                c.started.elapsed().as_millis(),
                c.last_ms[0],
                c.last_ms[1]
            )),
            ..LogEntry::default()
        });
    }

    fn publish(&mut self, f: &Finished, generation: u32, now: Epoch) -> Result<()> {
        let is_default = matches!(f.unit.as_str(), DEFAULT_CODEX | DEFAULT_AGY);
        let base = Attempt {
            unit: f.unit.clone(),
            grp: String::new(),
            provider: provider_name(f.provider).into(),
            attempt_at: now,
            status: "ok".into(),
            ttl_seconds: ttl_seconds(
                self.coord
                    .interval(&f.unit)
                    .unwrap_or_else(|| self.interval()),
                timeout_secs(f.provider),
            ),
            generation: Some(generation),
            catalog_revision: self.coord.revision(),
            cli_version: None,
            binary: None,
            values: None,
        };
        let (obs, binary) = match &f.result {
            Ok((o, b)) => (o, b.clone()),
            Err(e) => {
                // A failed attempt marks every known group of the unit and keeps its values.
                let unit = if is_default {
                    self.default_unit(f.provider)
                } else {
                    f.unit.clone()
                };
                let mut groups: Vec<String> = self
                    .model
                    .units
                    .iter()
                    .filter(|u| u.unit == unit && u.row.is_some())
                    .map(|u| u.grp.clone())
                    .collect();
                if groups.is_empty() {
                    groups.push(String::new());
                }
                let status = serde_json::to_value(e.attempt_status())?
                    .as_str()
                    .unwrap_or("error")
                    .to_string();
                // A failed attempt is logged; the store sanitizes every field (§6.8).
                let _ = self.store.log(&LogEntry {
                    ts: now,
                    correlation_id: self.cycle.as_ref().map(|c| c.id.clone()),
                    app_version: app_version(),
                    component: "coordinator".into(),
                    event: "read.failed".into(),
                    unit: Some(unit.clone()),
                    stage: Some("read".into()),
                    // The kind only: a CLI's own message can name folders of this PC.
                    reason: Some(e.kind().into()),
                    outcome: Some(status.clone()),
                    freshness: Some("stale".into()),
                    ..LogEntry::default()
                });
                for grp in groups {
                    self.judge_idle(&unit, &grp, None, f.read_at);
                    self.store.publish(&Attempt {
                        unit: unit.clone(),
                        grp,
                        status: status.clone(),
                        ..base.clone()
                    })?;
                }
                return Ok(());
            }
        };
        match obs {
            Observation::Codex(o) => {
                let identity = o.account.identity.stable().map(|s| s.key());
                let unit = if is_default {
                    let u = identity.clone().unwrap_or_else(|| CODEX_DESKTOP.into());
                    self.current.insert(f.provider, u.clone());
                    u
                } else {
                    f.unit.clone()
                };
                let read = o.idle_read(f.read_at, generation).map(|r| IdlePrev {
                    read: IdleRead::Codex(r),
                    at: f.read_at,
                    binary: binary.clone(),
                    identity: identity.clone(),
                });
                let verdict = self.judge_idle(&unit, "", read, f.read_at);
                let info = Info {
                    email: o.account.email.clone(),
                    plan: o
                        .account
                        .plan_type
                        .clone()
                        .or_else(|| o.limits.plan_type.clone()),
                    workspace: o.account.workspace_name.clone(),
                    identity,
                    restrictions: Some(o.limits.restrictions.clone()),
                    credits: Some(o.limits.credits.clone()),
                    idle: verdict == Some(IdleVerdict::Idle)
                        && self.cfg.matrix.lookup(Cli::Codex, &o.cli_version).idle,
                    five_hour_disabled: false,
                };
                self.publish_ok(
                    Attempt {
                        unit,
                        cli_version: Some(o.cli_version.clone()),
                        binary: Some(binary),
                        values: Some(o.values()),
                        ..base
                    },
                    &info,
                    verdict,
                )
            }
            Observation::Agy(o) => {
                let key = o.key();
                let unit = if is_default {
                    self.current.insert(f.provider, key.clone());
                    key.clone()
                } else {
                    f.unit.clone()
                };
                // Groups known from earlier reads that this response no longer has are absent.
                let mut groups: Vec<String> = o.groups.iter().map(|g| g.name.clone()).collect();
                for u in self.model.units.iter().filter(|u| u.unit == unit) {
                    if u.row.is_some() && !u.grp.is_empty() && !groups.contains(&u.grp) {
                        groups.push(u.grp.clone());
                    }
                }
                if groups.is_empty() {
                    groups.push(String::new());
                }
                for grp in groups {
                    let read = o
                        .group(&grp)
                        .and_then(|g| g.idle_read(f.read_at, generation))
                        .map(|r| IdlePrev {
                            read: IdleRead::Agy(r),
                            at: f.read_at,
                            binary: binary.clone(),
                            identity: Some(key.clone()),
                        });
                    let verdict = self.judge_idle(&unit, &grp, read, f.read_at);
                    let info = Info {
                        email: Some(o.email.trim().to_string()),
                        identity: Some(key.clone()),
                        idle: verdict == Some(IdleVerdict::Idle)
                            && self.cfg.matrix.lookup(Cli::Agy, &o.cli_version).idle,
                        five_hour_disabled: o.group(&grp).is_some_and(|g| g.five_hour_disabled()),
                        ..Info::default()
                    };
                    self.publish_ok(
                        Attempt {
                            unit: unit.clone(),
                            values: Some(o.group_values(&grp)),
                            grp,
                            cli_version: Some(o.cli_version.clone()),
                            binary: Some(binary.clone()),
                            ..base.clone()
                        },
                        &info,
                        verdict,
                    )?;
                }
                Ok(())
            }
        }
    }

    /// The two-read idle rule for this read and the one before it, which it then replaces.
    fn judge_idle(
        &mut self,
        unit: &str,
        grp: &str,
        read: Option<IdlePrev>,
        now: Epoch,
    ) -> Option<IdleVerdict> {
        let key = (unit.to_string(), grp.to_string());
        let prev = self.prev_idle.remove(&key);
        let verdict = read.as_ref().map(|r| {
            let v = match (r.read, prev.as_ref().map(|p| p.read)) {
                (IdleRead::Codex(c), Some(IdleRead::Codex(p))) => idle::codex_idle(Some(&p), &c),
                (IdleRead::Codex(c), _) => idle::codex_idle(None, &c),
                (IdleRead::Agy(c), Some(IdleRead::Agy(p))) => idle::agy_idle(Some(&p), &c),
                (IdleRead::Agy(c), _) => idle::agy_idle(None, &c),
            };
            let comparable = prev
                .as_ref()
                .is_none_or(|p| p.binary == r.binary && p.identity == r.identity);
            if v == IdleVerdict::Idle && !comparable {
                IdleVerdict::NoDecision
            } else {
                v
            }
        });
        self.notes.push(IdleNote {
            key: key.clone(),
            verdict,
            reads: [prev.map_or(now, |p| p.at), now],
        });
        if let Some(r) = read {
            self.prev_idle.insert(key, r);
        }
        verdict
    }

    fn publish_ok(&mut self, a: Attempt, info: &Info, verdict: Option<IdleVerdict>) -> Result<()> {
        self.store
            .publish_with_info(&a, Some(&serde_json::to_value(info)?))?;
        // §4.5 learning reads: verified identity only, so two logins are never combined.
        if let (Some(v), true) = (&a.values, info.identity.is_some())
            && let Some(five) = v.five_hour.valid_remaining()
        {
            self.store.add_sample(
                &a.unit,
                &a.grp,
                &LearnRead {
                    at: a.attempt_at,
                    generation: a.generation.unwrap_or(0),
                    fresh: true,
                    idle: matches!(verdict, Some(IdleVerdict::Idle | IdleVerdict::PossiblyIdle)),
                    five_hour_remaining: five,
                    five_hour_resets_at: v.five_hour.resets_at,
                    weekly_remaining: v.weekly.valid_remaining(),
                },
                v.weekly.resets_at,
            )?;
            self.cache.invalidate(&a.unit, &a.grp);
        }
        Ok(())
    }

    /// Headless producer (`aq read --refresh`): one refresh of everything, then done.
    pub async fn refresh_once(&mut self, provider: Option<Provider>) -> Result<()> {
        self.refresh_all(provider);
        while !self.idle() {
            if let Some(f) = self.next_finished().await {
                self.apply(f)?;
            }
        }
        Ok(())
    }

    /// Ends every child. Nothing in flight is published.
    pub async fn shutdown(mut self) {
        self.cancel.cancel();
        // The reads end by themselves once cancelled; the job ends what does not.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while self.tasks.join_next().await.is_some() {}
        })
        .await;
    }
}

/// `AttemptStatus` for tests and callers that only have the model.
pub fn attempt_of(model: &Model, unit: &str) -> Option<AttemptStatus> {
    model
        .units
        .iter()
        .find(|u| u.unit == unit)
        .and_then(|u| u.attempt_status())
}
