//! The Codex shim (SPEC §5.7, §4.3; PLAN M6a) and what `aq run codex` shares with it.
//!
//! - [`launch`] — bypass, admission, read snapshot, contract, config copy, spawn, wait
//! - [`resolve`] — the data root and the real `codex` (never the npm one)
//! - [`config_copy`] — `config.toml`, `AGENTS.md` and the `skills\`/`rules\` junctions
//! - [`cmdline`] — the raw argument text, passed on byte for byte
//! - [`console`] — surviving Ctrl+C/Ctrl+Break while the child handles them
//! - [`path_entry`] — the app-owned User PATH entry
//! - [`setup`] — shim enable (real binary, `settings.json`, PATH) and disable
//!
//! No async runtime. The capability matrix is the same data file and code as `aq-providers`
//! (included by path, so the shim does not link the provider adapters).

#[path = "../../aq-providers/src/capabilities.rs"]
pub mod capabilities;
pub mod cmdline;
pub mod config_copy;
pub mod console;
pub mod launch;
pub mod path_entry;
pub mod resolve;
pub mod setup;
