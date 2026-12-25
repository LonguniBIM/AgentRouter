//! The shim on and off, for the window's switch and `aq shim` alike (SPEC §5.7, §6.5; D40).

use crate::Config;
use aq_providers::capabilities::Cli;
use aq_shim::path_entry::Change;
use aq_shim::setup::{self, Enabled, Status};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// No console window flashes up when the window runs `--version`.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The real `codex` version, if the capability matrix lists it (§5.7 "Real binary").
fn matrix_version(cfg: &Config, path: &Path) -> Result<String, String> {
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
        Some(_) => Err(format!("version {v} is never wrapped")),
        None => Err(format!("version {v} is not in the capability matrix")),
    }
}

/// `aq shim enable`: the desktop bundle first, then the configured `codex`.
pub fn enable(cfg: &Config) -> Result<Enabled, String> {
    let mut candidates: Vec<PathBuf> = cfg.desktop_codex.clone().into_iter().collect();
    candidates.extend(cfg.codex.clone());
    candidates.dedup();
    setup::enable(
        &cfg.root,
        &candidates,
        |p| matrix_version(cfg, p),
        &*cfg.user_path,
    )
}

/// `aq shim disable`.
pub fn disable(cfg: &Config) -> Result<Change, String> {
    setup::disable(&cfg.root, &*cfg.user_path)
}

/// `aq shim status`.
pub fn status(cfg: &Config) -> Status {
    setup::status(&cfg.root, &*cfg.user_path)
}
