//! State-loss recovery with merge-forward, steps R1–R10 (SPEC §6.7 Recovery).
//!
//! The live database files are never moved or renamed: they are copied, verified, and only
//! then deleted. Each recovery has its own `recovery\<recoveryId>\` folder and reads and writes
//! only that folder and the live database paths. Each step is recorded in the journal **when
//! done**, and the next owner resumes at the first step that is not recorded.
//!
//! R7a transforms in `stage.db` (no keys, foreign keys, `CHECK`s or triggers): source-tagged
//! copies, the merge rules, NORMALIZE (action rows first, gate rows last), completeness, then
//! the pre-load checks ([`crate::merge`]). R7b loads the result into `new.db` with the full schema in one
//! transaction and runs the post-load assertions. R8 promotes exactly the file R7b built and
//! recorded.
//!
//! **Taking over an old recovery** (SPEC 5.12 §6.7): a recovery that a build before v0.2.1 began
//! is never finished, converted or trusted. On the user's click its database is set aside in
//! `promoted-<k>\` and the state is built again from the saved copies ([`Leave::Rebuild`]). The
//! same path answers every loss of evidence in `lost\`: the recovery blocks, and goes on without
//! the lost state only if the user says so ([`Leave::WithoutLost`]).

use crate::backup::list_backups;
use crate::digest::{logical_digest, row_counts};
use crate::fsutil::{self, hash_file};
use crate::hooks::Hooks;
use crate::journal::{
    Branch, Built, Choice, Classification, ExcludeL, Gone, GoneFile, Journal, JournalState,
    ManifestEntry, RStep, Retry, Step, Takeover, TakeoverState, Transformed,
};
use crate::lock::{ActivationLock, PUBLICATION_WAIT, WriterLock};
pub use crate::merge::{Folders, derived_id, preload_checks};
use crate::merge::{apply_incomplete, copy_source, merge, normalize, profile_list, split_ids};
use crate::paths::DataRoot;
use crate::schema::{self, BUILD_SCHEMA, SchemaVersion, TABLES};
use crate::store::{OpenOutcome, Store, integrity_check};
use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The live trio, in manifest order (§6.7 R2/R3).
pub const TRIO: [&str; 3] = ["state.db", "state.db-wal", "state.db-shm"];
/// R4 deletion order.
pub const CLEAR_ORDER: [&str; 3] = ["state.db-shm", "state.db-wal", "state.db"];

/// The reasons that decide how a blocked recovery goes on.
pub const EVIDENCE_MISSING: &str = "evidence missing";
pub const FOLDERS_CHANGED: &str = "login folders changed";
const LIVE_CHANGED: &str = "a live file changed while it was set aside";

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
    /// Where a takeover sets the live database aside; `k` is from 1.
    pub fn promoted(&self, k: u32) -> PathBuf {
        self.dir.join(format!("promoted-{k}"))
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
    /// *Rebuild from the saved copies*: a recovery of an older build ([`old_recovery`]), or one
    /// whose finished database failed the checks of R10 ([`Blocked::rebuild`]).
    Rebuild,
    /// *Go on without the lost state* ([`Blocked::evidence`]).
    WithoutLost,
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
    /// The files of `lost\` that are missing or changed now, if that is the reason. The user can
    /// put them back, or go on without the lost state.
    pub evidence: Option<Vec<GoneFile>>,
    /// Rebuild from the saved copies is offered.
    pub rebuild: bool,
}

/// What the live database of a pending old recovery is (§6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldLive {
    /// No live file.
    None,
    /// The old build had not deleted anything yet: the usual rules go on.
    Untouched,
    /// Only `state.db`, exactly as the old build made it.
    Recognised,
    /// Anything else, for example because the old build had already written to it.
    NotRecognised,
}

/// The recovery of a build before v0.2.1 that is still pending: it is continued only by
/// [`Leave::Rebuild`]. `None` for every other journal. Nothing is written.
pub fn old_recovery(root: &DataRoot, j: &Journal) -> Option<OldLive> {
    if !j.is_recovery() || !j.is_old_format() || j.is_done() {
        return None;
    }
    if step_of(j) <= RStep::R2 {
        return Some(OldLive::Untouched);
    }
    let there: Vec<&str> = TRIO
        .into_iter()
        .filter(|n| root.path().join(n).exists())
        .collect();
    let built = j.built.as_ref().map(|b| &b.sha256);
    Some(match there[..] {
        [] => OldLive::None,
        ["state.db"]
            if built.is_some()
                && hash_file(&root.state_db()).ok().map(|h| h.1).as_ref() == built =>
        {
            OldLive::Recognised
        }
        _ => OldLive::NotRecognised,
    })
}

