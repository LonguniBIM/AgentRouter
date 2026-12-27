//! Data root layout (SPEC §6.6) and path validation (§6.4).
//!
//! - Ids match `^[a-z0-9-]{1,40}$`.
//! - Managed paths must resolve under the data root, through no reparse point.
//! - External (registered) folders must be real directories (not reparse points) outside the
//!   data root; they are validated at every use.

use std::fmt;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    InvalidId(String),
    NotAbsolute,
    OutsideRoot,
    InsideRoot,
    ReparsePoint(PathBuf),
    NotADirectory,
    Missing,
    Traversal,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PathError::InvalidId(_) => write!(f, "invalid id"),
            PathError::NotAbsolute => write!(f, "path is not absolute"),
            PathError::OutsideRoot => write!(f, "path resolves outside the data root"),
            PathError::InsideRoot => write!(f, "an external folder may not be in the data root"),
            PathError::ReparsePoint(_) => write!(f, "path contains a reparse point"),
            PathError::NotADirectory => write!(f, "not a folder"),
            PathError::Missing => write!(f, "folder does not exist"),
            PathError::Traversal => write!(f, "path contains '..' or a prefix"),
        }
    }
}

/// Ids match `^[a-z0-9-]{1,40}$` (§6.4).
pub fn validate_id(id: &str) -> Result<(), PathError> {
    let ok = (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(PathError::InvalidId(id.chars().take(40).collect()))
    }
}

pub fn is_reparse_point(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(false)
}

/// Folder names of the providers under `profiles\` (§6.4).
pub fn provider_dir(provider: &str) -> Option<&'static str> {
    match provider {
        "codex" => Some("codex"),
        "antigravity" => Some("agy"),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRoot {
    root: PathBuf,
}

impl DataRoot {
    /// Use `root` as the data root, creating it if needed. Tests always pass a temporary
    /// directory here.
    pub fn new(root: impl Into<PathBuf>) -> std::io::Result<DataRoot> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        Ok(DataRoot { root })
    }

    pub fn path(&self) -> &Path {
        &self.root
    }
    pub fn state_lock(&self) -> PathBuf {
        self.root.join("state.lock")
    }
    pub fn admission_lock(&self) -> PathBuf {
        self.root.join("admission.lock")
    }
    pub fn activation_lock(&self) -> PathBuf {
        self.root.join("activation.lock")
    }
    pub fn settings_json(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    /// Local overrides of the capability matrix; they only turn capabilities off (§6.3).
    pub fn capability_overrides(&self) -> PathBuf {
        self.root.join("capability-overrides.json")
    }
    pub fn state_db(&self) -> PathBuf {
        self.root.join("state.db")
    }
    pub fn state_wal(&self) -> PathBuf {
        self.root.join("state.db-wal")
    }
    pub fn state_shm(&self) -> PathBuf {
        self.root.join("state.db-shm")
    }
    pub fn activation_json(&self) -> PathBuf {
        self.root.join("activation.json")
    }
    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }
    pub fn recovery_root(&self) -> PathBuf {
        self.root.join("recovery")
    }
    pub fn recovery_dir(&self, recovery_id: &str) -> PathBuf {
        self.recovery_root().join(recovery_id)
    }
    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }
    pub fn versions_dir(&self) -> PathBuf {
        self.root.join("versions")
    }
    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("bin")
    }

    /// The data root shows earlier use (§5.1): `profiles\`, `backups\` or `activation.json`.
    /// A stray `state.db-wal` or `recovery\` also counts, so that no trace of a previous
    /// database leads to a silent clean install.
    pub fn shows_earlier_use(&self) -> bool {
        self.profiles_dir().exists()
            || self.backups_dir().exists()
            || self.activation_json().exists()
            || self.recovery_root().exists()
            || self.state_wal().exists()
    }

    /// `profiles\<provider>\<id>\g<N>\` (§6.4), validated: the id, a path under the root, and
    /// no reparse point on any existing component below the root.
    pub fn managed_generation_dir(
        &self,
        provider: &str,
        id: &str,
        n: u32,
    ) -> Result<PathBuf, PathError> {
        validate_id(id)?;
        let pdir = provider_dir(provider).ok_or(PathError::InvalidId(provider.to_string()))?;
        if n == 0 {
            return Err(PathError::InvalidId(format!("g{n}")));
        }
        let p = self
            .profiles_dir()
            .join(pdir)
            .join(id)
            .join(format!("g{n}"));
        self.check_under_root(&p)?;
        Ok(p)
    }

    /// `profiles\<provider>\<id>\` (§6.4), validated like a generation folder.
    pub fn managed_account_dir(&self, provider: &str, id: &str) -> Result<PathBuf, PathError> {
        validate_id(id)?;
        let pdir = provider_dir(provider).ok_or(PathError::InvalidId(provider.to_string()))?;
        let p = self.profiles_dir().join(pdir).join(id);
        self.check_under_root(&p)?;
        Ok(p)
    }

    /// A path that must stay under the data root: lexically (no `..`, no prefix or root
    /// component after the join) and physically (no reparse point between the root and the
    /// path, and the canonical form starts with the canonical root).
    pub fn check_under_root(&self, p: &Path) -> Result<(), PathError> {
        let rel = p
            .strip_prefix(&self.root)
            .map_err(|_| PathError::OutsideRoot)?;
        if rel
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(PathError::Traversal);
        }
        let mut cur = self.root.clone();
        for c in rel.components() {
            cur.push(c);
            if !cur.exists() && std::fs::symlink_metadata(&cur).is_err() {
                break;
            }
            if is_reparse_point(&cur) {
                return Err(PathError::ReparsePoint(cur));
            }
        }
        if p.exists() {
            let canon_root = std::fs::canonicalize(&self.root).map_err(|_| PathError::Missing)?;
            let canon = std::fs::canonicalize(p).map_err(|_| PathError::Missing)?;
            if !canon.starts_with(&canon_root) {
                return Err(PathError::OutsideRoot);
            }
        }
        Ok(())
    }

    /// Validate a registered (external) profile folder at use (§6.4, §5.2): absolute, an
    /// existing real directory, not a reparse point, and outside the data root.
    pub fn validate_external_dir(&self, p: &Path) -> Result<PathBuf, PathError> {
        if !p.is_absolute() {
            return Err(PathError::NotAbsolute);
        }
        if p.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(PathError::Traversal);
        }
        let meta = std::fs::symlink_metadata(p).map_err(|_| PathError::Missing)?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(PathError::ReparsePoint(p.to_path_buf()));
        }
        if !meta.is_dir() {
            return Err(PathError::NotADirectory);
        }
        let canon_root = std::fs::canonicalize(&self.root).map_err(|_| PathError::Missing)?;
        let canon = std::fs::canonicalize(p).map_err(|_| PathError::Missing)?;
        if canon.starts_with(&canon_root) {
            return Err(PathError::InsideRoot);
        }
        Ok(p.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_pattern() {
        for ok in ["a", "acc1", "ag-2", &"a".repeat(40)] {
            assert!(validate_id(ok).is_ok(), "{ok}");
        }
        for bad in ["", "A", "acc_1", "acc 1", "..", "a/b", "é", &"a".repeat(41)] {
            assert!(validate_id(bad).is_err(), "{bad}");
        }
    }
}
