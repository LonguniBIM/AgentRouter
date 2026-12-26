//! Activation procedure, steps 1–8 (SPEC §6.7): install, upgrade and rollback.
//!
//! Each step is idempotent and is recorded in the journal **before** it runs. A process that
//! finds the journal not `done` either takes `activation.lock` and resumes from the recorded
//! step while holding the writer lock, or stays read-only. Step 3 is never skipped: a resume
//! past step 3 applies it again first.

use crate::fsutil;
use crate::hooks::Hooks;
use crate::journal::{Journal, JournalState, Step};
use crate::lock::{ActivationLock, PUBLICATION_WAIT, WriterLock};
use crate::paths::DataRoot;
use crate::schema::{MIN_WRITER_MINOR, SchemaVersion};
use crate::store::{OpenOutcome, Store};
use crate::{Error, Result, junction};
use std::time::Duration;

/// GUI quiesce wait (§6.7 step 2).
pub const QUIESCE_WAIT: Duration = Duration::from_secs(30);

/// Signals a running GUI to exit (§6.7 step 2).
pub trait Quiesce {
    fn signal_exit(&self, root: &DataRoot);
}

/// Production: set the named event the GUI waits on. A GUI that is not running has no event.
pub struct NamedEventQuiesce;

/// Name of the GUI's exit event for a data root.
pub fn exit_event_name(root: &DataRoot) -> String {
    let h = fsutil::sha256_hex(root.path().to_string_lossy().to_lowercase().as_bytes());
    format!("Local\\AI-Quota.{}.exit", &h[..16])
}

/// Name of the event a second GUI sets so that the running one comes to the front (§6.2).
pub fn focus_event_name(root: &DataRoot) -> String {
    exit_event_name(root).replace(".exit", ".focus")
}

impl Quiesce for NamedEventQuiesce {
    fn signal_exit(&self, root: &DataRoot) {
        crate::events::signal(&exit_event_name(root));
    }
}

/// The oldest build that `aq activate` accepts as a target (§6.7 Rollback, D77): an older one
/// deletes login folders after a state loss and does not know deleted rows.
pub const OLDEST_TARGET: (u32, u32, u32) = (0, 2, 1);

/// Whether `v` is this version or a later one. A pre-release of the oldest target is older than
/// it, and a word that is no version is not known to be newer.
fn target_allowed(v: &str) -> bool {
    let core = v.split('+').next().unwrap_or_default();
    let (core, pre) = match core.split_once('-') {
        Some((c, _)) => (c, true),
        None => (core, false),
    };
    let n: Option<Vec<u32>> = core.split('.').map(|p| p.parse().ok()).collect();
    match n.as_deref() {
        Some([a, b, c]) => {
            let v = (*a, *b, *c);
            v > OLDEST_TARGET || (v == OLDEST_TARGET && !pre)
        }
        _ => false,
    }
}

/// The build that `bin\` points to.
pub fn active_version(root: &DataRoot) -> Option<String> {
    let bin = std::fs::canonicalize(root.bin_dir()).ok()?;
    let versions = std::fs::canonicalize(root.versions_dir()).ok()?;
    (bin.parent() == Some(&versions)).then(|| Some(bin.file_name()?.to_str()?.to_string()))?
}

/// Whether `bin\` points to a build before v0.2.1: the update must still be activated.
pub fn active_is_too_old(root: &DataRoot) -> bool {
    active_version(root).is_some_and(|v| !target_allowed(&v))
}

fn check_target(v: &str) -> Result<()> {
    if target_allowed(v) {
        return Ok(());
    }
    let (a, b, c) = OLDEST_TARGET;
    Err(Error::Refused(format!(
        "{v} is older than {a}.{b}.{c}: there is no way back to it"
    )))
}

/// One schema migration (step 6).
pub struct Migration {
    pub from: SchemaVersion,
    pub to: SchemaVersion,
    pub sql: &'static str,
}