/// A file against its manifest entry.
fn matches(p: &Path, e: &ManifestEntry) -> bool {
    e.present
        && hash_file(p).ok() == Some((e.size.unwrap_or(0), e.sha256.clone().unwrap_or_default()))
}

/// The files of `lost\` that are not what the manifest says.
fn lost_evidence(root: &DataRoot, j: &Journal) -> Vec<GoneFile> {
    let lost = Folder::new(root, j.recovery_id.as_deref().unwrap_or_default()).lost();
    j.manifest
        .iter()
        .flatten()
        .filter(|e| e.present)
        .filter_map(|e| {
            let p = lost.join(&e.name);
            let reason = if matches(&p, e) {
                return None;
            } else if p.exists() {
                Gone::Changed
            } else {
                Gone::Missing
            };
            Some(GoneFile {
                name: e.name.clone(),
                reason,
            })
        })
        .collect()
}

/// The manifest of the live trio as it is now.
fn live_trio(root: &DataRoot) -> Result<Vec<ManifestEntry>> {
    TRIO.into_iter()
        .map(|name| {
            let p = root.path().join(name);
            let found = if p.exists() {
                Some(hash_file(&p)?)
            } else {
                None
            };
            Ok(ManifestEntry {
                name: name.into(),
                present: found.is_some(),
                size: found.as_ref().map(|f| f.0),
                sha256: found.map(|f| f.1),
            })
        })
        .collect()
}

/// Live files that are not what an open takeover expects: neither as recorded, nor deleted by it.
fn takeover_changes(root: &DataRoot, t: &Takeover) -> Vec<String> {
    t.live
        .iter()
        .filter(|e| {
            let p = root.path().join(&e.name);
            if t.cleared.contains(&e.name) || !e.present {
                p.exists()
            } else {
                // Absent is fine once every copy is made: the deletion was not recorded yet.
                !(matches(&p, e) || (!p.exists() && copies_made(t)))
            }
        })
        .map(|e| e.name.clone())
        .collect()
}

/// Every present file of the live trio has its verified copy.
fn copies_made(t: &Takeover) -> bool {
    t.live
        .iter()
        .filter(|e| e.present)
        .all(|e| aside(t, &e.name).is_some())
}

/// The recorded copy of a live file, as `promoted-<k>/<name>`.
fn aside<'a>(t: &'a Takeover, name: &str) -> Option<&'a String> {
    t.set_aside
        .iter()
        .find(|p| p.split_once('/').is_some_and(|(_, n)| n == name))
}

