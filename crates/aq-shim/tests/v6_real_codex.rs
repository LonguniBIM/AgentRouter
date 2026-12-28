//! V6 on a real `codex.exe` (D45): the shim forwards to it, with the switch of D84 only when it
//! routes, and wraps its version. Run by
//! hand, for each version that gets `shimWraps`:
//!
//! ```text
//! AQ_REAL_CODEX=<codex.exe> AQ_REAL_CODEX_VERSION=<x.y.z> cargo test -p aq-shim --test v6_real_codex -- --ignored
//! ```
//!
//! Everything is in a temporary folder without a login, and no command here calls a model.

mod common;

use common::*;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const SHIM: &str = env!("CARGO_BIN_EXE_aq-shim");
const INIT: &str = r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"aq-v6","title":null,"version":"0"}}}"#;

fn command(exe: &Path, lab: &Lab, home: Option<&Path>, args: &[&str]) -> Command {
    let mut c = Command::new(exe);
    lab.child_env(&mut c);
    c.env_remove("AQ_TEST_SHIM_MATRIX") // the matrix that ships
        .env("USERPROFILE", lab.home.parent().unwrap())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(h) = home {
        c.env("CODEX_HOME", h);
    }
    c
}

/// `app-server` through the shim: one `initialize`, its answer, then the end of stdin.
fn codex_home_of_app_server(lab: &Lab, home: Option<&Path>) -> PathBuf {
    let mut child = command(Path::new(SHIM), lab, home, &["app-server"])
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{INIT}").unwrap();
    let answer = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(&l).ok())
        .find(|v| v["id"] == 1)
        .expect("an answer to initialize");
    drop(stdin);
    child.wait().unwrap();
    answer["result"]["codexHome"].as_str().unwrap().into()
}

fn real() -> (PathBuf, String) {
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("set {n}"));
    (var("AQ_REAL_CODEX").into(), var("AQ_REAL_CODEX_VERSION"))
}

#[test]
#[ignore = "needs a real codex.exe: AQ_REAL_CODEX, AQ_REAL_CODEX_VERSION"]
fn v6_the_shim_forwards_to_the_real_codex_and_wraps_its_version() {
    let (codex, version) = real();
    let mut lab = Lab::new();
    lab.real = codex;
    std::fs::write(lab.home.join("config.toml"), "").unwrap();
    aq_store::settings::Settings {
        real_codex_path: Some(lab.real.to_string_lossy().into_owned()),
        ..Default::default()
    }
    .save(&lab.root)
    .unwrap();
    let g1 = lab.add(ID1, IDENT1);
    lab.publish_as(ID1, IDENT1, 60.0, now(), &version, Some(lab.binary()));
    lab.store.set_auto_switch(ID1, true, now()).unwrap();

    for routed in [false, true] {
        let home: &PathBuf = if routed {
            lab.set_target(ID1, IDENT1, 1, now());
            &g1
        } else {
            &lab.home
        };
        let both = |args: &[&str]| -> (Output, Output) {
            let d = command(&lab.real, &lab, Some(home), args).output().unwrap();
            // Not routed: `CODEX_HOME` is set, so the shim passes through (T31), and the real
            // `~/.codex` is never used. Routed: the shim alone chooses the folder.
            let env = (!routed).then_some(home.as_path());
            let s = command(Path::new(SHIM), &lab, env, args).output().unwrap();
            assert_eq!(s.status.code(), d.status.code(), "{routed} {args:?}");
            (d, s)
        };
        for args in [
            &["--version"][..],
            &["exec", "--help"],
            &["--no-such-flag", "Tên có dấu", "a \"b\" c\\"],
            &["login", "status"],
        ] {
            let (d, s) = both(args);
            let t = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            assert_eq!(t(&s.stdout), t(&d.stdout), "{routed} {args:?}");
            assert_eq!(t(&s.stderr), t(&d.stderr), "{routed} {args:?}");
            println!("routed {routed} {args:?}: exit {:?}", d.status.code());
        }
        // D84: this version knows the switch, and it turns the background server off.
        let env = (!routed).then_some(home.as_path());
        let o = command(Path::new(SHIM), &lab, env, &["features", "list"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        let list = String::from_utf8_lossy(&o.stdout).into_owned();
        let row = list
            .lines()
            .find(|l| l.starts_with("daemon_auto_start "))
            .expect("the feature is known");
        let state = if routed { "false" } else { "true" };
        assert!(row.trim_end().ends_with(state), "{row}");
        println!("routed {routed} {row}");
        // stdin and stdout of a long-lived protocol; the answer names the CODEX_HOME in use.
        let env = (!routed).then_some(home.as_path());
        let got = codex_home_of_app_server(&lab, env);
        assert_eq!(
            std::fs::canonicalize(got).unwrap(),
            std::fs::canonicalize(home).unwrap(),
            "routed {routed}"
        );
    }
}
