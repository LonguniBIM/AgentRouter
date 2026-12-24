//! State-loss recovery with merge-forward, steps R1–R10 (SPEC §6.7 Recovery).
//!
//! The live database files are never moved or renamed: they are copied, verified, and only
//! then deleted. Each recovery has its own `recovery\<recoveryId>\` folder and reads and writes
//! only that folder and the live database paths. Each step is recorded in the journal **when
//! done**, and the next owner resumes at the first step that is not recorded.
//!
//! R7a transforms in `stage.db` (no keys, foreign keys, `CHECK`s or triggers): source-tagged
//! copies, the merge rules, NORMALIZE (action rows first, gate rows last), completeness, then
//! the five pre-load checks. R7b loads the result into `new.db` with the full schema in one
//! transaction and runs the post-load assertions. R8 promotes exactly the file R7b built and
//! recorded.

use crate::backup::list_backups;
use crate::digest::{logical_digest, row_counts};
use crate::fsutil::{self, hash_file};
use crate::hooks::Hooks;
use crate::journal::{
    Branch, Built, Choice, Classification, Journal, JournalKind, JournalState, ManifestEntry,
    RStep, Retry, Step, Transformed,
};
use crate::lock::{ActivationLock, PUBLICATION_WAIT, WriterLock};
use crate::paths::DataRoot;
use crate::schema::{self, BUILD_SCHEMA, FOREIGN_KEYS, SchemaVersion, TABLES, UNIQUE_KEYS};
use crate::store::{OpenOutcome, Store, integrity_check};
use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags, params};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The live trio, in manifest order (§6.7 R2/R3).
pub const TRIO: [&str; 3] = ["state.db", "state.db-wal", "state.db-shm"];
/// R4 deletion order.
pub const CLEAR_ORDER: [&str; 3] = ["state.db-shm", "state.db-wal", "state.db"];

/// R6: the user's choice, given the classification of L and the backups on offer.
pub trait Chooser {
    fn choose(&self, classification: Classification, backups: &[String]) -> Choice;
}

pub struct Env<'a> {
    pub hooks: &'a dyn Hooks,
    pub chooser: &'a dyn Chooser,
    pub publication_wait: Duration,
    pub writer_wait: Duration,
}

impl<'a> Env<'a> {
    pub fn new(hooks: &'a dyn Hooks, chooser: &'a dyn Chooser) -> Env<'a> {
        Env {
            hooks,
            chooser,
            publication_wait: PUBLICATION_WAIT,
            writer_wait: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done { history_complete: bool },
    Blocked(String),
}

/// Paths of one recovery's folder.
pub struct Folder {
    pub dir: PathBuf,
}

impl Folder {
    pub fn new(root: &DataRoot, id: &str) -> Folder {
        Folder {
            dir: root.recovery_dir(id),
        }
    }
    pub fn lost(&self) -> PathBuf {
        self.dir.join("lost")
    }
    pub fn work(&self) -> PathBuf {
        self.dir.join("work")
    }
    pub fn k_db(&self) -> PathBuf {
        self.dir.join("k.db")
    }
    pub fn stage_db(&self) -> PathBuf {
        self.dir.join("stage.db")
    }
    pub fn new_db(&self) -> PathBuf {
        self.dir.join("new.db")
    }
}

struct Run<'a> {
    root: &'a DataRoot,
    env: &'a Env<'a>,
    j: Journal,
    owner: i64,
    now: i64,
}

/// Start a recovery, or resume the one whose journal is not `done`.
///
/// - Another owner holds `activation.lock` → `Err(ActivationBusy)` (exit 9).
/// - `writer`: pass the writer lock if this process already holds it (the GUI that found the
///   state loss); otherwise it is taken here, waiting at most `env.writer_wait`.
pub fn run(
    root: &DataRoot,
    owner: i64,
    now: i64,
    writer: Option<WriterLock>,
    env: &Env<'_>,
) -> Result<Outcome> {
    begin(root, owner, now, writer, env, None)
}

/// How the user leaves a blocked recovery (SPEC §6.7, D20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    /// The same recovery continues by the step that blocked.
    TryAgain,
    /// A new recovery on the files as they are now ([`Blocked::start_over`]).
    StartOver,
}

/// Leave a blocked recovery, only ever on the user's click. One journal write under both locks
/// decides it, so a crash leaves the recovery either still blocked or resumed.
pub fn leave_blocked(
    root: &DataRoot,
    owner: i64,
    now: i64,
    writer: Option<WriterLock>,
    env: &Env<'_>,
    how: Leave,
) -> Result<Outcome> {
    begin(root, owner, now, writer, env, Some(how))
}

/// What a blocked recovery needs from the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    pub reason: String,
    /// The step that blocked.
    pub step: RStep,
    /// Live files, by name, that are not what the recovery expects.
    pub files: Vec<String>,
    /// Start over is allowed: this recovery has not deleted a live file. After that, its `lost\`
    /// can hold the only copy, and a new recovery would not read it.
    pub start_over: bool,
}

