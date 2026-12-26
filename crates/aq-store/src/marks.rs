//! The app's marks in a managed login folder (SPEC 5.12 §5.4, D75), and the one-line purge mark
//! of a deletion (§5.10).
//!
//! `profiles\<provider>\<id>\` holds two one-line files besides its generations:
//! - `.aq-adding`: written by Add before it creates `g1`. Only a folder with it, and without the
//!   next one, may be deleted at start-up.
//! - `.aq-owner`: whose login the folder holds: provider, id and identity hash `<h>`.
//!
//! A mark is written to a temporary file, flushed, and renamed into place without replacing
//! anything, so an existing one is never changed. A mark that is not a regular file, or whose
//! line is not exactly the expected form, is not a mark. Nothing here follows a link.

use crate::fsutil::{move_new, sha256_hex};
use crate::paths::{is_reparse_point, provider_dir, validate_id};
use crate::{DataRoot, Error, Result};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const ADDING: &str = ".aq-adding";
pub const OWNER: &str = ".aq-owner";
pub const PURGE: &str = ".aq-purge";
/// Format number of every mark of this build.
const FORMAT: &str = "1";
/// A mark is one short line; anything longer is not one.
const MAX_LEN: u64 = 256;

/// `<h>` of §5.10: lower-case hex SHA-256 of the provider, a line feed and the stable identity.
pub fn identity_hash(provider: &str, identity: &str) -> String {
    sha256_hex(format!("{provider}\n{identity}").as_bytes())
}

/// Whose login a folder holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub provider: String,
    pub id: String,
    pub h: String,
}

/// The mark of a folder being purged (§5.10 step 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purge {
    pub owner: Owner,
    pub n: String,
}

pub fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_account(provider: &str, id: &str) -> bool {
    provider_dir(provider).is_some() && validate_id(id).is_ok()
}

/// A real directory: exists, is a folder, and is not a link.
pub fn is_real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) && !is_reparse_point(p)
}

