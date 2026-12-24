//! T57 — leaving a blocked recovery (SPEC 5.5 §6.7, D20): Try again and Start over.

mod common;

use aq_store::admission::Admission;
use aq_store::hooks::Hooks;
use aq_store::journal::{Branch, Journal, JournalState, RStep};
use aq_store::recovery::{self, Leave, Outcome, blocked};
use aq_store::{DataRoot, Error};
use common::*;
use std::path::PathBuf;
use std::time::Duration;

const DONE: Outcome = Outcome::Done {
    history_complete: true,
};

fn run(root: &DataRoot, hooks: &dyn Hooks) -> Outcome {
    let ch = Choose(Branch::MergeForward);
    e2e::recovery_run(root, EPOCH + 7, NOW, &recovery::Env::new(hooks, &ch)).unwrap()
}

fn leave_with(
    root: &DataRoot,
    how: Leave,
    branch: Branch,
    hooks: &dyn Hooks,
) -> aq_store::Result<Outcome> {
    let ch = Choose(branch);
    let env = recovery::Env::new(hooks, &ch);
    e2e::recovery_leave(root, EPOCH + 8, NOW + 60, &env, how)
}

/// In this process always: a merge defect needs the test-only `tamper_stage` hook, which a
/// release build does not have.
fn run_local(root: &DataRoot, hooks: &dyn Hooks) -> Outcome {
    let ch = Choose(Branch::MergeForward);
    recovery::run(root, EPOCH + 7, NOW, None, &recovery::Env::new(hooks, &ch)).unwrap()
}

fn leave_local(root: &DataRoot, how: Leave, hooks: &dyn Hooks) -> Outcome {
    let ch = Choose(Branch::MergeForward);
    let env = recovery::Env::new(hooks, &ch);
    recovery::leave_blocked(root, EPOCH + 8, NOW + 60, None, &env, how).unwrap()
}

fn again(root: &DataRoot) -> Outcome {
    leave_with(root, Leave::TryAgain, Branch::MergeForward, &FailAt::none()).unwrap()
}

fn journal(root: &DataRoot) -> Journal {
    Journal::read(root).unwrap().unwrap()
}

fn folder(root: &DataRoot) -> PathBuf {
    root.recovery_dir(journal(root).recovery_id.as_deref().unwrap())
}

/// Blocked at `step`, naming `files`; every gate is closed.
fn assert_blocked(root: &DataRoot, out: &Outcome, step: RStep, files: &[&str], start_over: bool) {
    assert!(matches!(out, Outcome::Blocked(_)), "{out:?}");
    let b = blocked(root, &journal(root)).unwrap();
    assert_eq!((b.step, b.start_over), (step, start_over), "{b:?}");
    assert_eq!(b.files, files, "{b:?}");
    assert!(Admission::enter(root, Duration::from_millis(50)).is_err());
}

/// The recovery ended, kept its id, and wrote down each retry.
fn assert_done(root: &DataRoot, out: Outcome, id: &Option<String>, retries: &[RStep]) {
    assert_eq!(out, DONE);
    let j = journal(root);
    assert_eq!(j.state, JournalState::Done);
    assert_eq!(&j.recovery_id, id);
    let steps: Vec<RStep> = j.retries.iter().map(|r| r.step).collect();
    assert_eq!(steps, retries);
    assert!(j.retries.iter().all(|r| !r.reason.is_empty()));
    assert!(Admission::enter(root, Duration::from_millis(50)).is_ok());
}

/// Writes a foreign `name` when the run reaches `point`.
fn foreign(root: &DataRoot, point: &'static str, name: &'static str) -> impl Hooks {
    let p = root.path().join(name);
    Probe(move |at: &str| {
        if at == point {
            std::fs::write(&p, b"written by someone else").unwrap();
        }
    })
}

fn move_away(r: &Root, name: &str) -> PathBuf {
    let to = r._dir.path().join(format!("moved-{name}"));
    std::fs::rename(r.root.path().join(name), &to).unwrap();
    to
}

