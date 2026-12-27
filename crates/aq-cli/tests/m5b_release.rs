//! M5b · T62 on the **release package**, with the real v0.2.0 programs (SPEC 5.12 §6.7, PLAN
//! §7 step 5): the upgrade, what v0.2.0 can still do after it, the recoveries that v0.2.0 left
//! unfinished, missing evidence, and a deletion in the shipped window (T58).
//!
//! Ignored by default. `scripts/m8-e2e.ps1 -PreviousRelease <v0.2.0 package> -PreviousDriver
//! <aq-e2e-driver.exe built from v0.2.0>` runs them, and runs `m5b_takeover` with both drivers.
//! v0.2.0 itself makes every old journal here; the buttons are clicked in the shipped windows.
//!
//! Each case has its own temporary data root, CLI homes and fake CLIs.

mod release;
#[path = "../../aq-store/tests/common/mod.rs"]
mod store;

use aq_app::testkit::*;
use aq_store::journal::{Journal, JournalState};
use aq_store::{DataRoot, junction, marks};
use release::ui::Window;
use release::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use store::{EPOCH, Fx, NOW, open_fixture, tree_hashes};

const OLD: &str = "0.2.0";
const ID: &str = "11111111-2222-3333-4444-555555555555";
const LEGACY: &str = "codex-acc2";
/// The journal, the database, the backups, the recoveries, the logins and the active version.
type Frozen = BTreeMap<String, String>;

/// Runs `f` for every item, `n` at a time.
fn each<T: Sync>(n: usize, items: &[T], f: impl Fn(&T) + Sync) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| {
                while let Some(i) =
                    items.get(next.fetch_add(1, std::sync::atomic::Ordering::SeqCst))
                {
                    f(i);
                }
            });
        }
    });
}

fn who(n: u32) -> Cx {
    Cx::new(n, (20.0, 3), (40.0, 90))
}

fn to_1_0(c: &rusqlite::Connection) {
    c.execute("UPDATE meta SET min_writer_minor = 0", [])
        .unwrap();
    c.pragma_update(None, "user_version", 100).unwrap();
}

/// Both packages under `versions\`, `bin\` at `active`.
fn installed(lab: &Lab, active: &str) {
    for (v, from) in [(OLD, previous_release_dir()), (VERSION, release_dir())] {
        let dir = lab.cfg.root.versions_dir().join(v);
        std::fs::create_dir_all(&dir).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let p = e.unwrap().path();
            std::fs::copy(&p, dir.join(p.file_name().unwrap())).unwrap();
        }
    }
    junction::create(
        &lab.cfg.root.bin_dir(),
        &lab.cfg.root.versions_dir().join(active),
    )
    .unwrap();
}

fn exe(lab: &Lab, v: &str, name: &str) -> PathBuf {
    lab.cfg.root.versions_dir().join(v).join(name)
}

/// One legacy id with identity A (user 1) in the backup and B (user 2) in the live state; B has a
/// promoted `g2`. Some rows of the live state are only in its WAL. Schema 1.0, v0.2.0 active.
fn legacy(backup: bool) -> Lab {
    let lab = Lab::new();
    let root = lab.cfg.root.clone();
    std::fs::create_dir_all(root.path()).unwrap();
    let (a, b) = (who(1).identity(), who(2).identity());
    if backup {
        let src = lab.dir.join("k-src.db");
        let c = open_fixture(&src);
        let f = Fx { c: &c };
        f.account(LEGACY, &a, 100);
        f.optin(LEGACY, "wake");
        f.gate(LEGACY, "open", None, None, None);
        c.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
        to_1_0(&c);
        aq_store::backup::backup_connection(&c, &root.backups_dir(), 100, NOW - 3600).unwrap();
    }
    let src = lab.dir.join("l-src.db");
    let c = open_fixture(&src);
    let f = Fx { c: &c };
    f.account(LEGACY, &b, 200);
    f.generation(LEGACY, 2, true, 210);
    c.execute("UPDATE account SET active_generation = 2", [])
        .unwrap();
    to_1_0(&c);
    c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    c.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    f.log("only-in-the-wal", 300);
    c.execute("UPDATE meta SET recovery_state = 'ok'", [])
        .unwrap();
    for (from, to) in [
        (src.clone(), root.state_db()),
        (src.with_extension("db-wal"), root.state_wal()),
        (src.with_extension("db-shm"), root.state_shm()),
    ] {
        std::fs::copy(from, to).unwrap();
    }
    for (n, c) in [(1, who(1)), (2, who(2))] {
        let dir = root.managed_generation_dir("codex", LEGACY, n).unwrap();
        lab.write(&dir, "fake-codex.json", &c.scenario());
        lab.write(&dir, "auth.json", &json!({}));
    }
    installed(&lab, OLD);
    lab
}

