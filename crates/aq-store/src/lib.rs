//! Local storage under `%LOCALAPPDATA%\AI-Quota` (SPEC §6). M3 fills this in.

use std::path::PathBuf;

/// Data root. Tests must pass their own root instead of calling this.
pub fn default_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("AI-Quota"))
}
