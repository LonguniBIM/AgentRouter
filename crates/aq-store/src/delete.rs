//! Deleting an account (SPEC 5.12 §5.10, D68–D74): the steps under the admission lock, the purge
//! of a staged login folder, and the reconciliation at the next start.
//!
//! The row, the stage number `<n>` and the marks decide together, never a folder name alone:
//! - `<id>.deleting-<n>\`: staged; nothing in it was deleted. A live account gets it back.
//! - `<id>.purging-<n>\`: holds `.aq-purge` and the folder `login`, which may be incomplete and is
//!   never put back.
//!
//! Only the writer calls this, and only for a confirmation the user gave in the window. The one
//! part a headless read may run is [`Store::put_back_interrupted`].

use crate::fsutil::{move_new, remove_file_if_exists};
use crate::guard::Deleted;
use crate::hooks::Hooks;
use crate::journal::Journal;
use crate::lock::{ADMISSION_WAIT, AdmissionLock};
use crate::marks::{self, Owner, Purge, is_absent, is_real_dir};
use crate::paths::{PathError, is_reparse_point};
use crate::store::{AccountRow, os_random};
use crate::{BUILD_SCHEMA, Error, Result, Store};
use std::path::{Path, PathBuf};

const LOGIN: &str = "login";

/// What the dialog showed when the user confirmed. It is compared with the live row, and the
/// folder is looked at again, before anything changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub account: AccountRow,
    /// Whether the login folder will be deleted.
    pub delete_folder: bool,
}

/// The login folder of an account, as the dialog and the card describe it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LoginFolder {
    /// A registered folder or a default login: the app never changes it.
    #[default]
    NotManaged,
    /// Its owner mark names this account.
    Proven,
    /// `<id>` is missing and exactly one `<id>.deleting-<n>` is proven: an earlier attempt.
    Staged(String),
    /// It exists without the proof: a deletion of the account keeps it.
    Unproven,
    /// `<id>`, or a folder above it, is a link.
    Link,
    /// Only a `<id>.purging-…` is left. Nothing reads it.
    PartlyDeleted,
    Missing,
}

impl LoginFolder {
    pub fn deletable(&self) -> bool {
        matches!(self, LoginFolder::Proven | LoginFolder::Staged(_))
    }
}

/// Why nothing was deleted (D72). The account is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The card is not what the dialog showed, or is gone.
    Changed,
    OpenAction,
    Journal,
    NotActivated,
    LockTimeout,
    Link,
    /// Windows refused the rename.
    InUse,
    Failed(String),
}

impl Refusal {
    pub fn text(&self) -> String {
        match self {
            Refusal::Changed => {
                "The account has changed since you were asked. Look at it again.".into()
            }
            Refusal::OpenAction => {
                "A wake or reset request of this account is open or its outcome is unknown. \
                 Settle it first."
                    .into()
            }
            Refusal::Journal => "An update or a recovery is not finished.".into(),
            Refusal::NotActivated => "The update to this version is not activated.".into(),
            Refusal::LockTimeout => {
                "Another program is starting a session or an update right now. Try again.".into()
            }
            Refusal::Link => "Its login folder is a link. AI Quota does not follow it.".into(),
            Refusal::InUse => {
                "A program is using its login folder. Close the codex and agy sessions of this \
                 account, and other programs that have the folder open, then try again."
                    .into()
            }
            Refusal::Failed(e) => format!("An error: {e}."),
        }
    }
}

/// How steps (2) to (5) ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deletion {
    /// The row is a deleted one; the purge may follow.
    Done,
    Refused(Refusal),
    /// The account is still there, but its login folder could not be renamed back.
    NotPutBack(String),
    /// Nothing says whether the account was deleted. No more folder changes, reads, targets or
    /// wakes until the next start.
    Unknown(String),
}

/// A deletion that is committed but whose folder is still there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupPending {
    /// What is in the way.
    pub path: PathBuf,
    pub why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Deleting,
    Purging,
}