/// D26: a reader during an open recovery (the window, `aq read`) opens `state.db` immutable. It
/// creates no `-shm` or `-wal` after the R2 manifest, so R4 does not block on a file it made.
#[test]
fn t57_d26_reader_during_recovery_creates_no_live_file() {
    for shm in [true, false] {
        let r = root();
        scenario(&r);
        if !shm {
            let _ = std::fs::remove_file(r.root.state_shm());
        }
        let root = r.root.clone();
        let trio = move || {
            ["state.db", "state.db-wal", "state.db-shm"]
                .map(|f| std::fs::read(root.path().join(f)).ok())
        };
        let root = r.root.clone();
        let probe = Probe(|p: &str| {
            if p == "R2" {
                let before = trio();
                let s = aq_store::Store::open_reader(&root, aq_store::BUILD_SCHEMA).unwrap();
                let n: i64 = s
                    .conn()
                    .query_row("SELECT count(*) FROM account", [], |r| r.get(0))
                    .unwrap();
                assert!(n >= 1);
                drop(s);
                assert!(
                    trio() == before,
                    "the reader changed a live file (shm {shm})"
                );
            }
        });
        let out = run(&r.root, &probe);
        assert_eq!(
            out,
            Outcome::Done {
                history_complete: true
            },
            "{out:?}"
        );
    }
}

#[test]
fn t57_r3_try_again_and_start_over() {
    let r = root();
    scenario(&r);
    let original = std::fs::read(r.root.state_wal()).unwrap();
    let out = run(&r.root, &foreign(&r.root, "R2", "state.db-wal"));
    assert_blocked(&r.root, &out, RStep::R3, &["state.db-wal"], true);
    // The same cause blocks again.
    let out = again(&r.root);
    assert_blocked(&r.root, &out, RStep::R3, &["state.db-wal"], true);
    let id = journal(&r.root).recovery_id;
    std::fs::write(r.root.state_wal(), &original).unwrap();
    let out = again(&r.root);
    assert_done(&r.root, out, &id, &[RStep::R3, RStep::R3]);

    // Start over takes the files as they are now, and keeps the old folder.
    let r = root();
    scenario(&r);
    let mut changed = original;
    changed.extend_from_slice(b"changed");
    let wal = r.root.state_wal();
    let probe = Probe(|p: &str| {
        if p == "R2" {
            std::fs::write(&wal, &changed).unwrap();
        }
    });
    let out = run(&r.root, &probe);
    assert_blocked(&r.root, &out, RStep::R3, &["state.db-wal"], true);
    let (old, old_id) = (folder(&r.root), journal(&r.root).recovery_id);
    let before = tree_hashes(&old);
    let out = leave_with(
        &r.root,
        Leave::StartOver,
        Branch::BackupOnly,
        &FailAt::none(),
    )
    .unwrap();
    assert!(matches!(out, Outcome::Done { .. }), "{out:?}");
    let j = journal(&r.root);
    assert_ne!(j.recovery_id, old_id);
    assert!(j.retries.is_empty());
    assert_eq!(tree_hashes(&old), before, "the old evidence is unchanged");
    assert_eq!(
        std::fs::read(folder(&r.root).join("lost").join("state.db-wal")).unwrap(),
        changed
    );
}

#[test]
fn t57_r4_start_over_only_before_a_deletion() {
    // `-shm` is the first file R4 deletes, so nothing is gone yet.
    let r = root();
    scenario(&r);
    let out = run(&r.root, &foreign(&r.root, "R3", "state.db-shm"));
    assert_blocked(&r.root, &out, RStep::R4, &["state.db-shm"], true);
    let id = journal(&r.root).recovery_id;
    let moved = move_away(&r, "state.db-shm");
    let out = again(&r.root);
    assert_done(&r.root, out, &id, &[RStep::R4]);
    assert_eq!(std::fs::read(moved).unwrap(), b"written by someone else");

    // `state.db` is the last: `-shm` and `-wal` are already deleted.
    let r = root();
    scenario(&r);
    let out = run(&r.root, &foreign(&r.root, "R4:state.db-wal", "state.db"));
    assert_blocked(&r.root, &out, RStep::R4, &["state.db"], false);
    let e = leave_with(&r.root, Leave::StartOver, Branch::Empty, &FailAt::none()).unwrap_err();
    assert!(matches!(e, Error::Journal(_)), "{e}");
    let out = again(&r.root);
    assert_blocked(&r.root, &out, RStep::R4, &["state.db"], false);
    assert_eq!(
        std::fs::read(r.root.state_db()).unwrap(),
        b"written by someone else",
        "the app never touches the foreign file"
    );
    let id = journal(&r.root).recovery_id;
    move_away(&r, "state.db");
    let out = again(&r.root);
    assert_done(&r.root, out, &id, &[RStep::R4, RStep::R4]);
}

