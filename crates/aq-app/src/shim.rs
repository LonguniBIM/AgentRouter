//! The shim on and off, for the window's switch and `aq shim` alike (SPEC §5.7, §6.5; D40).

use crate::Config;
use aq_providers::capabilities::Cli;
use aq_shim::path_entry::Change;
use aq_shim::setup::{self, Enabled, Status};
use std::cell::Cell;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// No console window flashes up when the window runs `--version`.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The real `codex` version, if the capability matrix lists it (§5.7 "Real binary").
/// `refused` tells that a version was found but is not one the shim is for (D82).
fn matrix_version(cfg: &Config, path: &Path, refused: &Cell<bool>) -> Result<String, String> {
    let out = Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|_| "could not run --version".to_string())?;
    let v = aq_providers::version::parse_version(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| "no version in its --version output".to_string())?;
    match cfg.matrix.entry(Cli::Codex, &v) {
        Some(e) if e.read_verified => Ok(v),
        other => {
            refused.set(true);
            Err(if other.is_some() {
                format!("version {v} is never wrapped")
            } else {
                format!("version {v} is not in the capability matrix")
            })
        }
    }
}

/// `aq shim enable`: the desktop bundle first, then the configured `codex`.
pub fn enable(cfg: &Config) -> Result<Enabled, String> {
    // A window that has been open for long may know a Codex Desktop that is gone (D81).
    let followed = cfg.follow_codex();
    let cfg = followed.as_ref().unwrap_or(cfg);
    let refused = Cell::new(false);
    let mut candidates: Vec<PathBuf> = cfg.desktop_codex.clone().into_iter().collect();
    candidates.extend(cfg.codex.clone());
    candidates.dedup();
    setup::enable(
        &cfg.root,
        &candidates,
        |p| matrix_version(cfg, p, &refused),
        &*cfg.user_path,
    )
    .map_err(|e| {
        if refused.get() {
            format!(
                "{e}. Codex works without the shim: leave it off until AI Quota supports this \
                 version"
            )
        } else {
            e
        }
    })
}

/// `aq shim disable`.
pub fn disable(cfg: &Config) -> Result<Change, String> {
    setup::disable(&cfg.root, &*cfg.user_path)
}

/// `aq shim status`.
pub fn status(cfg: &Config) -> Status {
    setup::status(&cfg.root, &*cfg.user_path, &cfg.desktop)
}
