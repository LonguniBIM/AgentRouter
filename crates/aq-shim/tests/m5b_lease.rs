//! T60 through the shim, and what the lease does not cover (SPEC 5.12 §5.10 *What "in use"
//! covers*).

mod common;
#[path = "common/lease.rs"]
mod lease;

use common::*;
use lease::*;
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;

fn shim() -> Command {
    Command::new(env!("CARGO_BIN_EXE_aq-shim"))
}

#[test]
fn t60_shim_a_running_child_keeps_its_folder() {
    a_running_child_keeps_its_folder(shim);
}

#[test]
fn t60_shim_no_lease_passes_through() {
    no_lease_passes_through(shim);
}

#[test]
fn t60_shim_a_launch_during_a_deletion() {
    a_launch_during_a_deletion(shim);
}

/// Without a lease: a file open inside and a working directory inside prevent the deletion.
#[test]
fn t60_other_programs_with_something_open_inside() {
    let lab = lab();
    let g1 = lab.gen_dir(ID1, 1);
    let file = std::fs::File::open(g1.join("login.txt")).unwrap();
    assert!(take_folder(&lab.root, ID1).is_err());
    drop(file);

    let mut c = Command::new(&lab.real);
    c.current_dir(&g1);
    let run = Running::start(&lab, c);
    assert!(take_folder(&lab.root, ID1).is_err());
    assert_eq!(run.end(), 42);
    take_folder(&lab.root, ID1).unwrap();
}

/// The documented limit: a handle on `<id>` itself with delete sharing, and a path that a program
/// only remembers. The deletion succeeds, and the path never leads to another login.
#[test]
fn t60_the_documented_limit() {
    let lab = lab();
    let g1 = lab.gen_dir(ID1, 1);
    let id_dir = g1.parent().unwrap().to_path_buf();
    let _held = std::fs::OpenOptions::new()
        .access_mode(1)
        .share_mode(7)
        .custom_flags(0x0200_0000)
        .open(&id_dir)
        .unwrap();
    let mut c = Command::new(&lab.real);
    lab.add(ID2, IDENT2);
    std::fs::write(lab.gen_dir(ID2, 1).join("login.txt"), "login of acc2").unwrap();
    take_folder(&lab.root, ID1).unwrap();
    assert!(!g1.exists());
    // An `aq pick` path used late.
    let o = c
        .env("FAKE_CODEX_ECHO", "steps")
        .env("CODEX_HOME", &g1)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut p| {
            use std::io::Write;
            p.stdin.take().unwrap().write_all(b"use\n")?;
            p.wait_with_output()
        })
        .unwrap();
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("error"), "{text}");
}