/// `<id>.deleting-<n>` or `<id>.purging-<n>`: the id, the phase and the number.
fn parse_stage(name: &str) -> Option<(&str, Phase, &str)> {
    let (id, rest) = name.split_once('.')?;
    let (phase, n) = match rest.split_once('-')? {
        ("deleting", n) => (Phase::Deleting, n),
        ("purging", n) => (Phase::Purging, n),
        _ => return None,
    };
    marks::is_hex(n, 16).then_some((id, phase, n))
}

pub(crate) fn is_stage_name(name: &str) -> bool {
    parse_stage(name).is_some()
}

/// The next thing a purge has to do, (a) to (e) of §5.10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Mark,
    Move,
    Login,
    Unmark,
    Remove,
}

/// The two places of one stage number.
struct Places {
    owner: Owner,
    n: String,
    staged: PathBuf,
    purging: PathBuf,
}

fn is_regular_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()) && !is_reparse_point(p)
}

fn tmp_of(purging: &Path) -> PathBuf {
    purging.join(format!("{}.tmp", marks::PURGE))
}

impl Store {
    fn account_dir(&self, provider: &str, id: &str) -> Result<PathBuf> {
        Ok(self.root().managed_account_dir(provider, id)?)
    }

    fn stage_dir(&self, provider: &str, id: &str, phase: &str, n: &str) -> Result<PathBuf> {
        Ok(self
            .account_dir(provider, id)?
            .with_file_name(format!("{id}.{phase}-{n}")))
    }

    /// The stages on disk that carry the name of `a`.
    fn stages(&self, a: &AccountRow) -> Vec<(Phase, String, PathBuf)> {
        let dir = crate::paths::provider_dir(&a.provider);
        marks::profile_entries(self.root())
            .unwrap_or_default()
            .into_iter()
            .filter(|e| Some(e.provider_dir) == dir)
            .filter_map(|e| {
                let (id, phase, n) = parse_stage(&e.name)?;
                (id == a.id).then(|| (phase, n.to_string(), e.path.clone()))
            })
            .collect()
    }

    /// The login folder of a live account.
    pub fn login_folder(&self, a: &AccountRow) -> LoginFolder {
        if a.kind != "managed" {
            return LoginFolder::NotManaged;
        }
        let dir = match self.root().managed_account_dir(&a.provider, &a.id) {
            Ok(d) => d,
            Err(PathError::ReparsePoint(_)) => return LoginFolder::Link,
            Err(_) => return LoginFolder::Unproven,
        };
        let owner = Store::owner_of(a);
        if !is_absent(&dir) {
            return if marks::proven(self.root(), &dir, &owner) {
                LoginFolder::Proven
            } else {
                LoginFolder::Unproven
            };
        }
        let stages = self.stages(a);
        let mut proven = stages.iter().filter(|(phase, _, p)| {
            *phase == Phase::Deleting && marks::proven(self.root(), p, &owner)
        });
        match (proven.next(), proven.next()) {
            (Some((_, n, _)), None) => LoginFolder::Staged(n.clone()),
            (None, _) if !stages.is_empty() && stages.iter().all(|s| s.0 == Phase::Purging) => {
                LoginFolder::PartlyDeleted
            }
            _ => LoginFolder::Missing,
        }
    }

    /// Steps (2) to (4): under the exclusive admission lock, the checks, the rename of the login
    /// folder and the transaction. The caller has stopped the reads of the account, and does (5)
    /// and [`Store::purge_deleted`] after [`Deletion::Done`].
    pub fn delete_account(&self, c: &Confirmation, now: i64, hooks: &dyn Hooks) -> Deletion {
        match self.delete_checked(c, now, hooks) {
            Ok(d) => d,
            Err(r) => Deletion::Refused(r),
        }
    }