/// Without the lock files. An empty `state.db-wal` is what SQLite makes when a reader opens the
/// database; it holds nothing and counts as absent.
fn frozen(root: &DataRoot) -> Frozen {
    let mut out = Frozen::new();
    for f in [root.activation_json(), root.state_db(), root.state_wal()] {
        if f.metadata().is_ok_and(|m| m.len() > 0) {
            out.insert(f.display().to_string(), store::sha(&f));
        }
    }
    for d in [
        root.profiles_dir(),
        root.recovery_root(),
        root.backups_dir(),
    ] {
        for (p, h) in tree_hashes(&d) {
            out.insert(d.join(p).display().to_string(), h);
        }
    }
    out.insert("bin".into(), bin_version(root).unwrap_or_default());
    out
}

/// Nothing changed; the message has only what did.
fn assert_frozen(root: &DataRoot, before: &Frozen, what: &str) {
    let now = frozen(root);
    let diff: Vec<String> = before
        .keys()
        .chain(now.keys())
        .filter(|k| before.get(*k) != now.get(*k))
        .map(|k| format!("{k}: {:?} -> {:?}", before.get(k), now.get(k)))
        .collect();
    assert!(diff.is_empty(), "{what}: {diff:#?}");
}

/// The logins alone; a read that ran would leave the fake's log in them.
fn logins(root: &DataRoot) -> Vec<(PathBuf, String)> {
    tree_hashes(&root.profiles_dir())
        .into_iter()
        .filter(|(p, _)| {
            let n = p.file_name().unwrap().to_string_lossy();
            n == "auth.json" || n == "fake-codex.json"
        })
        .collect()
}

/// Everything the real v0.2.0 can be started as. It changes nothing.
fn v0_2_0_changes_nothing(lab: &Lab, window: bool, what: &str) -> String {
    let before = frozen(&lab.cfg.root);
    for args in [
        &["read"][..],
        &["pick", "codex"],
        &["read", "--refresh"],
        &["activate", OLD],
    ] {
        let o = run(&exe(lab, OLD, "aq.exe"), lab, args, None);
        if args != ["read"] {
            assert_ne!(o.code, 0, "{what} {args:?}: {}", o.stdout);
        }
        assert_frozen(&lab.cfg.root, &before, &format!("{what}: v0.2.0 {args:?}"));
    }
    let shim = Command::new(exe(lab, OLD, "codex.exe"))
        .arg("--version")
        .envs(lab.env())
        .output()
        .unwrap();
    assert!(shim.status.code().is_some());
    assert_frozen(&lab.cfg.root, &before, &format!("{what}: v0.2.0 shim"));
    let mut text = String::new();
    if window {
        let w = Window::open(&exe(lab, OLD, "aq-gui.exe"), lab);
        wait_until("the old window to say something", 30, || {
            text = w.text();
            text.contains("could not start") || text.contains("ead-only")
        });
        std::thread::sleep(Duration::from_millis(700));
        text = w.text();
        w.kill();
        assert_frozen(
            &lab.cfg.root,
            &before,
            &format!("{what}: the v0.2.0 window"),
        );
    }
    text
}

/// Under the shared lock: a reader without it can make the rename of a journal write fail, and
/// the program then stops and goes on at its next start.
fn journal_of(root: &DataRoot) -> Journal {
    let _shared = aq_store::lock::AdmissionLock::shared(root, Duration::from_secs(5)).unwrap();
    journal(root).expect("a journal")
}

fn choice(branch: &str) -> impl Fn(&Value) -> Value {
    let branch = branch.to_string();
    move |c: &Value| {
        let backups = c["backups"].as_array().unwrap();
        let class = c["classification"].as_str().unwrap_or_default();
        let b = match branch.as_str() {
            "a" if class.contains("nreadable") => "b",
            b => b,
        };
        if b == "c" || backups.is_empty() {
            json!({ "branch": "c" })
        } else {
            json!({ "branch": b, "backup": backups.last().unwrap() })
        }
    }
}

fn request(root: &DataRoot, op: &str, leave: Option<&str>) -> Value {
    json!({ "op": op, "root": root.path(), "owner": EPOCH + 9, "now": aq_store::now_epoch(),
            "leave": leave, "writerWaitMs": 5000 })
}

/// A recovery with the id `ID`, begun as each build writes it.
fn begin(root: &DataRoot, old: bool) {
    Journal::new_recovery(EPOCH, ID, NOW)
        .publish(root, Duration::from_secs(1))
        .unwrap();
    if old {
        let mut v: Value =
            serde_json::from_slice(&std::fs::read(root.activation_json()).unwrap()).unwrap();
        v["kind"] = json!("recovery");
        v.as_object_mut().unwrap().remove("profiles");
        std::fs::write(root.activation_json(), v.to_string()).unwrap();
    }
}

/// The real v0.2.0 recovery, killed at `point`.
fn old_recovery_at(lab: &Lab, point: &str, branch: &str) {
    let root = &lab.cfg.root;
    begin(root, true);
    let r = drive(
        &previous_driver(),
        &request(root, "recover", None),
        &choice(branch),
        &mut |p| p == point,
    );
    assert!(r.is_none(), "{point} not reached: {r:?}");
    assert!(journal_of(root).is_old_format() && !journal_of(root).is_done());
}

