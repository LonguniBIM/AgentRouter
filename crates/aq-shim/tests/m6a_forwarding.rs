//! M6a process-level tests of the shim binary (V6b, T32 launch, T41 on fakes): `fake-codex` in
//! echo mode is the real binary. A direct run and a run through the shim get the same arguments,
//! stdin and environment; their stdout, stderr and exit code must be byte-identical, apart from
//! `CODEX_HOME` and the switch of D84 when a target is used (T65).

mod common;

use common::*;
use serde_json::Value;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const SHIM: &str = env!("CARGO_BIN_EXE_aq-shim");

pub struct Out {
    pub head: Value,
    /// stdout after the JSON head line: the echoed stdin.
    pub rest: Vec<u8>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub code: i32,
}

pub fn run(exe: &Path, lab: &Lab, setup: impl Fn(&mut Command), stdin: &[u8]) -> Out {
    let mut c = Command::new(exe);
    lab.child_env(&mut c);
    c.env("FAKE_CODEX_ECHO", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    setup(&mut c);
    let mut child = c.spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let data = stdin.to_vec();
    let feeder = std::thread::spawn(move || {
        let _ = input.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    feeder.join().unwrap();
    let nl = out
        .stdout
        .iter()
        .position(|&b| b == b'\n')
        .unwrap_or(out.stdout.len());
    let head = serde_json::from_slice(&out.stdout[..nl]).unwrap_or(Value::Null);
    Out {
        head,
        rest: out.stdout.get(nl + 1..).unwrap_or_default().to_vec(),
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code().unwrap(),
    }
}

pub fn args_cases() -> Vec<Vec<String>> {
    vec![
        vec![],
        vec!["--version".into()],
        vec![
            "exec".into(),
            "a b".into(),
            "quote\"inside".into(),
            "".into(),
        ],
        vec![
            "Tên có dấu ✓".into(),
            "trail\\".into(),
            "back\\\\\"slash".into(),
            "--flag=x y".into(),
            "  lead and tail  ".into(),
        ],
    ]
}

fn stdin_bytes() -> Vec<u8> {
    let mut v: Vec<u8> = (0..=255u8).cycle().take(300_000).collect();
    v.extend_from_slice(b"\r\n\x00\xff\x1a end");
    v
}

fn assert_same(direct: &Out, via: &Out, env_same: bool) {
    assert_eq!(via.head["argv"], direct.head["argv"]);
    assert_eq!(via.head["rawTail"], direct.head["rawTail"]);
    assert_eq!(via.rest, direct.rest, "stdin echoed byte for byte");
    assert_eq!(via.stderr, direct.stderr);
    assert_eq!(via.code, direct.code);
    if env_same {
        assert_eq!(via.head["envDigest"], direct.head["envDigest"]);
        assert_eq!(via.stdout, direct.stdout);
    }
}

/// A launch with a target: the switch of D84, then everything as in a direct run.
fn assert_routed(direct: &Out, via: &Out) {
    let mut argv = vec![Value::from("--disable"), Value::from("daemon_auto_start")];
    argv.extend(direct.head["argv"].as_array().unwrap().iter().cloned());
    assert_eq!(via.head["argv"], Value::from(argv));
    let raw = via.head["rawTail"].as_str().unwrap();
    let user = raw.strip_prefix("--disable daemon_auto_start").unwrap();
    assert_eq!(
        user.trim_start_matches([' ', '\t']),
        direct.head["rawTail"].as_str().unwrap()
    );
    assert_eq!(via.rest, direct.rest, "stdin echoed byte for byte");
    assert_eq!(via.stderr, direct.stderr);
    assert_eq!(via.code, direct.code);
}

#[test]
fn v6b_pass_through_is_byte_identical() {
    let lab = Lab::new(); // no target: pass-through
    let input = stdin_bytes();
    for args in args_cases() {
        for code in ["0", "1", "130", "-1073741510"] {
            let set = |c: &mut Command| {
                c.args(&args).env("FAKE_CODEX_EXIT", code);
            };
            let direct = run(&lab.real, &lab, set, &input);
            let via = run(Path::new(SHIM), &lab, set, &input);
            assert_eq!(direct.code.to_string(), code);
            assert_eq!(direct.head["codexHome"], Value::Null);
            assert_same(&direct, &via, true);
        }
    }
}

#[test]
fn v6b_raw_command_line_is_passed_unchanged() {
    let lab = Lab::new();
    for raw in [
        r#"a"b c\"d "#,
        r#""unterminated quote"#,
        r#"x\\\\"y z" \\\"w"#,
        "  many   blanks\t tab ",
    ] {
        let set = |c: &mut Command| {
            c.raw_arg(raw);
        };
        let direct = run(&lab.real, &lab, set, b"");
        let via = run(Path::new(SHIM), &lab, set, b"");
        assert_same(&direct, &via, true);
    }
}

#[test]
fn t32_v6b_target_sets_codex_home_and_forwards_everything_else() {
    let lab = Lab::routed();
    let input = stdin_bytes();
    for args in args_cases() {
        let set = |c: &mut Command| {
            c.args(&args).env("FAKE_CODEX_EXIT", "1");
        };
        let direct = run(&lab.real, &lab, set, &input);
        let via = run(Path::new(SHIM), &lab, set, &input);
        assert_eq!(
            via.head["codexHome"].as_str().map(std::path::PathBuf::from),
            Some(lab.gen_dir(ID1, 1))
        );
        assert_routed(&direct, &via);
    }
}

/// T65: with a target, D84's switch comes once and first, then the user's arguments unchanged;
/// the copied config is not edited. A pass-through gets exactly the user's arguments.
#[test]
fn t65_only_a_routed_codex_gets_the_background_server_switch() {
    let lab = Lab::routed();
    for raw in [
        "",
        "exec x",
        "resume --last",
        "-- x",
        "--no-daemon",
        "--enable daemon_auto_start",
        r#""Tên có dấu" "a \"b\"" c\"#,
        r#"a"b c\"d "#,
        "  many   blanks\t tab ",
    ] {
        let plain = |c: &mut Command| {
            c.raw_arg(raw);
        };
        let direct = run(&lab.real, &lab, plain, b"");
        assert_routed(&direct, &run(Path::new(SHIM), &lab, plain, b""));
        for (k, v) in [("CODEX_HOME", r"C:\somewhere\else"), ("AQ_BYPASS", "1")] {
            let set = |c: &mut Command| {
                c.raw_arg(raw).env(k, v);
            };
            let direct = run(&lab.real, &lab, set, b"");
            assert_same(&direct, &run(Path::new(SHIM), &lab, set, b""), true);
        }
    }
    let copied = std::fs::read(lab.gen_dir(ID1, 1).join("config.toml")).unwrap();
    assert_eq!(copied, std::fs::read(lab.home.join("config.toml")).unwrap());
}

#[test]
fn t31_preset_codex_home_and_bypass_keep_the_environment() {
    let lab = Lab::routed();
    for (k, v) in [("CODEX_HOME", r"C:\somewhere\else"), ("AQ_BYPASS", "1")] {
        let set = |c: &mut Command| {
            c.arg("exec").env(k, v);
        };
        let direct = run(&lab.real, &lab, set, b"in");
        let via = run(Path::new(SHIM), &lab, set, b"in");
        assert_same(&direct, &via, true);
        let home = via.head["codexHome"].as_str().map(str::to_string);
        assert_eq!(home, (k == "CODEX_HOME").then(|| v.to_string()));
    }
}

#[test]
fn missing_real_codex_exits_127_with_one_line() {
    let lab = Lab::new();
    std::fs::remove_file(&lab.real).unwrap();
    let out = run(Path::new(SHIM), &lab, |_| {}, b"");
    assert_eq!(out.code, 127);
    assert!(out.stdout.is_empty());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.starts_with("aq: ") && err.trim_end().lines().count() == 1,
        "{err}"
    );
}

#[test]
fn shim_in_root_bin_finds_its_data_root_without_the_variable() {
    let lab = Lab::routed();
    let bin = lab.root.bin_dir();
    std::fs::create_dir_all(&bin).unwrap();
    let shim = bin.join("codex.exe");
    std::fs::copy(SHIM, &shim).unwrap();
    let out = run(
        &shim,
        &lab,
        |c| {
            c.env_remove("AQ_DATA_ROOT");
        },
        b"",
    );
    assert_eq!(
        out.head["codexHome"].as_str().map(std::path::PathBuf::from),
        Some(lab.gen_dir(ID1, 1))
    );
}

/// Ctrl+Break reaches the child; the shim survives it and returns the child's 130. (Ctrl+C
/// uses the same console delivery, but can only be sent to every process of the console,
/// the test runner included.)
#[test]
fn v6b_ctrl_break_reaches_the_child_and_its_exit_code_returns() {
    use windows::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
    let lab = Lab::routed();
    for exe in [lab.real.clone(), Path::new(SHIM).to_path_buf()] {
        let mut c = Command::new(&exe);
        lab.child_env(&mut c);
        c.env("FAKE_CODEX_ECHO", "ctrl")
            .creation_flags(0x0000_0200) // CREATE_NEW_PROCESS_GROUP
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().unwrap();
        let mut out = child.stdout.take().unwrap();
        let mut buf = [0u8; 6];
        out.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ready\n");
        // SAFETY: plain FFI call with a process-group id.
        if unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) }.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("no console attached: Ctrl+Break not testable here");
            return;
        }
        let t = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "child did not end");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(130), "{exe:?}");
    }
}

