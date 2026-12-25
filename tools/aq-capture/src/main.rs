//! `aq-capture`: one read-only V1 capture against a real CLI (PLAN 5.1 M2, §3 V1).
//!
//! ```text
//! aq-capture codex --binary <codex.exe> --codex-home <dir> --fixtures <dir> --name <name> [--two-read]
//! aq-capture agy   --binary <agy.exe>   --profile <dir>    --fixtures <dir> --name <name> [--two-read]
//! aq-capture agy   --binary <agy.exe>   --default-login    --fixtures <dir> --name <name> [--two-read]
//! ```
//!
//! `agy` has two kinds of run (SPEC 5.4 §3.2): `--profile` sets `USERPROFILE` to the directory and
//! `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`, and is refused on a version that is not
//! isolation-verified (only `--version` was run then); `--default-login` keeps the real
//! `USERPROFILE` and removes the variable. A profile directory equal to the real home is refused.
//!
//! Calls only `--version`, `app-server` with `initialize` / `account/read` (`refreshToken: false`)
//! / `account/rateLimits/read`, `agy login --status` and `agy usage --json` (the Codex client
//! refuses anything else). Raw output stays in memory: only the **sanitized** fixture is written,
//! and the written files are checked again; on any finding the fixture directory is removed and
//! the tool exits 1. It prints one sanitized JSON summary line for the run record.

use aq_providers::agy::{AgyRead, AgyReader, AgyRun, AgyTarget, ISOLATION_VAR};
use aq_providers::codex::{CodexRead, CodexReader, CodexTarget};
use aq_providers::fixtures::{self, golden_bytes};
use aq_providers::idle::{CODEX_MIN_GAP, agy_two_read, codex_two_read};
use aq_providers::job::Job;
use aq_providers::sanitize::{Sanitizer, check};
use aq_providers::time::now_epoch;
use aq_providers::version::VersionCache;
use aq_providers::{Cancel, ReadError};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Args {
    cli: String,
    binary: PathBuf,
    profile: PathBuf,
    fixtures: PathBuf,
    name: String,
    two_read: bool,
    default_login: bool,
}

fn usage() -> ! {
    eprintln!(
        "usage: aq-capture codex|agy --binary <exe> --codex-home|--profile <dir> (agy: or --default-login) --fixtures <dir> --name <name> [--two-read]"
    );
    std::process::exit(2)
}

fn parse() -> Args {
    let mut it = std::env::args().skip(1);
    let cli = it.next().unwrap_or_else(|| usage());
    let (mut binary, mut profile, mut fixtures, mut name, mut two_read) =
        (None, None, None, None, false);
    let mut default_login = false;
    while let Some(a) = it.next() {
        match a.as_str() {
            "--binary" => binary = it.next().map(PathBuf::from),
            "--codex-home" | "--profile" => profile = it.next().map(PathBuf::from),
            "--fixtures" => fixtures = it.next().map(PathBuf::from),
            "--name" => name = it.next(),
            "--two-read" => two_read = true,
            "--default-login" => default_login = true,
            _ => usage(),
        }
    }
    let name = name.unwrap_or_else(|| usage());
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        eprintln!("--name must match [a-z0-9-]+");
        std::process::exit(2);
    }
    if cli != "codex" && cli != "agy" {
        usage();
    }
    let real_home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if default_login {
        if cli != "agy" || profile.is_some() {
            usage();
        }
        profile = real_home;
    } else if cli == "agy"
        && let (Some(p), Some(h)) = (&profile, &real_home)
        && std::fs::canonicalize(p).ok() == std::fs::canonicalize(h).ok()
    {
        eprintln!("--profile is the real USERPROFILE: use --default-login");
        std::process::exit(2);
    }
    Args {
        cli,
        binary: binary.unwrap_or_else(|| usage()),
        profile: profile.unwrap_or_else(|| usage()),
        fixtures: fixtures.unwrap_or_else(|| usage()),
        name,
        two_read,
        default_login,
    }
}

fn write_json(dir: &Path, name: &str, v: &Value) {
    let mut t = serde_json::to_string_pretty(v).expect("json");
    t.push('\n');
    std::fs::write(dir.join(name), t).expect("write fixture file");
}

