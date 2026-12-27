//! T62 (store part, on fakes) — a recovery or an activation that a build before v0.2.1 left
//! pending, and evidence that is lost (SPEC 5.12 §6.7). The runs with the real v0.2.0 programs
//! are the packaged part of T62 (`aq-cli/tests/m5b_release.rs`). With `AQ_PREVIOUS_DRIVER`, the
//! driver built from v0.2.0, that code makes every old recovery and upgrade of this file too.

mod common;

use aq_store::admission::Admission;
use aq_store::hooks::Hooks;
use aq_store::journal::{Branch, Choice, Classification, Gone, Journal, RStep, TakeoverState};
use aq_store::recovery::{self, Chooser, Env, Leave, OldLive, Outcome, blocked, old_recovery};
use aq_store::{BUILD_SCHEMA, DataRoot, Error, OpenOutcome, Store, marks};
use common::*;
use rusqlite::params;
use std::path::PathBuf;
use std::time::Duration;

const ID: &str = "11111111-2222-3333-4444-555555555555";
const LEGACY: &str = "codex-acc2";
const BRANCHES: [Branch; 3] = [Branch::MergeForward, Branch::BackupOnly, Branch::Empty];

/// Run `f` for every item, a few at a time: each case has its own data root.
fn each<T: Sync>(items: &[T], f: impl Fn(&T) + Sync) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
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

/// A database as v0.2.0 writes it: schema 1.0.
fn to_1_0(c: &rusqlite::Connection) {
    c.execute("UPDATE meta SET min_writer_minor = 0", [])
        .unwrap();
    c.pragma_update(None, "user_version", 100).unwrap();
}

/// One legacy id with identity A in K and B in L; B has a promoted `g2` on disk. L has rows that
/// are only in its WAL.
fn legacy(backup: bool) -> Root {
    let r = root();
    if backup {
        let src = r._dir.path().join("k-src.db");
        let c = open_fixture(&src);
        let f = Fx { c: &c };
        f.account(LEGACY, "A", 100);
        f.optin(LEGACY, "wake");
        f.gate(LEGACY, "open", None, None, None);
        c.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
        to_1_0(&c);
        aq_store::backup::backup_connection(&c, &r.root.backups_dir(), 100, NOW - 3600).unwrap();
    }
    let src = r._dir.path().join("l-src.db");
    let c = open_fixture(&src);
    let f = Fx { c: &c };
    f.account(LEGACY, "B", 200);
    f.generation(LEGACY, 2, true, 210);
    c.execute("UPDATE account SET active_generation = 2", [])
        .unwrap();
    f.gate(LEGACY, "blocked", None, Some("w"), Some(NOW + 60));
    to_1_0(&c);
    c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    c.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    f.action("w", "wake", LEGACY, "B", "done", None, 205);
    c.execute("UPDATE meta SET recovery_state = 'ok'", [])
        .unwrap();
    for (from, to) in [
        (src.clone(), r.root.state_db()),
        (src.with_extension("db-wal"), r.root.state_wal()),
        (src.with_extension("db-shm"), r.root.state_shm()),
    ] {
        std::fs::copy(from, to).unwrap();
    }
    for (n, login) in [(1, "login of A or B"), (2, "login of B")] {
        let dir = r.root.managed_generation_dir("codex", LEGACY, n).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("login.txt"), login).unwrap();
    }
    r
}

fn journal(root: &DataRoot) -> Journal {
    Journal::read(root).unwrap().unwrap()
}

fn folder(root: &DataRoot) -> PathBuf {
    root.recovery_dir(ID)
}

fn trio(root: &DataRoot) -> Vec<(String, Vec<u8>)> {
    recovery::TRIO
        .iter()
        .filter_map(|n| Some((n.to_string(), std::fs::read(root.path().join(n)).ok()?)))
        .collect()
}

/// Rewrite `activation.json` as the older build writes it.
fn age_journal(root: &DataRoot) {
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.activation_json()).unwrap()).unwrap();
    let o = v.as_object_mut().unwrap();
    let kind = o["kind"]
        .as_str()
        .unwrap()
        .trim_end_matches("_2")
        .to_string();
    o.insert("kind".into(), kind.into());
    o.remove("profiles");
    if let Some(t) = o.get_mut("transformed") {
        t.as_object_mut().unwrap().remove("givenIds");
    }
    std::fs::write(
        root.activation_json(),
        serde_json::to_vec_pretty(&v).unwrap(),
    )
    .unwrap();
}

