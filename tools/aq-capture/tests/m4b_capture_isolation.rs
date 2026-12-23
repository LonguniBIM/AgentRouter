//! SPEC §3.2 for the capture tool: a profile run sets the isolation variable and is refused on a
//! version that is not isolation-verified. Fakes only.

use aq_app::testkit::*;
use std::process::Command;

fn capture(lab: &Lab, profile: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_aq-capture"))
        .args(["agy", "--name", "test", "--binary"])
        .arg(lab.cfg.agy.as_ref().unwrap())
        .arg("--profile")
        .arg(profile)
        .arg("--fixtures")
        .arg(lab.dir.join("fixtures"))
        .output()
        .unwrap()
}

#[test]
fn t54_capture_refuses_a_version_that_is_not_isolated() {
    let lab = Lab::new();
    let home = lab.agy_folder("a", &agy_fixture()[2].scenario());
    lab.agy_version(AGY_SHARED);
    let o = capture(&lab, &home);
    assert!(!o.status.success());
    assert_eq!(starts(&home, "fake-agy.log"), 0, "only --version ran");
    assert!(!lab.dir.join("fixtures").exists(), "nothing written");
}

#[test]
fn t54_capture_sets_the_isolation_variable() {
    let lab = Lab::new();
    let home = lab.agy_folder("a", &agy_fixture()[2].scenario());
    let o = capture(&lab, &home);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let calls: Vec<_> = log_lines(&home, "fake-agy.log")
        .into_iter()
        .filter(|l| l["event"] == "start")
        .collect();
    assert!(calls.len() >= 3);
    assert!(calls.iter().all(|c| c["isolated"] == "true"), "{calls:?}");
}
