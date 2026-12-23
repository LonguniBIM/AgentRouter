//! `activation.json`, the journal of an activation or a recovery (SPEC §6.7).
//!
//! Exactly one process owns a journal: the holder of `activation.lock`. Every write is a temp
//! file, flush and rename, made under the **exclusive** admission lock, so every admission that
//! starts after a publication sees it (§6.2).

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalKind {
    Activation,
    Recovery,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    pub state: JournalState,
    pub kind: JournalKind,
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
}

impl Journal {
    pub fn new_activation(owner: i64, from: &str, to: &str) -> Journal {
        Journal {
            state: JournalState::InProgress,
            kind: JournalKind::Activation,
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
        }
    }

    pub fn new_recovery(owner: i64, recovery_id: &str, started_at: i64) -> Journal {
        Journal {
            state: JournalState::InProgress,
            kind: JournalKind::Recovery,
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
        }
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
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        fsutil::atomic_write(&root.activation_json(), &bytes)?;
        Ok(())
    }
}