/// A recovery of the older build, stopped at `point`: by the real v0.2.0 code, or imitated. Its
/// promoted database has the schema of that build, and before R9 the journal knows the hash.
fn old_recovery_at(root: &DataRoot, point: &str, branch: Branch) {
    Journal::new_recovery(EPOCH, ID, NOW)
        .publish(root, Duration::from_secs(1))
        .unwrap();
    let ch = Choose(branch);
    let h = FailAt::new(point, Fault::Crash);
    if let Some(exe) = e2e::old_driver() {
        age_journal(root);
        let request = serde_json::json!({ "op": "recover", "root": root.path(),
            "owner": EPOCH, "now": NOW, "writerWaitMs": 2000 });
        let choose = |c: &serde_json::Value| {
            let class = serde_json::from_value(c["classification"].clone()).unwrap();
            let backups: Vec<String> = serde_json::from_value(c["backups"].clone()).unwrap();
            serde_json::to_value(ch.choose(class, &backups)).unwrap()
        };
        let e = e2e::old_run(&exe, request, &h, &choose).unwrap_err();
        assert!(matches!(e, Error::Injected(_)), "v0.2.0 at {point}: {e}");
        assert!(journal(root).is_old_format());
        return;
    }
    let e = e2e::recovery_run(root, EPOCH, NOW, &Env::new(&h, &ch)).unwrap_err();
    assert!(matches!(e, Error::Injected(_)), "{point}: {e}");
    age_journal(root);
    if matches!(point, "R8:renamed" | "R8" | "R9" | "R10:meta") {
        let c = live(root);
        to_1_0(&c);
        c.pragma_update(None, "journal_mode", "DELETE").unwrap();
        drop(c);
        if point.starts_with("R8") {
            let mut v: serde_json::Value =
                serde_json::from_slice(&std::fs::read(root.activation_json()).unwrap()).unwrap();
            v["built"]["sha256"] = sha(&root.state_db()).into();
            std::fs::write(root.activation_json(), v.to_string()).unwrap();
        }
    }
}

/// The chooser of a window: records what R6 offered.
struct Ask {
    branch: Branch,
    asked: std::cell::RefCell<Vec<(Classification, usize)>>,
}

impl Ask {
    fn new(branch: Branch) -> Ask {
        Ask {
            branch,
            asked: Default::default(),
        }
    }
}

impl Chooser for Ask {
    fn choose(&self, c: Classification, backups: &[String]) -> Choice {
        self.asked.borrow_mut().push((c, backups.len()));
        // The window never offers (a) for an unreadable L, nor (b) without a backup.
        let branch = match self.branch {
            Branch::MergeForward if !c.is_readable() => Branch::BackupOnly,
            b => b,
        };
        let branch = if backups.is_empty() {
            Branch::Empty
        } else {
            branch
        };
        Choice {
            branch,
            backup: backups.last().cloned().filter(|_| branch != Branch::Empty),
            backup_sha256: None,
        }
    }
}

fn leave(root: &DataRoot, how: Leave, hooks: &dyn Hooks, ask: &Ask) -> aq_store::Result<Outcome> {
    e2e::recovery_leave(root, EPOCH + 8, NOW + 60, &Env::new(hooks, ask), how)
}

fn resume(root: &DataRoot, hooks: &dyn Hooks, ask: &Ask) -> aq_store::Result<Outcome> {
    e2e::recovery_run(root, EPOCH + 9, NOW + 90, &Env::new(hooks, ask))
}

/// Go on until the recovery is done, as the user would: *Rebuild* while the journal is the old
/// build's, *Go on without the lost state* while it blocks on evidence, else a plain start.
fn finish(root: &DataRoot, ask: &Ask) {
    for _ in 0..8 {
        let j = journal(root);
        if j.is_done() {
            return;
        }
        let none = FailAt::none();
        let out = if old_recovery(root, &j).is_some() {
            leave(root, Leave::Rebuild, &none, ask)
        } else if blocked(root, &j).is_some_and(|b| b.evidence.is_some()) {
            leave(root, Leave::WithoutLost, &none, ask)
        } else {
            resume(root, &none, ask)
        };
        out.unwrap();
    }
    panic!("not done: {:?}", journal(root));
}

fn live_accounts(root: &DataRoot) -> Vec<(String, String)> {
    let c = live(root);
    let mut s = c
        .prepare("SELECT stable_identity, id FROM account ORDER BY stable_identity")
        .unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// What holds after every finished recovery of the [`legacy`] state.
fn assert_done(root: &DataRoot, identities: &[&str], what: &str) {
    let j = journal(root);
    assert!(j.is_done() && !j.is_old_format(), "{what}");
    let c = live(root);
    assert_eq!(q1::<i64>(&c, "PRAGMA user_version"), 101, "{what}");
    assert_eq!(
        q1::<i64>(&c, "SELECT min_writer_minor FROM meta"),
        1,
        "{what}"
    );
    drop(c);
    let accounts = live_accounts(root);
    let who: Vec<&str> = accounts.iter().map(|a| a.0.as_str()).collect();
    assert_eq!(who, identities, "{what}");
    let mut ids: Vec<&String> = accounts.iter().map(|a| &a.1).collect();
    ids.dedup();
    assert_eq!(ids.len(), identities.len(), "{what}");
    let w = aq_store::lock::WriterLock::try_acquire(root, EPOCH + 20).unwrap();
    let OpenOutcome::Opened(s) = Store::open_writer(root, &w, BUILD_SCHEMA, NOW).unwrap() else {
        panic!("{what}")
    };
    // No card is bound to a folder that is not proven for it: with both identities known, the
    // unproven folder is nobody's.
    for a in s.accounts().unwrap() {
        if identities.len() == 2 {
            assert_ne!(a.id, LEGACY, "{what}");
            assert!(!s.folder_of_another(&a), "{what}");
        }
    }
    assert!(
        Admission::enter(root, Duration::from_millis(50)).is_ok(),
        "{what}"
    );
}

fn identities(b: Branch) -> &'static [&'static str] {
    match b {
        Branch::MergeForward => &["A", "B"],
        Branch::BackupOnly => &["A"],
        Branch::Empty => &[],
    }
}