/// The note of the window when v0.2.0 opened the live database in between: its reader leaves an
/// empty `state.db-wal` and a `state.db-shm`. *Try again* records them anew (SPEC §6.7).
const TOUCHED: &str = "a live file changed while it was set aside";

/// Waits until the window has finished the recovery.
fn until_done(w: &Window, root: &DataRoot, what: &str) {
    let end = std::time::Instant::now() + Duration::from_secs(25);
    while !journal_of(root).is_done() {
        if w.text().contains(TOUCHED) {
            w.click("Try again");
        }
        assert!(
            std::time::Instant::now() < end,
            "{what}: not done, step {:?} {:?}\n{}",
            journal_of(root).step,
            journal_of(root).reason,
            w.text()
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Drives v0.2.1 on, as the user would click, until the recovery is done.
fn finish(root: &DataRoot, branch: &str) {
    for _ in 0..8 {
        let j = journal_of(root);
        if j.is_done() {
            return;
        }
        let how = if aq_store::recovery::old_recovery(root, &j).is_some() {
            Some("rebuild")
        } else {
            aq_store::recovery::blocked(root, &j).map(|b| {
                if b.evidence.is_some() {
                    return "without_lost";
                }
                // v0.2.0 opened the database before R4: its `state.db-shm` is another one.
                if b.start_over {
                    return "start_over";
                }
                // It opened the database that R8 had just put there. The user moves what the
                // screen names: the empty `state.db-wal` and the `state.db-shm`.
                for f in &b.files {
                    let from = root.path().join(f);
                    assert_ne!(f, "state.db");
                    if f == "state.db-wal" {
                        assert_eq!(from.metadata().unwrap().len(), 0);
                    }
                    std::fs::rename(from, root.path().parent().unwrap().join(f)).unwrap();
                }
                "try_again"
            })
        };
        let op = if how.is_some() { "leave" } else { "recover" };
        let r = drive(
            &driver_exe(),
            &request(root, op, how),
            &choice(branch),
            &mut |_| false,
        )
        .unwrap();
        assert!(r.get("ok").is_some(), "{r}");
    }
    panic!("not done: {:?}", journal_of(root));
}

fn identities(branch: &str) -> Vec<String> {
    match branch {
        "a" => vec![who(1).identity(), who(2).identity()],
        "b" => vec![who(1).identity()],
        _ => vec![],
    }
}

/// `done` in format 2 with the numbers of v0.2.1, and exactly these identities under different
/// ids, none of them bound to a folder that is not proven for it.
fn assert_recovered(lab: &Lab, want: &[String], what: &str) {
    let root = &lab.cfg.root;
    let j = journal_of(root);
    assert!(j.is_done() && !j.is_old_format(), "{what}: {j:?}");
    let c = db(root);
    assert_eq!(q1::<i64>(&c, "PRAGMA user_version"), 101, "{what}");
    assert_eq!(q1::<i64>(&c, "SELECT min_writer_minor FROM meta"), 1);
    let mut q = c
        .prepare("SELECT stable_identity, id FROM account ORDER BY stable_identity")
        .unwrap();
    let rows: Vec<(String, String)> = q
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let got: Vec<&String> = rows.iter().map(|r| &r.0).collect();
    assert_eq!(got, want.iter().collect::<Vec<_>>(), "{what}");
    if rows.len() == 2 {
        assert_ne!(rows[0].1, rows[1].1);
        // Nothing proves whose the old folder is: it is nobody's.
        assert!(rows.iter().all(|r| r.1 != LEGACY), "{what}: {rows:?}");
    }
    let shown = aq(lab, &["read"]).json();
    assert_eq!(shown["recoveryState"], "ok", "{what}");
}

/// Every old live file is live or complete in `promoted-<k>\`.
fn assert_set_aside(root: &DataRoot, was: &[(String, Vec<u8>)], what: &str) {
    for (name, bytes) in was {
        let found = (1..5)
            .map(|k| {
                root.recovery_dir(ID)
                    .join(format!("promoted-{k}"))
                    .join(name)
            })
            .chain([root.path().join(name)])
            .any(|p| std::fs::read(p).ok().as_ref() == Some(bytes));
        assert!(found, "{what}: {name}");
    }
}

fn trio(root: &DataRoot) -> Vec<(String, Vec<u8>)> {
    aq_store::recovery::TRIO
        .iter()
        .filter_map(|n| Some((n.to_string(), std::fs::read(root.path().join(n)).ok()?)))
        .collect()
}

/// The points where v0.2.0 leaves a database that must never be `done` (i to iv of T62).
const CRITICAL: [&str; 5] = ["R8:renamed", "R8", "R9", "R10:meta", "R7b"];

/// A recovery that the real v0.2.0 left unfinished, in the shipped v0.2.1 window from `versions\`
/// and from `bin\`: nothing changes before the click; then the state is built again.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_takeover_in_the_shipped_window() {
    let mut cases = vec![];
    for (i, p) in CRITICAL.iter().enumerate() {
        for (k, b) in ["a", "b", "c"].iter().enumerate() {
            cases.push((*p, *b, (i + k) % 2 == 0));
        }
    }
    each(4, &cases, |(point, branch, from_bin)| {
        let what = format!("{point} ({branch}) from bin {from_bin}");
        let lab = legacy(true);
        let root = lab.cfg.root.clone();
        old_recovery_at(&lab, point, branch);
        let gui = if *from_bin {
            junction::retarget(&root.bin_dir(), &root.versions_dir().join(VERSION)).unwrap();
            root.bin_dir().join("aq-gui.exe")
        } else {
            exe(&lab, VERSION, "aq-gui.exe")
        };
        let (before, was, had) = (frozen(&root), trio(&root), logins(&root));
        aq(&lab, &["pick", "codex"]).error(7);
        aq(&lab, &["read", "--refresh"]).error(7);
        aq(&lab, &["read"]).json();
        let w = Window::open(&gui, &lab);
        w.wait_text("A recovery of an older version is not finished");
        std::thread::sleep(Duration::from_millis(500));
        assert_frozen(&root, &before, &format!("{what}: before the click"));
        w.click("Rebuild from the saved copies");
        until_done(&w, &root, &what);
        w.kill();
        assert_recovered(&lab, &identities(branch), &what);
        assert_set_aside(&root, &was, &what);
        assert_eq!(logins(&root), had, "{what}");
        println!("{what}: ok");
    });
}

/// Stopped at every write of the takeover, v0.2.0 started in between, stopped again at the next
/// one, and finished; every tenth time by the shipped window on its own.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_takeover_stopped_and_v0_2_0_started() {
    let mut cases = vec![];
    for start in ["R8:renamed", "R9"] {
        let lab = legacy(true);
        old_recovery_at(&lab, start, "a");
        let mut seen = vec![];
        drive(
            &driver_exe(),
            &request(&lab.cfg.root, "leave", Some("rebuild")),
            &choice("a"),
            &mut |p| {
                if !seen.contains(&p.to_string()) {
                    seen.push(p.to_string());
                }
                false
            },
        );
        assert!(seen.iter().any(|p| p == "TO:closed") && seen.iter().any(|p| p == "R10"));
        for i in 0..seen.len() {
            let next = seen.get(i + 1).cloned().unwrap_or_default();
            cases.push((cases.len(), start, seen[i].clone(), next));
        }
    }
    println!("{} stops", cases.len());
    each(6, &cases, |(n, start, p, next)| {
        let what = format!("{start}, {p}");
        let lab = legacy(true);
        let root = lab.cfg.root.clone();
        old_recovery_at(&lab, start, "a");
        let (was, had) = (trio(&root), logins(&root));
        let r = drive(
            &driver_exe(),
            &request(&root, "leave", Some("rebuild")),
            &choice("a"),
            &mut |x| x == p,
        );
        assert!(r.is_none(), "{what}");
        if p != "TO:before" {
            assert!(!journal_of(&root).is_old_format(), "{what}");
            if !journal_of(&root).is_done() {
                v0_2_0_changes_nothing(&lab, n % 10 == 0, &what);
                drive(
                    &driver_exe(),
                    &request(&root, "recover", None),
                    &choice("a"),
                    &mut |x| x == next,
                );
                if !journal_of(&root).is_done() {
                    v0_2_0_changes_nothing(&lab, n % 10 == 5, &what);
                }
            }
        }
        // The window goes on by itself once the choice is recorded and nothing blocks.
        if n % 10 == 3 && !journal_of(&root).is_old_format() && !journal_of(&root).is_done() {
            let w = Window::open(&exe(&lab, VERSION, "aq-gui.exe"), &lab);
            until_done(&w, &root, &what);
            w.kill();
        }
        finish(&root, "a");
        assert_recovered(&lab, &identities("a"), &what);
        assert_set_aside(&root, &was, &what);
        assert_eq!(logins(&root), had, "{what}");
    });
}

fn damage(root: &DataRoot, file: &str, gone: bool) -> Vec<u8> {
    let p = root.recovery_dir(ID).join("lost").join(file);
    let was = std::fs::read(&p).unwrap();
    if gone {
        std::fs::remove_file(&p).unwrap();
    } else {
        std::fs::write(&p, b"not what was saved").unwrap();
    }
    was
}

/// Missing and changed evidence in the shipped window: it names the file, *Try again* with the
/// file back gives everything, and *Go on without the lost state* never offers the merge, also
/// with the file back after the decision and a crash after it.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_missing_evidence_in_the_shipped_window() {
    let mut cases = vec![];
    for own in [None, Some("R3"), Some("R4")] {
        for file in ["state.db-wal", "state.db"] {
            for gone in [true, false] {
                for go_on in [true, false] {
                    cases.push((own, file, gone, go_on));
                }
            }
        }
    }
    each(4, &cases, |(own, file, gone, go_on)| {
        let what = format!("own {own:?} {file} gone {gone} go on {go_on}");
        let lab = legacy(true);
        let root = lab.cfg.root.clone();
        if let Some(at) = *own {
            // A recovery of v0.2.1 itself, killed at R3 (found by R4) or R4 (found by R5).
            begin(&root, false);
            let r = drive(
                &driver_exe(),
                &request(&root, "recover", None),
                &choice("a"),
                &mut |p| p == at,
            );
            assert!(r.is_none());
        } else {
            old_recovery_at(&lab, "R9", "a");
        }
        let bytes = damage(&root, file, *gone);
        let (was, had) = (trio(&root), logins(&root));
        let gui = exe(&lab, VERSION, "aq-gui.exe");
        let w = Window::open(&gui, &lab);
        if own.is_none() {
            w.click("Rebuild from the saved copies");
        }
        let why = if *gone { "missing" } else { "changed" };
        w.wait_text(&format!("{file} ({why})"));
        assert_eq!(trio(&root), was, "{what}: the live files stay");
        v0_2_0_blocked(&lab, &what);
        // Its reader may have rewritten `state.db-shm`, the index of SQLite; nothing else.
        let data = |v: Vec<(String, Vec<u8>)>| -> Vec<(String, Vec<u8>)> {
            v.into_iter()
                .filter(|(n, b)| n != "state.db-shm" && !b.is_empty())
                .collect()
        };
        assert_eq!(data(trio(&root)), data(was), "{what}");
        let was = trio(&root);
        let lost = root.recovery_dir(ID).join("lost").join(file);
        if !go_on {
            std::fs::write(&lost, &bytes).unwrap();
            w.click("Try again");
            // A recovery of its own had not asked yet.
            if own.is_some() {
                w.click("Restore it and keep newer changes");
            }
            until_done(&w, &root, &what);
            w.kill();
            assert_recovered(&lab, &identities("a"), &what);
            assert!(journal_of(&root).exclude_l.is_none());
        } else {
            w.click("Go on without the lost state");
            wait_until("the question or the note", 20, || {
                let t = w.text();
                t.contains("How should the state be restored?") || t.contains(TOUCHED)
            });
            if w.text().contains(TOUCHED) {
                w.click("Try again");
            }
            w.wait_text("How should the state be restored?");
            // Killed after the decision, with the file back: the decision holds.
            assert!(journal_of(&root).exclude_l.is_some(), "{what}");
            w.kill();
            std::fs::write(&lost, &bytes).unwrap();
            v0_2_0_changes_nothing(&lab, false, &what);
            let w = Window::open(&gui, &lab);
            w.wait_text("The damaged database cannot be read.");
            assert!(!w.enabled("Restore it and keep newer changes"), "{what}");
            w.click("Restore only this backup");
            until_done(&w, &root, &what);
            w.kill();
            assert_recovered(&lab, &identities("b"), &what);
        }
        assert_set_aside(&root, &was, &what);
        assert_eq!(logins(&root), had, "{what}");
        println!("{what}: ok");
    });
}