/// `None` unless `j` is a blocked recovery.
pub fn blocked(root: &DataRoot, j: &Journal) -> Option<Blocked> {
    if j.kind != JournalKind::Recovery || j.state != JournalState::Blocked {
        return None;
    }
    let step = blocked_step(j);
    let manifest = j.manifest.as_deref().unwrap_or_default();
    // The live file against the manifest; `None` = the file is absent.
    let same = |e: &ManifestEntry| {
        let p = root.path().join(&e.name);
        p.exists().then(|| {
            e.present
                && hash_file(&p).ok()
                    == Some((e.size.unwrap_or(0), e.sha256.clone().unwrap_or_default()))
        })
    };
    let files = match step {
        RStep::R3 => manifest
            .iter()
            .filter(|e| e.present && !j.staged.contains(&e.name) && same(e) != Some(true))
            .map(|e| e.name.clone())
            .collect(),
        RStep::R4 => manifest
            .iter()
            .filter(|e| !j.cleared.contains(&e.name) && same(e) == Some(false))
            .map(|e| e.name.clone())
            .collect(),
        RStep::R8 => foreign_at_r8(root, j),
        _ => vec![],
    };
    let deleted = manifest
        .iter()
        .any(|e| e.present && j.cleared.contains(&e.name));
    Some(Blocked {
        reason: j.reason.clone().unwrap_or_default(),
        step,
        files,
        start_over: matches!(step, RStep::R3 | RStep::R4) && !deleted,
    })
}

/// The journal records the last step done, so the next one is the step that blocked.
fn blocked_step(j: &Journal) -> RStep {
    match step_of(j) {
        RStep::R1 => RStep::R2,
        RStep::R2 => RStep::R3,
        RStep::R3 => RStep::R4,
        RStep::R4 => RStep::R5,
        RStep::R5 => RStep::R6,
        RStep::R6 => RStep::R7a,
        RStep::R7a => RStep::R7b,
        RStep::R7b => RStep::R8,
        RStep::R8 => RStep::R9,
        RStep::R9 | RStep::R10 => RStep::R10,
    }
}

/// Live files that keep R8 from promoting `new.db`.
fn foreign_at_r8(root: &DataRoot, j: &Journal) -> Vec<String> {
    let built = j.built.as_ref().map(|b| b.sha256.clone());
    TRIO.iter()
        .filter(|n| {
            let p = root.path().join(n);
            p.exists() && (**n != "state.db" || hash_file(&p).ok().map(|h| h.1) != built)
        })
        .map(|n| n.to_string())
        .collect()
}

fn begin(
    root: &DataRoot,
    owner: i64,
    now: i64,
    writer: Option<WriterLock>,
    env: &Env<'_>,
    leave: Option<Leave>,
) -> Result<Outcome> {
    // R1: own and publish.
    let alock = ActivationLock::try_acquire(root)?;
    if let Some(how) = leave {
        let j = Journal::read(root)?;
        let Some((j, b)) = j.and_then(|j| blocked(root, &j).map(|b| (j, b))) else {
            return Err(Error::Journal("no blocked recovery".into()));
        };
        let writer = match writer {
            Some(w) => w,
            None => WriterLock::acquire_within(root, owner, env.writer_wait)?,
        };
        let mut r = Run {
            root,
            env,
            j,
            owner,
            now,
        };
        match how {
            Leave::TryAgain => r.try_again(b)?,
            Leave::StartOver if b.start_over => {
                let id = uuid::Uuid::new_v4().to_string();
                r.j = Journal::new_recovery(owner, &id, now);
                env.hooks.at("D20:before")?;
                r.publish()?;
            }
            Leave::StartOver => {
                return Err(Error::Journal(
                    "this recovery already deleted a live file".into(),
                ));
            }
        }
        env.hooks.at("D20:published")?;
        let out = r.steps(&writer);
        drop(writer);
        drop(alock);
        return out;
    }
    let j = match Journal::read(root)? {
        Some(j) if !j.is_done() => {
            if j.kind != JournalKind::Recovery {
                return Err(Error::Journal("an activation journal is pending".into()));
            }
            if j.state == JournalState::Blocked {
                return Ok(Outcome::Blocked(j.reason.clone().unwrap_or_default()));
            }
            j
        }
        _ => {
            let id = uuid::Uuid::new_v4().to_string();
            let j = Journal::new_recovery(owner, &id, now);
            j.publish(root, env.publication_wait)?;
            j
        }
    };
    let writer = match writer {
        Some(w) => w,
        None => WriterLock::acquire_within(root, owner, env.writer_wait)?,
    };
    env.hooks.at("R1")?;
    let mut r = Run {
        root,
        env,
        j,
        owner,
        now,
    };
    let out = r.steps(&writer);
    drop(writer);
    drop(alock);
    out
}

fn step_of(j: &Journal) -> RStep {
    j.recovery_step().unwrap_or(RStep::R1)
}

