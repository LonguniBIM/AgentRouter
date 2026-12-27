//! T60 through `aq run codex`: the same lease as the shim (SPEC 5.12 §4.3).

#[path = "../../aq-shim/tests/common/mod.rs"]
mod common;
#[path = "../../aq-shim/tests/common/lease.rs"]
mod lease;

use lease::*;
use std::process::Command;

fn aq_run_codex() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_aq"));
    c.args(["run", "codex", "--"]);
    c
}

#[test]
fn t60_run_codex_a_running_child_keeps_its_folder() {
    a_running_child_keeps_its_folder(aq_run_codex);
}

#[test]
fn t60_run_codex_no_lease_passes_through() {
    no_lease_passes_through(aq_run_codex);
}

#[test]
fn t60_run_codex_a_launch_during_a_deletion() {
    a_launch_during_a_deletion(aq_run_codex);
}