/// While a v0.2.1 window holds the lock, v0.2.0 on the command line changes nothing either.
fn v0_2_0_blocked(lab: &Lab, what: &str) {
    let before = frozen(&lab.cfg.root);
    for args in [&["read", "--refresh"][..], &["activate", OLD]] {
        let o = run(&exe(lab, OLD, "aq.exe"), lab, args, None);
        assert_ne!(o.code, 0, "{what} {args:?}");
    }
    assert_frozen(&lab.cfg.root, &before, what);
}

/// Two accounts at schema 1.0 with v0.2.0 active, both read once by v0.2.0.
fn v0_2_0_in_use() -> Lab {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        for n in [1, 2] {
            let c = who(n);
            lab.managed_codex(&s, &c.id, &c.label, &c.identity(), &c.scenario());
            s.set_wake(&c.id, "", true, aq_store::now_epoch()).unwrap();
        }
        to_1_0(s.conn());
    }
    installed(&lab, OLD);
    let o = run(
        &exe(&lab, OLD, "aq.exe"),
        &lab,
        &["read", "--refresh"],
        None,
    );
    assert_eq!(o.code, 0, "{}", o.stderr);
    lab
}

/// The rows that an upgrade must not change.
fn rows(root: &DataRoot) -> String {
    let c = db(root);
    [
        "SELECT group_concat(id || stable_identity || label || active_generation || hidden) FROM account",
        "SELECT group_concat(account_id || n || promoted_at) FROM generation",
        "SELECT group_concat(unit || grp || state) FROM wake_gate",
        "SELECT count(*) || '' FROM action",
    ]
    .iter()
    .map(|q| q1::<Option<String>>(&c, q).unwrap_or_default() + "\n")
    .collect()
}

