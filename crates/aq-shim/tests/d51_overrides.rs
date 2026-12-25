//! D51 in the shim (SPEC §6.3, §5.7): the shim applies `capability-overrides.json` from its data
//! root before the §4.3 contract. A row only turns `shimWraps` off; a row the app wrote counts only
//! for the build that wrote it; a file that cannot be read turns idle and wake off, as in the app,
//! and `shimWraps` too, so the launch passes through (D65). Each test uses its own temporary data root.

mod common;

use aq_core::shim::PassReason;
use aq_shim::launch::{BUILD, NoHooks, Why};
use common::*;
use serde_json::{Value, json};
use std::process::{Command, Stdio};

fn write_overrides(lab: &Lab, rows: Value) {
    std::fs::write(
        lab.root.capability_overrides(),
        json!({ "entries": rows }).to_string(),
    )
    .unwrap();
}

fn why(lab: &Lab) -> Why {
    lab.plan_at(&lab.ctx(), now(), &NoHooks).why
}

#[test]
fn d51_no_file_keeps_the_matrix() {
    let lab = Lab::routed();
    assert!(!lab.root.capability_overrides().exists());
    assert_eq!(why(&lab), Why::Target);
}

#[test]
fn d51_a_row_turns_shim_wraps_off() {
    let lab = Lab::routed();
    write_overrides(
        &lab,
        json!([{ "cli": "codex", "version": "0.179.0", "shimWraps": false }]),
    );
    let p = lab.plan_at(&lab.ctx(), now(), &NoHooks);
    assert_eq!(p.why, Why::Contract(PassReason::VersionNotWrapped));
    assert_eq!(p.codex_home, None, "pass-through keeps the environment");
}

#[test]
fn d51_a_row_without_cli_matches_every_cli_of_that_version() {
    let lab = Lab::routed();
    write_overrides(&lab, json!([{ "version": "0.179.0", "shimWraps": false }]));
    assert_eq!(why(&lab), Why::Contract(PassReason::VersionNotWrapped));
}

#[test]
fn d51_rows_for_other_versions_or_capabilities_change_nothing() {
    let lab = Lab::routed();
    write_overrides(
        &lab,
        json!([
            { "cli": "codex", "version": "0.178.0", "shimWraps": false },
            { "cli": "codex", "version": "0.179.0", "wake": false, "idle": false },
            { "cli": "agy", "version": "0.179.0", "shimWraps": false }
        ]),
    );
    assert_eq!(why(&lab), Why::Target);
}

#[test]
fn d51_a_row_never_turns_shim_wraps_on() {
    let lab = Lab::routed();
    // The context's matrix says no for 0.179.0; a row saying yes is ignored.
    let mut m: Value = serde_json::from_str(&wraps_matrix_text()).unwrap();
    for e in m["entries"].as_array_mut().unwrap() {
        if e["cli"] == "codex" && e["version"] == "0.179.0" {
            e["shimWraps"] = json!(false);
        }
    }
    let ctx = aq_shim::launch::Context {
        matrix: aq_shim::capabilities::Matrix::parse(&m.to_string()).unwrap(),
        ..lab.ctx()
    };
    write_overrides(
        &lab,
        json!([{ "cli": "codex", "version": "0.179.0", "shimWraps": true }]),
    );
    assert_eq!(
        lab.plan_at(&ctx, now(), &NoHooks).why,
        Why::Contract(PassReason::VersionNotWrapped)
    );
}

#[test]
fn d51_an_app_row_counts_only_for_its_own_build() {
    let lab = Lab::routed();
    write_overrides(
        &lab,
        json!([{ "cli": "codex", "version": "0.179.0", "shimWraps": false,
                 "build": "0.0.0-another-build", "reason": "test" }]),
    );
    assert_eq!(why(&lab), Why::Target, "another build's row is ignored");
    write_overrides(
        &lab,
        json!([{ "cli": "codex", "version": "0.179.0", "shimWraps": false,
                 "build": BUILD, "reason": "test" }]),
    );
    assert_eq!(why(&lab), Why::Contract(PassReason::VersionNotWrapped));
}

#[test]
fn d65_an_unreadable_file_turns_idle_wake_and_the_shim_off() {
    let lab = Lab::routed();
    std::fs::write(lab.root.capability_overrides(), b"{ not json").unwrap();
    let m = lab.ctx().effective_matrix(&lab.root);
    let caps = m.lookup(aq_shim::capabilities::Cli::Codex, "0.179.0");
    assert!(!caps.idle && !caps.wake, "fail closed for automation (D51)");
    assert!(!caps.shim_wraps, "fail closed for the shim (D65)");
    let p = lab.plan_at(&lab.ctx(), now(), &NoHooks);
    assert_eq!(p.why, Why::Contract(PassReason::VersionNotWrapped));
    assert_eq!(p.codex_home, None);
    // Readable again: routed again.
    std::fs::write(lab.root.capability_overrides(), b"{\"entries\": []}").unwrap();
    assert_eq!(why(&lab), Why::Target);
}

#[test]
fn d51_the_file_is_read_at_each_launch() {
    let lab = Lab::routed();
    let ctx = lab.ctx();
    assert_eq!(lab.plan_at(&ctx, now(), &NoHooks).why, Why::Target);
    write_overrides(
        &lab,
        json!([{ "cli": "codex", "version": "0.179.0", "shimWraps": false }]),
    );
    assert_eq!(
        lab.plan_at(&ctx, now(), &NoHooks).why,
        Why::Contract(PassReason::VersionNotWrapped)
    );
    std::fs::remove_file(lab.root.capability_overrides()).unwrap();
    assert_eq!(lab.plan_at(&ctx, now(), &NoHooks).why, Why::Target);
}

#[test]
fn d51_the_shim_program_passes_through_on_an_override_row() {
    let lab = Lab::routed();
    let head = |lab: &Lab| -> Value {
        let mut c = Command::new(env!("CARGO_BIN_EXE_aq-shim"));
        lab.child_env(&mut c);
        let out = c
            .arg("exec")
            .env("FAKE_CODEX_ECHO", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        let line = out.stdout.split(|&b| b == b'\n').next().unwrap();
        serde_json::from_slice(line).unwrap()
    };
    assert_eq!(
        head(&lab)["codexHome"]
            .as_str()
            .map(std::path::PathBuf::from),
        Some(lab.gen_dir(ID1, 1))
    );
    write_overrides(
        &lab,
        json!([{ "cli": "codex", "version": "0.179.0", "shimWraps": false }]),
    );
    assert_eq!(head(&lab)["codexHome"], Value::Null);
}
