//! Test double for `agy` (PLAN 5.1 §4): `--version`, `login --status`, `usage --json`.
//!
//! The scenario is `$FAKE_AGY_SCENARIO`, else `$USERPROFILE/fake-agy.json`, so each profile
//! directory answers for itself. Keys (all optional):
//! - `version`: the `--version` output (default `1.6.2`).
//! - `email`: the signed-in account; `null` = not signed in. `loginStatus`: `{stdout, exit}`
//!   overrides the status output verbatim.
//! - `usage`: the JSON document printed by `usage --json` (or `{"sequence": [...]}` by invocation);
//!   `usageRaw`: a raw string printed instead; `usageExit`: its exit code;
//!   `usageStderr`: a line printed to stderr.
//! - `faults`: `usage` / `login` → `{"kind": "hang" | "malformed" | "truncate" | "exit"}` (or a
//!   sequence).
//!
//! Two login stores (A2, C11/V10): with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` the login and the
//! scenario belong to `USERPROFILE`. Without the variable there is one shared default login,
//! whatever `USERPROFILE` is: the directory named by `<exe>.default-store` next to the binary (or
//! `$FAKE_AGY_DEFAULT_STORE`). Without either, `USERPROFILE` stands for the default login.
//! `login` (interactive) follows the scenario's `interactive`, else `<exe>.login.json`:
//! `{email, ms, exit, stdout, stderr}`; `email` **replaces** the login of the active store.
//!
//! More keys:
//! - `wake`: what `agy -p` does (see `common::wake`). `$nowIso+N` in `usage` is a sliding time.
//! - `email` may be a sequence, advanced by each `login --status` (an identity switch mid-read).
//! - `<exe>.leak` next to the binary: an e-mail that every isolated store without a login of its
//!   own reports as signed in (a folder that is not empty before Add, T56 `PROFILE`).
//! - `latency`: as for `fake-codex`; `latencyOn`: the one command delayed, such as `usage`. `spawnChild`: start a sleeping grandchild.
//!
//! Every invocation is logged to `$USERPROFILE/fake-agy.log` with its arguments.

#[path = "../../fake-codex/src/common.rs"]
mod common;

use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;

const ISOLATION_VAR: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";
/// Written by `login`: the store's current email, over the scenario's `email`.
const LOGIN_FILE: &str = "fake-agy.login";

/// The directory whose login this run sees.
fn active_store() -> Option<PathBuf> {
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if std::env::var(ISOLATION_VAR).as_deref() == Ok("true") {
        return profile;
    }
    std::env::var_os("FAKE_AGY_DEFAULT_STORE")
        .map(PathBuf::from)
        .or_else(|| {
            let e = std::env::current_exe().ok()?;
            let t = std::fs::read_to_string(e.with_extension("default-store")).ok()?;
            Some(PathBuf::from(t.trim()))
        })
        .or(profile)
}

const LOG: &str = "fake-agy.log";