impl Run<'_> {
    fn id(&self) -> String {
        self.j
            .recovery_id
            .clone()
            .expect("recovery journal has an id")
    }
    fn folder(&self) -> Folder {
        Folder::new(self.root, &self.id())
    }
    fn publish(&mut self) -> Result<()> {
        self.j.owner = self.owner;
        self.j.publish(self.root, self.env.publication_wait)
    }
    fn record(&mut self, s: RStep) -> Result<()> {
        self.j.step = Step::Recovery(s);
        self.publish()
    }
    fn block(&mut self, reason: String) -> Result<Outcome> {
        self.j.state = JournalState::Blocked;
        self.j.reason = Some(reason.clone());
        self.publish()?;
        Ok(Outcome::Blocked(reason))
    }

    /// D20: back to `in_progress` at the step that blocked, or at the earlier step whose input
    /// has to change.
    fn try_again(&mut self, b: Blocked) -> Result<()> {
        let f = self.folder();
        match b.step {
            // Scratch files and a copy of a backup: `lost\` and `backups\` are not touched.
            RStep::R7a | RStep::R7b => {
                for db in [f.k_db(), f.stage_db(), f.new_db()] {
                    remove_db_files(&db)?;
                }
                self.j.choice = None;
                self.j.transformed = None;
                self.j.built = None;
                self.j.step = Step::Recovery(RStep::R5);
            }
            RStep::R8 => {
                let built = self.j.built.as_ref().map(|b| b.sha256.clone());
                if !self.root.state_db().exists()
                    && hash_file(&f.new_db()).ok().map(|h| h.1) != built
                {
                    self.j.built = None;
                    self.j.step = Step::Recovery(RStep::R7a);
                }
            }
            _ => {}
        }
        self.j.retries.push(Retry {
            at: self.now,
            step: b.step,
            reason: b.reason,
        });
        self.j.state = JournalState::InProgress;
        self.j.reason = None;
        self.env.hooks.at("D20:before")?;
        self.publish()
    }

    fn steps(&mut self, writer: &WriterLock) -> Result<Outcome> {
        let hooks = self.env.hooks;
        if step_of(&self.j) < RStep::R2 {
            self.r2_manifest()?;
            hooks.at("R2")?;
        }
        if step_of(&self.j) < RStep::R3 {
            if let Some(b) = self.r3_stage()? {
                return Ok(b);
            }
            hooks.at("R3")?;
        }
        if step_of(&self.j) < RStep::R4 {
            if let Some(b) = self.r4_clear()? {
                return Ok(b);
            }
            hooks.at("R4")?;
        }
        if step_of(&self.j) < RStep::R5 {
            self.r5_classify()?;
            hooks.at("R5")?;
        }
        if step_of(&self.j) < RStep::R6 {
            if let Some(b) = self.r6_choose()? {
                return Ok(b);
            }
            hooks.at("R6")?;
        }
        if step_of(&self.j) < RStep::R7a {
            if let Some(b) = self.r7a_transform()? {
                return Ok(b);
            }
            hooks.at("R7a")?;
        }
        if step_of(&self.j) < RStep::R7b {
            if let Some(b) = self.r7b_load()? {
                return Ok(b);
            }
            hooks.at("R7b")?;
        }
        if step_of(&self.j) < RStep::R8 {
            if let Some(b) = self.r8_promote()? {
                return Ok(b);
            }
            hooks.at("R8")?;
        }
        if step_of(&self.j) < RStep::R9 {
            let store = self.open_live(writer)?;
            store.suspend_automation(self.now)?;
            drop(store);
            self.record(RStep::R9)?;
            hooks.at("R9")?;
        }
        // R10.
        let store = self.open_live(writer)?;
        store
            .conn()
            .execute("UPDATE meta SET recovery_state = 'ok' WHERE id = 1", [])?;
        drop(store);
        hooks.at("R10:meta")?;
        self.j.step = Step::Recovery(RStep::R10);
        self.j.state = JournalState::Done;
        self.publish()?;
        hooks.at("R10")?;
        Ok(Outcome::Done {
            history_complete: self
                .j
                .transformed
                .as_ref()
                .map(|t| t.history_complete)
                .unwrap_or(false),
        })
    }

    fn open_live(&self, writer: &WriterLock) -> Result<Store> {
        match Store::open_writer_ignoring_journal(self.root, writer, BUILD_SCHEMA, self.now)? {
            OpenOutcome::Opened(s) if s.is_writable() => Ok(s),
            other => Err(Error::Journal(format!("live database after R8: {other:?}"))),
        }
    }

    // --- R2 ---------------------------------------------------------------------------

    fn r2_manifest(&mut self) -> Result<()> {
        let mut m = vec![];
        for name in TRIO {
            let p = self.root.path().join(name);
            if p.exists() {
                let (size, sha) = hash_file(&p)?;
                m.push(ManifestEntry {
                    name: name.into(),
                    present: true,
                    size: Some(size),
                    sha256: Some(sha),
                });
            } else {
                m.push(ManifestEntry {
                    name: name.into(),
                    present: false,
                    size: None,
                    sha256: None,
                });
            }
        }
        self.j.manifest = Some(m);
        self.record(RStep::R2)
    }

    fn manifest(&self) -> Vec<ManifestEntry> {
        self.j.manifest.clone().unwrap_or_default()
    }

    // --- R3 ---------------------------------------------------------------------------

    fn r3_stage(&mut self) -> Result<Option<Outcome>> {
        let lost = self.folder().lost();
        std::fs::create_dir_all(&lost)?;
        for e in self.manifest().into_iter().filter(|e| e.present) {
            let dst = lost.join(&e.name);
            let want = (e.size.unwrap_or(0), e.sha256.clone().unwrap_or_default());
            if self.j.staged.contains(&e.name) && hash_file(&dst).ok() == Some(want.clone()) {
                continue;
            }
            let part = lost.join(format!("{}.part", e.name));
            fsutil::remove_file_if_exists(&part)?;
            let src = self.root.path().join(&e.name);
            if hash_file(&src).ok() != Some(want.clone()) {
                return self.block("source changed".into()).map(Some);
            }
            self.env.hooks.at(&format!("R3:{}:copy", e.name))?;
            fsutil::copy_flush(&src, &part)?;
            self.env.hooks.at(&format!("R3:{}:part", e.name))?;
            if hash_file(&part)? != want {
                return Err(Error::Journal(format!(
                    "{}: staged copy does not verify",
                    e.name
                )));
            }
            self.env.hooks.at(&format!("R3:{}:verified", e.name))?;
            fsutil::move_replace(&part, &dst)?;
            self.env.hooks.at(&format!("R3:{}:renamed", e.name))?;
            if !self.j.staged.contains(&e.name) {
                self.j.staged.push(e.name.clone());
            }
            self.publish()?;
        }
        self.record(RStep::R3)?;
        Ok(None)
    }

    // --- R4 ---------------------------------------------------------------------------

    fn r4_clear(&mut self) -> Result<Option<Outcome>> {
        let manifest = self.manifest();
        let lost = self.folder().lost();
        // Every manifest file must be staged and verified before any live file is deleted.
        for e in manifest.iter().filter(|e| e.present) {
            let want = (e.size.unwrap_or(0), e.sha256.clone().unwrap_or_default());
            if !self.j.staged.contains(&e.name) || hash_file(&lost.join(&e.name)).ok() != Some(want)
            {
                return Err(Error::Journal(format!("{} is not staged", e.name)));
            }
        }
        for name in CLEAR_ORDER {
            if self.j.cleared.iter().any(|c| c == name) {
                continue;
            }
            let e = manifest.iter().find(|e| e.name == name).expect("trio");
            let live = self.root.path().join(name);
            if live.exists() {
                let same = e.present
                    && hash_file(&live).ok()
                        == Some((e.size.unwrap_or(0), e.sha256.clone().unwrap_or_default()));
                if !same {
                    return self
                        .block(format!("{name} changed after the manifest"))
                        .map(Some);
                }
                std::fs::remove_file(&live)?;
            }
            self.j.cleared.push(name.to_string());
            self.publish()?;
            self.env.hooks.at(&format!("R4:{name}"))?;
        }
        self.record(RStep::R4)?;
        Ok(None)
    }

    // --- R5 ---------------------------------------------------------------------------

    fn r5_classify(&mut self) -> Result<()> {
        let f = self.folder();
        let work = f.work();
        fsutil::remove_dir_all_if_exists(&work)?;
        std::fs::create_dir_all(&work)?;
        let manifest = self.manifest();
        for e in manifest.iter().filter(|e| e.present) {
            fsutil::copy_flush(&f.lost().join(&e.name), &work.join(&e.name))?;
        }
        let db_present = manifest.iter().any(|e| e.name == "state.db" && e.present);
        let c = if db_present {
            classify(&work.join("state.db"))
        } else {
            Classification::Unreadable
        };
        self.j.classification = Some(c);
        self.record(RStep::R5)
    }

    // --- R6 ---------------------------------------------------------------------------

    fn r6_choose(&mut self) -> Result<Option<Outcome>> {
        let class = self.j.classification.unwrap_or(Classification::Unreadable);
        let backups: Vec<String> = list_backups(&self.root.backups_dir())?
            .into_iter()
            .filter(|n| backup_schema(n).is_some_and(compatible))
            .collect();
        let mut choice = self.env.chooser.choose(class, &backups);
        match choice.branch {
            Branch::MergeForward if !class.is_readable() => {
                return Err(Error::Journal("branch (a) needs a readable L".into()));
            }
            Branch::MergeForward | Branch::BackupOnly => {
                let name = choice
                    .backup
                    .clone()
                    .filter(|b| backups.contains(b))
                    .ok_or_else(|| Error::Journal("choice names no offered backup".into()))?;
                let k = self.folder().k_db();
                let part = self.folder().dir.join("k.db.part");
                fsutil::copy_flush(&self.root.backups_dir().join(&name), &part)?;
                fsutil::move_replace(&part, &k)?;
                self.env.hooks.at("R6:copied")?;
                // SQLite reports heavy damage as an error, not as a result of the check.
                let ic = Connection::open_with_flags(
                    &k,
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )
                .and_then(|conn| integrity_check(&conn));
                let ic = match ic {
                    Err(e) if is_corruption(&e) => e.to_string(),
                    r => r?,
                };
                if ic != "ok" {
                    return self
                        .block(format!("backup {name} fails integrity_check"))
                        .map(Some);
                }
                choice.backup_sha256 = Some(hash_file(&k)?.1);
            }
            Branch::Empty => {
                choice.backup = None;
                choice.backup_sha256 = None;
            }
        }
        self.j.choice = Some(choice);
        self.record(RStep::R6)?;
        Ok(None)
    }

    // --- R7a --------------------------------------------------------------------------

    fn r7a_transform(&mut self) -> Result<Option<Outcome>> {
        let f = self.folder();
        let stage = f.stage_db();
        remove_db_files(&stage)?;
        let choice = self.j.choice.clone().expect("R6 recorded");
        let class = self.j.classification.unwrap_or(Classification::Unreadable);
        if let (Some(sha), true) = (&choice.backup_sha256, choice.branch != Branch::Empty)
            && hash_file(&f.k_db())?.1 != *sha
        {
            return self
                .block("k.db does not match the recorded hash".into())
                .map(Some);
        }
        let complete =
            choice.branch == Branch::MergeForward && class == Classification::ReadableComplete;
        let conn = Connection::open_with_flags(
            &stage,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_URI,
        )?;
        conn.execute_batch(&schema::stage_ddl())?;
        let mut sources = vec![];
        if choice.branch != Branch::Empty {
            attach(&conn, &f.k_db(), "k")?;
            sources.push(("k", "K"));
        }
        if choice.branch == Branch::MergeForward {
            attach(&conn, &f.work().join("state.db"), "l")?;
            sources.push(("l", "L"));
        }
        // A source that the classification found readable can still hold damaged pages that only
        // the merge reads. That blocks R7a, like a failed check; Try again asks R6 again (D20).
        let transformed = (|| -> Result<Vec<(u8, usize)>> {
            let tx = conn.unchecked_transaction()?;
            for (schema_name, tag) in &sources {
                copy_source(&tx, schema_name, tag)?;
            }
            self.env.hooks.at("R7a:inside")?;
            merge(&tx, self.root, self.j.started_at.unwrap_or(self.now))?;
            normalize(&tx)?;
            if !complete {
                apply_incomplete(&tx)?;
            }
            #[cfg(feature = "test-hooks")]
            self.env.hooks.tamper_stage(&tx)?;
            #[cfg(feature = "test-hooks")]
            let skip = self.env.hooks.skip_preload_check();
            #[cfg(not(feature = "test-hooks"))]
            let skip: Option<u8> = None;
            let failures: Vec<(u8, usize)> = preload_checks(&tx, "main")?
                .into_iter()
                .filter(|(n, c)| *c > 0 && Some(*n) != skip)
                .collect();
            tx.commit()?;
            Ok(failures)
        })();
        let failures = match transformed {
            Ok(f) => f,
            Err(Error::Sql(e)) if is_corruption(&e) => {
                drop(conn);
                return self
                    .block(format!("a source could not be read during the merge: {e}"))
                    .map(Some);
            }
            Err(e) => return Err(e),
        };
        for (s, _) in &sources {
            conn.execute(&format!("DETACH DATABASE {s}"), [])?;
        }
        if !failures.is_empty() {
            drop(conn);
            return self
                .block(format!("pre-load check failed: {failures:?}"))
                .map(Some);
        }
        let digest = logical_digest(&conn, "main")?;
        drop(conn);
        self.j.transformed = Some(Transformed {
            logical_digest: digest,
            history_complete: complete,
        });
        self.record(RStep::R7a)?;
        Ok(None)
    }

    // --- R7b --------------------------------------------------------------------------

    fn r7b_load(&mut self) -> Result<Option<Outcome>> {
        let f = self.folder();
        let new = f.new_db();
        remove_db_files(&new)?;
        if !f.stage_db().exists() {
            // stage.db is scratch: rebuild it.
            if let Some(b) = self.r7a_transform()? {
                return Ok(Some(b));
            }
        }
        let want = self.j.transformed.clone().expect("R7a recorded");
        let conn = Connection::open_with_flags(
            &new,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_URI,
        )?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(&schema::live_ddl())?;
        conn.pragma_update(None, "user_version", BUILD_SCHEMA.user_version())?;
        attach(&conn, &f.stage_db(), "s")?;
        let load = (|| -> Result<()> {
            let tx = conn.unchecked_transaction()?;
            for (table, cols) in schema::live_columns() {
                let names = cols
                    .iter()
                    .map(|(c, _)| c.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let order = schema::primary_key(table).join(", ");
                tx.execute(
                    &format!("INSERT INTO main.{table} ({names}) SELECT {names} FROM s.{table} ORDER BY {order}"),
                    [],
                )?;
            }
            self.env.hooks.at("R7b:inside")?;
            tx.commit()?;
            Ok(())
        })();
        match load {
            Ok(()) => {}
            Err(Error::Sql(e)) if is_constraint(&e) => {
                drop(conn);
                return self.block(format!("R7b constraint failure: {e}")).map(Some);
            }
            Err(e) => return Err(e),
        }
        self.env.hooks.at("R7b:committed")?;
        let mut problems = vec![];
        let ic = integrity_check(&conn)?;
        if ic != "ok" {
            problems.push(format!("integrity_check: {ic}"));
        }
        let fk: i64 = conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })?;
        if fk != 0 {
            problems.push(format!("foreign_key_check: {fk} rows"));
        }
        for (n, c) in preload_checks(&conn, "main")? {
            if c > 0 {
                problems.push(format!("post-load check {n}: {c} rows"));
            }
        }
        if row_counts(&conn, "main")? != row_counts(&conn, "s")? {
            problems.push("row counts differ from stage.db".into());
        }
        conn.execute("DETACH DATABASE s", [])?;
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        let digest = logical_digest(&conn, "main")?;
        if digest != want.logical_digest {
            problems.push("logicalDigest differs from R7a".into());
        }
        drop(conn);
        if !problems.is_empty() {
            return self.block(problems.join("; ")).map(Some);
        }
        let sha = hash_file(&new)?.1;
        self.j.built = Some(Built {
            sha256: sha,
            logical_digest: digest,
        });
        self.record(RStep::R7b)?;
        Ok(None)
    }

    // --- R8 ---------------------------------------------------------------------------

    fn r8_promote(&mut self) -> Result<Option<Outcome>> {
        let built = self.j.built.clone().expect("R7b recorded");
        let live = self.root.state_db();
        let new = self.folder().new_db();
        let sha_of = |p: &Path| hash_file(p).ok().map(|(_, s)| s);
        if self.root.state_wal().exists() || self.root.state_shm().exists() {
            return self
                .block("a live -wal or -shm appeared before R8".into())
                .map(Some);
        }
        if live.exists() {
            if sha_of(&live) != Some(built.sha256.clone()) {
                return self
                    .block("live state.db is not the built file".into())
                    .map(Some);
            }
        } else if sha_of(&new) == Some(built.sha256.clone()) {
            self.env.hooks.at("R8:before")?;
            fsutil::move_replace(&new, &live)?;
            self.env.hooks.at("R8:renamed")?;
        } else {
            return self
                .block("new.db is missing or not the built file".into())
                .map(Some);
        }
        self.record(RStep::R8)?;
        Ok(None)
    }
}

