//! File helpers: hashing, durable rename (`MoveFileExW` with `REPLACE_EXISTING` and
//! `WRITE_THROUGH`), and temp-file-plus-rename writes.

use crate::Result;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::core::PCWSTR;

pub fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Rename `from` over `to` on the same volume: `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`
/// (SPEC §6.7 R8). The call returns only after the move is flushed to disk.
pub fn move_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let (a, b) = (wide(from), wide(to));
    unsafe {
        MoveFileExW(
            PCWSTR(a.as_ptr()),
            PCWSTR(b.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

/// A handle on the directory `dir` that restricts nobody. While it is open, Windows refuses to
/// rename the folders above it: the lease of a running `codex` (SPEC 5.12 §4.3).
pub fn hold_dir(dir: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };
    let f = std::fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(dir)?;
    if !f.metadata()?.is_dir() {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    Ok(f)
}

/// Rename `from` to `to`, write-through, and fail if `to` exists: nothing is replaced.
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let (a, b) = (wide(from), wide(to));
    unsafe {
        MoveFileExW(
            PCWSTR(a.as_ptr()),
            PCWSTR(b.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 and size of a file.
pub fn hash_file(path: &Path) -> std::io::Result<(u64, String)> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        h.update(&buf[..n]);
    }
    Ok((size, hex(&h.finalize())))
}

/// Write `bytes` to `path` through `<path>.tmp`, flush, then rename over `path`.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!(
        "{}tmp",
        path.extension()
            .map(|e| format!("{}.", e.to_string_lossy()))
            .unwrap_or_default()
    ));
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    move_replace_retry(&tmp, path)
}

/// How long [`atomic_write`] waits for another program to close the file. Well below
/// [`crate::lock::ADMISSION_WAIT`]: a journal is written under the exclusive admission lock.
pub const REPLACE_WAIT: Duration = Duration::from_millis(500);

/// [`move_replace`], tried again for up to [`REPLACE_WAIT`] while another program (a virus
/// scanner, a backup, an indexer) has `to` open. Until it succeeds `to` keeps its old content.
fn move_replace_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let end = Instant::now() + REPLACE_WAIT;
    loop {
        match move_replace(from, to) {
            Err(e) if held_open(&e) && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(20));
            }
            r => return r,
        }
    }
}

/// `ERROR_ACCESS_DENIED` and `ERROR_SHARING_VIOLATION`: what a rename over an open file returns.
fn held_open(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32))
}

/// Copy `src` to `dst`, flushing the copy to disk.
pub fn copy_flush(src: &Path, dst: &Path) -> std::io::Result<u64> {
    let mut input = File::open(src)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(dst)?;
    let n = std::io::copy(&mut input, &mut out)?;
    out.sync_all()?;
    Ok(n)
}

pub fn remove_file_if_exists(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

pub fn remove_dir_all_if_exists(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// Convenience for the crate's `Result`.
pub fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(Into::into)
}

/// `YYYYMMDDTHHMMSSZ` for a Unix time (UTC), used in backup file names.
pub fn utc_stamp(epoch: i64) -> String {
    let days = epoch.div_euclid(86_400);
    let secs = epoch.rem_euclid(86_400);
    // Civil-from-days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_stamp_known_values() {
        assert_eq!(utc_stamp(0), "19700101T000000Z");
        assert_eq!(utc_stamp(1_798_027_200), "20261223T120000Z");
    }

    /// Another program has the file open for a moment, or for good.
    #[test]
    fn atomic_write_waits_for_a_file_that_is_open_elsewhere() {
        let p = std::env::temp_dir().join(format!("aq-fsutil-{}.json", std::process::id()));
        std::fs::write(&p, b"old").unwrap();

        let held = File::open(&p).unwrap();
        assert!(
            held_open(&move_replace_probe(&p)),
            "an open file is refused"
        );
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        atomic_write(&p, b"new").unwrap();
        t.join().unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"new");

        let held = File::open(&p).unwrap();
        let began = Instant::now();
        let e = atomic_write(&p, b"never").unwrap_err();
        assert!(held_open(&e), "{e}");
        assert!(began.elapsed() >= REPLACE_WAIT);
        assert_eq!(std::fs::read(&p).unwrap(), b"new", "the old content stays");
        drop(held);
        for f in [
            p.clone(),
            p.with_extension("json.tmp"),
            p.with_extension("probe"),
        ] {
            std::fs::remove_file(f).unwrap();
        }
    }

    fn move_replace_probe(to: &Path) -> std::io::Error {
        let from = to.with_extension("probe");
        std::fs::write(&from, b"x").unwrap();
        move_replace(&from, to).unwrap_err()
    }
}
