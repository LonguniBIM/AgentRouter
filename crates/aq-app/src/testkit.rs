//! Test-only: a temporary data root, copies of the fake CLIs, and the fixture accounts of PLAN §4.
//! Nothing here touches `%LOCALAPPDATA%\AI-Quota`, `~/.codex` or the real `USERPROFILE`. Every
//! account is invented (`example.invalid`).

use crate::clock::{Clock, Sleep};
use crate::config::Config;
use crate::model::Info;
use crate::runtime::now_epoch;
use aq_core::freshness::{BinaryId, UnitValues};
use aq_core::model::{ResetCredits, Restrictions, Window};
use aq_core::validity::agy_key;
use aq_providers::capabilities::{Cli, Matrix};
use aq_store::lock::WriterLock;
use aq_store::settings::Settings;
use aq_store::store::NewAccount;
use aq_store::unit_state::Attempt;
use aq_store::{BUILD_SCHEMA, DataRoot, OpenOutcome, Store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const CODEX_OK: &str = "codex-cli 0.179.0";
pub const AGY_ISOLATED: &str = "1.6.3";
pub const AGY_SHARED: &str = "1.6.2";
pub const GEMINI: &str = "Gemini Models";
pub const CLAUDE: &str = "Claude and GPT models";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Builds the fakes once per test process; returns the folder with the binaries.
fn fakes() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args(["build", "-q", "-p", "fake-codex", "-p", "fake-agy"])
            .current_dir(workspace_root())
            .status()
            .expect("cargo build of the fakes");
        assert!(status.success(), "building the fakes failed");
        std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| workspace_root().join("target"), PathBuf::from)
            .join("debug")
    })
}

/// Fake time for a lab (SPEC §5.6 W7, PLAN T34): wall and tick are separate, waiting takes no
/// real time, and the fakes' provider clock follows the real passage of time but not a wall clock
/// that somebody sets.
#[derive(Debug, Clone)]
pub struct TestClock(Arc<ClockInner>);

#[derive(Debug)]
struct ClockInner {
    st: Mutex<ClockState>,
    started: Instant,
    /// `<exe>.clock` of each fake.
    provider: Mutex<Vec<PathBuf>>,
}

#[derive(Debug, Clone)]
struct ClockState {
    /// Seconds that passed besides the real ones.
    passed: i64,
    /// Seconds the wall clock was set forward (or back).
    skew: i64,
    boot: u32,
    /// Tick at the start of this boot, relative to the time passed.
    tick_base_ms: i64,
    hour: Option<u8>,
    /// Real time a wait takes before the clocks move: with several accounts, long enough for the
    /// reads already running to end in the time they started in.
    real_wait: Duration,
}