fn code(e: &rusqlite::Error) -> Option<rusqlite::ErrorCode> {
    match e {
        rusqlite::Error::SqliteFailure(f, _) => Some(f.code),
        _ => None,
    }
}

fn is_constraint(e: &rusqlite::Error) -> bool {
    code(e) == Some(rusqlite::ErrorCode::ConstraintViolation)
}

fn is_corruption(e: &rusqlite::Error) -> bool {
    matches!(
        code(e),
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
    ) || matches!(e, rusqlite::Error::SqliteFailure(_, _) if code(e) == Some(rusqlite::ErrorCode::Unknown))
}

/// `user_version` of a backup file name `state-<uv>-<stamp>.db`.
fn backup_schema(name: &str) -> Option<SchemaVersion> {
    let uv: i64 = name
        .strip_prefix("state-")?
        .split('-')
        .next()?
        .parse()
        .ok()?;
    Some(SchemaVersion::from_user_version(uv))
}

fn compatible(v: SchemaVersion) -> bool {
    v.major == BUILD_SCHEMA.major && !(v.minor > BUILD_SCHEMA.minor)
}

fn remove_db_files(p: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut s = p.as_os_str().to_owned();
        s.push(suffix);
        fsutil::remove_file_if_exists(Path::new(&s))?;
    }
    Ok(())
}

