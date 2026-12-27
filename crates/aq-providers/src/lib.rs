//! Provider adapters (SPEC 5.1 §3.1, §3.2, §6.2, §6.3; PLAN 5.1 M2).
//!
//! - [`codex`]: JSON-RPC 2.0 client for `codex app-server` (`CODEX_HOME` per profile) and the
//!   mapping of `account/read` / `account/rateLimits/read` onto the `aq-core` validity rules.
//! - [`agy`]: runner for `agy usage --json` and `agy login --status` (`USERPROFILE` per profile)
//!   and the mapping of usage groups.
//! - [`version`]: CLI version capture keyed by the binary id (path + size + mtime).
//! - [`capabilities`]: the capability matrix data file (§6.3) and the off-only local override.
//! - [`job`]: the kill-on-close Job Object every child runs in.
//! - [`refresh`]: drives the `aq-core` refresh coordinator with these adapters.
//! - [`idle`]: two-read idle confirmation through the adapters (§3.1, §3.2).
//! - [`wake`]: the one wake request of each CLI and its outcome reads (§5.6 W5, W6).
//! - [`clock`]: wall, boot id, tick and local hour (§5.6 W7).
//! - [`sanitize`], [`fixtures`]: V1 fixture sanitization and the fixture → golden mapping.
//!
//! Reads are read-only: the Codex client refuses every method outside
//! [`codex::READ_ONLY_METHODS`], and an `agy` read only runs `--version`, `usage --json` and
//! `login --status`. The interactive `login` of each CLI runs only in Add and Re-login (SPEC §5.3,
//! §5.4), in a new profile folder, and the wake request only inside an admission (§5.6 W6).

pub mod agy;
pub mod capabilities;
pub mod clock;
pub mod codex;
pub mod fixtures;
pub mod idle;
pub mod job;
pub mod refresh;
pub mod sanitize;
pub mod time;
pub mod version;
pub mod wake;

use aq_core::freshness::AttemptStatus;
use std::fmt;

/// Why one read attempt failed. Every variant maps to an `attemptStatus` (§3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The per-unit timeout elapsed (§6.2: Codex 15 s, Antigravity 20 s); the child was killed.
    Timeout,
    /// The caller cancelled the read; the child was killed. Never published as a success.
    Cancelled,
    /// The CLI could not be started.
    Spawn(String),
    /// The CLI exited or reported an error that is not an auth failure.
    Provider(String),
    /// The provider refuses this account until its owner verifies it in a browser. Published as
    /// `error`: `attemptStatus` has no value of its own for it (§3.5).
    VerificationRequired,
    /// The whole response could not be parsed (§3.3: a malformed whole response fails the attempt).
    Malformed(String),
    /// Not signed in, or the provider rejected the credentials.
    Auth(String),
    /// A method outside the read-only allowlist was requested (programming error, never sent).
    Refused(String),
    /// A profile run on an `agy` version that is not isolation-verified (§3.2, A2): nothing but
    /// `--version` was run. Carries the observed version for the banner.
    IsolationUnverified(String),
    /// The identities around `usage --json` differ, or differ from the bound key (§3.2, A2).
    IdentityChanged,
}

impl ReadError {
    /// The kind only, for the log: a CLI's own message can name folders of this PC.
    pub fn kind(&self) -> &'static str {
        match self {
            ReadError::Timeout => "timeout",
            ReadError::Cancelled => "cancelled",
            ReadError::Spawn(_) => "spawn",
            ReadError::Provider(_) => "provider",
            ReadError::VerificationRequired => "verification_required",
            ReadError::Malformed(_) => "malformed",
            ReadError::Auth(_) => "auth",
            ReadError::Refused(_) => "refused",
            ReadError::IsolationUnverified(_) => "isolation_unverified",
            ReadError::IdentityChanged => "identity_changed",
        }
    }

    pub fn attempt_status(&self) -> AttemptStatus {
        match self {
            ReadError::Timeout => AttemptStatus::Timeout,
            ReadError::Malformed(_) => AttemptStatus::Malformed,
            ReadError::Auth(_) => AttemptStatus::AuthFailure,
            ReadError::IsolationUnverified(_) => AttemptStatus::IsolationUnverified,
            ReadError::IdentityChanged => AttemptStatus::IdentityChanged,
            ReadError::Cancelled
            | ReadError::Spawn(_)
            | ReadError::Provider(_)
            | ReadError::VerificationRequired
            | ReadError::Refused(_) => AttemptStatus::Error,
        }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Timeout => write!(f, "timeout"),
            ReadError::Cancelled => write!(f, "cancelled"),
            ReadError::Spawn(m) => write!(f, "could not start the CLI: {m}"),
            ReadError::Provider(m) => write!(f, "provider error: {m}"),
            ReadError::VerificationRequired => {
                write!(f, "the provider asks to verify this account")
            }
            ReadError::Malformed(m) => write!(f, "malformed response: {m}"),
            ReadError::Auth(m) => write!(f, "auth failure: {m}"),
            ReadError::Refused(m) => write!(f, "refused: {m}"),
            ReadError::IsolationUnverified(v) => {
                write!(
                    f,
                    "agy {v} is not isolation-verified; profiles are not read"
                )
            }
            ReadError::IdentityChanged => write!(f, "the login changed during the read"),
        }
    }
}

impl std::error::Error for ReadError {}

/// Cooperative cancellation shared by a caller and its reads (§6.2 "close during a read").
#[derive(Debug, Clone)]
pub struct Cancel {
    tx: std::sync::Arc<tokio::sync::watch::Sender<bool>>,
}

impl Default for Cancel {
    fn default() -> Self {
        Self::new()
    }
}

impl Cancel {
    pub fn new() -> Self {
        let (tx, _rx) = tokio::sync::watch::channel(false);
        Self {
            tx: std::sync::Arc::new(tx),
        }
    }

    pub fn cancel(&self) {
        self.tx.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.tx.borrow()
    }

    /// Resolves once [`Cancel::cancel`] has been called.
    pub async fn cancelled(&self) {
        let mut rx = self.tx.subscribe();
        let _ = rx.wait_for(|c| *c).await;
    }
}
