//! Test double for `codex` (PLAN 5.1 §4): `--version` and `app-server` (JSON-RPC 2.0 over stdio).
//!
//! The scenario is `$FAKE_CODEX_SCENARIO`, else `$CODEX_HOME/fake-codex.json`, so each profile
//! directory can answer differently. Keys (all optional):
//! - `version`: the `--version` line (default `codex-cli 0.179.0`).
//! - `responses`: method → result; `{"sequence": [...]}` varies by invocation. String values
//!   `$now`, `$now+N`, `$now-N` become epoch seconds at reply time (sliding `resetsAt`).
//! - `faults`: method → `{"kind": "hang" | "malformed" | "truncate" | "exit" | "error", ...}`;
//!   `{"sequence": [...]}` varies by invocation (`null` = no fault).
//! - `latency`: `{"dist": "fixed", "ms"}` or `{"dist": "lognormal", "p50Ms", "p95Ms", "seed"}`.
//!   `latencyOn`: the one method that is delayed (default: every call).
//! - `notifications`: sent after `initialize` (unknown ones included).
//! - `wake`: what `codex exec` does (see `common::wake`).
//! - `spawnChild`: start a sleeping grandchild (for Job Object tests).
//! - `login` (interactive, for Add): follows `<exe>.login.json` next to the binary:
//!   `{ms, exit, stderr, scenario}`; `scenario` becomes this `CODEX_HOME`'s `fake-codex.json`, and
//!   an empty `auth.json` is created.
//!
//! - `FAKE_CODEX_ECHO` (environment): the shim-forwarding echo mode of `echo.rs` (V6b).
//!
//! Every start and call is logged to `$CODEX_HOME/fake-codex.log`; the invocation counter lives in
//! `$CODEX_HOME/fake-codex.count`. Unscripted methods (including
//! `account/rateLimitResetCredit/consume`) are logged and answered with an error.

#[path = "common.rs"]
mod common;
mod echo;

use common::*;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;

const LOG: &str = "fake-codex.log";

fn default_responses() -> Value {
    json!({
        "initialize": { "userAgent": "fake-codex/0.179.0" },
        "account/read": {
            "account": { "type": "chatgpt", "email": "user-1@example.invalid", "planType": "plus", "workspaceName": null },
            "userId": "user-0001",
            "requiresOpenaiAuth": true,
            "workspaceRouting": { "chatgptAccountId": "acct-0001", "backendOrigin": "https://chatgpt.com", "accountRoutingOverride": "NO_CONSTRAINT" }
        },
        "model/list": { "data": [
            { "id": "fake-large", "model": "fake-large", "hidden": false, "isDefault": true,
              "displayName": "Large", "description": "", "defaultReasoningEffort": "medium",
              "supportedReasoningEfforts": [{ "reasoningEffort": "medium", "description": "" }] },
            { "id": "fake-mini", "model": "fake-mini", "hidden": false, "isDefault": false,
              "displayName": "Mini", "description": "", "defaultReasoningEffort": "medium",
              "supportedReasoningEfforts": [
                  { "reasoningEffort": "medium", "description": "" },
                  { "reasoningEffort": "low", "description": "" }] }
        ], "nextCursor": null },
        "account/rateLimits/read": {
            "ordinaryUsageAllowed": true,
            "rateLimits": {
                "primary": { "usedPercent": 25, "windowDurationMins": 300, "resetsAt": "$now+6000" },
                "secondary": { "usedPercent": 46, "windowDurationMins": 10080, "resetsAt": "$now+500000" },
                "rateLimitReachedType": null, "spendControlReached": false, "planType": "plus"
            },
            "rateLimitResetCredits": { "availableCount": 0, "credits": [] }
        }
    })
}

