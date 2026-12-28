//! The GUI's background thread (SPEC §6.2, §6.7). It owns the writer lock, the store and the
//! runtime; the window sends [`Cmd`]s and draws the latest [`Snapshot`]. Nothing here draws.

use crate::accounts::{self, Expected, OldGenerations, PendingGeneration};
use crate::config::Config;
use crate::inventory::{self, FlowError, Pending, Verified};
use crate::model::{LearnCache, Model};
use crate::runtime::{Runtime, now_epoch};
use aq_core::freshness::AttemptStatus;
use aq_core::model::{Epoch, Provider};
use aq_providers::Cancel;
use aq_providers::capabilities::{Cli, Matrix};
use aq_providers::codex::LoginError;
use aq_store::activation::{self, BlockedMode, Quiesce};
use aq_store::delete::{CleanupPending, Confirmation, Deletion};
use aq_store::hooks::{Hooks, NoHooks};
use aq_store::journal::{Choice, Classification, Journal, JournalState};
use aq_store::lock::WriterLock;
use aq_store::log::LogEntry;
use aq_store::recovery;
use aq_store::settings::Settings;
use aq_store::store::{Access, ReadOnlyReason, RecoveryTrigger};
use aq_store::{BUILD_SCHEMA, DataRoot, Error, OpenOutcome, Store};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// How often a read-only window looks again whether it may become the writer.
const RETRY: Duration = Duration::from_millis(500);
/// With cadences of their own, the units are looked at again at least this often.
const MAX_WAIT_SECS: i64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Starting,
    Normal,
    /// Another process writes (a headless read, or an activation). Reads only; retried.
    Waiting {
        activation: bool,
    },
    /// §6.7 schema policy.
    ReadOnly(String),
    /// Activation step 4 (§6.7): only the restart rules, Acknowledge and Resume.
    Blocked {
        reason: String,
        to: String,
    },
    /// State loss (§6.7). Nothing has been changed yet.
    RecoveryRequired(String),
    Recovering,
    /// R6: the user chooses.
    Choose {
        classification: Classification,
        backups: Vec<String>,
    },
    /// D20: the user may try again, or start over while nothing was deleted.
    RecoveryBlocked(recovery::Blocked),
    /// A recovery that a build before v0.2.1 left pending. Nothing is written until the user
    /// chooses *Rebuild from the saved copies* (§6.7).
    OldRecovery(recovery::OldLive),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowKind {
    Register,
    Add,
    /// Re-login of a managed account (§5.4).
    Relogin,
    /// Deleting an account, or removing a registered folder from the list (§5.10).
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flow {
    Idle,
    Running(FlowKind, Provider),
    Done { kind: FlowKind, label: String },
    Failed(FlowKind, FlowError),
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub mode: Mode,
    pub model: Arc<Model>,
    pub settings: Settings,
    pub in_flight: BTreeSet<String>,
    pub versions: HashMap<Provider, String>,
    /// The capabilities in use: the shipped matrix with the local overrides (§6.3).
    pub matrix: Arc<Matrix>,
    /// Unix seconds of the next automatic refresh; `None` = off or paused.
    pub next_refresh: Option<Epoch>,
    pub flow: Flow,
    /// A verification link the running sign-in printed: shown as text, never opened (§5.3).
    pub flow_link: Option<String>,
    /// Old (promoted, not active) generations per managed account, for Manage (§5.9).
    pub old_generations: HashMap<String, OldGenerations>,
    /// Login folders that no account uses, kept on disk and listed in Manage (§5.4, D75).
    pub kept_folders: Vec<PathBuf>,
    /// Deleted accounts whose login folder is not gone yet, with what is in the way (§5.10).
    pub cleanup_pending: Vec<CleanupPending>,
    /// The last command that failed, in words.
    pub notice: Option<String>,
    pub quit: bool,
    /// The shim switch of Settings (D40); `None` until read.
    pub shim: Option<ShimView>,
}

/// What Settings shows about routing `codex` through AI Quota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShimView {
    pub status: aq_shim::setup::Status,
    /// Enable or disable is running.
    pub busy: bool,
    /// What the last enable or disable said; `Err` = it did not happen.
    pub last: Option<Result<String, String>>,
}

impl Snapshot {
    /// Whether the installed `agy` is isolation-verified (§3.2): the tab offers Register, Add and
    /// Manage, and managed cards offer Re-login.
    pub fn agy_isolated(&self, cfg: &Config) -> bool {
        self.versions
            .get(&Provider::Antigravity)
            .is_some_and(|v| cfg.matrix.isolation_verified(v))
    }

    /// Whether the card of `p` offers Wake: the installed version starts windows (§5.6 W6).
    pub fn wake_offered(&self, p: Provider) -> bool {
        crate::wake::offered(&self.matrix, p, self.versions.get(&p).map(String::as_str))
    }

    pub fn unsupported(&self, cfg: &Config, p: Provider) -> Option<&str> {
        let cli = match p {
            Provider::Codex => Cli::Codex,
            Provider::Antigravity => Cli::Agy,
        };
        self.versions
            .get(&p)
            .map(String::as_str)
            .filter(|v| !cfg.matrix.lookup(cli, v).supported)
    }

    pub fn writable(&self) -> bool {
        self.mode == Mode::Normal
    }
}