fn assert_upgraded(lab: &Lab, want: &str, what: &str) {
    let root = &lab.cfg.root;
    let j = journal_of(root);
    assert!(j.is_done() && !j.is_old_format(), "{what}: {j:?}");
    assert_eq!(bin_version(root).as_deref(), Some(VERSION), "{what}");
    let c = db(root);
    assert_eq!(q1::<i64>(&c, "PRAGMA user_version"), 101, "{what}");
    assert_eq!(q1::<i64>(&c, "SELECT min_writer_minor FROM meta"), 1);
    assert_eq!(rows(root), want, "{what}");
}

/// The upgrade killed at each point, then v0.2.0 in every way it can be started, then v0.2.1.
/// The same for an upgrade that the v0.2.0 code runs.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_upgrade_stopped_at_each_point() {
    let ask = |_: &Value| Value::Null;
    let up = |root: &DataRoot, schema: (u32, u32)| {
        json!({ "op": "activate", "root": root.path(), "owner": 7, "now": aq_store::now_epoch(),
                "from": OLD, "to": VERSION, "targetSchema": [schema.0, schema.1],
                "quiesceWaitMs": 2000 })
    };
    let mut cases = vec![];
    for (old, driver, schema) in [
        (false, driver_exe(), (1, 1)),
        (true, previous_driver(), (1, 0)),
    ] {
        let lab = v0_2_0_in_use();
        let mut seen = vec![];
        let r = drive(&driver, &up(&lab.cfg.root, schema), &ask, &mut |p| {
            seen.push(p.to_string());
            false
        });
        assert_eq!(r.unwrap()["ok"], "done", "old {old}");
        println!("old {old}: {seen:?}");
        cases.extend(seen.into_iter().map(|p| (old, driver.clone(), schema, p)));
    }
    each(4, &cases, |(old, driver, schema, p)| {
        let what = format!("upgrade by {} at {p}", if *old { OLD } else { VERSION });
        let lab = v0_2_0_in_use();
        let root = lab.cfg.root.clone();
        let want = rows(&root);
        let had = logins(&root);
        let r = drive(driver, &up(&root, *schema), &ask, &mut |x| x == p);
        assert!(r.is_none(), "{what}");
        assert_eq!(journal_of(&root).is_old_format(), *old, "{what}");
        if !old && !journal_of(&root).is_done() {
            let text = v0_2_0_changes_nothing(&lab, true, &what);
            assert!(text.contains("could not start"), "{what}: {text}");
        }
        if *old {
            // v0.2.1 does not use the state before it is activated.
            aq(&lab, &["read", "--refresh"]).error(7);
            aq(&lab, &["pick", "codex"]).error(7);
        }
        for again in [false, true] {
            let o = aq_of(&lab, VERSION, &["activate", VERSION]);
            assert_eq!(o.code, 0, "{what} {again}: {} {}", o.stdout, o.stderr);
            assert_upgraded(&lab, &want, &what);
        }
        assert_eq!(logins(&root), had);
    });
}

