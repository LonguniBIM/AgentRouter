//! Local storage under `%LOCALAPPDATA%\AI-Quota` (SPEC 5.3 §6.2, §6.4, §6.6, §6.7).
//!
//! Module map (PLAN 5.3 M3):
//! - [`paths`] — the data root layout, id and path validation (§6.4)
//! - [`lock`] — `state.lock` (writer), `activation.lock` and `admission.lock` (§6.2)
//! - [`settings`] — `settings.json`
//! - [`shim`] — the `shim_target` row and the shim's one-transaction read snapshot (§4.3)
//! - [`schema`] — `state.db` schema 1.1 with every constraint, trigger and index (§6.6)
//! - [`store`] — opening `state.db` (schema policy, integrity check), catalog, opt-ins
//! - [`unit_state`] — the published unit state (§3.5)
//! - [`actions`] — wake gate and action-row transitions as conditional statements (§5.6 W4, §5.8)
//! - [`admission`] — admissions under the shared lock and the fail-closed gates (§6.2, §6.7)
//! - [`journal`] — `activation.json` (§6.7)
//! - [`activation`] — activation steps 1–8 (§6.7)
//! - [`recovery`] — state-loss recovery R1–R10 with merge-forward (§6.7)
//! - [`merge`] — the content of a recovery: ids, merge rules, NORMALIZE, checks (§6.7)
//! - [`digest`] — `logicalDigest` (§6.7)
//! - [`backup`] — online backups (§6.6)
//! - [`sample`] — reads kept for learning (§4.5)
//! - [`log`] — the sanitized log (§6.6, §6.8)
//! - [`marks`] — the marks in managed login folders (§5.4, §5.10)
//! - [`delete`] — deleting an account, the purge of its login folder, reconciliation (§5.10)
//! - [`guard`] — deleted rows, and the wake guard with one gate per key (§5.10)
//! - [`hooks`] — the test-only fault-injection seam (crash and disk-full points)
//!
//! Nothing here reads or writes credentials, runs a CLI or sends a request.

pub mod acl;
pub mod actions;
pub mod activation;
pub mod admission;
pub mod backup;
pub mod delete;
pub mod digest;
mod error;
pub mod events;
pub mod fsutil;
pub mod guard;
pub mod hooks;
pub mod journal;
pub mod junction;
pub mod lock;
pub mod log;
pub mod marks;
pub mod merge;
pub mod paths;
pub mod recovery;
pub mod sample;
pub mod schema;
pub mod settings;
pub mod shim;
pub mod store;
pub mod unit_state;

pub use error::{Error, Result};
pub use paths::DataRoot;
pub use schema::{BUILD_SCHEMA, SchemaVersion};
pub use store::{Access, OpenOutcome, ReadOnlyReason, RecoveryTrigger, Store};

use std::path::PathBuf;

/// Data root. Tests must pass their own root instead of calling this.
pub fn default_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("AI-Quota"))
}

/// A new unique action id (`wake-…`).
pub fn new_action_id(kind: &str) -> String {
    // 96 random bits: the log hides words of 32 characters or more, and an attempt must be
    // traceable there.
    format!(
        "{kind}-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..24]
    )
}

/// Wall clock in Unix seconds. Production code passes it in; tests pass fixed values.
pub fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
