//! V1 protocol fixtures (PLAN 5.1 §3 V1, §4; SPEC §6.3) under `tests/fixtures/protocol/`.
//!
//! Layout:
//! - `codex/<version>/<name>/`: `initialize.json`, `account-read.json`, `rate-limits-read.json`,
//!   `notifications.json`, `meta.json`, and the golden `unit.json`.
//! - `codex/<version>/schema/codex_app_server_protocol.v2.schemas.json`: the full v2 bundle.
//! - `agy/<version>/<shape>/<name>/`: `login-status.txt`, `usage.json`, `meta.json`, `unit.json`,
//!   where `<shape>` is `weekly-only` or `5h-weekly`, derived from the response, never the version.
//! - `synthetic/codex/<name>/`, `synthetic/agy/<name>/`: degradations of SPEC §3.4.
//!
//! Every fixture maps to its golden `unit.json` byte for byte ([`golden_bytes`]).

use crate::ReadError;
use crate::agy::{AgyObservation, map_usage, parse_login_status};
use crate::codex::map_read;
use serde_json::Value;
use std::path::Path;

pub const SCHEMA_BUNDLE: &str = "codex_app_server_protocol.v2.schemas.json";
/// SHA-256 of the v2 bundle of codex-cli 0.179.0 (evidence C01).
pub const SCHEMA_BUNDLE_SHA256: &str =
    "9d6e129226b769314b881529e52056686d6072a0d2addd9be269912f09e3a67c";

/// The golden form of an adapter document: compact JSON (sorted keys) plus `\n`.
pub fn golden_bytes(doc: &Value) -> Vec<u8> {
    let mut v = serde_json::to_vec(doc).expect("serializable");
    v.push(b'\n');
    v
}

fn read_json(dir: &Path, name: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))
}

fn meta_version(dir: &Path) -> Result<String, String> {
    read_json(dir, "meta.json")?
        .get("cliVersion")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "meta.json has no cliVersion".to_string())
}

/// Maps a Codex fixture directory to its adapter document, or the attempt failure.
pub fn codex_doc(dir: &Path) -> Result<Result<Value, ReadError>, String> {
    let version = meta_version(dir)?;
    let account = read_json(dir, "account-read.json")?;
    let limits = read_json(dir, "rate-limits-read.json")?;
    Ok(map_read(&account, &limits, &version).map(|o| o.doc()))
}

/// Maps an Antigravity fixture directory to its adapter document, or the attempt failure.
pub fn agy_doc(dir: &Path) -> Result<Result<Value, ReadError>, String> {
    let meta = read_json(dir, "meta.json")?;
    let version = meta_version(dir)?;
    let status =
        std::fs::read_to_string(dir.join("login-status.txt")).map_err(|e| e.to_string())?;
    let status_exit = meta
        .get("loginStatusExit")
        .and_then(Value::as_i64)
        .map(|c| c as i32)
        .or(Some(0));
    let usage = std::fs::read_to_string(dir.join("usage.json")).map_err(|e| e.to_string())?;
    Ok(parse_login_status(&status, status_exit).and_then(|email| {
        Ok(AgyObservation {
            cli_version: version,
            email,
            groups: map_usage(&usage)?,
        }
        .doc())
    }))
}

/// The document of a failed attempt, so degradations that fail the whole read have goldens too.
pub fn error_doc(e: &ReadError) -> Value {
    serde_json::json!({ "attemptStatus": e.attempt_status(), "error": e.to_string() })
}

/// The response shape of an `agy usage` document: `5h-weekly` if any group declares a `5h`
/// window, else `weekly-only`.
pub fn agy_shape(usage: &Value) -> &'static str {
    let any_5h = usage
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|g| {
            g.get("buckets")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .any(|b| b.get("window").and_then(Value::as_str) == Some("5h"));
    if any_5h { "5h-weekly" } else { "weekly-only" }
}