    fn delete_checked(
        &self,
        c: &Confirmation,
        now: i64,
        hooks: &dyn Hooks,
    ) -> std::result::Result<Deletion, Refusal> {
        let failed = |e: Error| Refusal::Failed(e.to_string());
        if self.found_schema() < BUILD_SCHEMA {
            return Err(Refusal::NotActivated);
        }
        self.require_writer().map_err(failed)?;
        let _lock = match AdmissionLock::exclusive(self.root(), ADMISSION_WAIT) {
            Ok(l) => l,
            Err(Error::AdmissionTimeout) => return Err(Refusal::LockTimeout),
            Err(e) => return Err(failed(e)),
        };
        match Journal::read(self.root()) {
            Ok(None) => {}
            Ok(Some(j)) if j.is_done() => {}
            _ => return Err(Refusal::Journal),
        }
        let a = match self.account(&c.account.id) {
            Ok(a) => a,
            Err(Error::UnknownId(_)) => return Err(Refusal::Changed),
            Err(e) => return Err(failed(e)),
        };
        if !a.same_login(&c.account) {
            return Err(Refusal::Changed);
        }
        if self.has_open_action(&a.id).map_err(failed)? {
            return Err(Refusal::OpenAction);
        }
        let folder = self.login_folder(&a);
        if folder == LoginFolder::Link {
            return Err(Refusal::Link);
        }
        if folder.deletable() != c.delete_folder {
            return Err(Refusal::Changed);
        }
        let n = match folder {
            LoginFolder::Staged(n) => Some(n),
            LoginFolder::Proven => match self.stage(&a, hooks) {
                Ok(n) => Some(n),
                Err((r, None)) => return Err(r),
                // The rename was reported as failed, but the folder is not where it was.
                Err((r, Some(n))) => return Ok(self.undo(&a, &n, r, hooks)),
            },
            _ => None,
        };
        let Err(e) = self.mark_deleted_with(&a, n.as_deref(), now, hooks) else {
            return Ok(Deletion::Done);
        };
        // The error does not say whether the transaction was committed: the row does.
        let row = hooks
            .at("delete:reread")
            .and_then(|()| self.any_account(&a.id));
        match row {
            Ok(Some(r)) if r.same_login(&a) => Ok(match &n {
                Some(n) => self.undo(&a, n, failed(e), hooks),
                None => Deletion::Refused(failed(e)),
            }),
            Ok(Some(r)) if Deleted::parse(&r.stable_identity).is_some_and(|d| d.n == n) => {
                Ok(Deletion::Done)
            }
            _ => Ok(Deletion::Unknown(e.to_string())),
        }
    }

    /// Step (3): `<id>` → `<id>.deleting-<n>`. On an error, `Some(n)` if the folder is not at
    /// its old place any more.
    fn stage(
        &self,
        a: &AccountRow,
        hooks: &dyn Hooks,
    ) -> std::result::Result<String, (Refusal, Option<String>)> {
        let failed = |e: Error| (Refusal::Failed(e.to_string()), None);
        let from = self.account_dir(&a.provider, &a.id).map_err(failed)?;
        let (n, to) = loop {
            let n = format!("{:016x}", os_random());
            let to = self
                .stage_dir(&a.provider, &a.id, "deleting", &n)
                .map_err(failed)?;
            let other = self
                .stage_dir(&a.provider, &a.id, "purging", &n)
                .map_err(failed)?;
            if is_absent(&to) && is_absent(&other) {
                break (n, to);
            }
        };
        hooks.at("delete:rename").map_err(failed)?;
        let moved = move_new(&from, &to).map_err(|e| match e.raw_os_error() {
            // ACCESS_DENIED, SHARING_VIOLATION, LOCK_VIOLATION: something is open inside.
            Some(5 | 32 | 33) => Refusal::InUse,
            _ => Refusal::Failed(e.to_string()),
        });
        let moved = moved.and_then(|()| {
            hooks
                .at("delete:renamed")
                .map_err(|e| Refusal::Failed(e.to_string()))
        });
        match moved {
            Ok(()) => Ok(n),
            Err(r) => Err((r, is_absent(&from).then_some(n))),
        }
    }

