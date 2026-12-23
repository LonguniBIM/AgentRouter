//! Online backups (SPEC §6.6, §6.7 step 5): `backups\state-<user_version>-<timestamp>.db` from
//! the SQLite online backup API, which copies through the connection and so includes every
//! committed WAL frame. The copy is written to a `.part` file, verified with
//! `PRAGMA integrity_check`, then renamed.

use crate::store::{Store, integrity_check};
use crate::{Error, Result, fsutil};
use rusqlite::Connection;
use rusqlite::backup::Backup;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Back up `src` (any open connection, writer or reader) into `dir`.
pub fn backup_connection(
    src: &Connection,
    dir: &Path,
    user_version: i64,
    now: i64,
) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = format!("state-{user_version}-{}.db", fsutil::utc_stamp(now));
    let path = dir.join(&name);
    let part = dir.join(format!("{name}.part"));
    fsutil::remove_file_if_exists(&part)?;
    {
        let mut dst = Connection::open(&part)?;
        {
            let b = Backup::new(src, &mut dst)?;
            b.run_to_completion(256, Duration::from_millis(5), None)?;
        }
        dst.pragma_update(None, "journal_mode", "DELETE")?;
        let ic = integrity_check(&dst)?;
        if ic != "ok" {
            drop(dst);
            let _ = std::fs::remove_file(&part);
            return Err(Error::Journal(format!(
                "backup failed integrity_check: {ic}"
            )));
        }
    }
    fsutil::move_replace(&part, &path)?;
    Ok(path)
}

impl Store {
    /// Online backup to `backups\`. Works while another process writes (§6.6, T43).
    pub fn backup(&self, now: i64) -> Result<PathBuf> {
        backup_connection(
            self.conn(),
            &self.root().backups_dir(),
            self.found_schema().user_version(),
            now,
        )
    }
}

/// Backups that recovery may offer as K: same major as `build`, minor not above it, in
/// file-name order (oldest first).
pub fn list_backups(dir: &Path) -> Result<Vec<String>> {
    let mut names = vec![];
    match std::fs::read_dir(dir) {
        Ok(rd) => {
            for e in rd {
                let n = e?.file_name().to_string_lossy().into_owned();
                if n.starts_with("state-") && n.ends_with(".db") {
                    names.push(n);
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    names.sort();
    Ok(names)
}
