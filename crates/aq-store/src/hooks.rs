//! Fault-injection seam for crash and disk-full tests (T48, T53).
//!
//! The activation and recovery runners call [`Hooks::at`] at every numbered point. Production
//! passes [`NoHooks`]. A test returns an error from `at` to model a crash at that point: the
//! runner propagates it at once, writes nothing more, and drops its locks, as the OS does
//! when a process dies. Returning an `io::ErrorKind::StorageFull` error models a full disk.
//! A hook may also run other work at the point, such as a second initiator or an admission.

use crate::Result;

pub trait Hooks {
    fn at(&self, point: &str) -> Result<()>;

    /// Test-only (`test-hooks` feature): the pre-load check to skip in R7a (1–5), to prove that
    /// R7b's constraints catch what a missing check lets through (T53).
    fn skip_preload_check(&self) -> Option<u8> {
        None
    }

    /// Test-only (`test-hooks` feature): runs on `stage.db` after NORMALIZE, before the
    /// pre-load checks, to model a merge defect.
    fn tamper_stage(&self, _stage: &rusqlite::Connection) -> Result<()> {
        Ok(())
    }
}

/// Production: no faults.
pub struct NoHooks;

impl Hooks for NoHooks {
    fn at(&self, _point: &str) -> Result<()> {
        Ok(())
    }
}
