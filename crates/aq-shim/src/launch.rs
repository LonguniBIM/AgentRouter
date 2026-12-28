//! The shim decision and the launch (SPEC §5.7, §4.3, §6.2), shared by `codex.exe` and
//! `aq run codex`.
//!
//! 1. **Bypass:** `CODEX_HOME` set or `AQ_BYPASS=1` → the real `codex` with the unchanged
//!    environment; the state is not even opened.
//! 2. **Open:** `state.db` read-only within 200 ms; missing, locked, unreadable or of another
//!    major → pass-through.
//! 3. **Admission** (shared lock, 2 s): the journal must be absent or `done`.
//! 4. **Snapshot** in one read-only transaction, then the §4.3 contract ([`aq_core::shim::admit`]),
//!    with the capability matrix as `capability-overrides.json` leaves it (§6.3, D51): a row can
//!    only turn `shimWraps` off, and a row the app wrote counts only for the build that wrote it.
//!    A file that cannot be read means pass-through (D65).
//! 5. **Config copy** into the generation directory; on failure the existing copy, with none →
//!    pass-through.
//! 6. **Lease** (§4.3): a handle on the generation directory, held until the child has ended, so
//!    a deletion cannot take the login from it. It cannot be opened → pass-through.
//! 7. **Spawn** (with `CODEX_HOME` = the generation directory and [`NO_BACKGROUND_SERVER`] before
//!    the user's arguments, or unchanged), **then** release the admission lock, then wait. The
//!    exit code is the child's.
//!
//! The shim never writes `state.db` or anything else in the data root.

use crate::capabilities::{Cli, Matrix};
use crate::resolve::Desktop;
use crate::{config_copy, resolve};
use aq_core::freshness::BinaryId;
use aq_core::shim::PassReason;
use aq_store::admission::{Admission, Refusal};
use aq_store::fsutil::hold_dir;
use aq_store::lock::ADMISSION_WAIT;
use aq_store::store::{Access, ReadOnlyReason};
use aq_store::{BUILD_SCHEMA, DataRoot, Store};
use std::fs::File;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// `state.db` must open read-only within 200 ms (§5.7).
pub const OPEN_WAIT: Duration = Duration::from_millis(200);

/// Exit code when the real `codex` cannot be found or started (§6.5 `aq run codex`).
pub const EXIT_NOT_STARTED: i32 = 127;

/// Goes before the user's arguments when the launch has a target (D84). The interactive `codex`
/// otherwise starts a shared background server, whose socket path in a managed login folder is
/// longer than `codex` accepts (107 bytes). An unknown feature name ends `codex` with exit 1, so
/// V6b checks this switch for every version that gets `shimWraps`.
pub const NO_BACKGROUND_SERVER: &str = "--disable daemon_auto_start";

/// Where the shim looks. Production fills it from the environment ([`Context::from_env`]).
#[derive(Debug, Clone)]
pub struct Context {
    /// The data root; `None` when it does not exist (nothing is created).
    pub root: Option<PathBuf>,
    /// `~/.codex`, the source of the copied config (§6.4).
    pub default_home: Option<PathBuf>,
    /// `CODEX_HOME` is present in the environment.
    pub codex_home_set: bool,
    /// `AQ_BYPASS=1`.
    pub bypass: bool,
    pub matrix: Matrix,
    /// What a stored Codex Desktop path that is gone is followed to (D80).
    pub desktop: Desktop,
}

/// Why the decision went the way it did (tests; never printed by default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    CodexHomeSet,
    Bypass,
    NoState,
    OtherMajor,
    Admission(String),
    SnapshotFailed,
    Contract(PassReason),
    ConfigCopyFailed,
    LeaseFailed,
    Target,
}

/// What to launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub real: PathBuf,
    /// `Some` = launch with this `CODEX_HOME`; `None` = pass-through, environment unchanged.
    pub codex_home: Option<PathBuf>,
    pub why: Why,
}

/// Test seams inside the admission (T39, T46). Production uses [`NoHooks`].
pub trait Hooks {
    /// After the admission's journal check, before the snapshot.
    fn admitted(&self) {}
    /// Inside the snapshot's read transaction, after its first statement.
    fn in_snapshot(&self) {}
    /// After the decision, before the spawn (the lock is still held).
    fn before_spawn(&self, _plan: &Plan) {}
}