fn uri(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for b in s.trim_start_matches('/').bytes() {
        if b.is_ascii_alphanumeric() || b"/:-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Attach read-only; a WAL database whose `-shm` cannot be used read-only is attached
/// normally (it is a scratch copy in `work\`).
fn attach(conn: &Connection, p: &Path, name: &str) -> Result<()> {
    let ro = format!("{}?mode=ro", uri(p));
    if conn
        .execute(&format!("ATTACH DATABASE ?1 AS {name}"), [&ro])
        .is_ok()
        && conn
            .query_row(
                &format!("SELECT count(*) FROM {name}.sqlite_master"),
                [],
                |r| r.get::<_, i64>(0),
            )
            .is_ok()
    {
        return Ok(());
    }
    let _ = conn.execute(&format!("DETACH DATABASE {name}"), []);
    conn.execute(&format!("ATTACH DATABASE ?1 AS {name}"), [&uri(p)])?;
    Ok(())
}

/// R5: classify the `work\` copy of L. It is opened together with its WAL, so committed
/// WAL-only rows are part of L. A readable copy is checkpointed into its main file.
pub fn classify(db: &Path) -> Classification {
    let Ok(conn) = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Classification::Unreadable;
    };
    let Ok(uv) = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)) else {
        return Classification::Unreadable;
    };
    if !compatible(SchemaVersion::from_user_version(uv)) {
        return Classification::Unreadable;
    }
    let ic = integrity_check(&conn).unwrap_or_else(|e| e.to_string());
    let readable: Vec<bool> = TABLES
        .iter()
        .map(|t| {
            conn.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| {
                r.get::<_, i64>(0)
            })
            .is_ok()
        })
        .collect();
    let class = if ic == "ok" && readable.iter().all(|b| *b) {
        Classification::ReadableComplete
    } else if readable.iter().any(|b| *b) {
        Classification::ReadablePartial
    } else {
        Classification::Unreadable
    };
    if class.is_readable() {
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        let _ = conn.pragma_update(None, "journal_mode", "DELETE");
    }
    class
}

