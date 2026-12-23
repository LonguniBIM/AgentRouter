//! Test double for `agy` (PLAN 5.1 §4): `--version`, `login --status`, `usage --json`.
//!
//! The scenario is `$FAKE_AGY_SCENARIO`, else `$USERPROFILE/fake-agy.json`, so each profile
//! directory answers for itself. Keys (all optional):
//! - `version`: the `--version` output (default `1.6.2`).
//! - `email`: the signed-in account; `null` = not signed in. `loginStatus`: `{stdout, exit}`
//!   overrides the status output verbatim.
//! - `usage`: the JSON document printed by `usage --json` (or `{"sequence": [...]}` by invocation);
//!   `usageRaw`: a raw string printed instead; `usageExit`: its exit code.
//! - `faults`: `usage` / `login` → `{"kind": "hang" | "malformed" | "truncate" | "exit"}` (or a
//!   sequence).
//! - `latency`: as for `fake-codex`. `spawnChild`: start a sleeping grandchild.
//!
//! Every invocation is logged to `$USERPROFILE/fake-agy.log` with its arguments.

#[path = "../../fake-codex/src/common.rs"]
mod common;

use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;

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
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let scenario = load_scenario("FAKE_AGY_SCENARIO", profile.as_deref(), "fake-agy.json");
    let state = state_dir("FAKE_AGY_SCENARIO", profile.as_deref(), "fake-agy.json");
    let dir = state.as_deref();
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
    let invocation = next_invocation(dir, &format!("fake-agy.{command}.count"));
    log(
        dir,
        LOG,
        json!({ "event": "start", "args": args, "invocation": invocation }),
    );
    if argv.first() == Some(&"usage")
        && scenario.get("spawnChild").and_then(Value::as_bool) == Some(true)
    {
        spawn_sleeper(dir, LOG);
    }
    std::thread::sleep(latency(scenario.get("latency"), invocation, 1));
    match argv.as_slice() {
        ["--version"] => println!("{}", version_line(&scenario, "1.6.2")),
        ["login", "--status"] => {
            apply_fault(&scenario, "login", invocation, dir);
            if let Some(ls) = scenario.get("loginStatus") {
                print!("{}", ls.get("stdout").and_then(Value::as_str).unwrap_or(""));
                std::process::exit(ls.get("exit").and_then(Value::as_i64).unwrap_or(0) as i32);
            }
            match scenario.get("email") {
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
        ["usage", "--json"] => {
            apply_fault(&scenario, "usage", invocation, dir);
            if let Some(raw) = scenario.get("usageRaw").and_then(Value::as_str) {
                print!("{raw}");
            } else {
                let doc = scenario
                    .get("usage")
                    .map(|u| pick_sequence(u, invocation))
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
        _ => {
            eprintln!("fake-agy: unsupported arguments {args:?}");
            std::process::exit(2);
        }
    }
}
