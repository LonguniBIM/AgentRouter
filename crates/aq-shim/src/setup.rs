//! Shim enable and disable (SPEC §5.7, §6.7 "Shim PATH entry").
//!
//! Enable: choose the real `codex` (desktop bundle first; never npm, never the shim itself),
//! check that its version is in the capability matrix, store its path in `settings.json`, then
//! put `<data root>\bin` first in the User PATH. Disable removes exactly that entry.

use crate::path_entry::{self, Change, PathStore};
use crate::resolve::{self, Desktop};
use aq_store::DataRoot;
use aq_store::settings::Settings;
use std::path::{Path, PathBuf};

/// The app-owned PATH entry: `<data root>\bin` (the active version's folder, §6.7 step 7).
pub fn entry(root: &DataRoot) -> PathBuf {
    root.bin_dir()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enabled {
    pub entry: PathBuf,
    pub real: PathBuf,
    pub version: String,
    pub change: Change,
}

/// `version_of(path)` runs `<path> --version` and returns the version if the capability matrix
/// lists it (§5.7 "its version must be in the matrix"), else why not.
pub fn enable(
    root: &DataRoot,
    candidates: &[PathBuf],
    version_of: impl Fn(&Path) -> Result<String, String>,
    store: &dyn PathStore,
) -> Result<Enabled, String> {
    let entry = entry(root);
    if !entry.join("codex.exe").is_file() {
        return Err(format!(
            "{} has no codex.exe; install a build that ships the shim first",
            entry.display()
        ));
    }
    let mut why = Vec::new();
    let mut chosen = None;
    for c in candidates {
        match resolve::acceptable(c, root.path()) {
            Err(r) => why.push(format!("{}: {r}", c.display())),
            Ok(()) => match version_of(c) {
                Ok(v) => {
                    chosen = Some((c.clone(), v));
                    break;
                }
                Err(e) => why.push(format!("{}: {e}", c.display())),
            },
        }
    }
    let Some((real, version)) = chosen else {
        return Err(if why.is_empty() {
            "no codex.exe was found".into()
        } else {
            format!("no usable codex.exe: {}", why.join("; "))
        });
    };
    let mut s = Settings::load(root)
        .map_err(|e| format!("settings.json was not read ({e}); nothing changed"))?
        .settings();
    s.real_codex_path = Some(real.to_string_lossy().into_owned());
    s.save(root)
        .map_err(|e| format!("settings.json was not written ({e}); nothing changed"))?;
    let change = path_entry::install(store, &entry)
        .map_err(|e| format!("the User PATH was not changed ({e})"))?;
    Ok(Enabled {
        entry,
        real,
        version,
        change,
    })
}

/// Removes the app's entry from the User PATH. `settings.json` keeps the real path.
pub fn disable(root: &DataRoot, store: &dyn PathStore) -> Result<Change, String> {
    path_entry::uninstall(store, &entry(root))
        .map_err(|e| format!("the User PATH was not changed ({e})"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub entry: PathBuf,
    pub first: bool,
    /// The entry is in the PATH, first or not.
    pub present: bool,
    pub shim_present: bool,
    /// The real `codex` in use.
    pub real: Option<PathBuf>,
    /// The stored path, when it is gone and `real` is the Codex Desktop used instead (D80).
    pub gone: Option<PathBuf>,
}

pub fn status(root: &DataRoot, store: &dyn PathStore, desktop: &Desktop) -> Status {
    let entry = entry(root);
    let (real, gone) =
        resolve::real_codex(root.path(), desktop).map_or((None, None), |r| (Some(r.path), r.gone));
    Status {
        first: path_entry::is_first(store, &entry).unwrap_or(false),
        present: path_entry::is_present(store, &entry).unwrap_or(false),
        shim_present: entry.join("codex.exe").is_file(),
        real,
        gone,
        entry,
    }
}