fn cols(table: &str) -> String {
    schema::live_columns()
        .into_iter()
        .find(|(t, _)| *t == table)
        .map(|(_, c)| c.into_iter().map(|(n, _)| n).collect::<Vec<_>>().join(", "))
        .expect("live table")
}

/// Copy one source into the `src_<table>` tables, tagged. Tables of a readable-partial L that
/// cannot be read are skipped.
fn copy_source(tx: &Connection, schema_name: &str, tag: &str) -> Result<()> {
    for table in TABLES {
        let c = cols(table);
        let order = schema::primary_key(table).join(", ");
        tx.execute_batch("SAVEPOINT src_copy")?;
        let r = tx.execute(
            &format!(
                "INSERT INTO src_{table} ({c}, src) SELECT {c}, ?1 FROM {schema_name}.{table} ORDER BY {order}"
            ),
            [tag],
        );
        match r {
            Ok(_) => tx.execute_batch("RELEASE src_copy")?,
            // A table of a readable-partial L that cannot be read is skipped; any other
            // failure (disk full, I/O) fails the step, which is retried on resume.
            Err(e) if tag == "L" && is_corruption(&e) => {
                tx.execute_batch("ROLLBACK TO src_copy; RELEASE src_copy")?
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO src_copy; RELEASE src_copy")?;
                return Err(e.into());
            }
        }
    }
    Ok(())
}

