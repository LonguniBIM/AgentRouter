//! Where things are: the data root, and the real `codex` (SPEC §5.7 "Real binary").
//!
//! - The real binary is the path stored in `settings.json` at shim enable; the shim never
//!   searches PATH (it would find itself).
//! - At enable, the desktop bundle is preferred; the npm `codex` (C06) is never wrapped, and
//!   neither is anything inside the data root.

use aq_store::DataRoot;
use aq_store::settings::Settings;
use std::path::{Path, PathBuf};

/// The data root of this shim, without creating anything:
/// 1. `AQ_DATA_ROOT`, for development and tests;
/// 2. else, when the program sits in a folder named `bin` whose parent holds `settings.json` or
///    `state.db`, that parent (the installed layout `<root>\bin\codex.exe`);
/// 3. else `%LOCALAPPDATA%\AI-Quota`.
///
/// Returns `None` when the folder does not exist.
pub fn data_root() -> Option<PathBuf> {
    let env = std::env::var_os("AQ_DATA_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let beside = || {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        if !dir
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
        {
            return None;
        }
        let root = dir.parent()?;
        (root.join("settings.json").is_file() || root.join("state.db").is_file())
            .then(|| root.to_path_buf())
    };
    env.or_else(beside)
        .or_else(aq_store::default_root)
        .filter(|p| p.is_dir())
}

/// The real `codex` stored at enable, if it still exists. `settings.json` is only read.
pub fn stored_real_codex(root: &Path) -> Option<PathBuf> {
    // `DataRoot::new` would create a missing folder; the caller passes an existing one.
    let root = DataRoot::new(root).ok()?;
    let s = Settings::load(&root).ok()?.settings();
    let p = PathBuf::from(s.real_codex_path?);
    (p.is_file() && acceptable(&p, root.path()).is_ok()).then_some(p)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    Missing,
    NotExe,
    Npm,
    InsideDataRoot,
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Rejected::Missing => "the file does not exist",
            Rejected::NotExe => "not a codex.exe program",
            Rejected::Npm => "the npm codex is never wrapped",
            Rejected::InsideDataRoot => "inside the AI Quota folder (the shim itself)",
        })
    }
}

/// The npm `codex` lives under `%APPDATA%\npm` (`codex`, `codex.cmd`, `codex.ps1`) or in a
/// `node_modules` tree.
pub fn is_npm(p: &Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    s.contains("\\node_modules\\")
        || std::env::var_os("APPDATA").is_some_and(|a| {
            let npm = Path::new(&a).join("npm");
            p.parent().is_some_and(|d| {
                d.to_string_lossy()
                    .eq_ignore_ascii_case(&npm.to_string_lossy())
            })
        })
        || s.contains("\\appdata\\roaming\\npm\\")
}

/// Whether `p` may be the real binary: an existing `codex.exe`, not npm, not under the data root.
pub fn acceptable(p: &Path, data_root: &Path) -> Result<(), Rejected> {
    if !p.is_file() {
        return Err(Rejected::Missing);
    }
    if is_npm(p) {
        return Err(Rejected::Npm);
    }
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err(Rejected::NotExe);
    }
    let canon = |x: &Path| std::fs::canonicalize(x).unwrap_or_else(|_| x.to_path_buf());
    if canon(p).starts_with(canon(data_root)) {
        return Err(Rejected::InsideDataRoot);
    }
    Ok(())
}

/// At enable: the desktop bundle first (C06), else the `codex.exe` found by the app's own
/// configuration (`candidates`, in order). The first acceptable one wins.
pub fn choose_real_codex(
    candidates: &[PathBuf],
    data_root: &Path,
) -> Result<PathBuf, Vec<(PathBuf, Rejected)>> {
    let mut why = Vec::new();
    for c in candidates {
        match acceptable(c, data_root) {
            Ok(()) => return Ok(c.clone()),
            Err(r) => why.push((c.clone(), r)),
        }
    }
    Err(why)
}

/// The desktop bundle's usual place (C06).
pub fn desktop_bundle() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|l| PathBuf::from(l).join(r"Programs\OpenAI\Codex\bin\codex.exe"))
}
