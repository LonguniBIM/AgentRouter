//! `activation.json`, the journal of an activation or a recovery (SPEC §6.7).
//!
//! Exactly one process owns a journal: the holder of `activation.lock`. Every write is a temp
//! file, flush and rename, made under the **exclusive** admission lock, so every admission that
//! starts after a publication sees it (§6.2).
//!
//! **Format 2** (SPEC 5.12 §6.7): from v0.2.1 every journal has the kind `activation_2` or
//! `recovery_2`. v0.1.0 and v0.2.0 know only the two old words and treat any other journal as
//! unreadable, so they stop before they read, create, resume or delete anything. An old-format
//! journal can be read here, but never written: it is taken over first ([`Kind::take_over`]).

use crate::lock::AdmissionLock;
use crate::paths::DataRoot;
use crate::{Error, Result, fsutil};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalState {
    InProgress,
    Blocked,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalKind {
    Activation,
    Recovery,
}

/// The `kind` field: what the journal is for, and whether a build before v0.2.1 wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "KindWord", into = "KindWord")]
pub struct Kind {
    pub what: JournalKind,
    pub old_format: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum KindWord {
    Activation,
    Recovery,
    #[serde(rename = "activation_2")]
    Activation2,
    #[serde(rename = "recovery_2")]
    Recovery2,
}

impl From<KindWord> for Kind {
    fn from(w: KindWord) -> Kind {
        let (what, old_format) = match w {
            KindWord::Activation => (JournalKind::Activation, true),
            KindWord::Recovery => (JournalKind::Recovery, true),
            KindWord::Activation2 => (JournalKind::Activation, false),
            KindWord::Recovery2 => (JournalKind::Recovery, false),
        };
        Kind { what, old_format }
    }
}

impl From<Kind> for KindWord {
    fn from(k: Kind) -> KindWord {
        match (k.what, k.old_format) {
            (JournalKind::Activation, true) => KindWord::Activation,
            (JournalKind::Recovery, true) => KindWord::Recovery,
            (JournalKind::Activation, false) => KindWord::Activation2,
            (JournalKind::Recovery, false) => KindWord::Recovery2,
        }
    }
}

impl Kind {
    fn new(what: JournalKind) -> Kind {
        Kind {
            what,
            old_format: false,
        }
    }

    /// From now on the journal is this build's: its next write is in format 2.
    pub fn take_over(&mut self) {
        self.old_format = false;
    }
}

/// Recovery steps, in order (§6.7 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RStep {
    R1,
    R2,
    R3,
    R4,
    R5,
    R6,
    R7a,
    R7b,
    R8,
    R9,
    R10,
}

/// `step`: a number 1–8 for an activation, `"R1"`…`"R10"` for a recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Step {
    Activation(u8),
    Recovery(RStep),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestEntry {
    pub name: String,
    pub present: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    ReadableComplete,
    ReadablePartial,
    Unreadable,
}

impl Classification {
    pub fn is_readable(&self) -> bool {
        !matches!(self, Classification::Unreadable)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Branch {
    /// (a) restore backup K and merge L forward.
    #[serde(rename = "a")]
    MergeForward,
    /// (b) restore K only.
    #[serde(rename = "b")]
    BackupOnly,
    /// (c) start empty.
    #[serde(rename = "c")]
    Empty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub branch: Branch,
    /// File name of K under `backups\`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transformed {
    pub logical_digest: String,
    pub history_complete: bool,
    /// The ids that R7a gave (§6.7 *Ids and login folders*), for check 7.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Built {
    pub sha256: String,
    pub logical_digest: String,
}

/// One use of Try again (D20): when, and which step had blocked for which reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retry {
    pub at: i64,
    pub step: RStep,
    pub reason: String,
}

/// One entry directly under `profiles\codex\` or `profiles\agy\`, as R6 records it (§6.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRecord {
    /// `codex` or `agy`.
    pub dir: String,
    pub name: String,
    /// `folder`, `link` or `file`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The id and `<h>` of a valid `.aq-owner`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverState {
    Open,
    Closed,
}

/// §6.7 *Taking over an old recovery*: the database that is live is set aside and the state is
/// built again from the saved copies. R5 does not start while it is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Takeover {
    pub from_step: RStep,
    /// `built.sha256` of the journal that was taken over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_built: Option<String>,
    /// The live trio when the takeover began, or when it was last recorded anew.
    pub live: Vec<ManifestEntry>,
    /// Verified copies, as `promoted-<k>/<name>`.
    #[serde(default)]
    pub set_aside: Vec<String>,
    /// Live files deleted after every copy was verified.
    #[serde(default)]
    pub cleared: Vec<String>,
    pub state: TakeoverState,
}

