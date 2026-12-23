//! Capability matrix (SPEC 5.1 §6.3), keyed by the CLI version observed at read time.
//!
//! The matrix is a data file shipped with each build ([`BUILTIN_MATRIX`]). A local override file
//! may only turn capabilities **off** (§5.6 W5, §6.3): [`Matrix::apply_override`] ignores any
//! attempt to turn one on. A version that is not in the matrix is read-only if parsing succeeds,
//! with a banner (`supported == false`), and has no other capability.

use serde::{Deserialize, Serialize};

/// The data file compiled into this build.
pub const BUILTIN_MATRIX: &str = include_str!("../data/capability-matrix.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cli {
    Codex,
    Agy,
}

/// Whether `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` gives a profile a login of its own (§6.3, A2).
/// `not_isolated` is the default for every version that has not passed V10.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginIsolation {
    #[default]
    NotIsolated,
    Verified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub cli: Cli,
    #[serde(default)]
    pub channel: Option<String>,
    pub version: String,
    pub read: bool,
    /// `false` = "read-only, unverified" (§6.3, npm 0.170.0): readable but not supported.
    pub read_verified: bool,
    pub idle: bool,
    pub wake: bool,
    pub shim_wraps: bool,
    pub reset: bool,
    pub reset_replay_supported: bool,
    /// `agy` only (A2): gates profile runs, Register and Add.
    #[serde(default)]
    pub login_isolation: LoginIsolation,
    /// §5.6 W2, recorded by V4/V5. Without it wake is off for the version.
    #[serde(default)]
    pub wake_completion_signal: Option<serde_json::Value>,
    #[serde(default)]
    pub gates: serde_json::Value,
    #[serde(default)]
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Matrix {
    pub schema_version: u32,
    #[serde(default)]
    pub source: String,
    pub entries: Vec<Entry>,
}

/// What a read of `cli` at `version` may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// Listed in the matrix with a verified read; otherwise the card shows the unsupported banner.
    pub supported: bool,
    /// Reads are attempted (always true: unknown versions are read-only if parsing succeeds).
    pub read: bool,
    pub idle: bool,
    pub wake: bool,
    pub shim_wraps: bool,
    pub reset: bool,
    pub reset_replay_supported: bool,
}

impl Capabilities {
    /// Any version not in the matrix (§6.3 last row).
    pub const UNKNOWN: Capabilities = Capabilities {
        supported: false,
        read: true,
        idle: false,
        wake: false,
        shim_wraps: false,
        reset: false,
        reset_replay_supported: false,
    };
}

/// One override row: every listed capability set to `false` is turned off. `true` is ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverrideEntry {
    pub cli: Option<Cli>,
    pub version: String,
    pub idle: Option<bool>,
    pub wake: Option<bool>,
    pub shim_wraps: Option<bool>,
    pub reset: Option<bool>,
    pub login_isolation: Option<LoginIsolation>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Override {
    #[serde(default)]
    pub entries: Vec<OverrideEntry>,
}

impl Matrix {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        let m: Matrix = serde_json::from_str(text)?;
        Ok(m.normalized())
    }

    /// The matrix shipped with this build.
    pub fn builtin() -> Self {
        Self::parse(BUILTIN_MATRIX).expect("the shipped capability matrix parses")
    }

    /// Enforces the invariants of §6.3 whatever the file says: `resetReplaySupported` is false
    /// for every version (§5.8 step 12); wake needs a recorded completion signal (§5.6 W2); an
    /// unverified read supports nothing else.
    fn normalized(mut self) -> Self {
        for e in &mut self.entries {
            e.reset_replay_supported = false;
            if e.wake_completion_signal.is_none() {
                e.wake = false;
            }
            if !e.read || !e.read_verified {
                e.idle = false;
                e.wake = false;
                e.shim_wraps = false;
                e.reset = false;
            }
        }
        self
    }

    pub fn entry(&self, cli: Cli, version: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.cli == cli && e.version == version)
    }

    /// Profile runs of `agy` are allowed at this version (§3.2, §6.3).
    pub fn isolation_verified(&self, version: &str) -> bool {
        self.entry(Cli::Agy, version)
            .is_some_and(|e| e.login_isolation == LoginIsolation::Verified)
    }

    pub fn lookup(&self, cli: Cli, version: &str) -> Capabilities {
        match self.entry(cli, version) {
            None => Capabilities::UNKNOWN,
            Some(e) => Capabilities {
                supported: e.read && e.read_verified,
                read: true,
                idle: e.idle,
                wake: e.wake,
                shim_wraps: e.shim_wraps,
                reset: e.reset,
                reset_replay_supported: false,
            },
        }
    }

    /// Applies a local override. It can only turn capabilities off.
    pub fn apply_override(&mut self, o: &Override) {
        for oe in &o.entries {
            for e in self
                .entries
                .iter_mut()
                .filter(|e| e.version == oe.version && oe.cli.is_none_or(|c| c == e.cli))
            {
                let off = |cur: &mut bool, v: Option<bool>| {
                    if v == Some(false) {
                        *cur = false;
                    }
                };
                off(&mut e.idle, oe.idle);
                off(&mut e.wake, oe.wake);
                off(&mut e.shim_wraps, oe.shim_wraps);
                off(&mut e.reset, oe.reset);
                if oe.login_isolation == Some(LoginIsolation::NotIsolated) {
                    e.login_isolation = LoginIsolation::NotIsolated;
                }
            }
        }
    }
}
