//! M6a: `aq run codex -- <args>` (SPEC §6.5, §5.7 launcher fallback): the shim's contract,
//! invoked explicitly, transparent (V6b), exempt from the JSON contract; exit 127 with one `aq: `
//! line when the real `codex` is missing.

#[path = "../../aq-shim/tests/common/mod.rs"]
mod common;

use common::*;
use serde_json::Value;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

const AQ: &str = env!("CARGO_BIN_EXE_aq");

struct Out {
    head: Value,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: i32,
}

fn run(lab: &Lab, aq: bool, raw: &str, stdin: &[u8], extra: &[(&str, &str)]) -> Out {
    let mut c = Command::new(if aq {
        std::path::Path::new(AQ)
    } else {
        lab.real.as_path()
    });
    lab.child_env(&mut c);
    c.env("FAKE_CODEX_ECHO", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in extra {
        c.env(k, v);
    }
    let line = if aq {
        format!("run codex -- {raw}")
    } else {
        raw.to_string()
    };
    if !line.is_empty() {
        c.raw_arg(line.trim_end_matches(' '));
    }
    let mut child = c.spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let data = stdin.to_vec();
    let t = std::thread::spawn(move || {
        let _ = input.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    t.join().unwrap();
    let nl = out
        .stdout
        .iter()
        .position(|&b| b == b'\n')
        .unwrap_or(out.stdout.len());
    Out {
        head: serde_json::from_slice(&out.stdout[..nl]).unwrap_or(Value::Null),
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code().unwrap(),
    }
}

const RAWS: [&str; 4] = [
    "",
    "--version",
    r#"exec "a b" "quote\"inside" "" "Tên có dấu ✓" trail\"#,
    r#"x\\\\"y z" \\\"w"#,
];

#[test]
fn v6b_run_codex_pass_through_is_byte_identical() {
    let lab = Lab::new();
    let input: Vec<u8> = (0..=255u8).cycle().take(100_000).collect();
    for raw in RAWS {
        for code in ["0", "1", "130"] {
            let direct = run(&lab, false, raw, &input, &[("FAKE_CODEX_EXIT", code)]);
            let via = run(&lab, true, raw, &input, &[("FAKE_CODEX_EXIT", code)]);
            assert_eq!(via.head["argv"], direct.head["argv"], "{raw}");
            assert_eq!(via.head["rawTail"], direct.head["rawTail"], "{raw}");
            assert_eq!(via.head["envDigest"], direct.head["envDigest"]);
            assert_eq!(via.stdout, direct.stdout);
            assert_eq!(via.stderr, direct.stderr);
            assert_eq!(
                (via.code, direct.code.to_string()),
                (direct.code, code.to_string())
            );
        }
    }
}

#[test]
fn t32_run_codex_with_a_target_sets_codex_home() {
    let lab = Lab::routed();
    let direct = run(&lab, false, "exec x", b"abc", &[]);
    let via = run(&lab, true, "exec x", b"abc", &[]);
    assert_eq!(
        via.head["codexHome"].as_str().map(std::path::PathBuf::from),
        Some(lab.gen_dir(ID1, 1))
    );
    // T65: the switch of D84, then the user's arguments.
    assert_eq!(direct.head["argv"], serde_json::json!(["exec", "x"]));
    assert_eq!(
        via.head["argv"],
        serde_json::json!(["--disable", "daemon_auto_start", "exec", "x"])
    );
    let bare = run(&lab, true, "", b"", &[]);
    assert_eq!(
        bare.head["argv"],
        serde_json::json!(["--disable", "daemon_auto_start"])
    );
    assert_eq!(via.stderr, direct.stderr);
    // T31: `CODEX_HOME` preset → unchanged environment.
    let via = run(&lab, true, "exec x", b"", &[("CODEX_HOME", r"C:\preset")]);
    assert_eq!(via.head["codexHome"], r"C:\preset");
    assert_eq!(via.head["argv"], direct.head["argv"]);
}

#[test]
fn run_codex_without_the_double_dash_passes_the_rest() {
    let lab = Lab::new();
    let mut c = Command::new(AQ);
    lab.child_env(&mut c);
    let out = c
        .env("FAKE_CODEX_ECHO", "args")
        .raw_arg("run codex --version")
        .output()
        .unwrap();
    let head: Value =
        serde_json::from_slice(out.stdout.split(|&b| b == b'\n').next().unwrap()).unwrap();
    assert_eq!(head["argv"], serde_json::json!(["--version"]));
}

#[test]
fn run_codex_missing_real_binary_exits_127() {
    let lab = Lab::new();
    std::fs::remove_file(&lab.real).unwrap();
    let out = run(&lab, true, "exec", b"", &[]);
    assert_eq!(out.code, 127);
    assert!(out.stdout.is_empty());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.starts_with("aq: ") && err.trim_end().lines().count() == 1,
        "{err}"
    );
}

#[test]
fn run_other_tool_is_a_usage_error_in_plain_text() {
    let out = Command::new(AQ).args(["run", "agy"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("aq: usage"));
}