    /// The account stays: its folder goes back.
    fn undo(&self, a: &AccountRow, n: &str, why: Refusal, hooks: &dyn Hooks) -> Deletion {
        match self.put_back(a, n, hooks) {
            Ok(()) => Deletion::Refused(why),
            Err(e) => Deletion::NotPutBack(e.to_string()),
        }
    }

    fn put_back(&self, a: &AccountRow, n: &str, hooks: &dyn Hooks) -> Result<()> {
        let from = self.stage_dir(&a.provider, &a.id, "deleting", n)?;
        let to = self.account_dir(&a.provider, &a.id)?;
        if !marks::proven(self.root(), &from, &Store::owner_of(a)) {
            return Err(Error::Invalid("the staged folder is not proven".into()));
        }
        hooks.at("delete:back")?;
        move_new(&from, &to)?;
        Ok(())
    }

    /// The first row of the reconciliation table: a live managed account whose folder is only
    /// staged gets it back. Run by the window and by `aq read --refresh` before any read. Returns
    /// the ids put back; one that could not be is tried again at the next start.
    pub fn put_back_interrupted(&self, hooks: &dyn Hooks) -> Result<Vec<String>> {
        self.require_writer()?;
        let mut done = Vec::new();
        for a in self.accounts()? {
            if let LoginFolder::Staged(n) = self.login_folder(&a)
                && self.put_back(&a, &n, hooks).is_ok()
            {
                done.push(a.id);
            }
        }
        Ok(done)
    }

    /// The reconciliation at the start of the window (§5.10), before any read, routing decision
    /// or wake: put back what a live account lost, and finish the purge of every deleted one.
    /// Everything else stays and is listed ([`Store::kept_folders`]).
    pub fn reconcile(&self, hooks: &dyn Hooks) -> Result<Vec<CleanupPending>> {
        self.put_back_interrupted(hooks)?;
        let mut pending = Vec::new();
        for a in self.deleted_accounts()? {
            pending.extend(self.purge_deleted(&a.id, hooks));
        }
        Ok(pending)
    }

    /// Step (6) for the deleted row `id`. Every step first reads the row and both places again
    /// (*When a purge may act*); in any other state than the listed ones nothing changes. Returns
    /// what is in the way, or nothing once both folders are gone.
    pub fn purge_deleted(&self, id: &str, hooks: &dyn Hooks) -> Option<CleanupPending> {
        // Five steps; a sixth look finds nothing left.
        for _ in 0..6 {
            let p = match self.places(id) {
                Ok(Some(p)) => p,
                Ok(None) => return None,
                Err(e) => {
                    return Some(CleanupPending {
                        path: self.root().profiles_dir(),
                        why: e.to_string(),
                    });
                }
            };
            let step = match self.next_step(&p) {
                Ok(Some(s)) => s,
                Ok(None) => return None,
                Err(stop) => return Some(stop),
            };
            if let Err(e) = self.purge_step(&p, step, hooks) {
                return Some(CleanupPending {
                    path: match step {
                        Step::Move => p.staged,
                        _ => p.purging,
                    },
                    why: e.to_string(),
                });
            }
        }
        None
    }

    /// The places of a deleted managed row that carries a stage number; `None` for any other row.
    fn places(&self, id: &str) -> Result<Option<Places>> {
        let Some(a) = self.any_account(id)? else {
            return Ok(None);
        };
        let Some(Deleted { id, h, n: Some(n) }) = Deleted::parse(&a.stable_identity) else {
            return Ok(None);
        };
        if a.kind != "managed" {
            return Ok(None);
        }
        Ok(Some(Places {
            staged: self.stage_dir(&a.provider, &id, "deleting", &n)?,
            purging: self.stage_dir(&a.provider, &id, "purging", &n)?,
            owner: Owner {
                provider: a.provider,
                id,
                h,
            },
            n,
        }))
    }