#[derive(Debug, Clone)]
pub enum Cmd {
    Refresh(Option<Provider>),
    Settings(Box<Settings>),
    Rename(String, Option<String>),
    SetHidden(String, bool),
    /// The auto-switch opt-in of a managed Codex account (§4.1, §4.3).
    SetAutoSwitch(String, bool),
    /// Read the shim's status again (`aq shim status`).
    ShimStatus,
    /// `aq shim enable` (true) or `disable` (false), from the Settings switch (D40).
    ShimRoute(bool),
    /// The wake opt-in of a managed account (§5.6). For a suspended unit it does not lift the
    /// suspension: that is `ReenableWake`.
    SetWake(String, bool),
    /// The answer of the dialog that turns a suspended wake on again (§5.6 W8).
    ReenableWake(String, bool),
    /// A dialog that pauses scheduling opened or closed (§6.2).
    Pause(bool),
    Register(Provider, PathBuf),
    Add(Provider),
    /// Re-login of a managed account (§5.4).
    Relogin(String),
    /// Delete an account, as the dialog showed it (§5.10).
    Delete(Box<Confirmation>),
    CancelFlow,
    DismissFlow,
    DismissNotice,
    /// Acknowledge a quarantined reset with what the user believes (§5.8 step 9).
    Acknowledge(String, String),
    AcknowledgeStateLoss,
    ResumeActivation,
    StartRecovery,
    LeaveBlockedRecovery(recovery::Leave),
    Choose(Choice),
    Quit,
}

/// The switch of Settings: what `aq shim enable | disable` do, and what to tell the user.
fn route_codex(cfg: &Config, on: bool) -> Result<String, String> {
    if on {
        crate::shim::enable(cfg).map(|e| {
            format!(
                "On: `codex` {} now goes through AI Quota. Open a new terminal for it to take \
                 effect.",
                e.version
            )
        })
    } else {
        crate::shim::disable(cfg)
            .map(|_| "Off: open a new terminal for it to take effect.".to_string())
    }
}

/// Handle to the engine thread.
pub struct Engine {
    tx: mpsc::UnboundedSender<Cmd>,
    shared: Arc<Mutex<Arc<Snapshot>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

impl Engine {
    /// Starts the thread. `wake` is called after every new snapshot (the GUI repaints).
    pub fn start(cfg: Arc<Config>, writer: Option<WriterLock>, wake: Wake) -> Engine {
        Engine::start_with(cfg, writer, wake, Arc::new(NoHooks))
    }

    /// As [`Engine::start`], with faults injected into a deletion and its reconciliation (tests).
    pub fn start_with(
        cfg: Arc<Config>,
        writer: Option<WriterLock>,
        wake: Wake,
        hooks: Arc<dyn Hooks + Send + Sync>,
    ) -> Engine {
        let (tx, rx) = mpsc::unbounded_channel();
        let first = Snapshot {
            mode: Mode::Starting,
            model: Arc::new(Model::default()),
            settings: Settings::default(),
            in_flight: BTreeSet::new(),
            versions: HashMap::new(),
            matrix: cfg.matrix.clone(),
            next_refresh: None,
            flow: Flow::Idle,
            flow_link: None,
            old_generations: HashMap::new(),
            kept_folders: Vec::new(),
            cleanup_pending: Vec::new(),
            notice: None,
            quit: false,
            shim: None,
        };
        let shared = Arc::new(Mutex::new(Arc::new(first.clone())));
        let out = shared.clone();
        let thread = std::thread::Builder::new()
            .name("engine".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                let mut w = Worker {
                    cfg,
                    rx,
                    out,
                    wake,
                    snap: first,
                    hooks,
                };
                rt.block_on(w.run(writer));
                w.snap.quit = true;
                w.post();
                // Children die with the job; a hung blocking task must not hold the exit.
                rt.shutdown_timeout(Duration::from_secs(2));
            })
            .expect("engine thread");
        Engine {
            tx,
            shared,
            thread: Some(thread),
        }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.shared.lock().expect("snapshot").clone()
    }