#[test]
fn t57_r6_damaged_backup_asks_again() {
    let r = root();
    scenario(&r);
    let backup = std::fs::read_dir(r.root.backups_dir())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let good = std::fs::read(&backup).unwrap();
    // Damage the pages after the schema, so that the file still opens.
    let mut bad = good.clone();
    let from = bad.len() / 2;
    bad[from..].fill(0xA5);
    std::fs::write(&backup, &bad).unwrap();
    let out = run(&r.root, &FailAt::none());
    assert_blocked(&r.root, &out, RStep::R6, &[], false);
    let out = again(&r.root);
    assert_blocked(&r.root, &out, RStep::R6, &[], false);
    let id = journal(&r.root).recovery_id;
    std::fs::write(&backup, &good).unwrap();
    let out = again(&r.root);
    assert_done(&r.root, out, &id, &[RStep::R6, RStep::R6]);
}

fn duplicate_action(stage: &rusqlite::Connection) {
    stage
        .execute_batch("INSERT INTO action SELECT * FROM action WHERE id = 'rk';")
        .unwrap();
}

#[test]
fn t57_r7_the_choice_is_asked_again() {
    for (skip, step) in [(None, RStep::R7a), (Some(2), RStep::R7b)] {
        let faulty = || {
            let mut h = FailAt::none();
            h.tamper = Some(duplicate_action);
            h.skip_check = skip;
            h
        };
        let r = root();
        scenario(&r);
        let out = run_local(&r.root, &faulty());
        assert_blocked(&r.root, &out, step, &[], false);
        let kept = [folder(&r.root).join("lost"), r.root.backups_dir()];
        let before = kept.each_ref().map(|d| tree_hashes(d));
        let id = journal(&r.root).recovery_id;
        let out = leave_local(&r.root, Leave::TryAgain, &faulty());
        assert_blocked(&r.root, &out, step, &[], false);

        // Another answer: start empty. The first choice and its files are gone.
        let h = FailAt::none();
        let out = leave_with(&r.root, Leave::TryAgain, Branch::Empty, &h).unwrap();
        assert!(matches!(out, Outcome::Done { .. }), "{out:?}");
        assert!(h.seen.borrow().iter().any(|p| p == "R6"), "asked again");
        let j = journal(&r.root);
        assert_eq!(j.recovery_id, id);
        assert_eq!(j.choice.unwrap().branch, Branch::Empty);
        assert_eq!(j.retries.len(), 2);
        assert!(!folder(&r.root).join("k.db").exists());
        assert_eq!(kept.each_ref().map(|d| tree_hashes(d)), before);
    }
}

#[test]
fn t57_r8_foreign_live_file_or_missing_new_db() {
    for name in ["state.db", "state.db-wal"] {
        let r = root();
        scenario(&r);
        let out = run(&r.root, &foreign(&r.root, "R7b", name));
        assert_blocked(&r.root, &out, RStep::R8, &[name], false);
        let out = again(&r.root);
        assert_blocked(&r.root, &out, RStep::R8, &[name], false);
        assert_eq!(
            std::fs::read(r.root.path().join(name)).unwrap(),
            b"written by someone else"
        );
        let (id, built) = (journal(&r.root).recovery_id, journal(&r.root).built);
        move_away(&r, name);
        let out = again(&r.root);
        assert_done(&r.root, out, &id, &[RStep::R8, RStep::R8]);
        assert_eq!(journal(&r.root).built, built, "the built file was promoted");
    }

    // `new.db` is gone, and there is no live database: it is built again.
    let r = root();
    scenario(&r);
    let root2 = r.root.clone();
    let out = run(
        &r.root,
        &Probe(|p: &str| {
            if p == "R7b" {
                std::fs::remove_file(folder(&root2).join("new.db")).unwrap();
            }
        }),
    );
    assert_blocked(&r.root, &out, RStep::R8, &[], false);
    let (id, digest) = (
        journal(&r.root).recovery_id,
        journal(&r.root).built.unwrap().logical_digest,
    );
    let out = again(&r.root);
    assert_done(&r.root, out, &id, &[RStep::R8]);
    assert_eq!(journal(&r.root).built.unwrap().logical_digest, digest);
}