/// `aq activate 0.2.1` run to its end by the v0.2.0 `aq.exe`: a false completion. The shipped
/// v0.2.1 window from `bin\` repairs it before its first read. And an upgrade that is blocked.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_false_completion_and_blocked_upgrade() {
    let lab = v0_2_0_in_use();
    let root = lab.cfg.root.clone();
    let want = rows(&root);
    let o = run(
        &exe(&lab, OLD, "aq.exe"),
        &lab,
        &["activate", VERSION],
        None,
    );
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert_eq!(bin_version(&root).as_deref(), Some(VERSION));
    assert_eq!(q1::<i64>(&db(&root), "PRAGMA user_version"), 100, "false");
    let before = frozen(&root);
    aq(&lab, &["read", "--refresh"]).error(7);
    assert_frozen(&root, &before, "nothing read or written");
    let w = Window::open(&root.bin_dir().join("aq-gui.exe"), &lab);
    wait_until("the repair", 60, || {
        q1::<i64>(&db(&root), "PRAGMA user_version") == 101 && journal_of(&root).is_done()
    });
    w.wait_text("All reads ok");
    w.kill();
    assert!(!journal_of(&root).is_old_format());
    assert_upgraded(&lab, &want, "repaired by the window");

    // Blocked: a wake that is not finished. v0.2.0 cannot go on with it.
    let lab = v0_2_0_in_use();
    let root = lab.cfg.root.clone();
    {
        let c = rusqlite::Connection::open(root.state_db()).unwrap();
        c.execute_batch(&format!(
            "BEGIN;
             UPDATE catalog SET automation_suspended = 0;
             UPDATE wake_gate SET state = 'in_flight', attempt_id = 'w' WHERE unit = 'codex-acc1';
             INSERT INTO action (id, kind, unit, grp, identity, generation, state, created_at,
               updated_at) VALUES ('w', 'wake', 'codex-acc1', '', '{}', 1, 'claimed', 1, 1);
             COMMIT",
            who(1).identity()
        ))
        .unwrap();
    }
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 8, "{} {}", o.stdout, o.stderr);
    assert_eq!(journal_of(&root).state, JournalState::Blocked);
    v0_2_0_changes_nothing(&lab, true, "blocked upgrade");
    // The shipped window of v0.2.1 applies the restart rules and resumes.
    let w = Window::open(&exe(&lab, VERSION, "aq-gui.exe"), &lab);
    w.click("Resume activation");
    wait_until("the upgrade", 60, || {
        journal(&root).is_some_and(|j| j.is_done())
    });
    w.kill();
    assert_eq!(q1::<i64>(&db(&root), "PRAGMA user_version"), 101);
    assert_eq!(bin_version(&root).as_deref(), Some(VERSION));
}

