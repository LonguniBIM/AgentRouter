//! T60 — the lease (SPEC 5.12 §4.3) with a real child: the same cases for the shim and for
//! `aq run codex`. The fake `codex` uses its folder only when the test says so, so "a delay before
//! the first file" needs no clock.

use crate::common::*;
use aq_store::DataRoot;
use aq_store::fsutil::move_new;
use aq_store::lock::AdmissionLock;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

/// The step of a deletion that takes a login folder away: the rename, under the exclusive
/// admission lock.
pub fn take_folder(root: &DataRoot, id: &str) -> std::io::Result<PathBuf> {
    let _l = AdmissionLock::exclusive(root, Duration::from_secs(2)).expect("admission lock");
    let from = root.managed_account_dir("codex", id).unwrap();
    let to = from.with_file_name(format!("{id}.deleting-0011223344556677"));
    move_new(&from, &to).map(|()| to)
}

pub struct Running {
    pub child: Child,
    stdin: Option<ChildStdin>,
    out: BufReader<ChildStdout>,
}

impl Running {
    /// Starts `cmd` with the fake in `steps` mode and waits until it is up.
    pub fn start(lab: &Lab, mut cmd: Command) -> Running {
        lab.child_env(&mut cmd);
        let mut child = cmd
            .env("FAKE_CODEX_ECHO", "steps")
            .env("FAKE_CODEX_EXIT", "42")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut r = Running {
            stdin: child.stdin.take(),
            out: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        assert_eq!(r.line(), "ready");
        r
    }
    fn line(&mut self) -> String {
        let mut s = String::new();
        self.out.read_line(&mut s).unwrap();
        s.trim_end().to_string()
    }
    /// The child reads, writes, renames and creates files in its folder.
    pub fn use_folder(&mut self) -> String {
        let i = self.stdin.as_mut().unwrap();
        writeln!(i, "use").unwrap();
        i.flush().unwrap();
        self.line()
    }
    pub fn end(mut self) -> i32 {
        drop(self.stdin.take());
        self.child.wait().unwrap().code().unwrap()
    }
}

pub fn lab() -> Lab {
    let lab = Lab::routed();
    std::fs::write(lab.gen_dir(ID1, 1).join("login.txt"), "login of acc1").unwrap();
    lab
}

/// Before the child opens a file, while it runs, and after it has ended.
pub fn a_running_child_keeps_its_folder(cmd: impl Fn() -> Command) {
    let lab = lab();
    let mut run = Running::start(&lab, cmd());
    // Nothing is open inside the folder yet: only the lease protects it.
    assert!(take_folder(&lab.root, ID1).is_err(), "during the delay");
    assert_eq!(
        run.use_folder(),
        "login of acc1",
        "the child is not restricted"
    );
    assert!(take_folder(&lab.root, ID1).is_err(), "while it runs");
    assert_eq!(run.use_folder(), "login of acc1");
    assert_eq!(run.end(), 42);
    let to = take_folder(&lab.root, ID1).expect("after the end");
    assert_eq!(
        std::fs::read(to.join("g1").join("login.txt")).unwrap(),
        b"login of acc1"
    );
    // The next launch finds no folder and passes through.
    let mut run = Running::start(&lab, cmd());
    assert!(run.use_folder().starts_with("error"), "no CODEX_HOME");
    assert_eq!(run.end(), 42);
}

/// The lease cannot be opened: the child runs without a target.
pub fn no_lease_passes_through(cmd: impl Fn() -> Command) {
    use std::os::windows::fs::OpenOptionsExt;
    let lab = lab();
    let dir = lab.gen_dir(ID1, 1);
    let _held = std::fs::OpenOptions::new()
        .access_mode(1)
        .share_mode(0)
        .custom_flags(0x0200_0000)
        .open(&dir)
        .unwrap();
    let mut run = Running::start(&lab, cmd());
    assert!(run.use_folder().starts_with("error"), "no CODEX_HOME");
    assert_eq!(run.end(), 42);
}

/// A launch at the same time as a deletion: it completes first, or it passes through.
pub fn a_launch_during_a_deletion(cmd: impl Fn() -> Command) {
    let lab = lab();
    let lock = AdmissionLock::exclusive(&lab.root, Duration::from_secs(1)).unwrap();
    let t = Instant::now();
    let mut run = Running::start(&lab, cmd());
    assert!(t.elapsed() >= Duration::from_millis(1900), "waits 2 s");
    assert!(run.use_folder().starts_with("error"), "passed through");
    assert_eq!(run.end(), 42);
    drop(lock);
    let mut run = Running::start(&lab, cmd());
    assert!(take_folder(&lab.root, ID1).is_err());
    assert_eq!(run.use_folder(), "login of acc1");
    assert_eq!(run.end(), 42);
}
