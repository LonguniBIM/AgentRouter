//! The GUI's background thread (SPEC §6.2, §6.7). It owns the writer lock, the store and the
//! runtime; the window sends [`Cmd`]s and draws the latest [`Snapshot`]. Nothing here draws.

use crate::config::Config;
use crate::inventory::{self, FlowError, Pending, Verified};
use crate::model::{LearnCache, Model};
use crate::runtime::{Runtime, now_epoch};
use aq_core::freshness::AttemptStatus;
use aq_core::model::{Epoch, Provider};
use aq_providers::Cancel;
use aq_providers::capabilities::Cli;
use aq_providers::codex::LoginError;
use aq_store::activation::{self, BlockedMode, Quiesce};
use aq_store::hooks::NoHooks;
use aq_store::journal::{Choice, Classification, Journal, JournalKind, JournalState};
use aq_store::lock::WriterLock;
use aq_store::recovery;
use aq_store::settings::Settings;
use aq_store::store::RecoveryTrigger;
use aq_store::{BUILD_SCHEMA, DataRoot, Error, OpenOutcome, Store};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// How often a read-only window looks again whether it may become the writer.
const RETRY: Duration = Duration::from_millis(500);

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
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowKind {
    Register,
    Add,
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
    /// Unix seconds of the next automatic refresh; `None` = off or paused.
    pub next_refresh: Option<Epoch>,
    pub flow: Flow,
    /// The last command that failed, in words.
    pub notice: Option<String>,
    pub quit: bool,
}