/// The digest of a recovery that v0.2.1 did alone, from the same evidence with the same id.
fn alone(r: &Root, branch: Branch) -> String {
    Journal::new_recovery(EPOCH, ID, NOW)
        .publish(&r.root, Duration::from_secs(1))
        .unwrap();
    resume(&r.root, &FailAt::none(), &Ask::new(branch)).unwrap();
    journal(&r.root).built.unwrap().logical_digest
}

const OLD_POINTS: &[&str] = &[
    "R1",
    "R2",
    "R3:state.db:renamed",
    "R3",
    "R4:state.db-shm",
    "R4:state.db-wal",
    "R4:state.db",
    "R4",
    "R5",
    "R6:copied",
    "R6",
    "R7a",
    "R7b",
    "R8:before",
    "R8:renamed",
    "R8",
    "R9",
    "R10:meta",
];

/// An old recovery that stopped at any point: nothing is written before the click, and the
/// rebuilt state is what v0.2.1 alone makes of the same evidence.
#[test]
fn t62_takeover_of_an_old_recovery_from_every_step() {
    let cases: Vec<(&str, Branch)> = OLD_POINTS
        .iter()
        .flat_map(|p| BRANCHES.map(|b| (*p, b)))
        .filter(|c| *c != ("R6:copied", Branch::Empty)) // (c) copies no backup
        .collect();
    let want: Vec<String> = BRANCHES.map(|b| alone(&legacy(true), b)).to_vec();
    each(&cases, |(point, branch)| {
        let what = format!("{point} {branch:?}");
        let r = legacy(true);
        old_recovery_at(&r.root, point, *branch);
        let (before, logins, lost) = (
            tree_hashes(r.root.path()),
            tree_hashes(&r.root.profiles_dir()),
            tree_hashes(&folder(&r.root).join("lost")),
        );
        let was = trio(&r.root);
        let j = journal(&r.root);
        assert!(j.is_old_format());
        let live = old_recovery(&r.root, &j).unwrap();
        let expect = match *point {
            "R1" | "R2" | "R3:state.db:renamed" => OldLive::Untouched,
            "R8:renamed" | "R8" => OldLive::Recognised,
            "R4:state.db" | "R4" | "R5" | "R6:copied" | "R6" | "R7a" | "R7b" | "R8:before" => {
                OldLive::None
            }
            _ => OldLive::NotRecognised,
        };
        assert_eq!(live, expect, "{what}");
        // Without the click: a start, Try again and Start over do nothing.
        let ask = Ask::new(*branch);
        assert!(resume(&r.root, &FailAt::none(), &ask).is_err(), "{what}");
        for how in [Leave::TryAgain, Leave::StartOver, Leave::WithoutLost] {
            assert!(
                leave(&r.root, how, &FailAt::none(), &ask).is_err(),
                "{what}"
            );
        }
        assert!(Admission::enter(&r.root, Duration::from_millis(50)).is_err());
        assert_eq!(
            tree_hashes(r.root.path()),
            before,
            "{what}: before the click"
        );

        let out = leave(&r.root, Leave::Rebuild, &FailAt::none(), &ask).unwrap();
        assert!(matches!(out, Outcome::Done { .. }), "{what}: {out:?}");
        assert_done(&r.root, identities(*branch), &what);
        let j = journal(&r.root);
        let n = BRANCHES.iter().position(|b| b == branch).unwrap();
        assert_eq!(j.built.unwrap().logical_digest, want[n], "{what}");
        assert_eq!(tree_hashes(&r.root.profiles_dir()), logins, "{what}");
        if !lost.is_empty() && *point != "R3:state.db:renamed" {
            assert_eq!(tree_hashes(&folder(&r.root).join("lost")), lost, "{what}");
        }
        if expect != OldLive::Untouched {
            for (name, bytes) in &was {
                let copy = folder(&r.root).join("promoted-1").join(name);
                assert_eq!(&std::fs::read(copy).unwrap(), bytes, "{what} {name}");
            }
            assert_eq!(j.takeover.unwrap().state, TakeoverState::Closed);
        }
        // A choice that was recorded is not asked again.
        let recorded = matches!(*point, "R6" | "R7a" | "R7b" | "R8:before")
            || point.starts_with("R8")
            || point.starts_with("R9")
            || point.starts_with("R10");
        assert_eq!(ask.asked.borrow().is_empty(), recorded, "{what}");
    });
}

/// Every point that a run of `make` passes, in order.
fn points(make: &dyn Fn() -> Root, how: Leave) -> Vec<String> {
    let r = make();
    let h = FailAt::none();
    leave(&r.root, how, &h, &Ask::new(Branch::MergeForward)).unwrap();
    let mut seen = h.seen.into_inner();
    seen.dedup();
    seen
}