/// `None` unless `j` is a blocked recovery.
pub fn blocked(root: &DataRoot, j: &Journal) -> Option<Blocked> {
    if !j.is_recovery() || j.is_old_format() || j.state != JournalState::Blocked {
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
    let open = j.takeover.as_ref().filter(|_| j.takeover_open());
    let files = match step {
        _ if open.is_some() => open.map(|t| takeover_changes(root, t)).unwrap_or_default(),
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
    let evidence = (j.reason.as_deref() == Some(EVIDENCE_MISSING)).then(|| lost_evidence(root, j));
    let start_over = match open {
        // The live files are then still the original ones.
        Some(t) => evidence.is_some() && t.from_step == RStep::R3 && t.cleared.is_empty(),
        None => matches!(step, RStep::R3 | RStep::R4),
    };
    Some(Blocked {
        reason: j.reason.clone().unwrap_or_default(),
        step,
        files,
        start_over: start_over && !deleted,
        evidence,
        rebuild: step == RStep::R10,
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
        let j = Journal::read(root)?.filter(|j| {
            if how == Leave::Rebuild {
                old_recovery(root, j).is_some() || blocked(root, j).is_some_and(|b| b.rebuild)
            } else {
                blocked(root, j).is_some()
            }
        });
        let Some(j) = j else {
            return Err(Error::Journal("no blocked recovery".into()));
        };
        let b = blocked(root, &j);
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
        match (how, b) {
            (Leave::Rebuild, _) => r.rebuild()?,
            (_, None) => unreachable!("only a blocked recovery gets here"),
            (Leave::TryAgain, Some(b)) => r.try_again(b)?,
            (Leave::WithoutLost, Some(b)) => match b.evidence.clone() {
                None => return Err(Error::Journal("no evidence is missing".into())),
                // The user has put the files back: nothing needs to be given up.
                Some(files) if files.is_empty() => r.try_again(b)?,
                Some(files) => r.exclude(files)?,
            },
            (Leave::StartOver, Some(b)) if b.start_over => {
                let id = uuid::Uuid::new_v4().to_string();
                r.j = Journal::new_recovery(owner, &id, now);
                env.hooks.at("D20:before")?;
                r.publish()?;
            }
            (Leave::StartOver, _) => {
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
            if !j.is_recovery() {
                return Err(Error::Journal("an activation journal is pending".into()));
            }
            if j.is_old_format() {
                return Err(Error::Journal(
                    "a recovery of an older build is continued only from the saved copies".into(),
                ));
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
        let folders = b.step == RStep::R8 && b.reason == FOLDERS_CHANGED;
        match b.step {
            _ if self.j.takeover_open() => {
                // The evidence is checked again by the takeover itself. A live file that changed:
                // what is there now is recorded anew and goes to a new folder.
                let live = live_trio(self.root)?;
                let t = self.j.takeover.as_mut().expect("an open takeover");
                if !takeover_changes(self.root, t).is_empty() {
                    t.live = live;
                    t.set_aside.clear();
                    t.cleared.clear();
                }
            }
            // Scratch files and a copy of a backup: `lost\` and `backups\` are not touched.
            _ if folders || matches!(b.step, RStep::R7a | RStep::R7b) => {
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

    /// *Rebuild from the saved copies*: the fence. One write turns the journal into this build's,
    /// drops what the other build made of the sources, and opens the takeover if a live file can
    /// already be gone.
    fn rebuild(&mut self) -> Result<()> {
        let from = step_of(&self.j);
        self.j.kind.take_over();
        self.j.state = JournalState::InProgress;
        self.j.reason = None;
        if from > RStep::R2 {
            self.open_takeover()?;
        }
        self.env.hooks.at("TO:before")?;
        self.publish()?;
        self.env.hooks.at("TO:fence")
    }

    /// Back to R4 with the live trio as it is now. The caller publishes.
    fn open_takeover(&mut self) -> Result<()> {
        self.j.takeover = Some(Takeover {
            from_step: step_of(&self.j),
            old_built: self.j.built.as_ref().map(|b| b.sha256.clone()),
            live: live_trio(self.root)?,
            set_aside: vec![],
            cleared: vec![],
            state: TakeoverState::Open,
        });
        self.j.transformed = None;
        self.j.built = None;
        self.j.step = Step::Recovery(RStep::R4);
        Ok(())
    }

    /// A file of `lost\` is missing or changed: one rule, whenever it is found.
    fn block_evidence(&mut self) -> Result<Outcome> {
        if !self.j.takeover_open() {
            self.open_takeover()?;
        }
        self.block(EVIDENCE_MISSING.into())
    }

    /// *Go on without the lost state*: one write, and it holds until this recovery is done.
    fn exclude(&mut self, files: Vec<GoneFile>) -> Result<()> {
        self.j.exclude_l = Some(ExcludeL {
            at: self.now,
            files,
        });
        self.j.classification = Some(Classification::Unreadable);
        self.j.state = JournalState::InProgress;
        self.j.reason = None;
        if self.j.choice.as_ref().map(|c| c.branch) == Some(Branch::MergeForward) {
            self.j.choice = None;
        }
        self.env.hooks.at("TO:exclude")?;
        self.publish()?;
        self.env.hooks.at("TO:excluded")
    }

    /// Points 2 to 4 of *Taking over an old recovery*. Every step looks at what is there, so a
    /// resumed run goes on where the last one stopped.
    fn take_over(&mut self) -> Result<Option<Outcome>> {
        let hooks = self.env.hooks;
        let f = self.folder();
        if self.j.exclude_l.is_none() && !lost_evidence(self.root, &self.j).is_empty() {
            return self.block_evidence().map(Some);
        }
        self.keep_choice(&f)?;
        // Set aside: first every copy, then the deletions.
        let t = self.j.takeover.clone().expect("an open takeover");
        if !takeover_changes(self.root, &t).is_empty() {
            return self.block(LIVE_CHANGED.into()).map(Some);
        }
        if !copies_made(&t) {
            let k = t
                .set_aside
                .first()
                .and_then(|p| p.strip_prefix("promoted-")?.split_once('/')?.0.parse().ok())
                .or_else(|| (1..).find(|k| !f.promoted(*k).exists()))
                .expect("a free number");
            let dir = f.promoted(k);
            std::fs::create_dir_all(&dir)?;
            for e in t.live.iter().filter(|e| e.present) {
                if aside(&t, &e.name).is_some() {
                    continue;
                }
                let part = dir.join(format!("{}.part", e.name));
                fsutil::remove_file_if_exists(&part)?;
                fsutil::copy_flush(&self.root.path().join(&e.name), &part)?;
                hooks.at(&format!("TO:{}:part", e.name))?;
                if !matches(&part, e) {
                    return self.block(LIVE_CHANGED.into()).map(Some);
                }
                fsutil::move_replace(&part, &dir.join(&e.name))?;
                hooks.at(&format!("TO:{}:copied", e.name))?;
                let t = self.j.takeover.as_mut().expect("an open takeover");
                t.set_aside.push(format!("promoted-{k}/{}", e.name));
                self.publish()?;
                hooks.at(&format!("TO:{}:aside", e.name))?;
            }
        }
        let t = self.j.takeover.clone().expect("an open takeover");
        for name in CLEAR_ORDER {
            let e = t.live.iter().find(|e| e.name == name).expect("trio");
            if !e.present || t.cleared.iter().any(|c| c == name) {
                continue;
            }
            let live = self.root.path().join(name);
            if live.exists() {
                // A live file is deleted only while its verified copy is there.
                let copy = f.dir.join(aside(&t, name).expect("copied above"));
                if !matches(&live, e) {
                    return self.block(LIVE_CHANGED.into()).map(Some);
                }
                if !matches(&copy, e) {
                    return Err(Error::Journal(format!(
                        "{name}: the copy set aside is gone"
                    )));
                }
                std::fs::remove_file(&live)?;
                hooks.at(&format!("TO:{name}:deleted"))?;
            }
            let t = self.j.takeover.as_mut().expect("an open takeover");
            t.cleared.push(name.to_string());
            self.publish()?;
            hooks.at(&format!("TO:{name}:cleared"))?;
        }
        // Rebuild from here on by R5 to R10.
        fsutil::remove_dir_all_if_exists(&f.work())?;
        for db in [f.stage_db(), f.new_db()] {
            remove_db_files(&db)?;
        }
        hooks.at("TO:scratch")?;
        self.j.takeover.as_mut().expect("an open takeover").state = TakeoverState::Closed;
        self.j.step = Step::Recovery(RStep::R4);
        self.publish()?;
        hooks.at("TO:closed")?;
        Ok(None)
    }

    /// A recorded choice with a backup stands only while `k.db`, or the backup itself, is the
    /// file it was made with. Otherwise R6 asks again.
    fn keep_choice(&mut self, f: &Folder) -> Result<()> {
        let Some(c) = self.j.choice.clone() else {
            return Ok(());
        };
        if c.branch == Branch::Empty {
            return Ok(());
        }
        let is_k = |p: &Path| {
            c.backup_sha256.is_some() && hash_file(p).ok().map(|h| h.1) == c.backup_sha256
        };
        if is_k(&f.k_db()) {
            return Ok(());
        }
        let backup = c.backup.as_ref().map(|b| self.root.backups_dir().join(b));
        remove_db_files(&f.k_db())?;
        if let Some(b) = backup.filter(|b| is_k(b)) {
            let part = f.dir.join("k.db.part");
            fsutil::copy_flush(&b, &part)?;
            fsutil::move_replace(&part, &f.k_db())?;
            return Ok(());
        }
        self.j.choice = None;
        self.publish()?;
        self.env.hooks.at("TO:choice")
    }

    fn steps(&mut self, writer: &WriterLock) -> Result<Outcome> {
        let hooks = self.env.hooks;
        if self.j.takeover_open()
            && let Some(b) = self.take_over()?
        {
            return Ok(b);
        }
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
            if let Some(b) = self.r5_classify()? {
                return Ok(b);
            }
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
        let mut bad: Vec<(u8, usize)> = preload_checks(store.conn(), "main", &self.folders())?
            .into_iter()
            .filter(|(_, c)| *c > 0)
            .collect();
        if store.found_schema() != BUILD_SCHEMA {
            bad.push((9, 1));
        }
        if !bad.is_empty() {
            drop(store);
            return self.block(format!("the finished database failed its checks: {bad:?}"));
        }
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
        self.j.manifest = Some(live_trio(self.root)?);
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
        // Every manifest file must be staged and verified before any live file is deleted.
        if !lost_evidence(self.root, &self.j).is_empty() {
            return self.block_evidence().map(Some);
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

    fn r5_classify(&mut self) -> Result<Option<Outcome>> {
        let f = self.folder();
        let work = f.work();
        fsutil::remove_dir_all_if_exists(&work)?;
        if self.j.exclude_l.is_some() {
            // Nothing in `lost\` is copied, opened or checked, also if the files came back.
            self.j.classification = Some(Classification::Unreadable);
            self.record(RStep::R5)?;
            return Ok(None);
        }
        if !lost_evidence(self.root, &self.j).is_empty() {
            return self.block_evidence().map(Some);
        }
        std::fs::create_dir_all(&work)?;
        let manifest = self.manifest();
        for e in manifest.iter().filter(|e| e.present) {
            let copy = work.join(&e.name);
            let copied = fsutil::copy_flush(&f.lost().join(&e.name), &copy);
            if !matches(&copy, e) {
                if !lost_evidence(self.root, &self.j).is_empty() {
                    return self.block_evidence().map(Some);
                }
                copied?;
                return Err(Error::Journal(format!(
                    "{}: the copy does not verify",
                    e.name
                )));
            }
        }
        let db_present = manifest.iter().any(|e| e.name == "state.db" && e.present);
        let c = if db_present {
            classify(&work.join("state.db"))
        } else {
            Classification::Unreadable
        };
        self.j.classification = Some(c);
        self.record(RStep::R5)?;
        Ok(None)
    }

    // --- R6 ---------------------------------------------------------------------------

    fn r6_choose(&mut self) -> Result<Option<Outcome>> {
        let class = self.j.classification.unwrap_or(Classification::Unreadable);
        // The choice of a recovery that was taken over stands; only the folder list is new.
        if let Some(c) = &self.j.choice
            && (c.branch != Branch::MergeForward || class.is_readable())
        {
            self.j.profiles = Some(profile_list(self.root)?);
            self.record(RStep::R6)?;
            return Ok(None);
        }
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
        self.j.profiles = Some(profile_list(self.root)?);
        self.record(RStep::R6)?;
        Ok(None)
    }

    // --- R7a --------------------------------------------------------------------------

    /// What check 7 compares with.
    fn folders(&self) -> Folders {
        Folders {
            list: self.j.profiles.clone().unwrap_or_default(),
            given: self
                .j
                .transformed
                .as_ref()
                .map(|t| t.given_ids.clone())
                .unwrap_or_default(),
        }
    }

    /// Whether the login folders are still what R6 recorded.
    fn folders_changed(&self) -> Result<bool> {
        Ok(self.j.profiles.as_ref() != Some(&profile_list(self.root)?))
    }

    fn r7a_transform(&mut self) -> Result<Option<Outcome>> {
        if self.folders_changed()? {
            return self.block(FOLDERS_CHANGED.into()).map(Some);
        }
        let f = self.folder();
        let stage = f.stage_db();
        remove_db_files(&stage)?;
        let choice = self.j.choice.clone().expect("R6 recorded");
        let class = self.j.classification.unwrap_or(Classification::Unreadable);
        if let (Some(sha), true) = (&choice.backup_sha256, choice.branch != Branch::Empty)
            && hash_file(&f.k_db()).ok().map(|h| h.1).as_ref() != Some(sha)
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
        let mut folders = self.folders();
        let transformed = (|| -> Result<Vec<(u8, usize)>> {
            let tx = conn.unchecked_transaction()?;
            for (schema_name, tag) in &sources {
                copy_source(&tx, schema_name, tag)?;
            }
            self.env.hooks.at("R7a:inside")?;
            match split_ids(&tx, &self.id(), &folders.list, choice.branch)? {
                Ok(given) => folders.given = given,
                Err(why) => return Err(Error::GateClosed(why)),
            }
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
            let failures: Vec<(u8, usize)> = preload_checks(&tx, "main", &folders)?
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
            Err(Error::GateClosed(why)) => {
                drop(conn);
                return self.block(why).map(Some);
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
            given_ids: folders.given,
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
        for (n, c) in preload_checks(&conn, "main", &self.folders())? {
            if c > 0 {
                problems.push(format!("post-load check {n}: {c} rows"));
            }
        }
        let uv: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if uv != BUILD_SCHEMA.user_version() {
            problems.push(format!("post-load check 9: user_version {uv}"));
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
            if self.folders_changed()? {
                return self.block(FOLDERS_CHANGED.into()).map(Some);
            }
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

pub(crate) fn is_corruption(e: &rusqlite::Error) -> bool {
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
