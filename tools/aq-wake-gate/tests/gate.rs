//! The gate tool of V4 and V5 on fakes: it sends nothing without the approval or on a window that
//! is not idle, exactly one request with it, and a killed run is `Unknown`.

use aq_app::testkit::*;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

fn run(cli: &str, exe: &Path, profile: &Path, model: &str, more: &[&str]) -> (i32, Value) {
    let o = Command::new(env!("CARGO_BIN_EXE_aq-wake-gate"))
        .args([cli, "--model", model, "--binary"])
        .arg(exe)
        .arg("--profile")
        .arg(profile)
        .args(more)
        .output()
        .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(!out.contains('@') && !out.contains("user-"), "{out}");
    let v = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}"));
    (o.status.code().unwrap(), v)
}

fn sends(dir: &Path, log: &str) -> usize {
    log_lines(dir, log)
        .iter()
        .filter(|l| l["event"] == "wake")
        .count()
}

fn codex(wake: Value, idle: bool) -> Value {
    let primary = |used: i64, at: Value| json!({ "usedPercent": used, "windowDurationMins": 300, "resetsAt": at });
    let mut v = Cx::new(1, (0.0, 5), (40.0, 90)).scenario();
    let p = "/responses/account~1rateLimits~1read/rateLimits/primary";
    let mut after = v.clone();
    *after.pointer_mut(p).unwrap() = primary(1, json!("$wake+18000"));
    *v.pointer_mut(p).unwrap() = if idle {
        primary(0, json!("$now+18000"))
    } else {
        primary(3, json!("$now+9000"))
    };
    v["wake"] = wake;
    v["wake"]["after"] = json!({ "responses": after["responses"] });
    v
}

#[test]
fn v4_tool_reads_only_without_the_approval_then_sends_once() {
    let lab = Lab::new();
    let exe = lab.cfg.codex.clone().unwrap();
    let home = lab.codex_folder("v4", &codex(json!({}), true));
    let (code, v) = run("codex", &exe, &home, "fake-mini", &[]);
    assert_eq!((code, &v["sent"]), (0, &json!(false)));
    assert_eq!(v["wouldSend"]["effort"], "low");
    assert_eq!(sends(&home, "fake-codex.log"), 0);

    let (code, v) = run("codex", &exe, &home, "fake-mini", &["--owner-approved"]);
    assert_eq!(code, 0);
    assert_eq!(v["exitCode"], 0);
    assert_eq!(v["finalMessage"], json!({ "chars": 2, "head": "OK" }));
    assert_eq!(v["windowActive"], true);
    assert!(v["outcome"].as_str().unwrap().starts_with("Done"));
    assert_eq!(sends(&home, "fake-codex.log"), 1);
}

#[test]
fn v4_tool_sends_nothing_on_an_active_window_or_for_an_unlisted_model() {
    let lab = Lab::new();
    let exe = lab.cfg.codex.clone().unwrap();
    let busy = lab.codex_folder("busy", &codex(json!({}), false));
    let idle = lab.codex_folder("idle", &codex(json!({}), true));
    std::thread::scope(|s| {
        s.spawn(|| {
            let (code, v) = run("codex", &exe, &busy, "fake-mini", &["--owner-approved"]);
            assert_eq!((code, &v["sent"]), (3, &json!(false)));
        });
        s.spawn(|| {
            let (code, v) = run("codex", &exe, &idle, "gone", &["--owner-approved"]);
            assert_eq!((code, &v["stage"]), (4, &json!("check")));
        });
    });
    assert_eq!(
        sends(&busy, "fake-codex.log") + sends(&idle, "fake-codex.log"),
        0
    );
}

#[test]
fn v4_tool_a_killed_run_is_unknown() {
    let lab = Lab::new();
    let home = lab.codex_folder("killed", &codex(json!({ "hang": true }), true));
    let (code, v) = run(
        "codex",
        lab.cfg.codex.as_ref().unwrap(),
        &home,
        "fake-mini",
        &["--owner-approved", "--kill-after-ms", "1000"],
    );
    assert_eq!((code, &v["killed"]), (0, &json!(true)));
    assert_eq!(v["exitCode"], Value::Null);
    assert_eq!(v["outcome"], "Unknown");
    assert_eq!(sends(&home, "fake-codex.log"), 1);
}

#[test]
fn v5_tool_starts_gemini_only() {
    let lab = Lab::new();
    let bucket = |reset: Option<&str>| {
        let mut b = json!({ "id": "gemini-5h", "window": "5h", "remaining_fraction": 1 });
        if let Some(r) = reset {
            b["reset_time"] = json!(r);
        }
        json!({ "conversation_id": "", "status": "SUCCESS", "response": "",
            "command": { "name": "usage", "data": { "groups": [
                { "name": GEMINI, "buckets": [b] },
                { "name": CLAUDE, "buckets": [
                    { "id": "3p-5h", "window": "5h", "remaining_fraction": 1 }] } ]}}})
    };
    let home = lab.agy_folder(
        "v5",
        &json!({ "email": "v5@example.invalid", "usage": bucket(Some("$nowIso+18000")),
                 "wake": { "after": { "usage": bucket(Some("$wakeIso+18000")) } } }),
    );
    let exe = lab.cfg.agy.clone().unwrap();
    let (code, v) = run("agy", &exe, &home, "light", &["--owner-approved"]);
    assert_eq!(code, 0);
    assert!(v["outcome"].as_str().unwrap().starts_with("Done"), "{v}");
    let has = |i: usize| v["after"][i]["fiveHour"]["hasResetTime"].clone();
    assert_eq!((has(0), has(1)), (json!(true), json!(false)));
    assert_eq!(v["sameLogin"], true);
    assert_eq!(sends(&home, "fake-agy.log"), 1);
}
