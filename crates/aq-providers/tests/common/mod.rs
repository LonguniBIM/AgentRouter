//! Shared helpers for the M2 adapter tests: fake binaries, temporary profiles, scenarios, logs.
//! Tests never touch the real `~/.codex`, `USERPROFILE` or `%LOCALAPPDATA%\AI-Quota`.

#![allow(dead_code)]

use aq_providers::agy::AgyReader;
use aq_providers::codex::CodexReader;
use aq_providers::job::Job;
use aq_providers::refresh::Adapters;
use aq_providers::version::VersionCache;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub struct Fakes {
    pub codex: PathBuf,
    pub agy: PathBuf,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Builds `fake-codex` and `fake-agy` once and returns their paths.
pub fn fakes() -> &'static Fakes {
    static FAKES: OnceLock<Fakes> = OnceLock::new();
    FAKES.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args(["build", "-q", "-p", "fake-codex", "-p", "fake-agy"])
            .current_dir(workspace_root())
            .status()
            .expect("cargo build of the fakes");
        assert!(status.success(), "building the fakes failed");
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| workspace_root().join("target"));
        let bin = target.join("debug");
        Fakes {
            codex: bin.join("fake-codex.exe"),
            agy: bin.join("fake-agy.exe"),
        }
    })
}

/// A copy of a fake binary at a new path whose `--version` prints `version_line` (another binary
/// id, as after a CLI update).
pub fn fake_copy(original: &Path, version_line: &str) -> PathBuf {
    let dir = temp_profile("bin");
    let exe = dir.join(original.file_name().unwrap());
    std::fs::copy(original, &exe).unwrap();
    std::fs::write(exe.with_extension("version"), version_line).unwrap();
    exe
}

/// A fresh temporary directory for one test profile.
pub fn temp_profile(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "aq-m2-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp profile");
    dir
}

pub fn codex_profile(tag: &str, scenario: &Value) -> PathBuf {
    let dir = temp_profile(tag);
    std::fs::write(dir.join("fake-codex.json"), scenario.to_string()).unwrap();
    dir
}

pub fn agy_profile(tag: &str, scenario: &Value) -> PathBuf {
    let dir = temp_profile(tag);
    std::fs::write(dir.join("fake-agy.json"), scenario.to_string()).unwrap();
    dir
}

/// The JSON lines a fake logged in `dir`.
pub fn log_lines(dir: &Path, name: &str) -> Vec<Value> {
    std::fs::read_to_string(dir.join(name))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

pub fn events<'a>(lines: &'a [Value], event: &str) -> Vec<&'a Value> {
    lines.iter().filter(|l| l["event"] == event).collect()
}

pub fn adapters(codex_timeout: Duration, agy_timeout: Duration) -> (Arc<Job>, Adapters) {
    let job = Arc::new(Job::new().expect("job object"));
    let versions = Arc::new(VersionCache::new());
    let mut codex = CodexReader::new(job.clone(), versions.clone());
    codex.timeout = codex_timeout;
    let mut agy = AgyReader::new(job.clone(), versions);
    agy.timeout = agy_timeout;
    (job, Adapters { codex, agy })
}

/// A Codex `account/read` result.
pub fn account(
    email: &str,
    workspace: Option<&str>,
    user_id: Option<&str>,
    acct: Option<&str>,
) -> Value {
    let mut v = serde_json::json!({
        "account": { "type": "chatgpt", "email": email, "planType": "team", "workspaceName": workspace },
        "requiresOpenaiAuth": true,
    });
    if let Some(u) = user_id {
        v["userId"] = u.into();
    }
    if let Some(a) = acct {
        v["workspaceRouting"] = serde_json::json!({
            "chatgptAccountId": a, "backendOrigin": "https://chatgpt.com", "accountRoutingOverride": "NO_CONSTRAINT"
        });
    }
    v
}

/// A Codex `account/rateLimits/read` result with both windows.
pub fn limits(used_5h: i64, used_week: i64) -> Value {
    serde_json::json!({
        "ordinaryUsageAllowed": true,
        "rateLimits": {
            "primary": { "usedPercent": used_5h, "windowDurationMins": 300, "resetsAt": "$now+6000" },
            "secondary": { "usedPercent": used_week, "windowDurationMins": 10080, "resetsAt": "$now+500000" },
            "rateLimitReachedType": null, "spendControlReached": false, "planType": "team"
        },
        "rateLimitResetCredits": { "availableCount": 0, "credits": [] }
    })
}

/// An `agy usage --json` document with the given groups of `(window, fraction, reset_time)`.
/// One bucket: `(window, remaining_fraction, reset_time)`.
pub type Bucket<'a> = (&'a str, f64, Option<&'a str>);

pub fn usage(groups: &[(&str, &[Bucket])]) -> Value {
    serde_json::json!({
        "conversation_id": "", "status": "SUCCESS", "response": "",
        "command": { "name": "usage", "data": { "groups": groups.iter().map(|(name, buckets)| serde_json::json!({
            "name": name,
            "buckets": buckets.iter().map(|(w, f, r)| {
                let mut b = serde_json::json!({ "id": format!("{name}-{w}"), "window": w, "remaining_fraction": f });
                if let Some(r) = r { b["reset_time"] = (*r).into(); }
                b
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>() }}
    })
}

pub fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}
