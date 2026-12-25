//! Shared by `fake-codex` and `fake-agy` (included with `#[path]`): scenario loading, `$now`
//! templates, invocation counters, the event log, latency distributions and child spawning.

#![allow(dead_code)]

use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The provider's clock: the real one plus the seconds in `<exe>.clock`, which a test with a fake
/// clock writes.
pub fn now_secs() -> i64 {
    let offset = std::env::current_exe()
        .ok()
        .and_then(|e| std::fs::read_to_string(e.with_extension("clock")).ok())
        .and_then(|t| t.trim().parse::<i64>().ok())
        .unwrap_or(0);
    offset
        + SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
}

/// `YYYY-MM-DDThh:mm:ssZ`.
pub fn rfc3339(t: i64) -> String {
    let (days, s) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// One scripted wake request (`codex exec`, `agy -p`). The scenario's `wake`:
/// `{ms, exit, message, hang, after}`. `after` replaces top-level keys of the scenario file before
/// the reply, i.e. the provider counted the request; `$wake+N` in it becomes a fixed epoch second
/// and `$wakeIso+N` a fixed RFC 3339 time. Returns the message; default `OK`, exit 0.
pub fn wake(
    dir: Option<&Path>,
    scenario_file: &str,
    log_name: &str,
    args: &[String],
    scenario: &Value,
) -> (String, i32) {
    let cwd_empty = std::env::current_dir()
        .and_then(std::fs::read_dir)
        .is_ok_and(|mut d| d.next().is_none());
    log(
        dir,
        log_name,
        serde_json::json!({ "event": "wake", "args": args, "cwdEmpty": cwd_empty }),
    );
    let w = scenario.get("wake").cloned().unwrap_or(Value::Null);
    std::thread::sleep(Duration::from_millis(
        w.get("ms").and_then(Value::as_u64).unwrap_or(0),
    ));
    if let (Some(Value::Object(after)), Some(d)) = (w.get("after"), dir)
        && let Value::Object(mut s) = scenario.clone()
    {
        for (k, v) in after {
            s.insert(k.clone(), expand_as(v, now_secs(), "$wake"));
        }
        let _ = std::fs::write(d.join(scenario_file), Value::Object(s).to_string());
    }
    if w.get("hang").and_then(Value::as_bool) == Some(true) {
        hang();
    }
    (
        w.get("message")
            .and_then(Value::as_str)
            .unwrap_or("OK")
            .to_string(),
        w.get("exit").and_then(Value::as_i64).unwrap_or(0) as i32,
    )
}

pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// The directory the fake may write its log and counter to: the profile directory only when it
/// holds the scenario file (or `env_var` is set). A fake run against a real profile without a
/// scenario never writes anything there.
pub fn state_dir(env_var: &str, profile: Option<&Path>, file_name: &str) -> Option<PathBuf> {
    let p = profile?;
    (std::env::var_os(env_var).is_some() || p.join(file_name).is_file()).then(|| p.to_path_buf())
}

/// Loads the scenario: `env_var` names a file, else `<profile>/<file_name>`, else `{}`.
pub fn load_scenario(env_var: &str, profile: Option<&Path>, file_name: &str) -> Value {
    let path = std::env::var_os(env_var)
        .map(PathBuf::from)
        .or_else(|| profile.map(|p| p.join(file_name)));
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| Value::Object(Default::default()))
}

/// The version line: the scenario's `version`, else `<exe>.version` next to the executable (tests
/// copy the fake to a new path to simulate another binary), else `default`.
pub fn version_line(scenario: &Value, default: &str) -> String {
    if let Some(v) = scenario.get("version").and_then(Value::as_str) {
        return v.to_string();
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| std::fs::read_to_string(e.with_extension("version")).ok())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| default.to_string())
}

/// Increments and returns the invocation counter stored next to the scenario (1-based).
pub fn next_invocation(dir: Option<&Path>, name: &str) -> u64 {
    let Some(dir) = dir else { return 1 };
    let path = dir.join(name);
    let n = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| t.trim().parse::<u64>().ok())
        .unwrap_or(0)
        + 1;
    let _ = std::fs::write(&path, n.to_string());
    n
}