fn default_usage() -> Value {
    json!({
        "conversation_id": "", "status": "SUCCESS", "response": "",
        "command": { "name": "usage", "data": { "groups": [
            { "name": "Gemini Models", "buckets": [
                { "id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.5, "reset_time": "2026-12-28T00:00:00Z" },
                { "id": "gemini-5h", "window": "5h", "remaining_fraction": 1 }
            ]}
        ]}}
    })
}

fn apply_fault(scenario: &Value, which: &str, invocation: u64, dir: Option<&std::path::Path>) {
    let Some(f) = scenario
        .get("faults")
        .and_then(|f| f.get(which))
        .map(|f| pick_sequence(f, invocation))
        .filter(|f| !f.is_null())
    else {
        return;
    };
    log(
        dir,
        LOG,
        json!({ "event": "fault", "which": which, "fault": f }),
    );
    match f.get("kind").and_then(Value::as_str) {
        Some("hang") => hang(),
        Some("malformed") => {
            println!("{{\"status\":\"SUCCESS\",\"command\":{{\"data\":");
            std::process::exit(0);
        }
        Some("truncate") => {
            print!("{{\"conversation_id\":\"\",\"sta");
            std::process::exit(0);
        }
        Some("exit") => {
            std::process::exit(f.get("code").and_then(Value::as_i64).unwrap_or(1) as i32)
        }
        _ => {}
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let profile = active_store();
    let isolated = std::env::var(ISOLATION_VAR).ok();
    let scenario = load_scenario("FAKE_AGY_SCENARIO", profile.as_deref(), "fake-agy.json");
    // What an interactive `login` does in a store that has no scenario yet: `<exe>.login.json`.
    let login_script: Value = std::env::current_exe()
        .ok()
        .and_then(|e| std::fs::read_to_string(e.with_extension("login.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let state = state_dir("FAKE_AGY_SCENARIO", profile.as_deref(), "fake-agy.json");
    let dir = state.as_deref();
    let dir = dir.or(profile.as_deref().filter(|p| p.join(LOGIN_FILE).is_file()));
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    if argv.first() == Some(&"__sleep") {
        hang();
    }
    // One counter per command, so a `usage` sequence advances once per `usage --json`.
    let command = argv
        .first()
        .copied()
        .unwrap_or("none")
        .trim_start_matches('-');
    let command = if argv == ["login"] {
        "interactive"
    } else {
        command
    };
    let invocation = next_invocation(dir, &format!("fake-agy.{command}.count"));
    log(
        dir,
        LOG,
        json!({ "event": "start", "args": args, "invocation": invocation, "isolated": isolated }),
    );
    if argv.first() == Some(&"usage")
        && scenario.get("spawnChild").and_then(Value::as_bool) == Some(true)
    {
        spawn_sleeper(dir, LOG);
    }
    if scenario
        .get("latencyOn")
        .and_then(Value::as_str)
        .is_none_or(|c| c == command)
    {
        std::thread::sleep(latency(scenario.get("latency"), invocation, 1));
    }
    match argv.as_slice() {
        ["--version"] => println!("{}", version_line(&scenario, "1.6.2")),
        ["login", "--status"] => {
            apply_fault(&scenario, "login", invocation, dir);
            if let Some(ls) = scenario.get("loginStatus") {
                print!("{}", ls.get("stdout").and_then(Value::as_str).unwrap_or(""));
                std::process::exit(ls.get("exit").and_then(Value::as_i64).unwrap_or(0) as i32);
            }
            if let Some(e) = profile
                .as_deref()
                .and_then(|p| std::fs::read_to_string(p.join(LOGIN_FILE)).ok())
            {
                println!("Signed in as {} (Google OAuth).", e.trim());
                return;
            }
            // A profile that looks signed in before any login (T56 `PROFILE`): `<exe>.leak`
            // holds the e-mail every isolated store without a login of its own reports.
            if isolated.is_some()
                && dir.is_none()
                && let Some(e) = std::env::current_exe()
                    .ok()
                    .and_then(|e| std::fs::read_to_string(e.with_extension("leak")).ok())
            {
                println!("Signed in as {} (Google OAuth).", e.trim());
                return;
            }
            let signed_out = isolated.is_some() && dir.is_none();
            let email = scenario
                .get("email")
                .map(|e| pick_sequence(e, invocation))
                .or(signed_out.then_some(Value::Null));
            match email.as_ref() {
                Some(Value::Null) => {
                    println!("Not logged in.");
                    std::process::exit(1);
                }
                e => println!(
                    // The format of agy 1.6.2 (V1 fixture agy/1.6.2/5h-weekly/default-login).
                    "Signed in as {} (Google OAuth).",
                    e.and_then(Value::as_str)
                        .unwrap_or("user-1@example.invalid")
                ),
            }
        }
        ["login"] => {
            let script = scenario.get("interactive").cloned().unwrap_or(login_script);
            let ms = script.get("ms").and_then(Value::as_u64).unwrap_or(0);
            std::thread::sleep(std::time::Duration::from_millis(ms));
            if let Some(out) = script.get("stdout").and_then(Value::as_str) {
                println!("{out}");
            }
            if let Some(e) = script.get("stderr").and_then(Value::as_str) {
                eprintln!("{e}");
            }
            if let (Some(email), Some(p)) = (
                script.get("email").and_then(Value::as_str),
                profile.as_deref(),
            ) {
                let _ = std::fs::create_dir_all(p.join(".gemini").join("antigravity-cli"));
                let _ = std::fs::write(p.join(LOGIN_FILE), email);
            }
            // A login that ignored the isolation variable: the shared default changes too.
            if let (Some(email), Some(p)) = (
                script.get("alsoDefault").and_then(Value::as_str),
                script.get("defaultStore").and_then(Value::as_str),
            ) {
                let _ = std::fs::write(PathBuf::from(p).join(LOGIN_FILE), email);
            }
            std::process::exit(script.get("exit").and_then(Value::as_i64).unwrap_or(0) as i32);
        }
        ["usage", "--json"] => {
            apply_fault(&scenario, "usage", invocation, dir);
            if let Some(e) = scenario.get("usageStderr").and_then(Value::as_str) {
                eprintln!("{e}");
            }
            if let Some(raw) = scenario.get("usageRaw").and_then(Value::as_str) {
                print!("{raw}");
            } else {
                let doc = scenario
                    .get("usage")
                    .map(|u| expand(&pick_sequence(u, invocation), now_secs()))
                    .unwrap_or_else(default_usage);
                println!("{doc}");
            }
            std::process::exit(
                scenario
                    .get("usageExit")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
            );
        }
        ["-p", ..] => {
            let (message, exit) = wake(dir, "fake-agy.json", LOG, &args, &scenario);
            println!("{message}");
            std::process::exit(exit);
        }
        _ => {
            eprintln!("fake-agy: unsupported arguments {args:?}");
            std::process::exit(2);
        }
    }
}