fn main() {
    // V6b: `FAKE_CODEX_ECHO` (see `echo.rs`) takes over before anything else.
    if let Some(mode) = std::env::var_os("FAKE_CODEX_ECHO").filter(|v| !v.is_empty()) {
        echo::run(&mode.to_string_lossy());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = std::env::var_os("CODEX_HOME").map(PathBuf::from);
    let scenario = load_scenario("FAKE_CODEX_SCENARIO", home.as_deref(), "fake-codex.json");
    let state = state_dir("FAKE_CODEX_SCENARIO", home.as_deref(), "fake-codex.json");
    let dir = state.as_deref();
    match args.first().map(String::as_str) {
        Some("--version") => {
            log(dir, LOG, json!({ "event": "version" }));
            println!("{}", version_line(&scenario, "codex-cli 0.179.0"));
        }
        Some("app-server") => app_server(dir, &scenario),
        Some("login") => login(home.as_deref()),
        Some("exec") => {
            let (message, exit) = wake(dir, "fake-codex.json", LOG, &args, &scenario);
            let out = args
                .iter()
                .position(|a| a == "--output-last-message")
                .and_then(|i| args.get(i + 1));
            if let Some(f) = out.filter(|_| !message.is_empty()) {
                let _ = std::fs::write(f, &message);
            }
            println!("{message}");
            std::process::exit(exit);
        }
        Some("__sleep") => hang(),
        other => {
            log(dir, LOG, json!({ "event": "unsupported", "args": args }));
            eprintln!("fake-codex: unsupported command {other:?}");
            std::process::exit(2);
        }
    }
}

fn login(home: Option<&std::path::Path>) {
    let script: Value = std::env::current_exe()
        .ok()
        .and_then(|e| std::fs::read_to_string(e.with_extension("login.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let ms = script.get("ms").and_then(Value::as_u64).unwrap_or(0);
    std::thread::sleep(std::time::Duration::from_millis(ms));
    if let Some(e) = script.get("stderr").and_then(Value::as_str) {
        eprintln!("{e}");
    }
    if let (Some(s), Some(h)) = (script.get("scenario"), home) {
        let _ = std::fs::write(h.join("fake-codex.json"), s.to_string());
        let _ = std::fs::write(h.join("auth.json"), "{}");
    }
    std::process::exit(script.get("exit").and_then(Value::as_i64).unwrap_or(0) as i32);
}

fn app_server(dir: Option<&std::path::Path>, scenario: &Value) {
    let invocation = next_invocation(dir, "fake-codex.count");
    log(
        dir,
        LOG,
        json!({ "event": "start", "invocation": invocation }),
    );
    if scenario.get("spawnChild").and_then(Value::as_bool) == Some(true) {
        spawn_sleeper(dir, LOG);
    }
    let defaults = default_responses();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    let mut calls = 0u64;
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let Some(id) = msg.get("id").cloned() else {
            log(
                dir,
                LOG,
                json!({ "event": "notification", "method": method }),
            );
            continue;
        };
        calls += 1;
        log(
            dir,
            LOG,
            json!({ "event": "call", "method": method, "params": msg.get("params") }),
        );
        // `latencyOn` names the one call that carries the latency of the whole read.
        let on = scenario.get("latencyOn").and_then(Value::as_str);
        if on.is_none_or(|m| m == method) {
            std::thread::sleep(latency(scenario.get("latency"), invocation, calls));
        }
        let fault = scenario
            .get("faults")
            .and_then(|f| f.get(&method))
            .map(|f| pick_sequence(f, invocation))
            .filter(|f| !f.is_null());
        if let Some(f) = fault {
            match f.get("kind").and_then(Value::as_str) {
                Some("hang") => hang(),
                Some("malformed") => {
                    let _ = writeln!(
                        out,
                        "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"broken\":"
                    );
                    let _ = out.flush();
                    continue;
                }
                Some("truncate") => {
                    let _ = write!(out, "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"resu");
                    let _ = out.flush();
                    std::process::exit(0);
                }
                Some("exit") => {
                    std::process::exit(f.get("code").and_then(Value::as_i64).unwrap_or(1) as i32);
                }
                Some("error") => {
                    let e = json!({ "code": f.get("code").cloned().unwrap_or(json!(-32000)),
                                    "message": f.get("message").cloned().unwrap_or(json!("fake error")) });
                    let _ = writeln!(out, "{}", json!({ "jsonrpc": "2.0", "id": id, "error": e }));
                    let _ = out.flush();
                    continue;
                }
                Some("result") => {
                    // A scripted raw result, e.g. a wrong type.
                    let r = f.get("value").cloned().unwrap_or(Value::Null);
                    let _ = writeln!(
                        out,
                        "{}",
                        json!({ "jsonrpc": "2.0", "id": id, "result": r })
                    );
                    let _ = out.flush();
                    continue;
                }
                _ => {}
            }
        }
        let scripted = scenario
            .get("responses")
            .and_then(|r| r.get(&method))
            .or_else(|| defaults.get(&method))
            .map(|r| expand(&pick_sequence(r, invocation), now_secs()));
        let reply = match scripted {
            Some(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            None => {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "not scripted" } })
            }
        };
        let _ = writeln!(out, "{reply}");
        if method == "initialize" {
            for n in scenario
                .get("notifications")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
            {
                let _ = writeln!(
                    out,
                    "{}",
                    json!({ "jsonrpc": "2.0", "method": n.get("method"), "params": n.get("params") })
                );
            }
        }
        let _ = out.flush();
    }
    log(dir, LOG, json!({ "event": "exit" }));
}