/// Re-checks every written file; on any finding removes the directory and exits 1.
fn verify_or_remove(dir: &Path, allowed: &[String]) -> usize {
    let mut n = 0;
    let mut findings = Vec::new();
    for e in std::fs::read_dir(dir).expect("fixture dir") {
        let p = e.expect("entry").path();
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        for f in check(&text, allowed) {
            findings.push(format!("{}: {f}", p.file_name().unwrap().to_string_lossy()));
        }
        n += 1;
    }
    if !findings.is_empty() {
        let _ = std::fs::remove_dir_all(dir);
        eprintln!("sanitization check failed; nothing kept:");
        for f in findings {
            eprintln!("  {f}");
        }
        std::process::exit(1);
    }
    n
}

fn fail(cli: &str, e: &ReadError, ms: u128) -> ! {
    let mut s = Sanitizer::new().with_environment();
    println!(
        "{}",
        json!({ "cli": cli, "attemptStatus": e.attempt_status(), "error": s.text(&e.to_string()), "durationMs": ms as u64 })
    );
    std::process::exit(3);
}

fn capture_codex(a: &Args, rt: &tokio::runtime::Runtime, job: Arc<Job>) {
    let reader = CodexReader::new(job, Arc::new(VersionCache::new()));
    let target = CodexTarget {
        binary: a.binary.clone(),
        codex_home: a.profile.clone(),
    };
    let t0 = Instant::now();
    let (read, second, verdict): (CodexRead, Option<CodexRead>, Option<String>) = if a.two_read {
        let gap = CODEX_MIN_GAP + Duration::from_secs(2);
        match rt.block_on(codex_two_read(&reader, &target, 1, gap, &Cancel::new())) {
            Ok(p) => (p.first, Some(p.second), Some(format!("{:?}", p.verdict))),
            Err(e) => fail("codex", &e, t0.elapsed().as_millis()),
        }
    } else {
        match rt.block_on(reader.read(&a.binary, &a.profile, &Cancel::new())) {
            Ok(r) => (r, None, None),
            Err(e) => fail("codex", &e, t0.elapsed().as_millis()),
        }
    };
    let ms = t0.elapsed().as_millis();
    let version = read.observation.cli_version.clone();
    let mut s = Sanitizer::new()
        .with_environment()
        .with_literal(&a.profile.to_string_lossy(), "<CODEX_HOME>");
    let dir = a.fixtures.join("codex").join(&version).join(&a.name);
    std::fs::create_dir_all(&dir).expect("fixture dir");
    write_json(&dir, "initialize.json", &s.json(&read.raw.initialize));
    write_json(&dir, "account-read.json", &s.json(&read.raw.account));
    write_json(
        &dir,
        "rate-limits-read.json",
        &s.json(&read.raw.rate_limits),
    );
    write_json(
        &dir,
        "notifications.json",
        &s.json(&Value::from(read.raw.notifications.clone())),
    );
    let binary_name = a
        .binary
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    write_json(
        &dir,
        "meta.json",
        &json!({
            "source": "real",
            "cli": "codex",
            "cliVersion": version,
            "binary": binary_name,
            "capturedAt": aq_core::contract::rfc3339(now_epoch()),
            "calls": ["--version", "app-server: initialize", "initialized", "account/read {refreshToken:false}", "account/rateLimits/read"],
            "redactions": s.report,
        }),
    );
    let doc = fixtures::codex_doc(&dir)
        .expect("fixture readable")
        .expect("sanitized fixture maps");
    std::fs::write(dir.join("unit.json"), golden_bytes(&doc)).expect("golden");
    let files = verify_or_remove(&dir, &[]);
    let second_doc = second.map(|r| s.json(&r.observation.doc()));
    println!(
        "{}",
        json!({
            "cli": "codex", "cliVersion": version, "attemptStatus": "ok", "durationMs": ms as u64,
            "fixture": format!("codex/{}/{}", version, a.name), "files": files,
            "unit": doc, "twoRead": verdict, "secondRead": second_doc,
            "notifications": read.raw.notifications.iter().filter_map(|n| n.get("method").cloned()).collect::<Vec<_>>(),
        })
    );
}

