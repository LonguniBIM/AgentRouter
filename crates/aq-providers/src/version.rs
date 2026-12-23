//! CLI version capture (SPEC 5.1 §3.1, §3.2, §6.3). The version is recorded with every read.
//! It is taken from `<binary> --version` once per binary id (path + size + mtime, §3.5), so a
//! replaced or updated binary is re-queried at its next read.

use crate::job::Job;
use crate::{Cancel, ReadError};
use aq_core::freshness::BinaryId;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;
use tokio::process::Command;

/// Timeout for one `--version` call.
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// The binary id of the CLI used for a read: absolute path + size + mtime (Unix seconds).
pub fn binary_id(path: &Path) -> std::io::Result<BinaryId> {
    let meta = std::fs::metadata(path)?;
    let mtime = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let abs = std::path::absolute(path)?;
    Ok(BinaryId {
        path: abs.to_string_lossy().into_owned(),
        size: meta.len(),
        mtime,
    })
}

/// The first `MAJOR.MINOR.PATCH[-pre]` token of a version line, e.g. `codex-cli 0.179.0` →
/// `0.179.0`, `agy 1.6.2` → `1.6.2`.
pub fn parse_version(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')')
        .map(|t| t.trim_start_matches(['v', 'V']))
        .find(|t| {
            let core = t.split(['-', '+']).next().unwrap_or("");
            let parts: Vec<&str> = core.split('.').collect();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_string)
}

/// Versions already captured, keyed by binary id.
#[derive(Debug, Default)]
pub struct VersionCache {
    map: Mutex<HashMap<BinaryId, String>>,
}

impl VersionCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// The version of `binary` and its binary id, from the cache or from `--version`.
    pub async fn version_of(
        &self,
        binary: &Path,
        job: &Job,
        cancel: &Cancel,
    ) -> Result<(String, BinaryId), ReadError> {
        let id = binary_id(binary).map_err(|e| ReadError::Spawn(e.to_string()))?;
        if let Some(v) = self.map.lock().expect("version cache").get(&id) {
            return Ok((v.clone(), id));
        }
        let v = run_version(binary, job, cancel).await?;
        self.map
            .lock()
            .expect("version cache")
            .insert(id.clone(), v.clone());
        Ok((v, id))
    }
}

/// Runs `<binary> --version` in the job and parses its first line with a version.
pub async fn run_version(binary: &Path, job: &Job, cancel: &Cancel) -> Result<String, ReadError> {
    let mut cmd = Command::new(binary);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (stdout, _code) = tokio::select! {
        r = tokio::time::timeout(VERSION_TIMEOUT, job.run_captured(&mut cmd)) => match r {
            Err(_) => return Err(ReadError::Timeout),
            Ok(r) => r?,
        },
        () = cancel.cancelled() => return Err(ReadError::Cancelled),
    };
    let text = String::from_utf8_lossy(&stdout);
    parse_version(&text)
        .ok_or_else(|| ReadError::Malformed("no version in --version output".into()))
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    #[test]
    fn parses_version_lines() {
        assert_eq!(
            parse_version("codex-cli 0.179.0\n").as_deref(),
            Some("0.179.0")
        );
        assert_eq!(parse_version("agy 1.6.2").as_deref(), Some("1.6.2"));
        assert_eq!(parse_version("1.6.1\r\n").as_deref(), Some("1.6.1"));
        assert_eq!(
            parse_version("v2.0.0-beta.1 (abc)").as_deref(),
            Some("2.0.0-beta.1")
        );
        assert_eq!(parse_version("no version"), None);
        assert_eq!(parse_version("1.6"), None);
    }
}