pub struct NoHooks;
impl Hooks for NoHooks {}

#[derive(Debug)]
pub enum LaunchError {
    /// The real `codex` is not configured or does not exist.
    NotFound,
    /// It exists but could not be started.
    Spawn(std::io::Error),
}

impl Context {
    pub fn from_env() -> Context {
        let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty());
        let root = resolve::data_root();
        let default_home = var("AQ_CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".codex")));
        Context {
            root,
            default_home,
            codex_home_set: std::env::var_os("CODEX_HOME").is_some(),
            bypass: std::env::var_os("AQ_BYPASS").is_some_and(|v| v == "1"),
            matrix: matrix(),
            desktop: Desktop::of_this_user(),
        }
    }

    /// The matrix with the data root's local overrides applied (§6.3, D51). The file is read once
    /// per launch. One that is there but cannot be read turns idle and wake off, as it does for
    /// the app, and also `shimWraps` (D65): it might hold a row that turns the shim off, so the
    /// launch passes through until the file can be read again.
    pub fn effective_matrix(&self, root: &DataRoot) -> Matrix {
        let (mut m, unreadable) = self
            .matrix
            .with_override_file(&root.capability_overrides(), BUILD);
        if unreadable.is_some() {
            m.close_shim();
        }
        m
    }
}

/// The build that reads the overrides: a row the app wrote counts only for its own build (D51).
/// All crates of the workspace share one version, so this is the app's build too.
pub const BUILD: &str = env!("CARGO_PKG_VERSION");

fn wraps(matrix: &Matrix, version: &str) -> bool {
    matrix.lookup(Cli::Codex, version).shim_wraps
}

/// The capability matrix built into this program (§6.3).
pub fn matrix() -> Matrix {
    #[cfg(feature = "test-matrix")]
    if let Some(p) = std::env::var_os("AQ_TEST_SHIM_MATRIX")
        && let Ok(text) = std::fs::read_to_string(p)
        && let Ok(m) = Matrix::parse(&text)
    {
        return m;
    }
    Matrix::builtin()
}

/// The binary id of the real `codex`, computed as the reader computes it (§3.5).
pub fn binary_id(path: &Path) -> Option<BinaryId> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let abs = std::path::absolute(path).ok()?;
    Some(BinaryId {
        path: abs.to_string_lossy().into_owned(),
        size: meta.len(),
        mtime,
    })
}

fn pass(real: &Path, why: Why) -> Plan {
    Plan {
        real: real.to_path_buf(),
        codex_home: None,
        why,
    }
}