/// Upgraded, with a kept folder, a staged one and deleted rows of both kinds.
fn upgraded_with_leftovers() -> Lab {
    use aq_store::delete::{Confirmation, Deletion};
    let lab = v0_2_0_in_use();
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    aq_of(&lab, VERSION, &["read", "--refresh"]).json();
    let (_w, s) = lab.writer();
    let now = aq_store::now_epoch();
    let ext = lab.codex_folder("mine", &who(3).scenario());
    let a = account("codex", "ext", "Ext", &who(3).identity(), Some(&ext), &[""]);
    s.add_account(&a, now).unwrap();
    for id in ["ext", "codex-acc2"] {
        let account = s.account(id).unwrap();
        let c = Confirmation {
            delete_folder: s.login_folder(&account).deletable(),
            account,
        };
        assert_eq!(c.delete_folder, id != "ext", "marked by the first read");
        assert_eq!(
            s.delete_account(&c, now, &aq_store::hooks::NoHooks),
            Deletion::Done
        );
    }
    let kept = lab.cfg.root.profiles_dir().join("codex").join("codex-acc9");
    lab.write(&kept.join("g1"), "auth.json", &json!({}));
    lab
}

/// After the upgrade v0.2.0 is started directly: with the journal, without it, with a pending
/// journal towards 0.2.0, and with a lost database. Every login folder and every row stays.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_v0_2_0_after_the_upgrade() {
    let cases = [
        "as it is",
        "no journal",
        "towards 0.2.0",
        "no state",
        "both",
    ];
    each(4, &cases, |case| {
        let lab = upgraded_with_leftovers();
        let root = lab.cfg.root.clone();
        let pending = r#"{"state":"in_progress","kind":"activation","owner":1,"step":4,"from":"0.2.1","to":"0.2.0"}"#;
        match *case {
            "as it is" => {
                for v in [VERSION, OLD] {
                    let before = frozen(&root);
                    let o = aq_of(&lab, v, &["activate", OLD]);
                    assert_eq!(o.code, 7, "{v}: {} {}", o.stdout, o.stderr);
                    assert_frozen(&root, &before, v);
                }
                let text = v0_2_0_changes_nothing(&lab, true, case);
                assert!(text.contains("could not start"), "{text}");
            }
            "no journal" => {
                std::fs::remove_file(root.activation_json()).unwrap();
                let text = v0_2_0_changes_nothing(&lab, true, case);
                assert!(text.contains("ead-only"), "{text}");
                for b in ["Add…", "Register existing…"] {
                    assert!(!w_enabled(&lab, b), "no Add in the old window");
                }
            }
            "towards 0.2.0" => {
                std::fs::write(root.activation_json(), pending).unwrap();
                let before = frozen(&root);
                let o = aq_of(&lab, VERSION, &["activate", VERSION]);
                assert_ne!(o.code, 0, "{}", o.stdout);
                assert_frozen(&root, &before, "v0.2.1 does not resume it");
                aq(&lab, &["pick", "codex"]).error(7);
            }
            "no state" => {
                for f in [root.state_db(), root.state_wal(), root.state_shm()] {
                    let _ = std::fs::remove_file(f);
                }
                let text = v0_2_0_changes_nothing(&lab, true, case);
                assert!(text.contains("could not start"), "{text}");
            }
            // The documented limit (SPEC §6.7 Rollback).
            _ => {
                for f in [
                    root.state_db(),
                    root.state_wal(),
                    root.state_shm(),
                    root.activation_json(),
                ] {
                    let _ = std::fs::remove_file(f);
                }
                let had = logins(&root);
                assert!(had.len() >= 3, "{had:?}");
                let w = Window::open(&exe(&lab, OLD, "aq-gui.exe"), &lab);
                w.click("Start recovery");
                w.click("Start empty");
                wait_until("the old recovery", 60, || {
                    journal(&root).is_some_and(|j| j.is_done())
                });
                std::thread::sleep(Duration::from_secs(1));
                w.kill();
                println!("left: {:?}", logins(&root));
                println!(
                    "both files lost, v0.2.0, Start empty: {} of {} login files left",
                    logins(&root).len(),
                    had.len()
                );
                let notes =
                    std::fs::read_to_string(release_dir().join("RELEASE-NOTES.md")).unwrap();
                for t in [
                    "deletes your login folders",
                    "delete the older folders under",
                    "There is no way back to v0.2.0",
                    "Rebuild from the saved copies",
                ] {
                    assert!(notes.contains(t), "the release notes say: {t}");
                }
            }
        }
        println!("{case}: ok");
    });
}

/// Whether the v0.2.0 window offers `button`.
fn w_enabled(lab: &Lab, button: &str) -> bool {
    let w = Window::open(&exe(lab, OLD, "aq-gui.exe"), lab);
    w.wait_text("Manage…");
    let on = w.enabled(button);
    w.kill();
    on
}