/// One row per key from `src_<table>`: the first by `rank`.
fn pick(tx: &Connection, table: &str, key: &[&str], rank: &str) -> Result<()> {
    let c = cols(table);
    let eq = key
        .iter()
        .map(|k| format!("b.{k} IS a.{k}"))
        .collect::<Vec<_>>()
        .join(" AND ");
    tx.execute(
        &format!(
            "INSERT INTO {table} ({c}) SELECT {c} FROM src_{table} a WHERE a.rowid = (
               SELECT b.rowid FROM src_{table} b WHERE {eq} ORDER BY {rank} LIMIT 1)"
        ),
        [],
    )?;
    Ok(())
}

const ACTION_RANK: &str = "CASE b.state WHEN 'claimed' THEN 0 WHEN 'dispatched' THEN 1 \
  WHEN 'quarantined' THEN 2 WHEN 'unknown' THEN 2 WHEN 'ineffective' THEN 2 ELSE 3 END DESC, \
  b.updated_at DESC, b.src DESC, b.rowid DESC";
const GATE_RANK: &str = "CASE b.state WHEN 'open' THEN 0 WHEN 'blocked' THEN 1 \
  WHEN 'in_flight' THEN 2 WHEN 'suspended' THEN 3 ELSE 4 END DESC, \
  CASE WHEN b.state = 'blocked' THEN b.window_end END DESC, b.src DESC, b.rowid DESC";

/// The merge rules of §6.7 (branch (b) has only K's rows and branch (c) none).
fn merge(tx: &Connection, root: &DataRoot, started_at: i64) -> Result<()> {
    // meta and catalog: one row each.
    tx.execute(
        "INSERT INTO meta (id, min_writer_minor, recovery_state, reset_withheld, created_at)
         SELECT 1, max(?1, IFNULL((SELECT max(min_writer_minor) FROM src_meta), 0)),
                'recovering', IFNULL((SELECT max(reset_withheld) FROM src_meta), 0),
                IFNULL((SELECT min(created_at) FROM src_meta), ?2)",
        params![schema::MIN_WRITER_MINOR, started_at],
    )?;
    tx.execute(
        "INSERT INTO catalog (id, revision, automation_suspended)
         SELECT 1, IFNULL((SELECT max(revision) FROM src_catalog), 0) + 1,
                IFNULL((SELECT max(automation_suspended) FROM src_catalog), 0)",
        [],
    )?;
    // Accounts: union by id, the later updatedAt.
    pick(
        tx,
        "account",
        &["id"],
        "b.updated_at DESC, b.src DESC, b.rowid DESC",
    )?;
    // Two ids with one stable identity: keep the later updatedAt, remap the other's rows.
    tx.execute_batch(
        "CREATE TEMP TABLE remap (old TEXT PRIMARY KEY, new TEXT NOT NULL);
         INSERT INTO remap (old, new)
           SELECT a.id, (SELECT b.id FROM account b WHERE b.provider = a.provider
                           AND b.stable_identity = a.stable_identity
                         ORDER BY b.updated_at DESC, b.id ASC LIMIT 1)
           FROM account a;
         DELETE FROM remap WHERE old = new;
         DELETE FROM account WHERE id IN (SELECT old FROM remap);
         -- Q14 (Owner decision): the dropped id's generations are not re-keyed; their rows
         -- go and their directories stay on disk, unreferenced, as evidence.
         DELETE FROM src_generation WHERE account_id IN (SELECT old FROM remap);
         UPDATE src_optin SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_unit_state SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_wake_gate SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_action SET unit = (SELECT new FROM remap WHERE old = unit)
           WHERE unit IN (SELECT old FROM remap);
         UPDATE src_shim_target SET account_ref = (SELECT new FROM remap WHERE old = account_ref)
           WHERE account_ref IN (SELECT old FROM remap);
         DROP TABLE temp.remap;",
    )?;
    // Generations: the promoted one wins, else the later updatedAt.
    pick(
        tx,
        "generation",
        &["account_id", "n"],
        "(b.promoted_at IS NOT NULL) DESC, b.updated_at DESC, b.src DESC, b.rowid DESC",
    )?;
    set_active_generations(tx, root)?;
    // Opt-ins: kept, every value off.
    pick(
        tx,
        "optin",
        &["unit", "grp", "kind"],
        "b.src DESC, b.rowid DESC",
    )?;
    tx.execute("UPDATE optin SET enabled = 0", [])?;
    // unit_state and shim_target are not merged.
    pick(tx, "wake_gate", &["unit", "grp"], GATE_RANK)?;
    pick(tx, "action", &["id"], ACTION_RANK)?;
    pick(tx, "sample", &["id"], "b.src DESC, b.rowid DESC")?;
    pick(tx, "log", &["id"], "b.src DESC, b.rowid DESC")?;
    Ok(())
}

