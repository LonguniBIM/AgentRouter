//! The refresh runtime (SPEC §3.5, §6.2): starts the reads the pure coordinator asks for, applies
//! its revision guard, and publishes every attempt to `state.db` as soon as it finishes. The GUI
//! engine and `aq read --refresh` use the same code; both hold the writer lock.
//!
//! One coordinator unit is one **read**: a default login or a catalog profile. An Antigravity read
//! returns every model group of the profile (Q11), so it publishes one row per group.

use crate::config::Config;
use crate::model::{AGY_DESKTOP, CODEX_DESKTOP, Info, LearnCache, Model, provider_name};
use aq_core::coordinator::{Applied, Coordinator, ReadOutcome, ReadRequest, timeout_secs};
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

pub struct Finished {
    token: u64,
    unit: String,
    provider: Provider,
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
enum IdlePrev {
    Codex(CodexIdleRead),
    Agy(AgyIdleRead),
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
    /// The CLI versions seen by the latest reads.
    pub versions: HashMap<Provider, String>,
    cycle: Option<Cycle>,
    cycles: u64,
    /// The GUI coordinator writes the routing target (§4.3); a headless producer does not.
    pub routing: bool,
}

pub fn now_epoch() -> Epoch {
    aq_store::now_epoch()
}

fn read_error_kind(e: &aq_providers::ReadError) -> &'static str {
    use aq_providers::ReadError as R;
    match e {
        R::Timeout => "timeout",
        R::Cancelled => "cancelled",
        R::Spawn(_) => "spawn",
        R::Provider(_) => "provider",
        R::Malformed(_) => "malformed",
        R::Auth(_) => "auth",
        R::Refused(_) => "refused",
        R::IsolationUnverified(_) => "isolation_unverified",
        R::IdentityChanged => "identity_changed",
    }
}

fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

impl Runtime {
    pub fn new(cfg: Arc<Config>, store: Store, settings: Settings) -> Result<Runtime> {
        let job = Arc::new(Job::new()?);
        let versions = Arc::new(VersionCache::new());
        let mut codex = CodexReader::new(job.clone(), versions.clone());
        codex.timeout = cfg.codex_timeout;
        let mut agy = AgyReader::new(job.clone(), versions);
        agy.timeout = cfg.agy_timeout;
        agy.matrix = cfg.matrix.clone();
        let now = now_epoch();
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
            versions,
            cycle: None,
            cycles: 0,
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
        Ok(rt)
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
        self.model = Model::load(&self.store, now_epoch(), &mut self.cache, &self.current)?;
        Ok(())
    }

    /// §4.3: re-decide the routing target, when this runtime is the routing writer.
    pub fn route(&mut self, now: Epoch) -> Result<Option<crate::routing::Routed>> {
        if !self.routing {
            return Ok(None);
        }
        let rules = crate::docs::rules(&self.settings);
        crate::routing::route(&self.store, &self.model, &self.cfg, &rules, now).map(Some)
    }

    /// The auto-switch opt-in of a Codex account (§4.1). Turning one on also lifts the
    /// suspension an activation or recovery left (§6.7 step 8); then the target is re-decided.
    pub fn set_auto_switch(&mut self, id: &str, on: bool) -> Result<()> {
        let now = now_epoch();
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
        self.route(now_epoch())?;
        let reqs = self.coord.request_refresh(&[id], now_epoch());
        self.start(reqs);
        Ok(())
    }

    /// Hide or restore (§5.5). A read in flight for a hidden account is discarded on return.
    pub fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<()> {
        self.store.set_hidden(id, hidden, now_epoch())?;
        if hidden {
            self.coord.hide(id);
        } else {
            self.coord.unhide(id);
            let reqs = self.coord.request_refresh(&[id], now_epoch());
            self.start(reqs);
        }
        self.reload()?;
        // A hidden target is revoked at once (§4.3 row 1).
        self.route(now_epoch())?;
        Ok(())
    }

    pub fn set_settings(&mut self, s: Settings) {
        self.settings = s;
        let i = self.interval();
        for u in self.read_units() {
            self.coord.set_interval(&u, i);
        }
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
        let now = now_epoch();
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

    /// The folder of a catalog profile, validated at every use (§6.4).
    fn profile_dir(&self, a: &AccountRow) -> std::result::Result<PathBuf, ReadError> {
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

    fn start(&mut self, reqs: Vec<ReadRequest>) {
        for r in reqs {
            let work = self.prepare(&r.unit, r.provider);
            let (token, unit, provider) = (r.token, r.unit, r.provider);
            let bin = match provider {
                Provider::Codex => self.cfg.codex.clone(),
                Provider::Antigravity => self.cfg.agy.clone(),
            };
            let (versions, job) = (self.codex.versions.clone(), self.job.clone());
            let cancel = self.cancel.clone();
            self.tasks.spawn(async move {
                let result = match work {
                    Ok(f) => f.await,
                    Err(e) => Err(e),
                };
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

    /// Applies one finished read: revision guard, publication, follow-up reads.
    pub fn apply(&mut self, f: Finished) -> Result<Applied> {
        if matches!(f.result, Err(ReadError::Cancelled)) {
            return Ok(Applied::DiscardedUnknown);
        }
        let now = now_epoch();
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
            self.publish(&f, generation, now)?;
            self.reload()?;
            self.route(now)?;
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
            ttl_seconds: ttl_seconds(self.interval(), timeout_secs(f.provider)),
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
                    reason: Some(read_error_kind(e).into()),
                    outcome: Some(status.clone()),
                    freshness: Some("stale".into()),
                    ..LogEntry::default()
                });
                for grp in groups {
                    self.prev_idle.remove(&(unit.clone(), grp.clone()));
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
                let read = o.idle_read(now, generation);
                let verdict = read.as_ref().map(|r| {
                    let prev = match self.prev_idle.get(&(unit.clone(), String::new())) {
                        Some(IdlePrev::Codex(p)) => Some(*p),
                        _ => None,
                    };
                    idle::codex_idle(prev.as_ref(), r)
                });
                self.remember_idle(&unit, "", read.map(IdlePrev::Codex));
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
                    let read = o.group(&grp).and_then(|g| g.idle_read(generation));
                    let verdict = read.as_ref().map(|r| {
                        let prev = match self.prev_idle.get(&(unit.clone(), grp.clone())) {
                            Some(IdlePrev::Agy(p)) => Some(*p),
                            _ => None,
                        };
                        idle::agy_idle(prev.as_ref(), r)
                    });
                    self.remember_idle(&unit, &grp, read.map(IdlePrev::Agy));
                    let info = Info {
                        email: Some(o.email.trim().to_string()),
                        identity: Some(key.clone()),
                        idle: verdict == Some(IdleVerdict::Idle)
                            && self.cfg.matrix.lookup(Cli::Agy, &o.cli_version).idle,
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

    fn remember_idle(&mut self, unit: &str, grp: &str, read: Option<IdlePrev>) {
        let k = (unit.to_string(), grp.to_string());
        match read {
            Some(r) => self.prev_idle.insert(k, r),
            None => self.prev_idle.remove(&k),
        };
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