fn capture_agy(a: &Args, rt: &tokio::runtime::Runtime, job: Arc<Job>) {
    let reader = AgyReader::new(job, Arc::new(VersionCache::new()));
    let target = if a.default_login {
        AgyTarget::default_login(&a.binary, &a.profile)
    } else {
        AgyTarget::profile(&a.binary, &a.profile, None)
    };
    let t0 = Instant::now();
    let (read, second, verdicts): (AgyRead, Option<AgyRead>, Option<Value>) = if a.two_read {
        // Two reads; the verdict per group is computed from the same pair.
        let first = rt
            .block_on(agy_two_read(
                &reader,
                &target,
                "",
                1,
                Duration::from_secs(12),
                &Cancel::new(),
            ))
            .unwrap_or_else(|e| fail("agy", &e, t0.elapsed().as_millis()));
        let v: Vec<Value> = first
            .first
            .observation
            .groups
            .iter()
            .map(|g| {
                let p = g.idle_read(first.first_at, 1);
                let c = first
                    .second
                    .observation
                    .group(&g.name)
                    .and_then(|x| x.idle_read(first.second_at, 1));
                let verdict = match (p, c) {
                    (p, Some(c)) => format!("{:?}", aq_core::idle::agy_idle(p.as_ref(), &c)),
                    _ => "Active".into(),
                };
                json!({ "group": g.name, "verdict": verdict })
            })
            .collect();
        (first.first, Some(first.second), Some(Value::from(v)))
    } else {
        let r = rt
            .block_on(reader.read(&target, &Cancel::new()))
            .unwrap_or_else(|e| fail("agy", &e, t0.elapsed().as_millis()));
        (r, None, None)
    };
    let ms = t0.elapsed().as_millis();
    let version = read.observation.cli_version.clone();
    let mut s = Sanitizer::new()
        .with_environment()
        .with_literal(&a.profile.to_string_lossy(), "<USERPROFILE>");
    let usage: Value = serde_json::from_str(read.raw.usage_stdout.trim()).unwrap_or(Value::Null);
    let shape = fixtures::agy_shape(&usage);
    let dir = a
        .fixtures
        .join("agy")
        .join(&version)
        .join(shape)
        .join(&a.name);
    std::fs::create_dir_all(&dir).expect("fixture dir");
    std::fs::write(
        dir.join("login-status.txt"),
        s.text(&read.raw.status_stdout),
    )
    .expect("write");
    write_json(&dir, "usage.json", &s.json(&usage));
    let binary_name = a
        .binary
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    write_json(
        &dir,
        "meta.json",
        &json!({
            "source": "real",
            "cli": "agy",
            "cliVersion": version,
            "binary": binary_name,
            "shape": shape,
            "loginStatusExit": read.raw.status_exit,
            "usageExit": read.raw.usage_exit,
            "capturedAt": aq_core::contract::rfc3339(now_epoch()),
            "run": match &target.run {
                AgyRun::DefaultLogin { .. } => json!({ "kind": "default-login", "removed": ISOLATION_VAR }),
                AgyRun::Profile { .. } => json!({ "kind": "profile", "set": format!("{ISOLATION_VAR}=true") }),
            },
            "calls": ["--version", "login --status", "usage --json", "login --status"],
            "redactions": s.report,
        }),
    );
    let doc = fixtures::agy_doc(&dir)
        .expect("fixture readable")
        .expect("sanitized fixture maps");
    let key = doc["key"]
        .as_str()
        .unwrap_or_default()
        .trim_start_matches("Antigravity:agy-")
        .to_string();
    std::fs::write(dir.join("unit.json"), golden_bytes(&doc)).expect("golden");
    let files = verify_or_remove(&dir, &[key]);
    println!(
        "{}",
        json!({
            "cli": "agy", "cliVersion": version, "attemptStatus": "ok", "durationMs": ms as u64,
            "fixture": format!("agy/{}/{}/{}", version, shape, a.name), "files": files,
            "shape": shape, "unit": doc, "twoRead": verdicts,
            "secondReadGroups": second.map(|r| r.observation.groups.len()),
        })
    );
}

fn main() {
    let a = parse();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let job = Arc::new(Job::new().expect("job object"));
    match a.cli.as_str() {
        "codex" => capture_codex(&a, &rt, job.clone()),
        _ => capture_agy(&a, &rt, job.clone()),
    }
    drop(job);
    rt.shutdown_background();
}