fn p95(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64) * 0.95).ceil() as usize - 1]
}

fn timed(exe: &Path, lab: &Lab) -> f64 {
    let mut c = Command::new(exe);
    lab.child_env(&mut c);
    c.env("FAKE_CODEX_ECHO", "args")
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let t = Instant::now();
    let s = c.status().unwrap();
    assert!(s.success());
    t.elapsed().as_secs_f64() * 1000.0
}

/// V6b performance: p95 of (shim − direct) over 200 paired launches ≤ 30 ms, for a pass-through
/// and for a target launch. Run with `--ignored`, ideally on a release build.
#[test]
#[ignore]
fn v6b_overhead_p95_within_30_ms_over_200_launches() {
    for (name, lab) in [("pass-through", Lab::new()), ("target", Lab::routed())] {
        for _ in 0..10 {
            timed(&lab.real, &lab);
            timed(Path::new(SHIM), &lab);
        }
        let (mut d, mut s, mut diff) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..200 {
            let a = timed(&lab.real, &lab);
            let b = timed(Path::new(SHIM), &lab);
            d.push(a);
            s.push(b);
            diff.push(b - a);
        }
        let (pd, ps, pdiff) = (p95(d.clone()), p95(s.clone()), p95(diff.clone()));
        let median = |v: &Vec<f64>| p95_at(v.clone(), 0.5);
        println!(
            "V6b {name}: direct p50 {:.1} p95 {pd:.1} ms; shim p50 {:.1} p95 {ps:.1} ms; \
             overhead p50 {:.1} p95 {pdiff:.1} ms (200 launches)",
            median(&d),
            median(&s),
            median(&diff)
        );
        assert!(pdiff <= 30.0, "{name}: p95 overhead {pdiff:.1} ms");
    }
}

fn p95_at(mut v: Vec<f64>, q: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[(((v.len() as f64) * q).ceil() as usize).max(1) - 1]
}