/// Stopped after every write of the takeover and of the rebuild, once and twice, and the
/// journal is never the old build's again.
#[test]
fn t62_takeover_stopped_at_every_point_and_resumed() {
    for start in ["R8", "R9", "R4:state.db-shm"] {
        let make = || {
            let r = legacy(true);
            old_recovery_at(&r.root, start, Branch::MergeForward);
            r
        };
        let all = points(&make, Leave::Rebuild);
        assert!(all.iter().any(|p| p == "TO:closed") && all.iter().any(|p| p == "R10"));
        let want = alone(&legacy(true), Branch::MergeForward);
        let cases: Vec<usize> = (0..all.len()).collect();
        each(&cases, |i| {
            let p = &all[*i];
            let r = make();
            let was = trio(&r.root);
            let logins = tree_hashes(&r.root.profiles_dir());
            let ask = Ask::new(Branch::MergeForward);
            let h = FailAt::new(p, Fault::Crash);
            let e = leave(&r.root, Leave::Rebuild, &h, &ask).unwrap_err();
            assert!(matches!(e, Error::Injected(_)), "{start} {p}: {e}");
            let j = journal(&r.root);
            assert_eq!(j.is_old_format(), p == "TO:before", "{start} {p}");
            // A second stop, at the next point that the resumed run passes.
            if !j.is_done() && !j.is_old_format() {
                let next = all.get(i + 1).cloned().unwrap_or_default();
                let _ = resume(&r.root, &FailAt::new(&next, Fault::Crash), &ask);
            }
            finish(&r.root, &ask);
            assert_done(&r.root, &["A", "B"], &format!("{start} {p}"));
            let j = journal(&r.root);
            assert_eq!(
                j.built.as_ref().unwrap().logical_digest,
                want,
                "{start} {p}"
            );
            // The copy that the journal names; `<k>` is the first free number, so a stop
            // before a copy was recorded takes the next one.
            let aside = j.takeover.unwrap().set_aside;
            assert_eq!(aside.len(), was.len(), "{start} {p}");
            for (name, bytes) in &was {
                let copy = aside.iter().find(|a| a.ends_with(&format!("/{name}")));
                let copy = folder(&r.root).join(copy.unwrap());
                assert_eq!(&std::fs::read(copy).unwrap(), bytes, "{start} {p} {name}");
            }
            assert_eq!(tree_hashes(&r.root.profiles_dir()), logins);
        });
    }
}

fn damage(root: &DataRoot, file: &str, how: Gone) -> Vec<u8> {
    let p = folder(root).join("lost").join(file);
    let was = std::fs::read(&p).unwrap();
    match how {
        Gone::Missing => std::fs::remove_file(&p).unwrap(),
        Gone::Changed => std::fs::write(&p, b"not what was saved").unwrap(),
    }
    was
}

fn assert_evidence(root: &DataRoot, file: &str, how: Gone, start_over: bool, what: &str) {
    let j = journal(root);
    let b = blocked(root, &j).unwrap_or_else(|| panic!("{what}: {j:?}"));
    assert_eq!(b.reason, "evidence missing", "{what}");
    let e = b.evidence.unwrap();
    assert_eq!(e.len(), 1, "{what}");
    assert_eq!((e[0].name.as_str(), e[0].reason), (file, how), "{what}");
    assert_eq!(b.start_over, start_over, "{what}");
    assert!(Admission::enter(root, Duration::from_millis(50)).is_err());
}

/// When the file is lost.
#[derive(Clone, Copy, PartialEq, Debug)]
enum When {
    /// An old recovery, before the click.
    BeforeClick,
    /// An old recovery, between the set-aside and R5.
    AfterAside,
    /// A recovery of v0.2.1 itself, found by R4 or by R5.
    OwnR4,
    OwnR5,
}

/// Brings `r` to the block on evidence. Returns the file that was lost.
fn lose(r: &Root, when: When, file: &str, how: Gone, branch: Branch) -> Vec<u8> {
    let bytes = std::cell::RefCell::new(vec![]);
    let hit = |point: &'static str| {
        let (root, bytes) = (r.root.clone(), &bytes);
        let file = file.to_string();
        Probe(move |p: &str| {
            if p == point {
                *bytes.borrow_mut() = damage(&root, &file, how);
            }
        })
    };
    let ask = Ask::new(branch);
    let out = match when {
        When::BeforeClick => {
            old_recovery_at(&r.root, "R9", branch);
            *bytes.borrow_mut() = damage(&r.root, file, how);
            leave(&r.root, Leave::Rebuild, &FailAt::none(), &ask)
        }
        When::AfterAside => {
            old_recovery_at(&r.root, "R9", branch);
            leave(&r.root, Leave::Rebuild, &hit("TO:closed"), &ask)
        }
        When::OwnR4 | When::OwnR5 => {
            Journal::new_recovery(EPOCH, ID, NOW)
                .publish(&r.root, Duration::from_secs(1))
                .unwrap();
            resume(
                &r.root,
                &hit(if when == When::OwnR4 { "R3" } else { "R4" }),
                &ask,
            )
        }
    };
    assert_eq!(out.unwrap(), Outcome::Blocked("evidence missing".into()));
    bytes.into_inner()
}

