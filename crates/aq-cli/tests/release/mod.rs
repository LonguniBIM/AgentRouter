//! Shared by the end-to-end tests on the release package: the shipped programs, and the
//! release-built driver held at a point. Everything runs in the data root of a [`Lab`].
#![allow(dead_code)]

pub mod ui;

use aq_app::testkit::*;
use aq_store::DataRoot;
use aq_store::journal::Journal;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn release_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("AQ_RELEASE_DIR").expect("AQ_RELEASE_DIR: the package folder"))
}

pub fn driver_exe() -> PathBuf {
    PathBuf::from(std::env::var_os("AQ_E2E_DRIVER").expect("AQ_E2E_DRIVER"))
}

pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Out {
    pub fn json(&self) -> Value {
        assert_eq!(self.code, 0, "{} {}", self.stdout, self.stderr);
        serde_json::from_str(&self.stdout).unwrap()
    }
    /// Nothing on stdout, one JSON error document on stderr (§6.5).
    pub fn error(&self, code: i32) {
        assert_eq!(self.code, code, "{} {}", self.stdout, self.stderr);
        assert_eq!(self.stdout, "");
        let v: Value = serde_json::from_str(self.stderr.trim()).unwrap();
        assert_eq!(v["schemaVersion"], 1);
    }
}

pub fn run(exe: &Path, lab: &Lab, args: &[&str], cwd: Option<&Path>) -> Out {
    let mut c = Command::new(exe);
    c.args(args).envs(lab.env());
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let o = c.output().unwrap();
    Out {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8(o.stdout).unwrap(),
        stderr: String::from_utf8(o.stderr).unwrap(),
    }
}

/// The shipped `aq.exe` from the package.
pub fn aq(lab: &Lab, args: &[&str]) -> Out {
    run(&release_dir().join("aq.exe"), lab, args, None)
}

/// The shipped `aq.exe` as installed under `versions\<v>\`.
pub fn aq_of(lab: &Lab, v: &str, args: &[&str]) -> Out {
    run(
        &lab.cfg.root.versions_dir().join(v).join("aq.exe"),
        lab,
        args,
        None,
    )
}

/// Installs the package as `versions\<v>\` (a copy, as the release notes say).
pub fn install(lab: &Lab, v: &str) {
    let dir = lab.cfg.root.versions_dir().join(v);
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(release_dir()).unwrap() {
        let p = e.unwrap().path();
        std::fs::copy(&p, dir.join(p.file_name().unwrap())).unwrap();
    }
    std::fs::write(dir.join("VERSION"), v).unwrap();
}

pub fn bin_version(root: &DataRoot) -> Option<String> {
    std::fs::read_to_string(root.bin_dir().join("VERSION")).ok()
}

pub fn journal(root: &DataRoot) -> Option<Journal> {
    Journal::read(root).unwrap()
}

pub fn db(root: &DataRoot) -> Connection {
    Connection::open_with_flags(root.state_db(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
}

pub fn q1<T: rusqlite::types::FromSql>(c: &Connection, sql: &str) -> T {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

pub fn wait_until(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A child this test started; killed if the test fails first.
pub struct Proc(pub Child);
impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// --- the release-built driver, held at a point ----------------------------------------------

/// `aq-e2e-driver.exe` stopped at a numbered point, holding whatever it holds there.
pub struct Held {
    pub p: Proc,
    pub stdin: ChildStdin,
    pub out: BufReader<ChildStdout>,
}

impl Held {
    /// Runs `request` and stops at the `n`th occurrence of `point` (answering R6 with `choice`).
    pub fn start(request: Value, point: &str, choice: Value) -> Held {
        let mut c = Command::new(driver_exe())
            .arg(request.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = c.stdin.take().unwrap();
        let out = BufReader::new(c.stdout.take().unwrap());
        let mut h = Held {
            p: Proc(c),
            stdin,
            out,
        };
        loop {
            let v = h.next();
            if v["at"] == point {
                return h;
            }
            if v.get("choose").is_some() {
                h.say(&choice);
            } else if v.get("result").is_some() {
                panic!("{point} not reached: {v}");
            } else {
                h.say(&json!("go"));
            }
        }
    }
    pub fn next(&mut self) -> Value {
        let mut l = String::new();
        assert!(self.out.read_line(&mut l).unwrap() > 0, "driver ended");
        serde_json::from_str(&l).unwrap()
    }
    pub fn say(&mut self, v: &Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }
    /// Lets it run to the end; returns its result.
    pub fn finish(mut self, choice: Value) -> Value {
        self.say(&json!("go"));
        loop {
            let v = self.next();
            if let Some(r) = v.get("result") {
                return r.clone();
            }
            if v.get("choose").is_some() {
                self.say(&choice);
            } else {
                self.say(&json!("go"));
            }
        }
    }
    /// A crash: `TerminateProcess`, now.
    pub fn kill(mut self) {
        self.p.0.kill().unwrap();
        self.p.0.wait().unwrap();
    }
}

/// Runs the package's `install.cmd` for `lab`'s data root, with no shortcut and no window.
pub fn install_cmd(lab: &Lab, package: &Path) -> Out {
    let o = Command::new("cmd")
        .arg("/c")
        .arg(package.join("install.cmd"))
        .arg("-DataRoot")
        .arg(lab.cfg.root.path())
        .args(["-NoShortcut", "-NoLaunch"])
        .envs(lab.env())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// The v0.2.0 package (`AQ_PREVIOUS_RELEASE_DIR`, the released zip extracted).
pub fn previous_release_dir() -> PathBuf {
    PathBuf::from(
        std::env::var_os("AQ_PREVIOUS_RELEASE_DIR")
            .expect("AQ_PREVIOUS_RELEASE_DIR: the v0.2.0 package folder"),
    )
}

/// The driver that was built from the source of v0.2.0, with that package.
pub fn previous_driver() -> PathBuf {
    PathBuf::from(
        std::env::var_os("AQ_PREVIOUS_DRIVER")
            .expect("AQ_PREVIOUS_DRIVER: aq-e2e-driver.exe built from v0.2.0"),
    )
}

/// Runs a driver until `stop` says so (then it is killed) or to its end. `choose` answers R6.
/// Returns the result, or `None` if it was killed.
pub fn drive(
    exe: &Path,
    request: &Value,
    choose: &dyn Fn(&Value) -> Value,
    stop: &mut dyn FnMut(&str) -> bool,
) -> Option<Value> {
    let mut c = Command::new(exe)
        .arg(request.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut h = Held {
        stdin: c.stdin.take().unwrap(),
        out: BufReader::new(c.stdout.take().unwrap()),
        p: Proc(c),
    };
    loop {
        let v = h.next();
        if let Some(p) = v["at"].as_str() {
            if stop(p) {
                h.kill();
                return None;
            }
            h.say(&json!("go"));
        } else if let Some(c) = v.get("choose") {
            h.say(&choose(c));
        } else if let Some(r) = v.get("result") {
            return Some(r.clone());
        } else {
            h.say(&json!("go"));
        }
    }
}
