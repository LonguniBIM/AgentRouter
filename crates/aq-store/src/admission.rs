//! Admissions and the fail-closed gates (SPEC §6.2, §6.7).
//!
//! Every side effect runs inside one admission: holding the **shared** admission lock it
//! (1) reads `activation.json` and stops if it is present and not `done`; (2) does its database
//! check; (3) spawns the child or sends the request; (4) releases the lock. It waits at most
//! 2 s for the lock and fails closed on timeout. Any error reading the journal also fails
//! closed.

use crate::journal::Journal;
use crate::lock::{ADMISSION_WAIT, AdmissionLock};
use crate::paths::DataRoot;
use crate::store::Store;
use crate::{Error, Result};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    LockTimeout,
    JournalNotDone,
    JournalUnreadable(String),
    RecoveryPending,
    AutomationSuspended,
    ResetWithheld,
}

/// What the admission is for: automation (shim target, wake) or reset (§6.7 gates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateKind {
    Automation,
    Reset,
}

/// A held admission. The shared lock is released when it is dropped, after the spawn or send.
#[derive(Debug)]
pub struct Admission {
    _lock: AdmissionLock,
}

impl Admission {
    /// Steps (1) of §6.2: take the shared lock and check the journal.
    pub fn enter(root: &DataRoot, wait: Duration) -> std::result::Result<Admission, Refusal> {
        let lock = match AdmissionLock::shared(root, wait) {
            Ok(l) => l,
            Err(Error::AdmissionTimeout) => return Err(Refusal::LockTimeout),
            Err(e) => return Err(Refusal::JournalUnreadable(e.to_string())),
        };
        match Journal::read(root) {
            Ok(None) => {}
            Ok(Some(j)) if j.is_done() => {}
            Ok(Some(_)) => return Err(Refusal::JournalNotDone),
            Err(e) => return Err(Refusal::JournalUnreadable(e.to_string())),
        }
        Ok(Admission { _lock: lock })
    }
}

/// The database part of the gates (§6.7): `recovery_state == ok`, and
/// `automation_suspended == 0` for automation, `reset_withheld == 0` for reset.
pub fn check_gates(store: &Store, kind: GateKind) -> std::result::Result<(), Refusal> {
    let g = store
        .gates()
        .map_err(|e| Refusal::JournalUnreadable(e.to_string()))?;
    if !g.recovery_ok {
        return Err(Refusal::RecoveryPending);
    }
    match kind {
        GateKind::Automation if g.automation_suspended => Err(Refusal::AutomationSuspended),
        GateKind::Reset if g.reset_withheld => Err(Refusal::ResetWithheld),
        _ => Ok(()),
    }
}

/// Result of a dispatch attempt.
#[derive(Debug, PartialEq, Eq)]
pub enum Dispatch<R> {
    /// `dispatched` was committed inside the admission, then `send` ran.
    Sent(R),
    /// The admission or a gate refused: the row is `aborted`, nothing was sent.
    Aborted(Refusal),
}

/// §5.6 W6 step 4: inside an admission, commit `dispatched` (send boundary), then `send`.
/// On any refusal: `aborted` + G2, and `send` is never called.
pub fn dispatch_wake<R>(
    store: &Store,
    id: &str,
    boot_id: &str,
    tick: u64,
    now: i64,
    send: impl FnOnce() -> R,
) -> Result<Dispatch<R>> {
    dispatch_wake_within(store, id, boot_id, tick, now, ADMISSION_WAIT, send)
}

pub fn dispatch_wake_within<R>(
    store: &Store,
    id: &str,
    boot_id: &str,
    tick: u64,
    now: i64,
    wait: Duration,
    send: impl FnOnce() -> R,
) -> Result<Dispatch<R>> {
    store.require_writer()?;
    let refusal = match Admission::enter(store.root(), wait) {
        Ok(adm) => match check_gates(store, GateKind::Automation) {
            Ok(()) => {
                store.commit_wake_dispatched(id, boot_id, tick, now)?;
                let r = send();
                drop(adm);
                return Ok(Dispatch::Sent(r));
            }
            Err(r) => r,
        },
        Err(r) => r,
    };
    store.abort_wake(id, &format!("admission: {refusal:?}"), now)?;
    Ok(Dispatch::Aborted(refusal))
}

/// §5.8 step 5: inside an admission, the conditional `dispatched` statement, then `send`.
/// On any refusal: `aborted`, and `send` is never called.
pub fn dispatch_reset<R>(
    store: &Store,
    id: &str,
    epoch: i64,
    token: &str,
    now: i64,
    send: impl FnOnce() -> R,
) -> Result<Dispatch<R>> {
    dispatch_reset_within(store, id, epoch, token, now, ADMISSION_WAIT, send)
}

pub fn dispatch_reset_within<R>(
    store: &Store,
    id: &str,
    epoch: i64,
    token: &str,
    now: i64,
    wait: Duration,
    send: impl FnOnce() -> R,
) -> Result<Dispatch<R>> {
    store.require_writer()?;
    let refusal = match Admission::enter(store.root(), wait) {
        Ok(adm) => match check_gates(store, GateKind::Reset) {
            Ok(()) => {
                store.commit_reset_dispatched(id, epoch, token, now)?;
                let r = send();
                drop(adm);
                return Ok(Dispatch::Sent(r));
            }
            Err(r) => r,
        },
        Err(r) => r,
    };
    store.abort_reset(id, &format!("admission: {refusal:?}"), now)?;
    Ok(Dispatch::Aborted(refusal))
}