impl TestClock {
    fn ms(&self, st: &ClockState) -> i64 {
        self.0.started.elapsed().as_millis() as i64 + st.passed * 1000
    }
    /// Time passes: both clocks and the provider's move.
    pub fn advance(&self, secs: i64) {
        let mut st = self.0.st.lock().unwrap();
        st.passed += secs;
        for f in self.0.provider.lock().unwrap().iter() {
            // Replaced, not rewritten: a fake may be reading it.
            let tmp = f.with_extension("clock-new");
            std::fs::write(&tmp, st.passed.to_string()).unwrap();
            for _ in 0..50 {
                if std::fs::rename(&tmp, f).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    /// The fake at `old` is now at `new`: its provider clock goes with it.
    pub fn exe_moved(&self, old: &Path, new: &Path) {
        for f in self.0.provider.lock().unwrap().iter_mut() {
            if *f == old.with_extension("clock") {
                *f = new.with_extension("clock");
            }
        }
        self.advance(0);
    }
    /// Somebody sets the wall clock; nothing else moves.
    pub fn jump_wall(&self, secs: i64) {
        self.0.st.lock().unwrap().skew += secs;
    }
    pub fn reboot(&self) {
        let mut st = self.0.st.lock().unwrap();
        st.boot += 1;
        st.tick_base_ms = self.ms(&st);
    }
    pub fn set_hour(&self, h: Option<u8>) {
        self.0.st.lock().unwrap().hour = h;
    }
    pub fn set_real_wait(&self, d: Duration) {
        self.0.st.lock().unwrap().real_wait = d;
    }
    pub fn now(&self) -> i64 {
        self.instant().wall
    }
}

impl Clock for TestClock {
    fn instant(&self) -> aq_core::wake::Instant {
        let st = self.0.st.lock().unwrap();
        aq_core::wake::Instant {
            wall: now_epoch() + st.passed + st.skew,
            boot_id: format!("test-boot-{}", st.boot),
            tick_ms: (self.ms(&st) - st.tick_base_ms).max(0) as u64,
        }
    }
    fn local_hour(&self, _: i64) -> Option<u8> {
        self.0.st.lock().unwrap().hour
    }
    fn sleep(&self, d: Duration) -> Sleep {
        // Counted from the first poll, like a real timer that is awaited at once.
        let c = self.clone();
        Box::pin(async move {
            let (until, real) = {
                let st = c.0.st.lock().unwrap();
                (c.ms(&st) + d.as_millis() as i64, st.real_wait)
            };
            tokio::time::sleep(real).await;
            // Waits that overlap end together, as real ones do.
            let left = until - c.ms(&c.0.st.lock().unwrap());
            c.advance((left.max(0) + 999) / 1000);
        })
    }
}

pub struct Lab {
    _tmp: tempfile::TempDir,
    pub dir: PathBuf,
    pub cfg: Config,
}

impl Default for Lab {
    fn default() -> Self {
        Self::new()
    }
}

impl Lab {
    /// Fakes at supported, isolation-verified versions; both default logins empty.
    pub fn new() -> Lab {
        let tmp = tempfile::Builder::new()
            .prefix("aq-m4-")
            .tempdir()
            .expect("temp dir");
        let dir = tmp.path().to_path_buf();
        for d in ["bin", "home", "codex-home"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let codex = dir.join("bin").join("codex.exe");
        let agy = dir.join("bin").join("agy.exe");
        std::fs::copy(fakes().join("fake-codex.exe"), &codex).unwrap();
        std::fs::copy(fakes().join("fake-agy.exe"), &agy).unwrap();
        let cfg = Config {
            exe_dir: None,
            root: DataRoot::new(dir.join("AI-Quota")).unwrap(),
            codex: Some(codex),
            desktop_codex: None,
            desktop: Default::default(),
            user_path: Arc::new(aq_shim::path_entry::Memory::default()),
            agy: Some(agy.clone()),
            codex_home: dir.join("codex-home"),
            user_home: dir.join("home"),
            matrix: Arc::new(Matrix::builtin()),
            codex_timeout: Duration::from_secs(15),
            agy_timeout: Duration::from_secs(20),
            login_timeout: Duration::from_secs(20),
            wake_timeout: Duration::from_secs(10),
            clock: Arc::new(crate::clock::SystemClock),
        };
        std::fs::write(
            agy.with_extension("default-store"),
            cfg.user_home.to_string_lossy().as_bytes(),
        )
        .unwrap();
        let lab = Lab {
            _tmp: tmp,
            dir,
            cfg,
        };
        lab.codex_version(CODEX_OK);
        lab.agy_version(AGY_ISOLATED);
        lab.write(&lab.cfg.codex_home, "fake-codex.json", &signed_out_codex());
        lab.write(
            &lab.cfg.user_home,
            "fake-agy.json",
            &json!({ "email": null }),
        );
        lab
    }

    /// Replaces the lab's clock with fake time.
    pub fn fake_clock(&mut self) -> TestClock {
        let exes = [&self.cfg.codex, &self.cfg.agy];
        let c = TestClock(Arc::new(ClockInner {
            st: Mutex::new(ClockState {
                passed: 0,
                skew: 0,
                boot: 1,
                tick_base_ms: -1_000_000,
                hour: Some(12),
                real_wait: Duration::ZERO,
            }),
            started: Instant::now(),
            provider: exes
                .into_iter()
                .flatten()
                .map(|e| e.with_extension("clock"))
                .collect::<Vec<_>>()
                .into(),
        }));
        self.cfg.clock = Arc::new(c.clone());
        c
    }

    /// The matrix as V3–V5 would leave it, for the fakes only: idle and wake on, a recorded
    /// completion signal and model for codex 0.179.0 and agy 1.6.3. `signal: false` leaves the
    /// signal out.
    pub fn wake_matrix(&mut self, signal: bool) {
        let mut m = Matrix::builtin();
        for (cli, version, model) in [
            (Cli::Codex, "0.179.0", "fake-mini"),
            (Cli::Agy, AGY_ISOLATED, "fake-light"),
        ] {
            let e = m
                .entries
                .iter_mut()
                .find(|e| e.cli == cli && e.version == version)
                .expect("matrix row");
            e.idle = true;
            e.wake = signal;
            e.wake_model = Some(model.into());
            e.wake_completion_signal =
                signal.then(|| json!({ "exitCode": 0, "finalMessagePrefix": "OK" }));
        }
        self.cfg.matrix = Arc::new(m);
    }

    pub fn write(&self, dir: &Path, name: &str, v: &Value) {
        assert!(dir.starts_with(&self.dir), "test writes stay in the lab");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(name), v.to_string()).unwrap();
    }

    fn set_version(&self, exe: &Path, line: &str) {
        std::fs::write(exe.with_extension("version"), line).unwrap();
        // Versions are cached per binary id (path, size, mtime): an update changes the mtime.
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let t = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + n * 60);
        std::fs::File::options()
            .write(true)
            .open(exe)
            .and_then(|f| f.set_modified(t))
            .unwrap();
    }
    pub fn codex_version(&self, line: &str) {
        self.set_version(self.cfg.codex.as_ref().unwrap(), line);
    }
    pub fn agy_version(&self, line: &str) {
        self.set_version(self.cfg.agy.as_ref().unwrap(), line);
    }

    /// What an interactive login does: `<exe>.login.json`.
    pub fn login_script(&self, exe: &Path, v: &Value) {
        std::fs::write(exe.with_extension("login.json"), v.to_string()).unwrap();
    }

    /// The writer, for seeding.
    pub fn writer(&self) -> (WriterLock, Store) {
        let w = WriterLock::try_acquire(&self.cfg.root, now_epoch()).expect("writer lock");
        match Store::open_writer(&self.cfg.root, &w, BUILD_SCHEMA, now_epoch()).unwrap() {
            OpenOutcome::Opened(s) => (w, s),
            o => panic!("unexpected {o:?}"),
        }
    }

    pub fn save_settings(&self, f: impl FnOnce(&mut Settings)) {
        let mut s = Settings::load(&self.cfg.root).unwrap().settings();
        f(&mut s);
        s.save(&self.cfg.root).unwrap();
    }

    /// A managed Codex account whose `g1` answers with `scenario`.
    pub fn managed_codex(
        &self,
        store: &Store,
        id: &str,
        label: &str,
        identity: &str,
        scenario: &Value,
    ) -> PathBuf {
        let home = self
            .cfg
            .root
            .managed_generation_dir("codex", id, 1)
            .unwrap();
        self.write(&home, "fake-codex.json", scenario);
        self.write(&home, "auth.json", &json!({}));
        store
            .add_account(
                &account("codex", id, label, identity, None, &[""]),
                now_epoch(),
            )
            .unwrap();
        home
    }

    /// A managed Antigravity account whose `g1` is signed in as `email` under the isolation
    /// variable (the fake's login file), bound to that e-mail's key.
    pub fn managed_agy(&self, store: &Store, id: &str, label: &str, email: &str) -> PathBuf {
        let home = self
            .cfg
            .root
            .managed_generation_dir("antigravity", id, 1)
            .unwrap();
        std::fs::create_dir_all(home.join(".gemini").join("antigravity-cli")).unwrap();
        std::fs::write(home.join("fake-agy.login"), email).unwrap();
        store
            .add_account(
                &account(
                    "antigravity",
                    id,
                    label,
                    &agy_key(email),
                    None,
                    &[GEMINI, CLAUDE],
                ),
                now_epoch(),
            )
            .unwrap();
        home
    }

    /// The e-mail every isolated `agy` folder without a login of its own reports (`None` = off).
    pub fn agy_leak(&self, email: Option<&str>) {
        let f = self.cfg.agy.as_ref().unwrap().with_extension("leak");
        match email {
            Some(e) => std::fs::write(f, e).unwrap(),
            None => {
                let _ = std::fs::remove_file(f);
            }
        }
    }

    /// An external Codex folder outside the data root.
    pub fn codex_folder(&self, name: &str, scenario: &Value) -> PathBuf {
        let home = self.dir.join("ext").join(name);
        self.write(&home, "fake-codex.json", scenario);
        self.write(&home, "auth.json", &json!({}));
        home
    }

    /// An `agy` user folder outside the data root, signed in under the isolation variable.
    pub fn agy_folder(&self, name: &str, scenario: &Value) -> PathBuf {
        let home = self.dir.join("ext").join(name);
        self.write(&home, "fake-agy.json", scenario);
        std::fs::create_dir_all(home.join(".gemini").join("antigravity-cli")).unwrap();
        home
    }

    /// The variables that point `aq.exe` and `aq-gui.exe` at this lab.
    pub fn env(&self) -> Vec<(&'static str, PathBuf)> {
        vec![
            ("AQ_DATA_ROOT", self.cfg.root.path().to_path_buf()),
            ("AQ_CODEX_BIN", self.cfg.codex.clone().unwrap()),
            ("AQ_AGY_BIN", self.cfg.agy.clone().unwrap()),
            ("AQ_CODEX_HOME", self.cfg.codex_home.clone()),
            ("AQ_USER_HOME", self.cfg.user_home.clone()),
            ("AQ_TEST_STORE_PACKAGES", self.dir.join("WindowsApps")),
        ]
    }

    /// The PLAN §4 fixture: 14 Codex accounts and 8 Antigravity emails. Reads run on the fakes.
    pub fn seed_dashboard(&self) {
        let (_w, store) = self.writer();
        for c in codex_fixture() {
            match c.kind {
                Kind::Managed => {
                    self.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
                }
                Kind::External => {
                    let home = self.codex_folder(&c.id, &c.scenario());
                    let mut a = account("codex", &c.id, &c.label, &c.identity(), None, &[""]);
                    a.external_path = Some(home.to_string_lossy().into_owned());
                    store.add_account(&a, now_epoch()).unwrap();
                }
                Kind::Desktop => {
                    self.write(&self.cfg.codex_home, "fake-codex.json", &c.scenario());
                }
            }
            if c.hidden {
                store.set_hidden(&c.id, true, now_epoch()).unwrap();
            }
        }
        for a in agy_fixture() {
            if a.default {
                self.write(&self.cfg.user_home, "fake-agy.json", &a.scenario());
            }
            if a.n == 0 {
                continue;
            }
            let id = format!("agy-ext{}", a.n);
            let home = self.agy_folder(&id, &a.scenario());
            let mut acc = account(
                "antigravity",
                &id,
                &format!("Ext {}", a.n),
                &agy_key(&a.email),
                None,
                &[GEMINI, CLAUDE],
            );
            acc.external_path = Some(home.to_string_lossy().into_owned());
            store.add_account(&acc, now_epoch()).unwrap();
        }
    }
}

pub fn account(
    provider: &str,
    id: &str,
    label: &str,
    identity: &str,
    external: Option<&Path>,
    groups: &[&str],
) -> NewAccount {
    NewAccount {
        id: id.into(),
        provider: provider.into(),
        stable_identity: identity.into(),
        label: label.into(),
        external_path: external.map(|p| p.to_string_lossy().into_owned()),
        groups: groups.iter().map(|g| (*g).to_string()).collect(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Managed,
    External,
    Desktop,
}

/// One scripted Codex login.
#[derive(Debug, Clone)]
pub struct Cx {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    pub n: u32,
    pub email: Option<String>,
    pub workspace: Option<String>,
    pub plan: String,
    /// Used percent and hours to the reset; `None` = window not reported.
    pub five: Option<(f64, i64)>,
    pub week: Option<(f64, i64)>,
    pub credits: u32,
    pub hidden: bool,
    pub missing_account_id: bool,
    pub auth_error: bool,
}

impl Cx {
    pub fn new(n: u32, five: (f64, i64), week: (f64, i64)) -> Cx {
        Cx {
            id: format!("codex-acc{n}"),
            label: format!("acc{n}"),
            kind: Kind::Managed,
            n,
            email: Some(format!("member{n}@example.invalid")),
            workspace: None,
            plan: "team".into(),
            five: Some(five),
            week: Some(week),
            credits: 0,
            hidden: false,
            missing_account_id: false,
            auth_error: false,
        }
    }

    pub fn identity(&self) -> String {
        format!("codex:user-{:04}:acct-{:04}", self.n, self.n)
    }

    pub fn scenario(&self) -> Value {
        if self.auth_error {
            return signed_out_codex();
        }
        let window = |w: Option<(f64, i64)>, mins: i64| match w {
            None => Value::Null,
            Some((used, h)) => json!({
                "usedPercent": used, "windowDurationMins": mins,
                "resetsAt": format!("$now+{}", h * 3600 + 300),
            }),
        };
        let mut routing = json!({
            "chatgptAccountId": format!("acct-{:04}", self.n),
            "backendOrigin": "https://chatgpt.com", "accountRoutingOverride": "NO_CONSTRAINT",
        });
        if self.missing_account_id {
            routing.as_object_mut().unwrap().remove("chatgptAccountId");
        }
        let credits: Vec<Value> = (0..self.credits)
            .map(|i| json!({ "id": format!("credit-{i}"), "status": "available", "expiresAt": "$now+864000" }))
            .collect();
        json!({ "responses": {
            "account/read": {
                "account": { "type": "chatgpt", "email": self.email, "planType": self.plan,
                             "workspaceName": self.workspace },
                "userId": format!("user-{:04}", self.n),
                "requiresOpenaiAuth": true,
                "workspaceRouting": routing,
            },
            "account/rateLimits/read": {
                "ordinaryUsageAllowed": true,
                "rateLimits": {
                    "primary": window(self.five, 300), "secondary": window(self.week, 10_080),
                    "rateLimitReachedType": null, "spendControlReached": false,
                    "planType": self.plan,
                },
                "rateLimitResetCredits": { "availableCount": self.credits, "credits": credits },
            }
        }})
    }
}

/// A Codex home without a login.
pub fn signed_out_codex() -> Value {
    json!({ "responses": {
        "account/read": { "account": null, "requiresOpenaiAuth": true }
    }})
}

/// The 14 Codex accounts of PLAN §4.
pub fn codex_fixture() -> Vec<Cx> {
    let mut v: Vec<Cx> = [
        (1, (25.0, 3), (46.0, 90)),
        (2, (60.0, 1), (30.0, 40)),
        (3, (10.0, 4), (85.0, 20)),
        (4, (92.0, 2), (55.0, 100)),
        (5, (0.0, 5), (12.0, 150)),
        (6, (45.0, 2), (62.0, 70)),
        (7, (100.0, 1), (71.0, 60)),
        (8, (5.0, 4), (99.0, 30)),
        (9, (33.0, 3), (20.0, 120)),
        (10, (18.0, 4), (38.0, 75)),
    ]
    .into_iter()
    .map(|(n, f, w)| Cx::new(n, f, w))
    .collect();
    // Two workspaces that share one email and one display name.
    for i in [1usize, 2] {
        v[i].email = Some("shared@example.invalid".into());
        v[i].workspace = Some("Studio North".into());
    }
    v[4].plan = "plus".into();
    v[5].credits = 1; // a pending reset
    v[7].hidden = true;
    v[8].missing_account_id = true;
    let mut broken = Cx::new(11, (0.0, 1), (0.0, 1)); // error with no email
    broken.email = None;
    broken.auth_error = true;
    let mut desktop = Cx::new(14, (40.0, 2), (50.0, 80));
    desktop.kind = Kind::Desktop;
    desktop.email = Some("desk@example.invalid".into());
    let mut ext1 = Cx::new(12, (70.0, 1), (15.0, 160));
    let mut ext2 = Cx::new(13, (8.0, 4), (59.0, 33));
    for (i, e) in [&mut ext1, &mut ext2].into_iter().enumerate() {
        e.kind = Kind::External;
        e.id = format!("codex-ext{}", i + 1);
        e.label = format!("Ext {}", i + 1);
    }
    ext2.five = None; // weekly only
    v.extend([broken, ext1, ext2, desktop]);
    v
}

/// One scripted Antigravity login: remaining fractions of (5h, weekly) for each group.
#[derive(Debug, Clone)]
pub struct Ag {
    pub n: u32,
    pub email: String,
    pub gemini: (Option<f64>, f64),
    pub claude: (Option<f64>, f64),
    /// Also the default login (the duplicate of a preferred profile).
    pub default: bool,
}

impl Ag {
    pub fn new(n: u32, gemini: (Option<f64>, f64), claude: (Option<f64>, f64)) -> Ag {
        Ag {
            n,
            email: format!("agy{n}@example.invalid"),
            gemini,
            claude,
            default: false,
        }
    }

    pub fn scenario(&self) -> Value {
        let now = now_epoch();
        let group = |name: &str, g: (Option<f64>, f64), h: i64| {
            let mut b = vec![json!({ "id": format!("{name}-weekly"), "window": "weekly",
                "remaining_fraction": g.1,
                "reset_time": aq_core::contract::rfc3339(now + h * 3600) })];
            if let Some(f) = g.0 {
                b.push(json!({ "id": format!("{name}-5h"), "window": "5h",
                    "remaining_fraction": f,
                    "reset_time": aq_core::contract::rfc3339(now + 3 * 3600) }));
            }
            json!({ "name": name, "buckets": b })
        };
        let h = 40 + i64::from(self.n) * 9;
        json!({ "email": self.email, "usage": {
            "conversation_id": "", "status": "SUCCESS", "response": "",
            "command": { "name": "usage", "data": { "groups": [
                group(GEMINI, self.gemini, h), group(CLAUDE, self.claude, h + 5),
            ]}}
        }})
    }
}

/// The 8 Antigravity emails of PLAN §4.
pub fn agy_fixture() -> Vec<Ag> {
    let mut v = vec![
        Ag::new(1, (Some(0.75), 0.54), (Some(1.0), 0.8)),
        Ag::new(2, (None, 0.62), (None, 0.31)), // a plan without 5h
        Ag::new(3, (Some(0.12), 0.4), (Some(0.5), 0.15)),
        Ag::new(4, (Some(0.9), 0.93), (None, 0.0)), // 5h missing and weekly 0
        Ag::new(5, (Some(0.4), 0.22), (Some(0.66), 0.71)),
        Ag::new(6, (Some(1.0), 1.0), (Some(1.0), 0.99)),
        Ag::new(7, (Some(0.0), 0.35), (Some(0.3), 0.44)),
        Ag::new(8, (Some(0.55), 0.07), (Some(0.81), 0.6)),
    ];
    v[0].default = true;
    v
}

/// Publishes one successful Codex read `age` seconds old, without running a CLI.
pub fn publish_codex(store: &Store, unit: &str, identity: &str, five: f64, week: f64, age: i64) {
    publish(store, unit, identity, five, week, age, "ok", "0.179.0", 1);
}

#[allow(clippy::too_many_arguments)]
pub fn publish(
    store: &Store,
    unit: &str,
    identity: &str,
    five: f64,
    week: f64,
    age: i64,
    status: &str,
    version: &str,
    generation: u32,
) {
    let at = now_epoch() - age;
    let info = Info {
        email: Some(format!("{unit}@example.invalid")),
        plan: Some("team".into()),
        identity: Some(identity.into()),
        restrictions: Some(Restrictions {
            ordinary_usage_allowed: Some(true),
            ..Restrictions::default()
        }),
        credits: Some(ResetCredits::none()),
        ..Info::default()
    };
    store
        .publish_with_info(
            &Attempt {
                unit: unit.into(),
                grp: String::new(),
                provider: "codex".into(),
                attempt_at: at,
                status: status.into(),
                ttl_seconds: 615,
                generation: Some(generation),
                catalog_revision: store.gates().unwrap().catalog_revision,
                cli_version: Some(version.into()),
                binary: Some(BinaryId {
                    path: "fake".into(),
                    size: 1,
                    mtime: 1,
                }),
                values: (status == "ok").then(|| UnitValues {
                    five_hour: Window::valid(five, Some(now_epoch() + 7200)),
                    weekly: Window::valid(week, Some(now_epoch() + 300_000)),
                }),
            },
            Some(&serde_json::to_value(info).unwrap()),
        )
        .unwrap();
}

/// The JSON lines a fake logged in `dir`.
pub fn log_lines(dir: &Path, name: &str) -> Vec<Value> {
    std::fs::read_to_string(dir.join(name))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

pub fn starts(dir: &Path, name: &str) -> usize {
    log_lines(dir, name)
        .iter()
        .filter(|l| l["event"] == "start")
        .count()
}

/// The id of the account with this label; empty if there is none. New ids have a random part.
pub fn id_of(m: &crate::model::Model, label: &str) -> String {
    m.units
        .iter()
        .find(|u| u.account.as_ref().is_some_and(|a| a.label == label))
        .map(|u| u.unit.clone())
        .unwrap_or_default()
}

/// Polls until `f` holds; panics with `what` after `secs`.
pub fn wait_for(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