impl Snapshot {
    /// Whether the installed `agy` is isolation-verified (§3.2): the tab offers Register.
    pub fn agy_isolated(&self, cfg: &Config) -> bool {
        self.versions
            .get(&Provider::Antigravity)
            .is_some_and(|v| cfg.matrix.isolation_verified(v))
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
    /// A dialog that pauses scheduling opened or closed (§6.2).
    Pause(bool),
    Register(Provider, PathBuf),
    Add(Provider),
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
        let (tx, rx) = mpsc::unbounded_channel();
        let first = Snapshot {
            mode: Mode::Starting,
            model: Arc::new(Model::default()),
            settings: Settings::default(),
            in_flight: BTreeSet::new(),
            versions: HashMap::new(),
            next_refresh: None,
            flow: Flow::Idle,
            notice: None,
            quit: false,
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
}

struct Worker {
    cfg: Arc<Config>,
    rx: mpsc::UnboundedReceiver<Cmd>,
    out: Arc<Mutex<Arc<Snapshot>>>,
    wake: Wake,
    snap: Snapshot,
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
            OpenOutcome::JournalPending(j) if j.kind == JournalKind::Recovery => {
                self.snap.model = Arc::default();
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
                    self.blocked(j).await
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
            Err(Error::ActivationBusy | Error::AdmissionTimeout | Error::ReadOnly(_)) => {
                Ok(self.waiting().await)
            }
            Err(e) => Err(e),
        }
    }

    /// Activation blocked (§6.7 step 4).
    async fn blocked(&mut self, j: Journal) -> aq_store::Result<Next> {
        let now = now_epoch();
        let b = match BlockedMode::take_over(&self.cfg.root, now, now) {
            Ok(b) => b,
            Err(Error::ActivationBusy | Error::WriterBusy) => return Ok(self.waiting().await),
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
        self.snap.settings = rt.settings.clone();
        self.post();
    }

    async fn normal(&mut self, store: Store, _writer: WriterLock) -> aq_store::Result<Next> {
        store.apply_restart_rules(now_epoch())?;
        let settings = match Settings::load(&self.cfg.root) {
            Ok(s) => s.settings(),
            Err(e) => {
                self.snap.notice = Some(format!("Settings not read, defaults in use ({e})"));
                Settings::default()
            }
        };
        let mut rt = Runtime::new(self.cfg.clone(), store, settings)?;
        self.snap.mode = Mode::Normal;
        // T29: the published state is on screen before the first read ends.
        self.sync(&rt);
        rt.refresh_all(None);
        self.sync(&rt);

        let (flow_tx, mut flow_rx) = mpsc::unbounded_channel::<FlowMsg>();
        let mut flow_cancel = Cancel::new();
        let mut paused = false;
        let mut last = Instant::now();
        loop {
            let interval = Duration::from_secs(rt.interval() as u64);
            let running = matches!(self.snap.flow, Flow::Running(..));
            let on = rt.settings.auto_refresh && !paused && !running;
            // While paused the countdown stops; on resume an overdue refresh runs at once.
            let due = last + interval;
            self.snap.next_refresh = on.then(|| {
                now_epoch()
                    + due
                        .saturating_duration_since(Instant::now())
                        .as_secs_f64()
                        .round() as i64
            });
            self.sync(&rt);
            tokio::select! {
                f = rt.next_finished() => {
                    if let Some(f) = f {
                        let r = rt.apply(f);
                        self.note(r);
                    }
                }
                () = tokio::time::sleep_until(due.into()), if on => {
                    last = Instant::now();
                    rt.refresh_all(None);
                }
                Some(m) = flow_rx.recv() => {
                    let now = now_epoch();
                    let (kind, r) = match m {
                        FlowMsg::Register(dir, v) => (
                            FlowKind::Register,
                            v.and_then(|(v, moved)| {
                                inventory::register(&rt.store, &v, &dir, now, moved.as_deref())
                            }),
                        ),
                        FlowMsg::Add(p, v) => (FlowKind::Add, match v {
                            Ok(v) => p.commit(&rt.store, &v, now).map(|()| (p.id, p.label)),
                            Err(e) => {
                                p.discard(rt.store.root());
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
                        // An Add in progress removes its own folder before the window goes.
                        if running
                            && let Ok(Some(FlowMsg::Add(p, _))) =
                                tokio::time::timeout(Duration::from_secs(3), flow_rx.recv()).await
                        {
                            p.discard(rt.store.root());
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
                    Some(Cmd::Settings(s)) => {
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
                    Some(Cmd::Pause(p)) => paused = p,
                    Some(Cmd::Register(provider, dir)) if !running => {
                        flow_cancel = Cancel::new();
                        self.snap.flow = Flow::Running(FlowKind::Register, provider);
                        self.spawn_register(&rt, provider, dir, flow_cancel.clone(), flow_tx.clone());
                    }
                    Some(Cmd::Add(provider)) if !running => {
                        flow_cancel = Cancel::new();
                        self.snap.flow = match self.spawn_add(
                            &rt, provider, flow_cancel.clone(), flow_tx.clone(),
                        ) {
                            Ok(()) => Flow::Running(FlowKind::Add, provider),
                            Err(e) => Flow::Failed(FlowKind::Add, e),
                        };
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

    fn spawn_register(
        &self,
        rt: &Runtime,
        provider: Provider,
        dir: PathBuf,
        cancel: Cancel,
        tx: mpsc::UnboundedSender<FlowMsg>,
    ) {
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

    fn spawn_add(
        &self,
        rt: &Runtime,
        provider: Provider,
        cancel: Cancel,
        tx: mpsc::UnboundedSender<FlowMsg>,
    ) -> Result<(), FlowError> {
        // The Antigravity isolation protocol of §5.3 belongs to M5 (T56).
        if provider != Provider::Codex {
            return Err(FlowError::CliUnsupported {
                cli: "agy",
                version: self
                    .snap
                    .versions
                    .get(&provider)
                    .cloned()
                    .unwrap_or_default(),
            });
        }
        let bin = self
            .cfg
            .codex
            .clone()
            .ok_or(FlowError::CliMissing("codex"))?;
        let p = Pending::create(&rt.store, provider)?;
        let (cfg, codex, agy, job) = (
            self.cfg.clone(),
            rt.codex.clone(),
            rt.agy.clone(),
            rt.job.clone(),
        );
        tokio::spawn(async move {
            let login =
                aq_providers::codex::login(&bin, &p.dir, &job, cfg.login_timeout, &cancel).await;
            let r = match login {
                Ok(()) => match inventory::verify(&cfg, &codex, &agy, provider, &p.dir, &cancel)
                    .await
                {
                    // The login said it succeeded but left nothing to read.
                    Err(FlowError::NoLogin) => Err(FlowError::Login(LoginError::Failed(Some(0)))),
                    r => r,
                },
                Err(e) => Err(FlowError::Login(e)),
            };
            let _ = tx.send(FlowMsg::Add(p, r));
        });
        Ok(())
    }
}

/// The last attempt status of a unit in a snapshot (tests).
pub fn attempt(s: &Snapshot, unit: &str) -> Option<AttemptStatus> {
    crate::runtime::attempt_of(&s.model, unit)
}