/// `activeGeneration` = the highest promoted generation of the account's own id whose
/// directory exists under that id (Q14, Owner decision). When none exists, the highest
/// promoted generation of its own id, whose missing directory makes the next read fail as
/// "not logged in": the user logs in again. A generation never comes from another id.
fn set_active_generations(tx: &Connection, root: &DataRoot) -> Result<()> {
    let accounts: Vec<(String, String)> = {
        let mut s =
            tx.prepare("SELECT id, provider FROM account WHERE kind = 'managed' ORDER BY id")?;
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (id, provider) in accounts {
        let gens: Vec<i64> = {
            let mut s = tx.prepare(
                "SELECT n FROM generation WHERE account_id = ?1 AND promoted_at IS NOT NULL
                 ORDER BY n DESC",
            )?;
            s.query_map([&id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let existing = gens.iter().copied().find(|n| {
            root.managed_generation_dir(&provider, &id, *n as u32)
                .map(|p| p.is_dir())
                .unwrap_or(false)
        });
        if let Some(n) = existing.or(gens.first().copied()) {
            tx.execute(
                "UPDATE account SET active_generation = ?2 WHERE id = ?1",
                params![id, n],
            )?;
        }
    }
    Ok(())
}

/// NORMALIZE (§6.7): action rows first, gate rows last.
fn normalize(tx: &Connection) -> Result<()> {
    tx.execute_batch(
        "CREATE TEMP TABLE open_wake (unit TEXT, grp TEXT);
         INSERT INTO open_wake SELECT unit, grp FROM action
           WHERE kind = 'wake' AND state IN ('claimed','dispatched');
         -- action rows
         UPDATE action SET state = 'aborted' WHERE kind = 'wake' AND state = 'claimed';
         UPDATE action SET state = 'unknown' WHERE kind = 'wake' AND state = 'dispatched';
         UPDATE action SET state = 'aborted' WHERE kind = 'reset' AND state = 'claimed';
         UPDATE action SET state = 'quarantined', provider_outcome = 'unknown'
           WHERE kind = 'reset' AND state = 'dispatched';
         -- gate rows: a claimed or dispatched wake
         UPDATE wake_gate SET state = 'suspended', suspend_reason = 'recovery_in_flight'
           WHERE EXISTS (SELECT 1 FROM open_wake o WHERE o.unit = wake_gate.unit
                         AND o.grp = wake_gate.grp);
         -- gate rows: in_flight with no open row left (SPEC question Q13)
         UPDATE wake_gate SET state = 'suspended', suspend_reason = 'recovery_in_flight'
           WHERE state = 'in_flight';
         -- gate rows, last: any wake row in unknown (R7 recovery_reconfirm)
         UPDATE wake_gate SET state = 'suspended', suspend_reason = 'recovery_reconfirm'
           WHERE state <> 'suspended' AND EXISTS (
             SELECT 1 FROM action a WHERE a.kind = 'wake' AND a.unit = wake_gate.unit
             AND a.grp = wake_gate.grp AND a.state = 'unknown');
         DROP TABLE temp.open_wake;",
    )?;
    Ok(())
}

/// Completeness (§6.7): incomplete history suspends every gate and withholds reset. A gate
/// already suspended keeps its more specific reason (Q15, Owner decision).
fn apply_incomplete(tx: &Connection) -> Result<()> {
    tx.execute_batch(
        "UPDATE wake_gate SET state = 'suspended', suspend_reason = 'recovery_incomplete'
           WHERE state <> 'suspended';
         UPDATE meta SET reset_withheld = 1;",
    )?;
    Ok(())
}

/// The five pre-load checks (§6.7), also the post-load assertions: (check number, rows).
pub fn preload_checks(conn: &Connection, s: &str) -> Result<Vec<(u8, usize)>> {
    let count = |sql: &str| -> Result<usize> {
        Ok(
            conn.query_row(&format!("SELECT count(*) FROM ({sql})"), [], |r| {
                r.get::<_, i64>(0)
            })? as usize,
        )
    };
    let mut out = vec![];
    // 1. claimed or dispatched rows.
    out.push((
        1,
        count(&format!(
            "SELECT id FROM {s}.action WHERE state IN ('claimed','dispatched')"
        ))?,
    ));
    // 2. duplicate keys.
    let mut dups = 0;
    for k in UNIQUE_KEYS {
        let c = k.columns.join(", ");
        let not_null = k
            .columns
            .iter()
            .map(|c| format!("{c} IS NOT NULL"))
            .collect::<Vec<_>>()
            .join(" AND ");
        let filter = match k.partial {
            Some(p) => format!("{not_null} AND ({p})"),
            None => not_null,
        };
        dups += count(&format!(
            "SELECT {c} FROM {s}.{} WHERE {filter} GROUP BY {c} HAVING count(*) > 1",
            k.table
        ))?;
    }
    out.push((2, dups));
    // 3. references to an absent account.
    let mut refs = 0;
    for (t, col) in FOREIGN_KEYS {
        refs += count(&format!(
            "SELECT {col} FROM {s}.{t} WHERE {col} IS NOT NULL AND {col} NOT IN (SELECT id FROM {s}.account)"
        ))?;
    }
    out.push((3, refs));
    // 4. the CHECK table of §6.6.
    let bad = schema::action_checks()
        .into_iter()
        .map(|c| format!("IFNULL(({c}), 0) = 0"))
        .collect::<Vec<_>>()
        .join(" OR ");
    out.push((4, count(&format!("SELECT id FROM {s}.action WHERE {bad}"))?));
    // 5. a gate not suspended while its unit has a wake row in unknown.
    out.push((
        5,
        count(&format!(
            "SELECT g.unit FROM {s}.wake_gate g WHERE g.state <> 'suspended' AND EXISTS (
               SELECT 1 FROM {s}.action a WHERE a.kind = 'wake' AND a.unit = g.unit
               AND a.grp = g.grp AND a.state = 'unknown')"
        ))?,
    ));
    Ok(out)
}