/// A crash before the journal write leaves the recovery blocked; one after it, resumed.
#[test]
fn t57_crash_before_and_after_the_journal_write() {
    for how in [Leave::TryAgain, Leave::StartOver] {
        for (point, state) in [
            ("D20:before", JournalState::Blocked),
            ("D20:published", JournalState::InProgress),
        ] {
            let r = root();
            scenario(&r);
            run(&r.root, &foreign(&r.root, "R3", "state.db-shm"));
            move_away(&r, "state.db-shm");
            let h = FailAt::new(point, Fault::Crash);
            let e = leave_with(&r.root, how, Branch::MergeForward, &h).unwrap_err();
            assert!(matches!(e, Error::Injected(_)), "{e}");
            assert_eq!(journal(&r.root).state, state, "{how:?} {point}");
            assert!(Admission::enter(&r.root, Duration::from_millis(50)).is_err());
            let out = if state == JournalState::Blocked {
                // Nothing continues without a click.
                assert!(matches!(run(&r.root, &FailAt::none()), Outcome::Blocked(_)));
                again(&r.root)
            } else {
                run(&r.root, &FailAt::none())
            };
            assert_eq!(out, DONE, "{how:?} {point}");
        }
    }

    // After R7 the files are removed first: a crash there can be tried again.
    let r = root();
    scenario(&r);
    let mut h = FailAt::none();
    h.tamper = Some(duplicate_action);
    run_local(&r.root, &h);
    let h = FailAt::new("D20:before", Fault::Crash);
    leave_with(&r.root, Leave::TryAgain, Branch::MergeForward, &h).unwrap_err();
    assert_eq!(journal(&r.root).state, JournalState::Blocked);
    assert_eq!(again(&r.root), DONE);
}

#[test]
fn t57_second_process_gets_exit_9_and_nothing_else_can_be_left() {
    let r = root();
    scenario(&r);
    run(&r.root, &foreign(&r.root, "R3", "state.db-shm"));
    move_away(&r, "state.db-shm");
    let root2 = r.root.clone();
    let probe = Probe(|p: &str| {
        if p.starts_with("D20") {
            for how in [Leave::TryAgain, Leave::StartOver] {
                let e = leave_with(&root2, how, Branch::Empty, &FailAt::none()).unwrap_err();
                assert_eq!(e.activate_exit_code(), 9, "{p}: {e}");
            }
        }
        if p != "R10" {
            assert!(Admission::enter(&root2, Duration::from_millis(50)).is_err());
        }
    });
    let out = leave_with(&r.root, Leave::TryAgain, Branch::MergeForward, &probe).unwrap();
    assert_eq!(out, DONE);
    // A recovery that is not blocked cannot be left.
    let e = leave_with(&r.root, Leave::StartOver, Branch::Empty, &FailAt::none()).unwrap_err();
    assert!(matches!(e, Error::Journal(_)), "{e}");
}

/// M8 finding: L passes R5 as readable-partial, but holds damaged pages that only the merge
/// reads. R7a blocks (it used to fail with an error and leave every gate closed, with no way
/// on); Try again asks R6 again, and restoring K alone reaches R10.
#[test]
fn t57_r7a_damaged_l_blocks_and_another_choice_finishes() {
    let r = root();
    scenario(&r);
    let p = r.root.state_db();
    let mut bytes = std::fs::read(&p).unwrap();
    let n = bytes.len();
    for b in &mut bytes[n / 2..(n / 2 + 4096).min(n)] {
        *b = 0x5a;
    }
    std::fs::write(&p, bytes).unwrap();
    let out = run(&r.root, &FailAt::none());
    assert!(
        matches!(&out, Outcome::Blocked(s) if s.contains("could not be read during the merge")),
        "{out:?}"
    );
    assert_blocked(&r.root, &out, RStep::R7a, &[], false);
    let id = journal(&r.root).recovery_id;
    let out = leave_with(
        &r.root,
        Leave::TryAgain,
        Branch::BackupOnly,
        &FailAt::none(),
    )
    .unwrap();
    assert_eq!(
        out,
        Outcome::Done {
            history_complete: false
        }
    );
    let j = journal(&r.root);
    assert_eq!(j.recovery_id, id);
    assert_eq!(j.choice.unwrap().branch, Branch::BackupOnly);
}