type Loss = (When, &'static str, Gone, Branch, bool);

fn losses() -> Vec<Loss> {
    let mut v = vec![];
    for when in [
        When::BeforeClick,
        When::AfterAside,
        When::OwnR4,
        When::OwnR5,
    ] {
        for file in ["state.db", "state.db-wal"] {
            for how in [Gone::Missing, Gone::Changed] {
                for branch in BRANCHES {
                    v.push((when, file, how, branch, true));
                }
                v.push((when, file, how, Branch::Empty, false));
            }
        }
    }
    v
}

fn set_aside_or_live(root: &DataRoot, was: &[(String, Vec<u8>)], what: &str) {
    for (name, bytes) in was {
        let found = (1..4)
            .map(|k| folder(root).join(format!("promoted-{k}")).join(name))
            .chain([root.path().join(name)])
            .any(|p| std::fs::read(p).ok().as_ref() == Some(bytes));
        assert!(found, "{what}: {name}");
    }
}

/// Without a decision nothing is lost; with the file back, *Try again* gives the full result.
#[test]
fn t62_missing_evidence_blocks_and_try_again_needs_the_file() {
    each(&losses(), |l| {
        let (when, file, how, branch, backup) = *l;
        let what = format!("{l:?}");
        let r = legacy(backup);
        let live_before = std::cell::RefCell::new(vec![]);
        let bytes = lose(&r, when, file, how, branch);
        *live_before.borrow_mut() = trio(&r.root);
        assert_evidence(&r.root, file, how, when == When::OwnR4, &what);
        if when == When::BeforeClick {
            assert!(!folder(&r.root).join("promoted-1").exists(), "{what}");
        }
        // A start does not go on by itself, and the same cause blocks again.
        let ask = Ask::new(branch);
        let none = FailAt::none();
        assert!(matches!(
            resume(&r.root, &none, &ask).unwrap(),
            Outcome::Blocked(_)
        ));
        assert!(matches!(
            leave(&r.root, Leave::TryAgain, &none, &ask).unwrap(),
            Outcome::Blocked(_)
        ));
        assert_eq!(trio(&r.root), *live_before.borrow(), "{what}");
        assert_evidence(&r.root, file, how, when == When::OwnR4, &what);
        std::fs::write(folder(&r.root).join("lost").join(file), &bytes).unwrap();
        // With the file back, *Go on without* gives nothing up either.
        let click = if branch == Branch::Empty {
            Leave::WithoutLost
        } else {
            Leave::TryAgain
        };
        let out = leave(&r.root, click, &none, &ask).unwrap();
        assert!(matches!(out, Outcome::Done { .. }), "{what}: {out:?}");
        assert!(journal(&r.root).exclude_l.is_none(), "{what}");
        assert_done(&r.root, identities(branch), &what);
        let want = alone(&legacy(backup), branch);
        assert_eq!(
            journal(&r.root).built.unwrap().logical_digest,
            want,
            "{what}"
        );
    });
}

/// After the decision nothing in `lost\` is read, whatever is there, and the recovery ends with
/// the backup or an empty list.
#[test]
fn t62_go_on_without_the_lost_state() {
    use std::os::windows::fs::OpenOptionsExt;
    each(&losses(), |l| {
        let (when, file, how, branch, backup) = *l;
        let what = format!("{l:?}");
        let r = legacy(backup);
        let bytes = lose(&r, when, file, how, branch);
        let was = trio(&r.root);
        let logins = tree_hashes(&r.root.profiles_dir());
        // The file comes back right after the decision, and no file of `lost\` can be opened.
        let lost = folder(&r.root).join("lost");
        let held = std::cell::RefCell::new(vec![]);
        let probe = Probe(|p: &str| {
            if p == "TO:excluded" {
                std::fs::write(lost.join(file), &bytes).unwrap();
                for e in std::fs::read_dir(&lost).unwrap() {
                    let f = std::fs::OpenOptions::new()
                        .read(true)
                        .share_mode(0)
                        .open(e.unwrap().path())
                        .unwrap();
                    held.borrow_mut().push(f);
                }
            }
        });
        let ask = Ask::new(branch);
        let out = leave(&r.root, Leave::WithoutLost, &probe, &ask).unwrap();
        assert_eq!(
            out,
            Outcome::Done {
                history_complete: false
            },
            "{what}"
        );
        assert!(!held.borrow().is_empty());
        held.borrow_mut().clear();
        for (c, _) in ask.asked.borrow().iter() {
            assert_eq!(*c, Classification::Unreadable, "{what}: (a) is not offered");
        }
        let j = journal(&r.root);
        let x = j.exclude_l.clone().unwrap();
        assert_eq!((x.files[0].name.as_str(), x.files[0].reason), (file, how));
        assert_eq!(j.classification, Some(Classification::Unreadable));
        assert_ne!(j.choice.as_ref().unwrap().branch, Branch::MergeForward);
        assert!(!folder(&r.root).join("work").exists(), "{what}");
        let want: &[&str] = if branch == Branch::Empty { &[] } else { &["A"] };
        assert_done(&r.root, want, &what);
        set_aside_or_live(&r.root, &was, &what);
        assert_eq!(tree_hashes(&r.root.profiles_dir()), logins, "{what}");
        assert_eq!(std::fs::read(lost.join(file)).unwrap(), bytes);
    });
}

/// (a) is refused, not only not offered, once the lost state is given up.
#[test]
fn t62_merge_is_not_accepted_without_the_lost_state() {
    let r = legacy(true);
    lose(
        &r,
        When::OwnR5,
        "state.db-wal",
        Gone::Missing,
        Branch::BackupOnly,
    );
    let ch = Choose(Branch::MergeForward);
    let none = FailAt::none();
    let env = Env::new(&none, &ch);
    assert!(e2e::recovery_leave(&r.root, EPOCH, NOW, &env, Leave::WithoutLost).is_err());
    assert!(!journal(&r.root).is_done());
    finish(&r.root, &Ask::new(Branch::MergeForward));
    assert_done(&r.root, &["A"], "after a refused merge");
}

/// Stopped at every point after the decision, with the file back: the decision holds.
#[test]
fn t62_the_decision_survives_every_stop() {
    for when in [When::BeforeClick, When::OwnR5] {
        let make = || {
            let r = legacy(true);
            lose(
                &r,
                when,
                "state.db-wal",
                Gone::Missing,
                Branch::MergeForward,
            );
            r
        };
        let all = points(&make, Leave::WithoutLost);
        let cases: Vec<usize> = (0..all.len()).collect();
        each(&cases, |i| {
            let p = &all[*i];
            let what = format!("{when:?} {p}");
            let r = legacy(true);
            let wal = lose(
                &r,
                when,
                "state.db-wal",
                Gone::Missing,
                Branch::MergeForward,
            );
            let was = trio(&r.root);
            let ask = Ask::new(Branch::MergeForward);
            let h = FailAt::new(p, Fault::Crash);
            assert!(
                leave(&r.root, Leave::WithoutLost, &h, &ask).is_err(),
                "{what}"
            );
            let decided = p != "TO:exclude";
            assert_eq!(journal(&r.root).exclude_l.is_some(), decided, "{what}");
            if decided {
                std::fs::write(folder(&r.root).join("lost").join("state.db-wal"), &wal).unwrap();
            }
            let next = all.get(i + 1).cloned().unwrap_or_default();
            if decided && !journal(&r.root).is_done() {
                let _ = resume(&r.root, &FailAt::new(&next, Fault::Crash), &ask);
            }
            finish(&r.root, &ask);
            assert_done(&r.root, &["A"], &what);
            set_aside_or_live(&r.root, &was, &what);
        });
    }
}

/// A live file that changes while it is set aside is kept as well.
#[test]
fn t62_a_live_file_changed_during_the_takeover() {
    for point in ["TO:fence", "TO:state.db:part", "TO:state.db:aside"] {
        let r = legacy(true);
        old_recovery_at(&r.root, "R8", Branch::MergeForward);
        let before = std::fs::read(r.root.state_db()).unwrap();
        let live = r.root.state_db();
        let probe = Probe(|p: &str| {
            if p == point {
                std::fs::write(&live, b"something else wrote this").unwrap();
            }
        });
        let ask = Ask::new(Branch::MergeForward);
        let out = leave(&r.root, Leave::Rebuild, &probe, &ask).unwrap();
        if point == "TO:state.db:part" {
            // The copy verified, so the change is found by the check before the deletion.
            assert!(matches!(out, Outcome::Blocked(_)), "{point}");
        }
        let b = blocked(&r.root, &journal(&r.root)).unwrap();
        assert_eq!(b.files, ["state.db"], "{point}");
        assert!(b.evidence.is_none() && !b.start_over);
        assert_eq!(std::fs::read(&live).unwrap(), b"something else wrote this");
        let out = leave(&r.root, Leave::TryAgain, &FailAt::none(), &ask).unwrap();
        assert!(matches!(out, Outcome::Done { .. }), "{point}: {out:?}");
        assert_done(&r.root, &["A", "B"], point);
        set_aside_or_live(
            &r.root,
            &[("state.db".into(), b"something else wrote this".to_vec())],
            point,
        );
        if point == "TO:state.db:aside" {
            set_aside_or_live(&r.root, &[("state.db".into(), before)], point);
        }
    }
}

/// `k.db` is gone: the backup of the same hash is copied again; without it R6 asks.
#[test]
fn t62_the_recorded_backup() {
    for (k_db, k) in [(false, true), (false, false), (true, false)] {
        let r = legacy(true);
        old_recovery_at(&r.root, "R8", Branch::BackupOnly);
        if !k_db {
            std::fs::remove_file(folder(&r.root).join("k.db")).unwrap();
        }
        if !k {
            std::fs::remove_dir_all(r.root.backups_dir()).unwrap();
        }
        let ask = Ask::new(Branch::BackupOnly);
        leave(&r.root, Leave::Rebuild, &FailAt::none(), &ask).unwrap();
        let asked = !k_db && !k;
        assert_eq!(ask.asked.borrow().len(), asked as usize, "{k_db} {k}");
        let want: &[&str] = if asked { &[] } else { &["A"] };
        assert_done(&r.root, want, &format!("{k_db} {k}"));
    }
}

/// R10: a finished database with the old writer minor is not `done`; it can be built again.
#[test]
fn t62_r10_refuses_the_numbers_of_an_older_build() {
    for sql in [
        "UPDATE meta SET min_writer_minor = 0",
        "PRAGMA user_version = 100",
    ] {
        let r = legacy(true);
        Journal::new_recovery(EPOCH, ID, NOW)
            .publish(&r.root, Duration::from_secs(1))
            .unwrap();
        let ask = Ask::new(Branch::MergeForward);
        let e = resume(&r.root, &FailAt::new("R9", Fault::Crash), &ask).unwrap_err();
        assert!(matches!(e, Error::Injected(_)));
        live(&r.root).execute_batch(sql).unwrap();
        let out = resume(&r.root, &FailAt::none(), &ask).unwrap();
        assert!(matches!(out, Outcome::Blocked(_)), "{sql}: {out:?}");
        let b = blocked(&r.root, &journal(&r.root)).unwrap();
        assert!(b.rebuild && b.step == RStep::R10, "{b:?}");
        leave(&r.root, Leave::Rebuild, &FailAt::none(), &ask).unwrap();
        assert_done(&r.root, &["A", "B"], sql);
        assert!(folder(&r.root).join("promoted-1").join("state.db").exists());
    }
}

/// The folder list: a folder added, removed or marked after R6 stops the promotion until the
/// user tries again, and the ids are given again from the new list.
#[test]
fn t59_folders_changed_after_r6() {
    let cases: Vec<(&str, u8)> = ["R6", "R7a", "R7b"]
        .into_iter()
        .flat_map(|p| (0..3).map(move |c| (p, c)))
        .collect();
    each(&cases, |(point, change)| {
        let r = legacy(true);
        let root = r.root.clone();
        let codex = root.profiles_dir().join("codex");
        let probe = Probe(|p: &str| {
            if p == *point {
                match change {
                    0 => std::fs::create_dir_all(codex.join("new")).unwrap(),
                    1 => std::fs::rename(codex.join(LEGACY), codex.join("kept")).unwrap(),
                    _ => {
                        let o = marks::Owner {
                            provider: "codex".into(),
                            id: LEGACY.into(),
                            h: marks::identity_hash("codex", "B"),
                        };
                        marks::write_owner(&codex.join(LEGACY), &o).unwrap();
                    }
                }
            }
        });
        Journal::new_recovery(EPOCH, ID, NOW)
            .publish(&root, Duration::from_secs(1))
            .unwrap();
        let ask = Ask::new(Branch::MergeForward);
        let out = resume(&root, &probe, &ask).unwrap();
        assert_eq!(
            out,
            Outcome::Blocked("login folders changed".into()),
            "{point} {change}"
        );
        assert!(!root.state_db().exists(), "nothing promoted");
        let out = leave(&root, Leave::TryAgain, &FailAt::none(), &ask).unwrap();
        assert!(matches!(out, Outcome::Done { .. }), "{point} {change}");
        let accounts = live_accounts(&root);
        assert_eq!(accounts.len(), 2);
        // Now proven for B: B keeps the id and its login.
        assert_eq!(accounts[1].1 == LEGACY, *change == 2, "{accounts:?}");
        assert_ne!(accounts[0].1, LEGACY);
    });
}

fn setup_1_0() -> Root {
    let r = root();
    {
        let (_w, s) = writer(&r.root);
        s.add_account(&codex("codex-acc1", "id-1"), NOW).unwrap();
        s.set_optin("codex-acc1", "", "wake", true, NOW).unwrap();
        to_1_0(s.conn());
    }
    for v in ["0.2.0", env!("CARGO_PKG_VERSION")] {
        std::fs::create_dir_all(r.root.versions_dir().join(v)).unwrap();
        std::fs::write(r.root.versions_dir().join(v).join("aq.exe"), v).unwrap();
    }
    aq_store::junction::create(&r.root.bin_dir(), &r.root.versions_dir().join("0.2.0")).unwrap();
    r
}

struct Nobody;
impl aq_store::activation::Quiesce for Nobody {
    fn signal_exit(&self, _root: &DataRoot) {}
}

fn activate(root: &DataRoot, to: &str, h: &dyn Hooks) -> aq_store::Result<i32> {
    let mut env = aq_store::activation::Env::new(&Nobody, h);
    env.quiesce_wait = Duration::from_millis(300);
    let req = aq_store::activation::Request {
        from: "0.2.0",
        to,
        target_schema: BUILD_SCHEMA,
        owner: EPOCH + 3,
        now: NOW,
    };
    e2e::activate(root, &req, &env).map(|o| o.exit_code())
}

fn assert_upgraded(r: &Root, what: &str) {
    let own = env!("CARGO_PKG_VERSION");
    let j = journal(&r.root);
    assert!(
        j.is_done() && j.is_activation() && !j.is_old_format(),
        "{what}"
    );
    assert_eq!(
        aq_store::activation::active_version(&r.root).as_deref(),
        Some(own),
        "{what}"
    );
    let c = live(&r.root);
    assert_eq!(q1::<i64>(&c, "PRAGMA user_version"), 101, "{what}");
    assert_eq!(
        q1::<i64>(&c, "SELECT min_writer_minor FROM meta"),
        1,
        "{what}"
    );
    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM account"), 1);
}

/// The upgrade from v0.2.0, stopped at each point: the journal is one that v0.2.0 cannot read,
/// a 1.0 state is not used, and running it again ends it.
#[test]
fn t62_upgrade_stopped_at_every_point() {
    let own = env!("CARGO_PKG_VERSION");
    let r = setup_1_0();
    let h = FailAt::none();
    assert_eq!(activate(&r.root, own, &h).unwrap(), 0);
    assert_upgraded(&r, "straight");
    assert_eq!(activate(&r.root, own, &FailAt::none()).unwrap(), 0);
    assert_upgraded(&r, "twice");
    let all = h.seen.into_inner();
    let cases: Vec<(String, bool)> = all
        .iter()
        .flat_map(|p| [(p.clone(), false), (p.clone(), true)])
        .collect();
    each(&cases, |(p, old)| {
        let r = setup_1_0();
        let h = FailAt::new(p, Fault::Crash);
        // The same stop in an upgrade that the v0.2.0 `aq.exe` runs: its own code.
        if let (true, Some(exe)) = (*old, e2e::old_driver()) {
            let request = serde_json::json!({ "op": "activate", "root": r.root.path(),
                "owner": EPOCH + 3, "now": NOW, "from": "0.2.0", "to": own,
                "targetSchema": [1, 0], "quiesceWaitMs": 300 });
            // It has fewer steps than this build, so it can also report `done`.
            let _ = e2e::old_run(&exe, request, &h, &|_| serde_json::Value::Null);
            assert!(journal(&r.root).is_old_format(), "{p}");
            assert_eq!(activate(&r.root, own, &FailAt::none()).unwrap(), 0, "{p}");
            assert_upgraded(&r, p);
            return;
        }
        assert!(activate(&r.root, own, &h).is_err(), "{p}");
        let word: serde_json::Value =
            serde_json::from_slice(&std::fs::read(r.root.activation_json()).unwrap()).unwrap();
        assert_eq!(word["kind"], "activation_2", "{p}");
        // The same stop in an upgrade that the v0.2.0 `aq.exe` ran.
        if *old && !journal(&r.root).is_done() {
            age_journal(&r.root);
        }
        assert_eq!(activate(&r.root, own, &FailAt::none()).unwrap(), 0, "{p}");
        assert_upgraded(&r, p);
    });
}

/// An upgrade that v0.2.0 reported as done without its migration or its switch.
#[test]
fn t62_a_false_completion_is_not_used() {
    let own = env!("CARGO_PKG_VERSION");
    let r = setup_1_0();
    std::fs::write(
        r.root.activation_json(),
        format!(r#"{{"state":"done","kind":"activation","owner":1,"step":8,"from":"0.2.0","to":"{own}"}}"#),
    )
    .unwrap();
    let before = tree_hashes(r.root.path());
    {
        let w = aq_store::lock::WriterLock::try_acquire(&r.root, EPOCH).unwrap();
        match Store::open_writer(&r.root, &w, BUILD_SCHEMA, NOW).unwrap() {
            OpenOutcome::Opened(s) => {
                assert!(!s.is_writable());
                assert!(s.set_nickname("codex-acc1", Some("x"), NOW).is_err());
            }
            o => panic!("{o:?}"),
        }
    }
    let db = |t: &[(PathBuf, String)]| t.iter().find(|f| f.0.ends_with("state.db")).cloned();
    assert_eq!(db(&tree_hashes(r.root.path())), db(&before));
    assert_eq!(activate(&r.root, own, &FailAt::none()).unwrap(), 0);
    assert_upgraded(&r, "repaired");
}

/// The way back to v0.2.0 is closed: exit 7, no journal, `bin\` as it was.
#[test]
fn t62_activating_an_older_build_is_refused() {
    let own = env!("CARGO_PKG_VERSION");
    let r = setup_1_0();
    assert_eq!(activate(&r.root, own, &FailAt::none()).unwrap(), 0);
    let journal_before = std::fs::read(r.root.activation_json()).unwrap();
    for v in ["0.2.0", "0.1.0", "0.2.1-rc1", "latest", ""] {
        let e = activate(&r.root, v, &FailAt::none()).unwrap_err();
        assert_eq!(e.activate_exit_code(), 7, "{v}: {e}");
        assert_eq!(
            std::fs::read(r.root.activation_json()).unwrap(),
            journal_before
        );
        assert_upgraded(&r, v);
    }
    // A pending journal towards v0.2.0 is not resumed.
    std::fs::write(
        r.root.activation_json(),
        r#"{"state":"in_progress","kind":"activation","owner":1,"step":4,"from":"0.2.1","to":"0.2.0"}"#,
    )
    .unwrap();
    let before = std::fs::read(r.root.activation_json()).unwrap();
    assert!(activate(&r.root, own, &FailAt::none()).is_err());
    assert_eq!(std::fs::read(r.root.activation_json()).unwrap(), before);
}

/// The journal of v0.2.1 is unreadable for the two words that v0.2.0 knows.
#[test]
fn t62_format_2_words() {
    let r = root();
    std::fs::create_dir_all(r.root.path()).unwrap();
    for (j, word) in [
        (Journal::new_recovery(1, ID, NOW), "recovery_2"),
        (Journal::new_activation(1, "0.2.0", "0.2.1"), "activation_2"),
    ] {
        j.publish(&r.root, Duration::from_secs(1)).unwrap();
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(r.root.activation_json()).unwrap()).unwrap();
        assert_eq!(v["kind"], word);
        age_journal(&r.root);
        let old = journal(&r.root);
        assert!(old.is_old_format());
        assert!(old.publish(&r.root, Duration::from_secs(1)).is_err());
    }
}

/// Both files lost after the upgrade, then *Start empty*: every login folder is kept.
#[test]
fn t62_a_1_0_backup_and_an_empty_start_keep_every_login_folder() {
    for branch in [Branch::BackupOnly, Branch::Empty] {
        let r = legacy(true);
        for (name, _) in trio(&r.root) {
            std::fs::remove_file(r.root.path().join(name)).unwrap();
        }
        let logins = tree_hashes(&r.root.profiles_dir());
        resume(&r.root, &FailAt::none(), &Ask::new(branch)).unwrap();
        assert_done(&r.root, identities(branch), "1.0 backup");
        assert_eq!(tree_hashes(&r.root.profiles_dir()), logins);
        let c = live(&r.root);
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM account WHERE id = ?1",
                params![LEGACY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, i64::from(branch == Branch::BackupOnly));
    }
}