pub fn migrations() -> &'static [Migration] {
    &[Migration {
        from: SchemaVersion { major: 1, minor: 0 },
        to: SchemaVersion { major: 1, minor: 1 },
        sql: "UPDATE meta SET min_writer_minor = 1 WHERE id = 1;",
    }]
}

pub struct Request<'a> {
    /// App version strings recorded in the journal.
    pub from: &'a str,
    pub to: &'a str,
    /// The schema of the target build (step 6 migrates only to a higher minor or major).
    pub target_schema: SchemaVersion,
    /// This process's `producerEpoch` (journal owner, writer epoch).
    pub owner: i64,
    pub now: i64,
}

pub struct Env<'a> {
    pub quiesce: &'a dyn Quiesce,
    pub hooks: &'a dyn Hooks,
    pub publication_wait: Duration,
    pub quiesce_wait: Duration,
    /// Step 6's migrations: this build's [`migrations`]. A test stands in for a later build
    /// with its own list (T24).
    pub migrations: &'a [Migration],
    /// The schema this build writes: [`crate::BUILD_SCHEMA`]. A test stands in for a later
    /// build that runs a rollback (T24).
    pub build: SchemaVersion,
}

impl<'a> Env<'a> {
    pub fn new(quiesce: &'a dyn Quiesce, hooks: &'a dyn Hooks) -> Env<'a> {
        Env {
            quiesce,
            hooks,
            publication_wait: PUBLICATION_WAIT,
            quiesce_wait: QUIESCE_WAIT,
            migrations: migrations(),
            build: crate::BUILD_SCHEMA,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Blocked(String),
}

impl Outcome {
    /// `aq activate` exit code (§6.5): 0 on `done`, 8 when `blocked`.
    pub fn exit_code(&self) -> i32 {
        match self {
            Outcome::Done => 0,
            Outcome::Blocked(_) => 8,
        }
    }
}

/// `aq activate <version>`, or a GUI resume. Starts a new activation, or resumes one whose
/// journal is not `done` (including a `blocked` one: running again is the user's resume).
pub fn activate(root: &DataRoot, req: &Request<'_>, env: &Env<'_>) -> Result<Outcome> {
    // Step 1: own.
    let alock = ActivationLock::try_acquire(root)?;
    // D25: a build that would open the database read-only cannot write step 3, so it refuses
    // before anything is published, and a journal it finds is left to a build that can.
    if let Some(why) = read_only_reason(root, env.build) {
        return Err(Error::ReadOnly(why));
    }
    check_target(req.to)?;
    let journal = match Journal::read(root)? {
        Some(j) if !j.is_done() => {
            if j.is_recovery() {
                if j.is_old_format() {
                    return Err(Error::Refused(format!(
                        "a recovery of an older build is pending. Open {} and choose Rebuild \
                         from the saved copies",
                        window_of(root, req.to).display()
                    )));
                }
                return Err(Error::Journal("a recovery journal is pending".into()));
            }
            take_over(root, j, env.publication_wait)?
        }
        _ => {
            // A clean data root (§5.1) gets its empty database first. Otherwise the journal
            // published below would itself count as earlier use, and step 3 would read the
            // missing `state.db` as lost state (M8 finding: a first install never finished).
            clean_install(root, req)?;
            // Step 1: publish. Exit 8 with nothing written if the lock is not obtained.
            let j = Journal::new_activation(req.owner, req.from, req.to);
            j.publish(root, env.publication_wait)?;
            env.hooks.at("A1")?;
            j
        }
    };
    run(root, alock, None, journal, req, env)
}

/// The window of the build `version`, for a message.
pub fn window_of(root: &DataRoot, version: &str) -> std::path::PathBuf {
    root.versions_dir().join(version).join("aq-gui.exe")
}

/// §6.7 *An old-format journal*: under `activation.lock`, the target rule, then the same journal
/// in format 2, before any step.
fn take_over(root: &DataRoot, mut j: Journal, wait: Duration) -> Result<Journal> {
    check_target(j.to.as_deref().unwrap_or_default())?;
    if j.is_old_format() {
        j.kind.take_over();
        j.publish(root, wait)?;
    }
    Ok(j)
}

/// Creates the empty database of a clean data root (§5.1) as the writer. A window that holds the
/// writer lock creates it itself, so a busy lock leaves it to the window.
fn clean_install(root: &DataRoot, req: &Request<'_>) -> Result<()> {
    if root.state_db().exists() || root.shows_earlier_use() {
        return Ok(());
    }
    std::fs::create_dir_all(root.path())?;
    let writer = match WriterLock::try_acquire(root, req.owner) {
        Ok(w) => w,
        Err(Error::WriterBusy) => return Ok(()),
        Err(e) => return Err(e),
    };
    match Store::open_writer(root, &writer, crate::BUILD_SCHEMA, req.now)? {
        OpenOutcome::Opened(_) => Ok(()),
        other => Err(Error::Journal(format!("clean install: {other:?}"))),
    }
}

/// Why `build` would open `state.db` read-only (§6.7 schema policy), if it would. A database
/// that cannot be read is left to the steps (recovery), so it gives `None` here.
fn read_only_reason(root: &DataRoot, build: SchemaVersion) -> Option<String> {
    if !root.state_db().exists() {
        return None;
    }
    let conn = rusqlite::Connection::open_with_flags(
        root.state_db(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .ok()?;
    let found = SchemaVersion::from_user_version(v);
    if found.major != build.major {
        return Some(format!(
            "the state has schema {}.{}; this build writes schema {}.x only",
            found.major, found.minor, build.major
        ));
    }
    let min: u32 = conn
        .query_row("SELECT min_writer_minor FROM meta WHERE id = 1", [], |r| {
            r.get(0)
        })
        .ok()?;
    (build.minor < min).then(|| {
        format!(
            "the state needs a writer of schema {}.{} or later; this build is {}.{}. Run the activation with the later build's aq.exe",
            build.major, min, build.major, build.minor
        )
    })
}

fn record(root: &DataRoot, j: &mut Journal, step: u8, env: &Env<'_>) -> Result<()> {
    j.step = Step::Activation(step);
    j.state = JournalState::InProgress;
    j.reason = None;
    j.publish(root, env.publication_wait)
}

fn block(root: &DataRoot, j: &mut Journal, reason: String, env: &Env<'_>) -> Result<Outcome> {
    j.state = JournalState::Blocked;
    j.reason = Some(reason.clone());
    j.publish(root, env.publication_wait)?;
    Ok(Outcome::Blocked(reason))
}

fn open_owned(
    root: &DataRoot,
    writer: &WriterLock,
    build: SchemaVersion,
    now: i64,
) -> Result<Store> {
    match Store::open_writer_ignoring_journal(root, writer, build, now)? {
        OpenOutcome::Opened(s) if s.is_writable() => Ok(s),
        OpenOutcome::Opened(s) => Err(Error::ReadOnly(format!("{:?}", s.access()))),
        OpenOutcome::RecoveryRequired(t) => {
            Err(Error::Journal(format!("recovery required: {t:?}")))
        }
        OpenOutcome::JournalPending(_) => unreachable!("journal check skipped"),
    }
}

fn run(
    root: &DataRoot,
    alock: ActivationLock,
    writer: Option<WriterLock>,
    mut j: Journal,
    req: &Request<'_>,
    env: &Env<'_>,
) -> Result<Outcome> {
    let mut resume_at = j.activation_step().unwrap_or(1).max(2);
    j.owner = req.owner;
    let to = j.to.clone().unwrap_or_else(|| req.to.to_string());

    // Step 2: quiesce, then the writer lock.
    let writer = match writer {
        Some(w) => w,
        None => {
            if resume_at <= 2 {
                record(root, &mut j, 2, env)?;
            }
            env.hooks.at("A2:before")?;
            env.quiesce.signal_exit(root);
            match WriterLock::acquire_within(root, req.owner, env.quiesce_wait) {
                Ok(w) => w,
                Err(Error::WriterBusy) => {
                    return block(
                        root,
                        &mut j,
                        "quiesce timeout: the GUI did not exit".into(),
                        env,
                    );
                }
                Err(e) => return Err(e),
            }
        }
    };
    env.hooks.at("A2")?;

    // Step 3 is never skipped.
    if resume_at <= 3 {
        record(root, &mut j, 3, env)?;
    }
    let store = open_owned(root, &writer, env.build, req.now)?;
    // A journal can name a later step than the state has reached (an older build finished or ran
    // it), so what is there decides: steps 5 to 7 are repeated when their result is missing.
    if store.found_schema() < req.target_schema {
        resume_at = resume_at.min(5);
    }
    if !junction::points_to(&root.bin_dir(), &root.versions_dir().join(&to)) {
        resume_at = resume_at.min(7);
    }
    env.hooks.at("A3:before")?;
    store.suspend_automation(req.now)?;
    env.hooks.at("A3")?;

    // Step 4: action gate.
    if resume_at <= 4 {
        record(root, &mut j, 4, env)?;
    }
    if resume_at <= 4 {
        let open = store.non_terminal_actions()?;
        if !open.is_empty() {
            drop(store);
            drop(writer);
            drop(alock);
            return block(
                root,
                &mut j,
                format!("{} action row(s) not terminal", open.len()),
                env,
            );
        }
    }
    env.hooks.at("A4")?;

    // Step 5: checkpoint and back up.
    if resume_at <= 5 {
        record(root, &mut j, 5, env)?;
        store
            .conn()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        env.hooks.at("A5:before-backup")?;
        store.backup(req.now)?;
    }
    env.hooks.at("A5")?;

    // Step 6: migrate, only towards a higher minor or major. One transaction.
    if resume_at <= 6 {
        record(root, &mut j, 6, env)?;
        let found = store.found_schema();
        if req.target_schema > found {
            let mut cur = found;
            let tx = store.conn().unchecked_transaction()?;
            while cur < req.target_schema {
                let Some(m) = env.migrations.iter().find(|m| m.from == cur) else {
                    drop(tx);
                    return block(
                        root,
                        &mut j,
                        format!("no migration from {}.{}", cur.major, cur.minor),
                        env,
                    );
                };
                tx.execute_batch(m.sql)?;
                tx.pragma_update(None, "user_version", m.to.user_version())?;
                cur = m.to;
            }
            tx.commit()?;
        }
    }
    env.hooks.at("A6")?;

    // Step 7: switch `bin\` to `versions\<to>\`.
    if resume_at <= 7 {
        record(root, &mut j, 7, env)?;
        let target = root.versions_dir().join(&to);
        if !target.is_dir() {
            drop(store);
            return block(root, &mut j, format!("build {to} is not installed"), env);
        }
        switch_bin(root, &target, env)?;
    }
    env.hooks.at("A7")?;

    // Step 8: finish.
    record(root, &mut j, 8, env)?;
    let found = store_schema(&store)?;
    drop(store);
    if let Some(why) = unfinished(root, &to, found, req.target_schema) {
        return block(root, &mut j, why, env);
    }
    j.state = JournalState::Done;
    j.publish(root, env.publication_wait)?;
    env.hooks.at("A8")?;
    drop(writer);
    drop(alock);
    Ok(Outcome::Done)
}

/// `user_version` and `min_writer_minor` as they are now.
fn store_schema(store: &Store) -> Result<(SchemaVersion, u32)> {
    let v: i64 = store
        .conn()
        .query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok((
        SchemaVersion::from_user_version(v),
        store.gates()?.min_writer_minor,
    ))
}

/// Step 8: why the activation is not finished, if it is not. A rollback within the major leaves
/// the later schema.
fn unfinished(
    root: &DataRoot,
    to: &str,
    (found, min_writer): (SchemaVersion, u32),
    target: SchemaVersion,
) -> Option<String> {
    if found.major != target.major || found < target || min_writer < MIN_WRITER_MINOR {
        return Some(format!(
            "the state has schema {}.{} (writer {min_writer}), not {}.{}",
            found.major, found.minor, target.major, target.minor
        ));
    }
    (!junction::points_to(&root.bin_dir(), &root.versions_dir().join(to)))
        .then(|| format!("bin does not point to build {to}"))
}

/// Step 7 (SPEC question Q16, Owner decision): `bin\` is a junction to `versions\<x.y.z>\`.
/// When it already is one, its target is rewritten in place, so `bin\` never disappears.
/// Otherwise (first activation, or an older plain `bin\` directory) the junction is created
/// under a temporary name and put in place of the old one, which is renamed aside first; a
/// resume finds `bin\` pointing at the target, a junction to retarget, or no `bin\`.
fn switch_bin(root: &DataRoot, target: &std::path::Path, env: &Env<'_>) -> Result<()> {
    let bin = root.bin_dir();
    let tmp = root.path().join("bin.new");
    let old = root.path().join("bin.old");
    if !junction::points_to(&bin, target) {
        if junction::is_junction(&bin) {
            env.hooks.at("A7:retarget")?;
            junction::retarget(&bin, target)?;
        } else {
            if std::fs::symlink_metadata(&tmp).is_ok() {
                junction::remove_link_or_dir(&tmp)?;
            }
            junction::create(&tmp, target)?;
            env.hooks.at("A7:created")?;
            if std::fs::symlink_metadata(&bin).is_ok() {
                if std::fs::symlink_metadata(&old).is_ok() {
                    junction::remove_link_or_dir(&old)?;
                }
                fsutil::move_replace(&bin, &old)?;
            }
            env.hooks.at("A7:aside")?;
            fsutil::move_replace(&tmp, &bin)?;
        }
    }
    for leftover in [&tmp, &old] {
        if std::fs::symlink_metadata(leftover).is_ok() {
            junction::remove_link_or_dir(leftover)?;
        }
    }
    Ok(())
}

/// Activation blocked at step 4 (§6.7): a GUI started in blocked mode takes over
/// `activation.lock` and the writer lock and allows only the restart rules of §5.6/§5.8 and
/// Acknowledge. Then the user resumes.
pub struct BlockedMode {
    alock: ActivationLock,
    writer: WriterLock,
    store: Store,
    journal: Journal,
}

impl BlockedMode {
    pub fn take_over(root: &DataRoot, owner: i64, now: i64) -> Result<BlockedMode> {
        let alock = ActivationLock::try_acquire(root)?;
        let journal = Journal::read(root)?
            .filter(|j| j.is_activation() && j.state == JournalState::Blocked)
            .ok_or_else(|| Error::Journal("no blocked activation".into()))?;
        let journal = take_over(root, journal, PUBLICATION_WAIT)?;
        let writer = WriterLock::try_acquire(root, owner)?;
        let store = open_owned(root, &writer, crate::BUILD_SCHEMA, now)?;
        Ok(BlockedMode {
            alock,
            writer,
            store,
            journal,
        })
    }

    pub fn apply_restart_rules(&self, now: i64) -> Result<crate::actions::RestartReport> {
        self.store.apply_restart_rules(now)
    }

    pub fn acknowledge_reset(&self, id: &str, assertion: &str, now: i64) -> Result<()> {
        self.store.acknowledge_reset(id, assertion, now)
    }

    /// Read access for the GUI.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The user resumes: re-run from the recorded step (step 4).
    pub fn resume(self, root: &DataRoot, req: &Request<'_>, env: &Env<'_>) -> Result<Outcome> {
        let BlockedMode {
            alock,
            writer,
            store,
            journal,
        } = self;
        drop(store);
        run(root, alock, Some(writer), journal, req, env)
    }
}