/// Nothing at all has this name. An error other than "not found" does not count as absent.
pub fn is_absent(p: &Path) -> bool {
    matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The fields of the mark `name` in `dir`, if it is a regular file with one well-formed line.
fn read(dir: &Path, name: &str, fields: usize) -> Option<Vec<String>> {
    let p = dir.join(name);
    let m = std::fs::symlink_metadata(&p).ok()?;
    if !m.is_file() || is_reparse_point(&p) || m.len() > MAX_LEN {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(&p)
        .ok()?
        .take(MAX_LEN + 1)
        .read_to_string(&mut text)
        .ok()?;
    let line = text.strip_suffix('\n')?;
    let v: Vec<String> = line.split(' ').map(str::to_string).collect();
    (v.len() == fields + 1 && v[0] == FORMAT && !line.contains(['\n', '\r'])).then(|| v[1..].into())
}

/// Writes the mark `name` in `dir`. One with the same content is fine; any other is an error.
fn write(dir: &Path, name: &str, fields: &[&str]) -> Result<()> {
    let have = read(dir, name, fields.len());
    if have.is_some_and(|h| h == fields) {
        return Ok(());
    }
    let to = dir.join(name);
    if !is_absent(&to) {
        return Err(Error::Invalid(format!(
            "{name} already names another login"
        )));
    }
    let tmp = dir.join(format!("{name}.tmp"));
    crate::fsutil::remove_file_if_exists(&tmp)?;
    {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(format!("{FORMAT} {}\n", fields.join(" ")).as_bytes())?;
        f.sync_all()?;
    }
    move_new(&tmp, &to)?;
    Ok(())
}

pub fn write_adding(dir: &Path, provider: &str, id: &str) -> Result<()> {
    write(dir, ADDING, &[provider, id])
}

/// The provider and id a valid `.aq-adding` names.
pub fn adding(dir: &Path) -> Option<(String, String)> {
    let v = read(dir, ADDING, 2)?;
    valid_account(&v[0], &v[1]).then(|| (v[0].clone(), v[1].clone()))
}

pub fn write_owner(dir: &Path, o: &Owner) -> Result<()> {
    write(dir, OWNER, &[&o.provider, &o.id, &o.h])
}

/// The owner a valid `.aq-owner` in `dir` names.
pub fn owner(dir: &Path) -> Option<Owner> {
    let v = read(dir, OWNER, 3)?;
    (valid_account(&v[0], &v[1]) && is_hex(&v[2], 64)).then(|| Owner {
        provider: v[0].clone(),
        id: v[1].clone(),
        h: v[2].clone(),
    })
}

pub fn write_purge(dir: &Path, p: &Purge) -> Result<()> {
    write(
        dir,
        PURGE,
        &[&p.owner.provider, &p.owner.id, &p.owner.h, &p.n],
    )
}

pub fn purge(dir: &Path) -> Option<Purge> {
    let v = read(dir, PURGE, 4)?;
    (valid_account(&v[0], &v[1]) && is_hex(&v[2], 64) && is_hex(&v[3], 16)).then(|| Purge {
        owner: Owner {
            provider: v[0].clone(),
            id: v[1].clone(),
            h: v[2].clone(),
        },
        n: v[3].clone(),
    })
}

/// A login folder is **proven** for an account when `dir` is a real folder under the data root,
/// reached through no link, and its owner mark names exactly this account (§5.4).
pub fn proven(root: &DataRoot, dir: &Path, o: &Owner) -> bool {
    root.check_under_root(dir).is_ok() && is_real_dir(dir) && owner(dir).as_ref() == Some(o)
}

/// Generation number of a `g<N>` name, whatever its case.
pub fn generation_of(name: &str) -> Option<u32> {
    let d = name.strip_prefix(['g', 'G'])?;
    (!d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
        .then(|| d.parse().ok())
        .flatten()
}

/// The numbers of every `g<N>` entry in a login folder. A missing folder has none.
pub fn generations_on_disk(dir: &Path) -> std::io::Result<Vec<u32>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut v = Vec::new();
    for e in entries {
        if let Some(n) = e?.file_name().to_str().and_then(generation_of) {
            v.push(n);
        }
    }
    v.sort_unstable();
    Ok(v)
}

/// One entry directly under `profiles\codex\` or `profiles\agy\`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEntry {
    /// `codex` or `agy`.
    pub provider_dir: &'static str,
    pub name: String,
    pub path: PathBuf,
    /// A real folder, not a file and not a link.
    pub real_dir: bool,
}

/// Every entry of both provider folders, by provider and name. A name that is not Unicode is
/// given in its lossy form: it can never be an id, but it still counts as a taken name.
pub fn profile_entries(root: &DataRoot) -> std::io::Result<Vec<ProfileEntry>> {
    let mut out = Vec::new();
    for provider_dir in ["codex", "agy"] {
        let base = root.profiles_dir().join(provider_dir);
        let entries = match std::fs::read_dir(&base) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for e in entries {
            let e = e?;
            let path = e.path();
            out.push(ProfileEntry {
                provider_dir,
                name: e.file_name().to_string_lossy().into_owned(),
                real_dir: is_real_dir(&path),
                path,
            });
        }
    }
    out.sort_by(|a, b| (a.provider_dir, &a.name).cmp(&(b.provider_dir, &b.name)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_round_trip_and_are_never_changed() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let o = Owner {
            provider: "codex".into(),
            id: "codex-acc1".into(),
            h: identity_hash("codex", "codex:u:a"),
        };
        assert_eq!(owner(d), None);
        write_owner(d, &o).unwrap();
        write_owner(d, &o).unwrap();
        assert_eq!(owner(d), Some(o.clone()));
        let other = Owner {
            h: identity_hash("codex", "codex:u:b"),
            ..o.clone()
        };
        assert!(write_owner(d, &other).is_err());
        assert_eq!(owner(d), Some(o.clone()));
        let p = Purge {
            owner: o,
            n: "0123456789abcdef".into(),
        };
        write_purge(d, &p).unwrap();
        assert_eq!(purge(d), Some(p));
        write_adding(d, "codex", "codex-acc1").unwrap();
        assert_eq!(adding(d), Some(("codex".into(), "codex-acc1".into())));
        assert!(!d.join(".aq-owner.tmp").exists());
    }

    #[test]
    fn malformed_marks_are_not_marks() {
        let t = tempfile::tempdir().unwrap();
        for bad in [
            "",
            "1 codex codex-acc1",
            "2 codex codex-acc1\n",
            "1 codex codex-acc1\n\n",
            "1 codex codex-acc1\r\n",
            "1 codex  codex-acc1\n",
            "1 other codex-acc1\n",
            "1 codex Codex-Acc1\n",
            "1 codex codex-acc1 more\n",
        ] {
            std::fs::write(t.path().join(ADDING), bad).unwrap();
            assert_eq!(adding(t.path()), None, "{bad:?}");
        }
    }

    #[test]
    fn generation_names() {
        assert_eq!(generation_of("g2"), Some(2));
        assert_eq!(generation_of("G10"), Some(10));
        for n in ["g", "g+1", "g1x", "h1", "g99999999999"] {
            assert_eq!(generation_of(n), None, "{n}");
        }
    }
}