/// What is wrong with a file of `lost\`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gone {
    Missing,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoneFile {
    pub name: String,
    pub reason: Gone,
}

/// The user went on without the lost state: until this recovery is done, no step checks, copies
/// or opens anything in `lost\`, also if the file comes back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludeL {
    pub at: i64,
    pub files: Vec<GoneFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    pub state: JournalState,
    pub kind: Kind,
    /// `producerEpoch` of the owner that wrote it.
    pub owner: i64,
    pub step: Step,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    // Activation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    // Recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// Fixed at R1; the only time R7a uses, so the transform is deterministic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<Vec<ManifestEntry>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staged: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cleared: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<Classification>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transformed: Option<Transformed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built: Option<Built>,
    /// D20: every block the user left with Try again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retries: Vec<Retry>,
    /// The folder list of R6: R7a decides about ids only from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<ProfileRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takeover: Option<Takeover>,
    #[serde(rename = "excludeL", default, skip_serializing_if = "Option::is_none")]
    pub exclude_l: Option<ExcludeL>,
}

impl Journal {
    pub fn new_activation(owner: i64, from: &str, to: &str) -> Journal {
        Journal {
            state: JournalState::InProgress,
            kind: Kind::new(JournalKind::Activation),
            owner,
            step: Step::Activation(1),
            reason: None,
            from: Some(from.to_string()),
            to: Some(to.to_string()),
            recovery_id: None,
            started_at: None,
            manifest: None,
            staged: vec![],
            cleared: vec![],
            classification: None,
            choice: None,
            transformed: None,
            built: None,
            retries: vec![],
            profiles: None,
            takeover: None,
            exclude_l: None,
        }
    }

    pub fn new_recovery(owner: i64, recovery_id: &str, started_at: i64) -> Journal {
        Journal {
            state: JournalState::InProgress,
            kind: Kind::new(JournalKind::Recovery),
            owner,
            step: Step::Recovery(RStep::R1),
            reason: None,
            from: None,
            to: None,
            recovery_id: Some(recovery_id.to_string()),
            started_at: Some(started_at),
            manifest: None,
            staged: vec![],
            cleared: vec![],
            classification: None,
            choice: None,
            transformed: None,
            built: None,
            retries: vec![],
            profiles: None,
            takeover: None,
            exclude_l: None,
        }
    }

    pub fn is_recovery(&self) -> bool {
        self.kind.what == JournalKind::Recovery
    }

    pub fn is_activation(&self) -> bool {
        self.kind.what == JournalKind::Activation
    }

    /// Written by a build before v0.2.1.
    pub fn is_old_format(&self) -> bool {
        self.kind.old_format
    }

    /// A takeover that has not yet set the live files aside.
    pub fn takeover_open(&self) -> bool {
        self.takeover
            .as_ref()
            .is_some_and(|t| t.state == TakeoverState::Open)
    }

    pub fn is_done(&self) -> bool {
        self.state == JournalState::Done
    }

    pub fn recovery_step(&self) -> Option<RStep> {
        match self.step {
            Step::Recovery(s) => Some(s),
            Step::Activation(_) => None,
        }
    }

    pub fn activation_step(&self) -> Option<u8> {
        match self.step {
            Step::Activation(s) => Some(s),
            Step::Recovery(_) => None,
        }
    }

    /// Read `activation.json`. Absent → `None`. A journal that cannot be read or parsed is an
    /// error, and every admission treats an error as "not done" (fail closed).
    pub fn read(root: &DataRoot) -> Result<Option<Journal>> {
        match std::fs::read(root.activation_json()) {
            Ok(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| Error::Journal(format!("unreadable activation.json: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Publish: under the exclusive admission lock (wait at most `wait`), temp file + flush +
    /// rename. `AdmissionTimeout` when the lock is not obtained; nothing is written then.
    pub fn publish(&self, root: &DataRoot, wait: Duration) -> Result<()> {
        let lock = AdmissionLock::exclusive(root, wait)?;
        self.write_locked(root, &lock)
    }

    /// Write while already holding the exclusive admission lock.
    pub fn write_locked(&self, root: &DataRoot, lock: &AdmissionLock) -> Result<()> {
        if !lock.is_exclusive() {
            return Err(Error::Journal(
                "journal written without the exclusive lock".into(),
            ));
        }
        if self.kind.old_format {
            return Err(Error::Journal(
                "a journal of an older build is taken over before it is written".into(),
            ));
        }
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        fsutil::atomic_write(&root.activation_json(), &bytes)?;
        Ok(())
    }
}