/// A recovery of v0.2.1 after the upgrade, killed at each step, then v0.2.0, then finished; with
/// each choice, from a 1.0 backup. Every login folder stays.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_own_recovery_interrupted_then_v0_2_0() {
    let steps = [
        "R1",
        "R2",
        "R3",
        "R4",
        "R5",
        "R6",
        "R7a",
        "R7b",
        "R8:renamed",
        "R8",
        "R9",
        "R10:meta",
    ];
    let cases: Vec<(usize, &str, &str)> = steps
        .iter()
        .flat_map(|p| ["a", "b", "c"].map(|b| (*p, b)))
        .enumerate()
        .map(|(i, (p, b))| (i, p, b))
        .collect();
    each(6, &cases, |(i, point, branch)| {
        let what = format!("{point} ({branch})");
        let lab = legacy(true);
        let root = lab.cfg.root.clone();
        let had = logins(&root);
        begin(&root, false);
        let r = drive(
            &driver_exe(),
            &request(&root, "recover", None),
            &choice(branch),
            &mut |p| p == *point,
        );
        assert!(r.is_none(), "{what}: {r:?}");
        let text = v0_2_0_changes_nothing(&lab, i % 5 == 0, &what);
        if i % 5 == 0 {
            assert!(text.contains("could not start"), "{what}: {text}");
        }
        finish(&root, branch);
        assert_recovered(&lab, &identities(branch), &what);
        assert_eq!(logins(&root), had, "{what}");
    });
}

/// The state is lost after the upgrade and v0.2.1 restores it, with each choice; then v0.2.0 is
/// started directly, with and without `activation.json`. Every login folder stays.
#[test]
#[ignore = "T62 on the release package: scripts/m8-e2e.ps1"]
fn t62_release_state_loss_after_the_upgrade_then_v0_2_0() {
    each(3, &["a", "b", "c"], |branch| {
        let lab = upgraded_with_leftovers();
        let root = lab.cfg.root.clone();
        let had = logins(&root);
        if *branch != "a" {
            for f in [root.state_wal(), root.state_shm()] {
                let _ = std::fs::remove_file(f);
            }
            std::fs::write(root.state_db(), b"not a database").unwrap();
        }
        begin(&root, false);
        finish(&root, branch);
        let j = journal_of(&root);
        assert!(j.is_done() && !j.is_old_format(), "{branch}: {j:?}");
        {
            let c = db(&root);
            assert_eq!(q1::<i64>(&c, "PRAGMA user_version"), 101, "{branch}");
            assert_eq!(q1::<i64>(&c, "SELECT min_writer_minor FROM meta"), 1);
        }
        assert_eq!(logins(&root), had, "{branch}");
        let text = v0_2_0_changes_nothing(&lab, true, branch);
        assert!(text.contains("could not start"), "{branch}: {text}");
        std::fs::remove_file(root.activation_json()).unwrap();
        let text = v0_2_0_changes_nothing(&lab, true, branch);
        assert!(text.contains("ead-only"), "{branch}: {text}");
        assert_eq!(logins(&root), had, "{branch}");
    });
}

/// T58 in the shipped window: *Delete…* in the card menu, Cancel, then *Delete account*.
#[test]
#[ignore = "T58 on the release package: scripts/m8-e2e.ps1"]
fn t58_release_delete_in_the_shipped_window() {
    let lab = v0_2_0_in_use();
    let root = lab.cfg.root.clone();
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    let own = |id: &str| root.managed_account_dir("codex", id).unwrap();
    let default = tree_hashes(&lab.cfg.codex_home);
    let w = Window::open(&root.bin_dir().join("aq-gui.exe"), &lab);
    wait_until("the owner marks", 60, || {
        ["codex-acc1", "codex-acc2"]
            .iter()
            .all(|id| marks::owner(&own(id)).is_some())
    });
    w.wait_text("Menu for acc1");
    w.click_mouse("Menu for acc1");
    w.click("Delete…");
    w.wait_text("This deletes the login folder of this account");
    assert!(w.text().contains("…@example.invalid"), "masked");
    w.click("Cancel");
    assert!(own("codex-acc1").is_dir());
    w.click_mouse("Menu for acc1");
    w.click("Delete…");
    w.click("Delete account");
    w.wait_text("Account deleted");
    w.click("Close");
    assert!(!own("codex-acc1").exists());
    assert!(own("codex-acc2").join("g1").join("auth.json").is_file());
    wait_until("the card to go", 20, || !w.has_button("Menu for acc1"));
    w.kill();
    let left: Vec<PathBuf> = std::fs::read_dir(root.profiles_dir().join("codex"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(left, [own("codex-acc2")]);
    let auth = |t: &[(PathBuf, String)]| -> Vec<String> {
        t.iter()
            .filter(|f| f.0.ends_with(Path::new("fake-codex.json")))
            .map(|f| f.1.clone())
            .collect()
    };
    assert_eq!(auth(&tree_hashes(&lab.cfg.codex_home)), auth(&default));
    let out = aq(&lab, &["read", "--refresh"]).json().to_string();
    assert!(!out.contains("codex-acc1") && out.contains("codex-acc2"));
    assert_eq!(
        q1::<String>(
            &db(&root),
            "SELECT group_concat(unit || outcome) FROM log WHERE event = 'account.delete'"
        ),
        "codex-acc1deleted"
    );
}