    fn next_step(&self, p: &Places) -> std::result::Result<Option<Step>, CleanupPending> {
        let stop = |path: &Path, why: &str| CleanupPending {
            path: path.to_path_buf(),
            why: why.into(),
        };
        let staged = if is_absent(&p.staged) {
            false
        } else if marks::proven(self.root(), &p.staged, &p.owner) {
            true
        } else {
            return Err(stop(&p.staged, "nothing proves whose login it holds"));
        };
        if is_absent(&p.purging) {
            return Ok(staged.then_some(Step::Mark));
        }
        if !is_real_dir(&p.purging) || self.root().check_under_root(&p.purging).is_err() {
            return Err(stop(&p.purging, "it is not a folder"));
        }
        let names: Vec<String> = std::fs::read_dir(&p.purging)
            .and_then(|d| {
                d.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
                    .collect()
            })
            .map_err(|e| stop(&p.purging, &e.to_string()))?;
        let has = |n: &str| names.iter().any(|x| x == n);
        let tmp = tmp_of(&p.purging);
        if names.is_empty() || (names.len() == 1 && is_regular_file(&tmp)) {
            return Ok(Some(if staged { Step::Mark } else { Step::Remove }));
        }
        let mine = Purge {
            owner: p.owner.clone(),
            n: p.n.clone(),
        };
        if marks::purge(&p.purging).as_ref() != Some(&mine) {
            return Err(stop(&p.purging, "it has no valid mark of this deletion"));
        }
        let login = p.purging.join(LOGIN);
        match (has(LOGIN), names.len()) {
            (false, 1) => Ok(Some(if staged { Step::Move } else { Step::Unmark })),
            (true, 2) if !is_real_dir(&login) => Err(stop(&login, "it is not a folder")),
            (true, 2) if staged => Err(stop(&p.staged, "the login folder exists twice")),
            (true, 2) => Ok(Some(Step::Login)),
            _ => Err(stop(&p.purging, "it holds something else")),
        }
    }

    fn purge_step(&self, p: &Places, step: Step, hooks: &dyn Hooks) -> Result<()> {
        let (before, after) = match step {
            Step::Mark => ("purge:a", "purge:a-done"),
            Step::Move => ("purge:b", "purge:b-done"),
            Step::Login => ("purge:c", "purge:c-done"),
            Step::Unmark => ("purge:d", "purge:d-done"),
            Step::Remove => ("purge:e", "purge:e-done"),
        };
        hooks.at(before)?;
        match step {
            Step::Mark => {
                if is_absent(&p.purging) {
                    crate::acl::create_private_dir_new(&self.root().profiles_dir(), &p.purging)?;
                    hooks.at("purge:folder")?;
                }
                marks::write_purge(
                    &p.purging,
                    &Purge {
                        owner: p.owner.clone(),
                        n: p.n.clone(),
                    },
                )?;
            }
            Step::Move => move_new(&p.staged, &p.purging.join(LOGIN))?,
            // Links inside are removed, not followed.
            Step::Login => std::fs::remove_dir_all(p.purging.join(LOGIN))?,
            Step::Unmark => remove_file_if_exists(&p.purging.join(marks::PURGE))?,
            Step::Remove => {
                remove_file_if_exists(&tmp_of(&p.purging))?;
                // Fails if anything is in it.
                std::fs::remove_dir(&p.purging)?;
            }
        }
        hooks.at(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_names() {
        let n = "0123456789abcdef";
        assert_eq!(
            parse_stage(&format!("codex-acc1.deleting-{n}")),
            Some(("codex-acc1", Phase::Deleting, n))
        );
        assert_eq!(
            parse_stage(&format!("codex-acc1.purging-{n}")).unwrap().1,
            Phase::Purging
        );
        for bad in [
            "codex-acc1",
            "codex-acc1.deleting-",
            "codex-acc1.deleting-0123456789abcde",
            "codex-acc1.deleting-0123456789ABCDEF",
            "codex-acc1.other-0123456789abcdef",
        ] {
            assert!(!is_stage_name(bad), "{bad}");
        }
    }
}