    /// Asks the engine to stop and waits until the writer lock is released.
    pub fn stop(&mut self) {
        self.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The GUI resumes an activation in its own process: there is no other GUI to signal.
struct NoGui;
impl Quiesce for NoGui {
    fn signal_exit(&self, _: &DataRoot) {}
}

/// R6 in a window: publishes the question and waits for the answer.
struct WindowChooser {
    ask: mpsc::UnboundedSender<(Classification, Vec<String>)>,
    answer: Mutex<std_mpsc::Receiver<Choice>>,
}

/// Raised when the window closes while R6 waits: the journal stays at R5 and resumes later.
struct Closed;

impl recovery::Chooser for WindowChooser {
    fn choose(&self, c: Classification, backups: &[String]) -> Choice {
        let _ = self.ask.send((c, backups.to_vec()));
        match self.answer.lock().expect("answer").recv() {
            Ok(choice) => choice,
            Err(_) => std::panic::resume_unwind(Box::new(Closed)),
        }
    }
}

enum Next {
    Quit,
    /// Open the state again (after an activation, a recovery, or a retry).
    Reopen,
}

enum FlowMsg {
    /// The folder, and its verified login with the card it moves, if any (Q41).
    Register(PathBuf, Result<(Verified, Option<String>), FlowError>),
    Add(Pending, Result<Verified, FlowError>),
    Relogin(PendingGeneration, Result<Verified, FlowError>),
    /// A verification link printed by the running sign-in.
    Link(String),
}

struct Worker {
    cfg: Arc<Config>,
    rx: mpsc::UnboundedReceiver<Cmd>,
    out: Arc<Mutex<Arc<Snapshot>>>,
    wake: Wake,
    snap: Snapshot,
    hooks: Arc<dyn Hooks + Send + Sync>,
}

fn trigger_text(t: &RecoveryTrigger) -> String {
    match t {
        RecoveryTrigger::Missing => "The state database is missing.".into(),
        RecoveryTrigger::Unreadable(_) => "The state database cannot be read.".into(),
        RecoveryTrigger::IntegrityFailed(_) => {
            "The state database failed its integrity check.".into()
        }
    }
}

impl Worker {
    fn post(&self) {
        *self.out.lock().expect("snapshot") = Arc::new(self.snap.clone());
        (self.wake)();
    }

    fn mode(&mut self, m: Mode) {
        self.snap.mode = m;
        self.snap.in_flight.clear();
        self.snap.next_refresh = None;
        self.post();
    }

    /// Shows whatever the database holds, without the writer lock.
    fn load_read_only(&mut self) {
        if let Ok(s) = Settings::load(&self.cfg.root) {
            self.snap.settings = s.settings();
        }
        let loaded = Store::open_reader(&self.cfg.root, BUILD_SCHEMA).and_then(|s| {
            Model::load(&s, now_epoch(), &mut LearnCache::default(), &HashMap::new())
        });
        self.snap.model = Arc::new(loaded.unwrap_or_default());
    }

    async fn run(&mut self, mut writer: Option<WriterLock>) {
        loop {
            let next = match self.open(writer.take()).await {
                Ok(n) => n,
                Err(e) => {
                    self.mode(Mode::Failed(aq_store::log::sanitize(&e.to_string())));
                    self.wait_quit().await
                }
            };
            if matches!(next, Next::Quit) {
                return;
            }
        }
    }

    async fn wait_quit(&mut self) -> Next {
        loop {
            match self.rx.recv().await {
                None | Some(Cmd::Quit) => return Next::Quit,
                _ => {}
            }
        }
    }

    /// Waits for a command, or for the next retry.
    async fn wait_retry(&mut self) -> Next {
        tokio::select! {
            c = self.rx.recv() => match c {
                None | Some(Cmd::Quit) => Next::Quit,
                _ => Next::Reopen,
            },
            () = tokio::time::sleep(RETRY) => Next::Reopen,
        }
    }

    async fn waiting(&mut self) -> Next {
        let activation = matches!(
            Journal::read(&self.cfg.root), Ok(Some(j)) if !j.is_done()
        );
        self.load_read_only();
        if activation {
            Arc::make_mut(&mut self.snap.model).recovery_ok = false;
        }
        self.mode(Mode::Waiting { activation });
        self.wait_retry().await
    }

    async fn open(&mut self, writer: Option<WriterLock>) -> aq_store::Result<Next> {
        let now = now_epoch();
        let root = self.cfg.root.clone();
        let writer = match writer {
            Some(w) => w,
            None => match WriterLock::try_acquire(&root, now) {
                Ok(w) => w,
                Err(Error::WriterBusy) => return Ok(self.waiting().await),
                Err(e) => return Err(e),
            },
        };
        match Store::open_writer(&root, &writer, BUILD_SCHEMA, now)? {
            OpenOutcome::Opened(store) if store.is_writable() => self.normal(store, writer).await,
            OpenOutcome::Opened(store)
                if matches!(
                    store.access(),
                    Access::ReadOnly(ReadOnlyReason::NotActivated { .. })
                ) =>
            {
                drop(store);
                let own = env!("CARGO_PKG_VERSION");
                if self.cfg.is_active_build() {
                    drop(writer); // the activation takes it itself
                    return self.resume_activation(None).await;
                }
                drop(writer);
                self.load_read_only();
                Arc::make_mut(&mut self.snap.model).recovery_ok = false;
                self.mode(Mode::ReadOnly(format!(
                    "the update to {own} is not activated. Close this window and run `aq activate \
                     {own}`"
                )));
                Ok(self.wait_quit().await)
            }
            OpenOutcome::Opened(store) => {
                let found = store.found_schema();
                drop(store);
                self.load_read_only();
                self.mode(Mode::ReadOnly(format!(
                    "written by another version (schema {}.{}, this build uses {}.{})",
                    found.major, found.minor, BUILD_SCHEMA.major, BUILD_SCHEMA.minor
                )));
                Ok(self.wait_quit().await)
            }
            OpenOutcome::RecoveryRequired(t) => {
                self.snap.model = Arc::default();
                self.mode(Mode::RecoveryRequired(trigger_text(&t)));
                loop {
                    match self.rx.recv().await {
                        None | Some(Cmd::Quit) => return Ok(Next::Quit),
                        Some(Cmd::StartRecovery) => return self.recover(writer, None).await,
                        _ => {}
                    }
                }
            }
            OpenOutcome::JournalPending(j) if j.is_recovery() => {
                self.snap.model = Arc::default();
                if let Some(live) = recovery::old_recovery(&root, &j) {
                    self.mode(Mode::OldRecovery(live));
                    loop {
                        match self.rx.recv().await {
                            None | Some(Cmd::Quit) => return Ok(Next::Quit),
                            Some(Cmd::LeaveBlockedRecovery(recovery::Leave::Rebuild)) => {
                                return self.recover(writer, Some(recovery::Leave::Rebuild)).await;
                            }
                            _ => {}
                        }
                    }
                }
                let Some(b) = recovery::blocked(&root, &j) else {
                    return self.recover(writer, None).await;
                };
                self.mode(Mode::RecoveryBlocked(b));
                loop {
                    match self.rx.recv().await {
                        None | Some(Cmd::Quit) => return Ok(Next::Quit),
                        Some(Cmd::LeaveBlockedRecovery(how)) => {
                            return self.recover(writer, Some(how)).await;
                        }
                        _ => {}
                    }
                }
            }
            OpenOutcome::JournalPending(j) => {
                drop(writer); // the activation takes it itself
                if j.state == JournalState::Blocked {
                    self.blocked(*j).await
                } else {
                    self.resume_activation(None).await
                }
            }
        }
    }

    async fn resume_activation(&mut self, blocked: Option<BlockedMode>) -> aq_store::Result<Next> {
        self.load_read_only();
        Arc::make_mut(&mut self.snap.model).recovery_ok = false;
        self.mode(Mode::Waiting { activation: true });
        let now = now_epoch();
        let req = activation::Request {
            from: env!("CARGO_PKG_VERSION"),
            to: env!("CARGO_PKG_VERSION"),
            target_schema: BUILD_SCHEMA,
            owner: now,
            now,
        };
        let env = activation::Env::new(&NoGui, &NoHooks);
        let root = self.cfg.root.clone();
        let r = tokio::task::block_in_place(|| match blocked {
            Some(b) => b.resume(&root, &req, &env),
            None => activation::activate(&root, &req, &env),
        });
        match r {
            Ok(_) => Ok(Next::Reopen),
            // D25: this build would open the state read-only; a later build finishes it.
            // So is one towards a build that is too old, or an older build's recovery.
            Err(
                Error::ActivationBusy
                | Error::AdmissionTimeout
                | Error::ReadOnly(_)
                | Error::Refused(_),
            ) => Ok(self.waiting().await),
            Err(e) => Err(e),
        }
    }

    /// Activation blocked (§6.7 step 4).
    async fn blocked(&mut self, j: Journal) -> aq_store::Result<Next> {
        let now = now_epoch();
        let b = match BlockedMode::take_over(&self.cfg.root, now, now) {
            Ok(b) => b,
            Err(Error::ActivationBusy | Error::WriterBusy | Error::Refused(_)) => {
                return Ok(self.waiting().await);
            }
            Err(e) => return Err(e),
        };
        b.apply_restart_rules(now)?;
        if let Ok(s) = Settings::load(&self.cfg.root) {
            self.snap.settings = s.settings();
        }
        loop {
            let mut m = Model::load(
                b.store(),
                now_epoch(),
                &mut LearnCache::default(),
                &HashMap::new(),
            )?;
            m.recovery_ok = false; // no decision while the journal is not done
            self.snap.model = Arc::new(m);
            self.mode(Mode::Blocked {
                reason: j.reason.clone().unwrap_or_default(),
                to: j.to.clone().unwrap_or_default(),
            });
            match self.rx.recv().await {
                None | Some(Cmd::Quit) => return Ok(Next::Quit),
                Some(Cmd::Acknowledge(id, belief)) => {
                    let r = b.acknowledge_reset(&id, &belief, now_epoch());
                    self.note(r);
                }
                Some(Cmd::ResumeActivation) => return self.resume_activation(Some(b)).await,
                _ => {}
            }
        }
    }

    /// Recovery R1–R10, on a blocking thread; R6 is asked in the window.
    async fn recover(
        &mut self,
        writer: WriterLock,
        leave: Option<recovery::Leave>,
    ) -> aq_store::Result<Next> {
        self.mode(Mode::Recovering);
        let root = self.cfg.root.clone();
        let (ask_tx, mut ask_rx) = mpsc::unbounded_channel();
        let (ans_tx, ans_rx) = std_mpsc::channel();
        let mut task = tokio::task::spawn_blocking(move || {
            let chooser = WindowChooser {
                ask: ask_tx,
                answer: Mutex::new(ans_rx),
            };
            let now = now_epoch();
            let env = recovery::Env::new(&NoHooks, &chooser);
            let owner = writer.producer_epoch;
            match leave {
                None => recovery::run(&root, owner, now, Some(writer), &env),
                Some(how) => recovery::leave_blocked(&root, owner, now, Some(writer), &env, how),
            }
        });
        loop {
            tokio::select! {
                r = &mut task => {
                    return match r {
                        // Done or blocked: the journal says which.
                        Ok(Ok(_)) => Ok(Next::Reopen),
                        Ok(Err(Error::ActivationBusy)) => Ok(self.waiting().await),
                        Ok(Err(e)) => Err(e),
                        Err(_) => Ok(Next::Quit),
                    };
                }
                Some((classification, backups)) = ask_rx.recv() => {
                    self.mode(Mode::Choose { classification, backups });
                }
                c = self.rx.recv() => match c {
                    None | Some(Cmd::Quit) => {
                        // Only R6 waits for the user; any other step finishes by itself first.
                        drop(ans_tx);
                        let _ = task.await;
                        return Ok(Next::Quit);
                    }
                    Some(Cmd::Choose(choice)) => {
                        let _ = ans_tx.send(choice);
                        self.mode(Mode::Recovering);
                    }
                    _ => {}
                }
            }
        }
    }

    fn note<T>(&mut self, r: aq_store::Result<T>) {
        if let Err(e) = r {
            self.snap.notice = Some(aq_store::log::sanitize(&e.to_string()));
        }
    }

    fn sync(&mut self, rt: &Runtime) {
        self.snap.model = Arc::new(rt.model.clone());
        self.snap.in_flight = rt.in_flight();
        self.snap.versions = rt.versions.clone();
        self.snap.matrix = rt.cfg.matrix.clone();
        self.snap.settings = rt.settings.clone();
        self.post();
    }

    fn shim_status(&mut self, last: Option<Result<String, String>>) {
        self.snap.shim = Some(ShimView {
            status: crate::shim::status(&self.cfg),
            busy: false,
            last,
        });
    }

    async fn normal(&mut self, store: Store, _writer: WriterLock) -> aq_store::Result<Next> {
        store.apply_restart_rules(now_epoch())?;
        // §5.10: before any read, routing decision or wake.
        self.snap.cleanup_pending = store.reconcile(&*self.hooks)?;
        // §5.4: an interrupted re-login left an unpromoted generation; promoted ones stay (§5.9).
        store.cleanup_unpromoted_generations()?;
        // D33, D75: an interrupted Add left a folder with its mark and no row. Others are kept.
        store.cleanup_interrupted_adds()?;
        self.snap.kept_folders = store.kept_folders()?;
        self.snap.old_generations = accounts::old_generations(&store);
        let settings = match Settings::load(&self.cfg.root) {
            Ok(s) => s.settings(),
            Err(e) => {
                self.snap.notice = Some(format!("Settings not read, defaults in use ({e})"));
                Settings::default()
            }
        };
        if matches!(Journal::read(&self.cfg.root), Ok(Some(j)) if j.is_recovery())
            && activation::active_is_too_old(&self.cfg.root)
        {
            self.snap.notice = Some(format!(
                "The recovery is done. To finish the update, close this window and run `aq \
                 activate {}`",
                env!("CARGO_PKG_VERSION")
            ));
        }
        let mut rt = Runtime::new(self.cfg.clone(), store, settings)?;
        self.shim_status(None);
        let (shim_tx, mut shim_rx) = mpsc::unbounded_channel::<Result<String, String>>();
        // The GUI coordinator is the routing writer (§4.3).
        rt.routing = true;
        let r = rt.route(rt.now());
        self.note(r);
        // §5.6 W6 step 1: this is the application start; the first reads follow.
        let r = rt.wake_begin();
        self.note(r);
        self.snap.mode = Mode::Normal;
        // T29: the published state is on screen before the first read ends.
        self.sync(&rt);
        rt.refresh_all(None);
        self.sync(&rt);

        let (flow_tx, mut flow_rx) = mpsc::unbounded_channel::<FlowMsg>();
        let mut flow_cancel = Cancel::new();
        let mut paused = false;
        let mut deleting: Option<Confirmation> = None;
        let mut last = Instant::now();
        // §4.3: re-decide at least every 5 minutes, whatever the reads do.
        let mut redecide =
            tokio::time::interval(Duration::from_secs(crate::routing::REDECIDE_SECS));
        redecide.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        redecide.tick().await;
        loop {
            // §5.10 step 1: the read of the account in flight has ended.
            if deleting
                .as_ref()
                .is_some_and(|c| !rt.reading(&c.account.id))
                && let Some(c) = deleting.take()
                && !self.delete(&mut rt, &c)
            {
                rt.shutdown().await;
                return Ok(self.stopped().await);
            }
            let interval = Duration::from_secs(rt.interval() as u64);
            let running = matches!(self.snap.flow, Flow::Running(..));
            let on = rt.settings.auto_refresh && !paused && !running;
            rt.set_paused(paused || running);
            // While paused the countdown stops; on resume an overdue refresh runs at once.
            let mut due = last + interval;
            // §6.2 (D46): with an auto-switch opt-in every unit has its own cadence.
            let cadenced = rt.cadenced();
            if cadenced {
                let wait = rt.next_due().map_or(MAX_WAIT_SECS, |d| d - rt.now());
                due = Instant::now() + Duration::from_secs(wait.clamp(0, MAX_WAIT_SECS) as u64);
            }
            self.snap.next_refresh = on.then(|| {
                if cadenced {
                    let now = rt.now();
                    return rt.next_due().unwrap_or(now + MAX_WAIT_SECS).max(now);
                }
                rt.now()
                    + due
                        .saturating_duration_since(Instant::now())
                        .as_secs_f64()
                        .round() as i64
            });
            self.sync(&rt);
            tokio::select! {
                           e = rt.next_event() => {
                               let r = rt.handle(e);
                               self.note(r);
                           }
                           () = tokio::time::sleep_until(due.into()), if on => {
                               last = Instant::now();
                               if cadenced {
                                   rt.refresh_due();
                               } else {
                                   rt.refresh_all(None);
                               }
                           }
                           Some(said) = shim_rx.recv() => {
                               // Enable stored the real `codex` path: keep it in what is saved next.
                               if let Ok(s) = Settings::load(&self.cfg.root) {
                                   let mut mine = rt.settings.clone();
                                   mine.real_codex_path = s.settings().real_codex_path;
                                   rt.set_settings(mine);
                               }
                               self.shim_status(Some(said));
                           }
                           _ = redecide.tick() => {
                               let r = rt.route(rt.now());
                               self.note(r);
                           }
                           Some(m) = flow_rx.recv() => {
                               let now = now_epoch();
                               if let FlowMsg::Link(l) = m {
                                   if matches!(self.snap.flow, Flow::Running(..)) {
                                       self.snap.flow_link = Some(l);
                                   }
                                   continue;
                               }
                               self.snap.flow_link = None;
                               let (kind, r) = match m {
                                   FlowMsg::Link(_) => unreachable!("handled above"),
                                   FlowMsg::Relogin(p, v) => {
                                       let r = match v {
                                           Ok(v) => p.commit(&rt.store, &v, now),
                                           Err(e) => {
                                               p.discard(&rt.store);
                                               Err(e)
                                           }
                                       };
                                       let r = r.and_then(|()| {
                                           rt.generation_promoted(&p.id, p.n)
                                               .map_err(|e| FlowError::Store(e.to_string()))
                                       });
                                       self.snap.old_generations = accounts::old_generations(&rt.store);
                                       self.snap.flow = match r {
                                           Ok(()) => Flow::Done { kind: FlowKind::Relogin, label: p.label },
                                           Err(e) => Flow::Failed(FlowKind::Relogin, e),
                                       };
                                       continue;
                                   }
                                   FlowMsg::Register(dir, v) => (
                                       FlowKind::Register,
                                       v.and_then(|(v, moved)| {
                                           inventory::register(&rt.store, &v, &dir, now, moved.as_deref())
                                       }),
                                   ),
                                   FlowMsg::Add(p, v) => (FlowKind::Add, match v {
                                       Ok(v) => p.commit(&rt.store, &v, now).map(|()| (p.id, p.label)),
                                       Err(e) => {
                                           p.discard(&rt.store);
                                           Err(e)
                                       }
                                   }),
                               };
                               self.snap.flow = match r {
                                   Ok((id, label)) => {
                                       let r = rt.account_added(&id);
                                       self.note(r);
                                       Flow::Done { kind, label }
                                   }
                                   Err(e) => Flow::Failed(kind, e),
                               };
                           }
                           c = self.rx.recv() => match c {
                               None | Some(Cmd::Quit) => {
                                   flow_cancel.cancel();
                                   // An Add or Re-login in progress removes its own folder before the window
                                   // goes; otherwise the next start does (§5.4).
                                   let until = Instant::now() + Duration::from_secs(3);
                                   if running {
            loop {
                                       match tokio::time::timeout_at(until.into(), flow_rx.recv()).await {
                                           Ok(Some(FlowMsg::Link(_))) => continue,
                                           Ok(Some(FlowMsg::Add(p, _))) => p.discard(&rt.store),
                                           Ok(Some(FlowMsg::Relogin(p, _))) => p.discard(&rt.store),
                                           _ => {}
                                       }
                                       break;
                                   }
            }
                                   rt.shutdown().await;
                                   return Ok(Next::Quit);
                               }
                               Some(Cmd::Refresh(p)) => {
                                   if p.is_none() {
                                       last = Instant::now();
                                   }
                                   rt.refresh_all(p);
                               }
                               Some(Cmd::Settings(mut s)) => {
                                   // The real `codex` path belongs to shim enable (§5.7), here or
                                   // in `aq shim enable`: the window's copy may be older.
                                   if let Ok(disk) = Settings::load(&self.cfg.root) {
                                       s.real_codex_path = disk.settings().real_codex_path;
                                   }
                                   let r = s.save(&self.cfg.root);
                                   self.note(r);
                                   rt.set_settings(*s);
                               }
                               Some(Cmd::Rename(id, name)) => {
                                   let r = rt
                                       .store
                                       .set_nickname(&id, name.as_deref(), now_epoch())
                                       .and_then(|()| rt.reload());
                                   self.note(r);
                               }
                               Some(Cmd::SetHidden(id, hidden)) => {
                                   let r = rt.set_hidden(&id, hidden);
                                   self.note(r);
                               }
                               Some(Cmd::SetAutoSwitch(id, on)) => {
                                   let r = rt.set_auto_switch(&id, on);
                                   self.note(r);
                               }
                               Some(Cmd::ShimStatus) => {
                                   let busy = self.snap.shim.as_ref().is_some_and(|s| s.busy);
                                   if !busy {
                                       self.shim_status(None);
                                   }
                               }
                               Some(Cmd::ShimRoute(on)) => {
                                   if let Some(v) = self.snap.shim.as_mut().filter(|v| !v.busy) {
                                       (v.busy, v.last) = (true, None);
                                       let (cfg, tx) = (rt.cfg.clone(), shim_tx.clone());
                                       // Its own thread: enable runs `codex --version`.
                                       std::thread::spawn(move || {
                                           let _ = tx.send(route_codex(&cfg, on));
                                       });
                                   }
                               }
                               Some(Cmd::SetWake(id, on)) => {
                                   let r = rt.set_wake(&id, on);
                                   self.note(r);
                               }
                               Some(Cmd::ReenableWake(id, yes)) => {
                                   let r = rt.reenable_wake(&id, yes);
                                   self.note(r);
                               }
                               Some(Cmd::Pause(p)) => {
                                   paused = p;
                                   if p {
                                       self.snap.old_generations = accounts::old_generations(&rt.store);
                                       self.snap.kept_folders =
                                           rt.store.kept_folders().unwrap_or_default();
                                   }
                               }
                               Some(Cmd::Register(provider, dir)) if !running => {
                                   flow_cancel = Cancel::new();
                                   self.snap.flow = Flow::Running(FlowKind::Register, provider);
                                   self.spawn_register(&rt, provider, dir, flow_cancel.clone(), flow_tx.clone());
                               }
                               Some(Cmd::Add(provider)) if !running => {
                                   flow_cancel = Cancel::new();
                                   self.snap.flow_link = None;
                                   self.snap.flow = match self.spawn_add(
                                       &rt, provider, flow_cancel.clone(), flow_tx.clone(),
                                   ) {
                                       Ok(()) => Flow::Running(FlowKind::Add, provider),
                                       Err(e) => Flow::Failed(FlowKind::Add, e),
                                   };
                               }
                               Some(Cmd::Relogin(id)) if !running => {
                                   flow_cancel = Cancel::new();
                                   self.snap.flow_link = None;
                                   self.snap.flow = match self.spawn_relogin(
                                       &rt, &id, flow_cancel.clone(), flow_tx.clone(),
                                   ) {
                                       Ok(p) => Flow::Running(FlowKind::Relogin, p),
                                       Err(e) => Flow::Failed(FlowKind::Relogin, e),
                                   };
                               }
                               Some(Cmd::Delete(c)) if !running => {
                                   let provider = crate::model::parse_provider(&c.account.provider)
                                       .unwrap_or(Provider::Codex);
                                   self.snap.flow = Flow::Running(FlowKind::Delete, provider);
                                   rt.hold(&c.account.id);
                                   deleting = Some(*c);
                               }
                               // D72. A second confirmation of the same deletion does nothing.
                               Some(Cmd::Delete(_)) if deleting.is_none() => {
                                   self.snap.notice = Some(
                                       "The account was not deleted: a sign-in or a check is \
                                        running. Try again when it has ended.".into(),
                                   );
                               }
                               Some(Cmd::CancelFlow) => flow_cancel.cancel(),
                               Some(Cmd::DismissFlow) if !running => self.snap.flow = Flow::Idle,
                               Some(Cmd::DismissNotice) => self.snap.notice = None,
                               Some(Cmd::Acknowledge(id, belief)) => {
                                   let r = rt
                                       .store
                                       .acknowledge_reset(&id, &belief, now_epoch())
                                       .and_then(|()| rt.reload());
                                   self.note(r);
                               }
                               Some(Cmd::AcknowledgeStateLoss) => {
                                   let r = rt.store.acknowledge_state_loss().and_then(|()| rt.reload());
                                   self.note(r);
                               }
                               Some(_) => {}
                           }
                       }
        }
    }

    /// Steps (2) to (6) of §5.10. `false`: nothing says whether the account was deleted, so
    /// nothing may be read, targeted or woken until the next start.
    fn delete(&mut self, rt: &mut Runtime, c: &Confirmation) -> bool {
        let id = &c.account.id;
        let label = c
            .account
            .nickname
            .clone()
            .unwrap_or_else(|| c.account.label.clone());
        let hooks = self.hooks.clone();
        let d = tokio::task::block_in_place(|| rt.store.delete_account(c, now_epoch(), &*hooks));
        // The id and the kind of result only: no name, e-mail or path.
        let (outcome, why) = match &d {
            Deletion::Done => ("deleted", None),
            Deletion::Refused(r) => ("refused", Some(r.text())),
            Deletion::NotPutBack(_) => (
                "folder_not_put_back",
                Some(
                    "The account was not deleted, but its login folder could not be put back. \
                     The next start of AI Quota tries again."
                        .to_string(),
                ),
            ),
            Deletion::Unknown(_) => ("unknown", None),
        };
        self.log_delete(rt, id, outcome);
        match d {
            Deletion::Unknown(_) => {
                self.snap.flow = Flow::Idle;
                self.snap.mode = Mode::ReadOnly(format!(
                    "the result of deleting {label} could not be read. Nothing is read, routed or \
                     woken until AI Quota is started again"
                ));
                return false;
            }
            Deletion::Refused(_) | Deletion::NotPutBack(_) => {
                self.snap.flow = Flow::Failed(
                    FlowKind::Delete,
                    FlowError::NotDeleted(aq_store::log::sanitize(&why.unwrap_or_default())),
                );
                let r = rt.release(id);
                self.note(r);
            }
            Deletion::Done => {
                let r = rt.account_deleted(id);
                self.note(r);
                self.sync(rt);
                let left = tokio::task::block_in_place(|| rt.store.purge_deleted(id, &*hooks));
                if let Some(p) = left {
                    self.log_delete(rt, id, "cleanup_pending");
                    self.snap.cleanup_pending.push(p);
                }
                self.snap.flow = Flow::Done {
                    kind: FlowKind::Delete,
                    label,
                };
            }
        }
        self.snap.kept_folders = rt.store.kept_folders().unwrap_or_default();
        self.snap.old_generations = accounts::old_generations(&rt.store);
        true
    }

    fn log_delete(&self, rt: &Runtime, id: &str, outcome: &str) {
        let _ = rt.store.log(&LogEntry {
            ts: now_epoch(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            component: "accounts".into(),
            event: "account.delete".into(),
            unit: Some(id.into()),
            outcome: Some(outcome.into()),
            ..LogEntry::default()
        });
    }

    /// Nothing runs any more; the window shows what it has until it is closed. The writer lock
    /// stays held, so no other process of the app reads or starts anything either.
    async fn stopped(&mut self) -> Next {
        self.snap.in_flight.clear();
        self.snap.next_refresh = None;
        self.post();
        loop {
            if let None | Some(Cmd::Quit) = self.rx.recv().await {
                return Next::Quit;
            }
        }
    }

    /// D81, for the programs that the account flows start.
    fn follow_codex(&mut self) {
        if let Some(c) = self.cfg.follow_codex() {
            self.cfg = Arc::new(c);
        }
    }

    fn spawn_register(
        &mut self,
        rt: &Runtime,
        provider: Provider,
        dir: PathBuf,
        cancel: Cancel,
        tx: mpsc::UnboundedSender<FlowMsg>,
    ) {
        self.follow_codex();
        let (cfg, codex, agy) = (self.cfg.clone(), rt.codex.clone(), rt.agy.clone());
        let accounts = rt.store.accounts().unwrap_or_default();
        tokio::spawn(async move {
            let r = match inventory::check_folder(&cfg.root, provider, &dir)
                .and_then(|d| inventory::folder_in_use(&accounts, &d).map(|()| d))
            {
                Ok(d) => match inventory::verify(&cfg, &codex, &agy, provider, &d, &cancel).await {
                    Ok(v) => {
                        let moved =
                            inventory::moved_card(&cfg, &codex, &agy, &accounts, &v, &d, &cancel)
                                .await;
                        Ok((d, (v, moved)))
                    }
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };
            let (dir, r) = match r {
                Ok((d, v)) => (d, Ok(v)),
                Err(e) => (dir, Err(e)),
            };
            let _ = tx.send(FlowMsg::Register(dir, r));
        });
    }

    /// The installed `agy` is known not to be isolation-verified: Add and Re-login are refused
    /// before any folder is made (§3.2, A2). An unknown version is checked again by the flow.
    fn agy_refused(&self) -> Option<FlowError> {
        self.snap
            .versions
            .get(&Provider::Antigravity)
            .filter(|v| !self.cfg.matrix.isolation_verified(v))
            .map(|v| FlowError::NotIsolated(v.clone()))
    }

    fn spawn_add(
        &mut self,
        rt: &Runtime,
        provider: Provider,
        cancel: Cancel,
        tx: mpsc::UnboundedSender<FlowMsg>,
    ) -> Result<(), FlowError> {
        self.follow_codex();
        match provider {
            Provider::Codex => {
                self.cfg
                    .codex
                    .as_ref()
                    .ok_or(FlowError::CliMissing("codex"))?;
            }
            Provider::Antigravity => {
                self.cfg.agy.as_ref().ok_or(FlowError::CliMissing("agy"))?;
                if let Some(e) = self.agy_refused() {
                    return Err(e);
                }
            }
        }
        let p = Pending::create(&rt.store, provider)?;
        let (cfg, codex, agy, job) = (
            self.cfg.clone(),
            rt.codex.clone(),
            rt.agy.clone(),
            rt.job.clone(),
        );
        tokio::spawn(async move {
            let r = match provider {
                Provider::Codex => {
                    let bin = cfg.codex.clone().expect("checked above");
                    match aq_providers::codex::login(&bin, &p.dir, &job, cfg.login_timeout, &cancel)
                        .await
                    {
                        Ok(()) => {
                            match inventory::verify(&cfg, &codex, &agy, provider, &p.dir, &cancel)
                                .await
                            {
                                // The login said it succeeded but left nothing to read.
                                Err(FlowError::NoLogin) => {
                                    Err(FlowError::Login(LoginError::Failed(Some(0))))
                                }
                                r => r,
                            }
                        }
                        Err(e) => Err(FlowError::Login(e)),
                    }
                }
                Provider::Antigravity => {
                    let links = tx.clone();
                    accounts::agy_protocol(&cfg, &agy, &p.dir, None, &cancel, move |l| {
                        let _ = links.send(FlowMsg::Link(l));
                    })
                    .await
                }
            };
            let _ = tx.send(FlowMsg::Add(p, r));
        });
        Ok(())
    }

    /// Re-login (§5.4): records `g<N+1>` unpromoted, creates it, and logs in there.
    fn spawn_relogin(
        &mut self,
        rt: &Runtime,
        id: &str,
        cancel: Cancel,
        tx: mpsc::UnboundedSender<FlowMsg>,
    ) -> Result<Provider, FlowError> {
        self.follow_codex();
        let a = rt
            .store
            .account(id)
            .map_err(|e| FlowError::Store(e.to_string()))?;
        let provider = crate::model::parse_provider(&a.provider)
            .ok_or_else(|| FlowError::Store(format!("unknown provider {}", a.provider)))?;
        match provider {
            Provider::Codex => {
                self.cfg
                    .codex
                    .as_ref()
                    .ok_or(FlowError::CliMissing("codex"))?;
            }
            Provider::Antigravity => {
                self.cfg.agy.as_ref().ok_or(FlowError::CliMissing("agy"))?;
                if let Some(e) = self.agy_refused() {
                    return Err(e);
                }
            }
        }
        // §5.4: the last read found another account in this card's folder.
        if rt.foreign(id) {
            return Err(FlowError::FolderOfAnother {
                label: a.nickname.unwrap_or(a.label),
            });
        }
        let p = PendingGeneration::create(&rt.store, id, now_epoch())?;
        let (cfg, codex, agy, job) = (
            self.cfg.clone(),
            rt.codex.clone(),
            rt.agy.clone(),
            rt.job.clone(),
        );
        tokio::spawn(async move {
            let expected: Expected = p.expected.clone();
            let r = match provider {
                Provider::Codex => {
                    accounts::codex_relogin(&cfg, &codex, &agy, &job, &p.dir, &expected, &cancel)
                        .await
                }
                Provider::Antigravity => {
                    let links = tx.clone();
                    accounts::agy_protocol(&cfg, &agy, &p.dir, Some(&expected), &cancel, move |l| {
                        let _ = links.send(FlowMsg::Link(l));
                    })
                    .await
                }
            };
            let _ = tx.send(FlowMsg::Relogin(p, r));
        });
        Ok(provider)
    }
}

/// The last attempt status of a unit in a snapshot (tests).
pub fn attempt(s: &Snapshot, unit: &str) -> Option<AttemptStatus> {
    crate::runtime::attempt_of(&s.model, unit)
}