/// Steps 1–7 up to the spawn. `spawn` runs while the admission lock is still held; its result is
/// returned after the lock is released, with the lease of a target. The caller keeps the lease
/// until the child has ended.
pub fn decide_and_spawn<T>(
    ctx: &Context,
    now: i64,
    hooks: &dyn Hooks,
    spawn: impl FnOnce(&Plan) -> T,
) -> Result<(Plan, T, Option<File>), LaunchError> {
    let root = ctx.root.as_deref();
    let real = root
        .and_then(|r| resolve::real_codex(r, &ctx.desktop))
        .ok_or(LaunchError::NotFound)?
        .path;
    if ctx.codex_home_set {
        let plan = pass(&real, Why::CodexHomeSet);
        let t = spawn(&plan);
        return Ok((plan, t, None));
    }
    if ctx.bypass {
        let plan = pass(&real, Why::Bypass);
        let t = spawn(&plan);
        return Ok((plan, t, None));
    }
    let Some(root) = root.and_then(|r| DataRoot::new(r).ok()) else {
        let plan = pass(&real, Why::NoState);
        let t = spawn(&plan);
        return Ok((plan, t, None));
    };
    let store = match Store::open_reader_within(&root, BUILD_SCHEMA, OPEN_WAIT) {
        Ok(s) => s,
        Err(_) => {
            let plan = pass(&real, Why::NoState);
            let t = spawn(&plan);
            return Ok((plan, t, None));
        }
    };
    // Another major, or a state whose update was not activated (§6.7).
    if matches!(
        store.access(),
        Access::ReadOnly(ReadOnlyReason::OtherMajor { .. })
    ) || store.found_schema() < BUILD_SCHEMA
    {
        drop(store);
        let plan = pass(&real, Why::OtherMajor);
        let t = spawn(&plan);
        return Ok((plan, t, None));
    }
    let admission = match Admission::enter(&root, ADMISSION_WAIT) {
        Ok(a) => a,
        Err(r) => {
            drop(store);
            let plan = pass(&real, Why::Admission(refusal_code(&r)));
            let t = spawn(&plan);
            return Ok((plan, t, None));
        }
    };
    hooks.admitted();
    let mut lease = None;
    let matrix = ctx.effective_matrix(&root);
    let plan = match store.shim_snapshot(|| hooks.in_snapshot()) {
        Err(_) => pass(&real, Why::SnapshotFailed),
        Ok(snap) => {
            match aq_core::shim::admit(&snap, now, binary_id(&real).as_ref(), |v| wraps(&matrix, v))
            {
                Err(reason) => pass(&real, Why::Contract(reason)),
                Ok(()) => {
                    // The snapshot's own generation: a re-login committed after the snapshot does not
                    // redirect this launch (T46 (iii)); promoted generations are never deleted (§5.9).
                    let t = snap.target.as_ref().expect("admitted implies a target");
                    match root.managed_generation_dir("codex", &t.account_ref, t.generation) {
                        Err(_) => pass(&real, Why::Contract(PassReason::GenerationMissing)),
                        Ok(dir) => match config_copy::prepare(ctx.default_home.as_deref(), &dir) {
                            Ok(()) => match hold_dir(&dir) {
                                Ok(h) => {
                                    lease = Some(h);
                                    Plan {
                                        real: real.clone(),
                                        codex_home: Some(dir),
                                        why: Why::Target,
                                    }
                                }
                                Err(_) => pass(&real, Why::LeaseFailed),
                            },
                            Err(_) => pass(&real, Why::ConfigCopyFailed),
                        },
                    }
                }
            }
        }
    };
    drop(store);
    hooks.before_spawn(&plan);
    let t = spawn(&plan);
    // §4.3 launch decision point: the lock is released only after the child was spawned.
    drop(admission);
    Ok((plan, t, lease))
}

fn refusal_code(r: &Refusal) -> String {
    match r {
        Refusal::LockTimeout => "lock_timeout",
        Refusal::JournalNotDone => "journal_not_done",
        Refusal::JournalUnreadable(_) => "journal_unreadable",
        Refusal::RecoveryPending => "recovery_pending",
        Refusal::AutomationSuspended => "automation_suspended",
        Refusal::ResetWithheld => "reset_withheld",
    }
    .to_string()
}

/// The child: `real` with the raw argument text `tail`, standard handles inherited. Only for a
/// target: `CODEX_HOME` is set, and [`NO_BACKGROUND_SERVER`] comes before `tail`.
pub fn command(plan: &Plan, tail: &[u16]) -> Command {
    let mut c = Command::new(&plan.real);
    if let Some(home) = &plan.codex_home {
        c.env("CODEX_HOME", home).raw_arg(NO_BACKGROUND_SERVER);
    }
    if !tail.is_empty() {
        c.raw_arg(String::from_utf16_lossy(tail));
    }
    c
}

/// Runs the whole launch and returns the exit code to use. `tail` is the raw argument text.
pub fn run(ctx: &Context, tail: &[u16], hooks: &dyn Hooks) -> i32 {
    crate::console::ignore_ctrl_events();
    let now = aq_store::now_epoch();
    match decide_and_spawn(ctx, now, hooks, |plan| command(plan, tail).spawn()) {
        Err(LaunchError::NotFound) => {
            eprintln!("aq: the real codex was not found; enable the shim again in AI Quota");
            EXIT_NOT_STARTED
        }
        Err(LaunchError::Spawn(_)) | Ok((_, Err(_), _)) => {
            eprintln!("aq: the real codex could not be started");
            EXIT_NOT_STARTED
        }
        Ok((_, Ok(mut child), lease)) => {
            let code = match child.wait() {
                Ok(status) => status.code().unwrap_or(1),
                Err(_) => 1,
            };
            drop(lease); // held until here
            code
        }
    }
}