/// Appends one JSON line to the log next to the scenario.
pub fn log(dir: Option<&Path>, name: &str, mut event: Value) {
    let Some(dir) = dir else { return };
    if let Value::Object(m) = &mut event {
        m.insert("pid".into(), std::process::id().into());
        m.insert("tMs".into(), Value::from(now_ms() as u64));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
    {
        // One write for the whole line: `writeln!` would write it in pieces, and a process killed
        // in between would spoil the next process's line too.
        let _ = f.write_all(format!("{event}\n").as_bytes());
    }
}

/// Replaces string values `$now`, `$now+N`, `$now-N` with integer epoch seconds, and `$nowIso±N`
/// with RFC 3339 text.
pub fn expand(v: &Value, now: i64) -> Value {
    expand_as(v, now, "$now")
}

fn expand_as(v: &Value, now: i64, name: &str) -> Value {
    match v {
        Value::String(s) if s.starts_with(name) => {
            let rest = &s[name.len()..];
            let (iso, rest) = match rest.strip_prefix("Iso") {
                Some(r) => (true, r),
                None => (false, rest),
            };
            let off = if rest.is_empty() {
                Some(0)
            } else {
                rest.parse::<i64>().ok()
            };
            match off {
                None => v.clone(),
                Some(o) if iso => Value::from(rfc3339(now + o)),
                Some(o) => Value::from(now + o),
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| expand_as(x, now, name)).collect()),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| (k.clone(), expand_as(x, now, name)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// A value or a sequence: arrays wrapped as `{"sequence": [...]}` are indexed by invocation
/// (1-based; the last entry repeats).
pub fn pick_sequence(v: &Value, invocation: u64) -> Value {
    match v.get("sequence").and_then(Value::as_array) {
        Some(seq) if !seq.is_empty() => {
            let i = (invocation.saturating_sub(1) as usize).min(seq.len() - 1);
            seq[i].clone()
        }
        _ => v.clone(),
    }
}

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Latency of one call: `{"dist":"fixed","ms":N}` or `{"dist":"lognormal","p50Ms":..,"p95Ms":..,
/// "seed":..}`. Deterministic per (seed, invocation, call).
pub fn latency(spec: Option<&Value>, invocation: u64, call: u64) -> Duration {
    let Some(spec) = spec else {
        return Duration::ZERO;
    };
    let f = |k: &str| spec.get(k).and_then(Value::as_f64);
    match spec.get("dist").and_then(Value::as_str) {
        Some("fixed") => Duration::from_millis(f("ms").unwrap_or(0.0) as u64),
        Some("lognormal") => {
            let (p50, p95) = (f("p50Ms").unwrap_or(0.0), f("p95Ms").unwrap_or(0.0));
            if p50 <= 0.0 || p95 <= 0.0 {
                return Duration::ZERO;
            }
            let seed = spec.get("seed").and_then(Value::as_u64).unwrap_or(0);
            let a = splitmix(seed ^ invocation.wrapping_mul(0x1000_0001) ^ call);
            let b = splitmix(a);
            let u1 = ((a >> 11) as f64 + 1.0) / (1u64 << 53) as f64;
            let u2 = (b >> 11) as f64 / (1u64 << 53) as f64;
            let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
            let sigma = (p95.ln() - p50.ln()) / 1.644_853_6;
            Duration::from_millis((p50.ln() + sigma * z).exp() as u64)
        }
        _ => Duration::ZERO,
    }
}

/// Sleeps forever (a hang fault).
pub fn hang() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

/// Starts a grandchild (`<self> __sleep`) that outlives nothing: it is in the caller's job, so
/// closing the job kills it. Logs its pid.
pub fn spawn_sleeper(dir: Option<&Path>, log_name: &str) {
    if let Ok(exe) = std::env::current_exe()
        && let Ok(child) = std::process::Command::new(exe)
            .arg("__sleep")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    {
        log(
            dir,
            log_name,
            serde_json::json!({ "event": "grandchild", "child": child.id() }),
        );
    }
}
