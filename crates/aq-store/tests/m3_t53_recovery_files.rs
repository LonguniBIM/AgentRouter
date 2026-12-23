//! T53 (store part) — the recovery file protocol of SPEC §6.7 R1–R10 with crash injection at
//! every numbered point, through the `Hooks` fault-injection seam. PLAN 5.3 §5 T53.

mod common;

use aq_store::admission::Admission;
use aq_store::journal::{Branch, Journal, JournalState, RStep};
use aq_store::recovery::{self, Outcome};
use aq_store::{DataRoot, Error};
use common::*;
use std::time::Duration;

/// K as a backup and L as a live trio (`state.db`, `-wal`, `-shm`) with a WAL-only action.
fn scenario(r: &Root) {
    make_backup(&r.root, |f| {
        f.account("acc1", "id-1", 100);
        f.account("acc2", "id-2", 100);
        f.gate("acc1", "open", None, None, None);
        f.action("rk", "reset", "acc1", "id-1", "dispatched", None, 100);
    });
    let scratch = r._dir.path().join("l-scratch.db");
    let conn = open_fixture(&scratch);
    {
        let f = Fx { c: &conn };
        f.account("acc1", "id-1", 100);
        f.account("acc2", "id-2", 150);
        f.gate("acc1", "in_flight", None, Some("wl"), None);
        f.action("wl", "wake", "acc1", "id-1", "dispatched", None, 200);
        f.optin("acc1", "wake");
        conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        f.action("rl-wal", "reset", "acc2", "id-2", "dispatched", None, 210);
        f.log("log-1", 300);
        conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
    }
    for (src, dst) in [
        (scratch.clone(), r.root.state_db()),
        (scratch.with_extension("db-wal"), r.root.state_wal()),
        (scratch.with_extension("db-shm"), r.root.state_shm()),
    ] {
        std::fs::copy(src, dst).unwrap();
    }
    drop(conn);
}

fn env_run(root: &DataRoot, hooks: &dyn aq_store::hooks::Hooks) -> aq_store::Result<Outcome> {
    let ch = Choose(Branch::MergeForward);
    let env = recovery::Env::new(hooks, &ch);
    recovery::run(root, EPOCH + 7, NOW, None, &env)
}

/// The resumed run's `logicalDigest`; byte hashes are compared only for the one file a run
/// built (checked at R8 in `t53_r8_promotes_exactly_the_built_file`).
fn final_digest(root: &DataRoot) -> String {
    let j = Journal::read(root).unwrap().unwrap();
    assert!(j.is_done());
    let built = j.built.unwrap();
    assert_eq!(built.logical_digest, j.transformed.unwrap().logical_digest);
    built.logical_digest
}

#[test]
fn t53_r8_promotes_exactly_the_built_file() {
    let r = root();
    scenario(&r);
    let root2 = r.root.clone();
    let checked = std::cell::Cell::new(false);
    let probe = Probe(|p: &str| {
        if p == "R8" {
            let j = Journal::read(&root2).unwrap().unwrap();
            assert_eq!(sha(&root2.state_db()), j.built.clone().unwrap().sha256);
            let d = aq_store::digest::logical_digest(&live(&root2), "main").unwrap();
            assert_eq!(d, j.built.unwrap().logical_digest);
            checked.set(true);
        }
    });
    env_run(&r.root, &probe).unwrap();
    assert!(checked.get());
}

fn uninterrupted_digest() -> String {
    let r = root();
    scenario(&r);
    assert_eq!(
        env_run(&r.root, &FailAt::none()).unwrap(),
        Outcome::Done {
            history_complete: true
        }
    );
    final_digest(&r.root)
}

const CRASH_POINTS: &[&str] = &[
    "R1",
    "R2",
    "R3:state.db:part",
    "R3:state.db:verified",
    "R3:state.db:renamed",
    "R3:state.db-wal:part",
    "R3:state.db-wal:verified",
    "R3:state.db-wal:renamed",
    "R3:state.db-shm:part",
    "R3:state.db-shm:verified",
    "R3:state.db-shm:renamed",
    "R3",
    "R4:state.db-shm",
    "R4:state.db-wal",
    "R4:state.db",
    "R4",
    "R5",
    "R6:copied",
    "R6",
    "R7a:inside",
    "R7a",
    "R7b:inside",
    "R7b:committed",
    "R7b",
    "R8:before",
    "R8:renamed",
    "R8",
    "R9",
    "R10:meta",
];

fn crash_then_resume(point: &str, fault: Fault) -> String {
    let r = root();
    scenario(&r);
    let hooks = FailAt::new(point, fault);
    let err = env_run(&r.root, &hooks).expect_err(point);
    match fault {
        Fault::Crash => assert!(matches!(err, Error::Injected(_)), "{point}: {err}"),
        Fault::DiskFull => assert!(err.is_storage_full(), "{point}: {err}"),
    }
    assert!(hooks.fired.get(), "{point} was reached");
    // After the crash the journal is not done, so every admission fails closed.
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert!(!j.is_done(), "{point}");
    assert_ne!(
        j.state,
        JournalState::Blocked,
        "{point}: a crash is not a block"
    );
    assert!(
        Admission::enter(&r.root, Duration::from_millis(50)).is_err(),
        "{point}"
    );
    let id_before = j.recovery_id.clone();
    // Evidence intact: every staged file still matches the manifest.
    let lost = r
        .root
        .recovery_dir(id_before.as_deref().unwrap())
        .join("lost");
    for e in j
        .manifest
        .iter()
        .flatten()
        .filter(|e| j.staged.contains(&e.name))
    {
        assert_eq!(
            sha(&lost.join(&e.name)),
            e.sha256.clone().unwrap(),
            "{point}"
        );
    }
    // The next owner resumes at the first unrecorded step, with the same recoveryId.
    let resumed = FailAt::none();
    assert_eq!(
        env_run(&r.root, &resumed).unwrap(),
        Outcome::Done {
            history_complete: true
        },
        "{point}"
    );
    let j2 = Journal::read(&r.root).unwrap().unwrap();
    assert_eq!(
        j2.recovery_id, id_before,
        "{point}: a new recovery id was created"
    );
    if let Some(s) = j.recovery_step() {
        let first = resumed.seen.borrow().first().cloned().unwrap_or_default();
        assert_eq!(first, "R1", "{point}");
        // No recorded step ran again.
        for done in ["R2", "R3", "R4", "R5", "R6", "R7a", "R7b", "R8", "R9"] {
            let step: RStep = serde_json::from_value(serde_json::json!(done)).unwrap();
            if step <= s {
                assert!(
                    !resumed.seen.borrow().iter().any(|p| p == done),
                    "{point}: {done} ran again"
                );
            }
        }
    }
    final_digest(&r.root)
}

#[test]
fn t53_crash_after_each_point_resumes_to_same_logical_digest() {
    let want = uninterrupted_digest();
    for p in CRASH_POINTS {
        assert_eq!(crash_then_resume(p, Fault::Crash), want, "crash at {p}");
    }
}

#[test]
fn t53_r7a_stage_db_deleted_and_redone_on_resume() {
    let r = root();
    scenario(&r);
    let _ = env_run(&r.root, &FailAt::new("R7a:inside", Fault::Crash)).unwrap_err();
    let id = Journal::read(&r.root)
        .unwrap()
        .unwrap()
        .recovery_id
        .unwrap();
    let stage = r.root.recovery_dir(&id).join("stage.db");
    assert!(stage.exists(), "partial stage.db left by the crash");
    assert_eq!(
        env_run(&r.root, &FailAt::none()).unwrap(),
        Outcome::Done {
            history_complete: true
        }
    );
}

#[test]
fn t53_r7b_new_db_without_recorded_hash_is_rebuilt_with_hash_is_promoted() {
    // Without the recorded hash: new.db complete but R7b not recorded.
    let r = root();
    scenario(&r);
    let _ = env_run(&r.root, &FailAt::new("R7b:committed", Fault::Crash)).unwrap_err();
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert!(j.built.is_none());
    let new = r
        .root
        .recovery_dir(j.recovery_id.as_deref().unwrap())
        .join("new.db");
    assert!(new.exists());
    assert_eq!(
        env_run(&r.root, &FailAt::none()).unwrap(),
        Outcome::Done {
            history_complete: true
        }
    );
    // With the recorded hash: R8 promotes exactly that file.
    let r = root();
    scenario(&r);
    let _ = env_run(&r.root, &FailAt::new("R7b", Fault::Crash)).unwrap_err();
    let j = Journal::read(&r.root).unwrap().unwrap();
    let built = j.built.clone().unwrap();
    let new = r
        .root
        .recovery_dir(j.recovery_id.as_deref().unwrap())
        .join("new.db");
    assert_eq!(sha(&new), built.sha256);
    let resumed = FailAt::none();
    env_run(&r.root, &resumed).unwrap();
    assert!(
        !resumed.seen.borrow().iter().any(|p| p == "R7b:committed"),
        "R7b not redone"
    );
    assert!(!new.exists());
}

#[test]
fn t53_no_live_file_deleted_before_all_staged() {
    let r = root();
    scenario(&r);
    let root2 = r.root.clone();
    let probe = Probe(|p: &str| {
        if p.starts_with("R3") || p == "R2" || p == "R1" {
            for f in [root2.state_db(), root2.state_wal(), root2.state_shm()] {
                assert!(f.exists(), "{p}: {f:?} deleted early");
            }
        }
    });
    assert_eq!(
        env_run(&r.root, &probe).unwrap(),
        Outcome::Done {
            history_complete: true
        }
    );
}

#[test]
fn t53_live_file_changed_between_r2_and_r3_blocks_nothing_deleted() {
    let r = root();
    scenario(&r);
    let wal = r.root.state_wal();
    let probe = Probe(|p: &str| {
        if p == "R2" {
            let mut b = std::fs::read(&wal).unwrap();
            b.extend_from_slice(b"changed");
            std::fs::write(&wal, b).unwrap();
        }
    });
    let out = env_run(&r.root, &probe).unwrap();
    assert_eq!(out, Outcome::Blocked("source changed".into()));
    for f in [r.root.state_db(), r.root.state_wal(), r.root.state_shm()] {
        assert!(f.exists(), "{f:?} deleted");
    }
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert_eq!(j.state, JournalState::Blocked);
    assert!(Admission::enter(&r.root, Duration::from_millis(50)).is_err());
    // A blocked recovery stays blocked on a new start; the user decides.
    assert!(matches!(
        env_run(&r.root, &FailAt::none()).unwrap(),
        Outcome::Blocked(_)
    ));
}

#[test]
fn t53_live_file_with_other_hash_during_r4_blocks() {
    let r = root();
    scenario(&r);
    let shm = r.root.state_shm();
    let probe = Probe(|p: &str| {
        if p == "R3" {
            std::fs::write(&shm, b"written by someone else").unwrap();
        }
    });
    let out = env_run(&r.root, &probe).unwrap();
    assert!(
        matches!(&out, Outcome::Blocked(r) if r.contains("state.db-shm")),
        "{out:?}"
    );
    assert!(r.root.state_db().exists() && r.root.state_wal().exists());
}

#[test]
fn t53_stale_recovery_folders_and_old_lost_files_never_read_or_changed() {
    let r = root();
    scenario(&r);
    let old = r.root.recovery_dir("00000000-old-tool-version");
    std::fs::create_dir_all(old.join("lost")).unwrap();
    std::fs::write(old.join("lost").join("state.db"), b"old evidence").unwrap();
    std::fs::write(old.join("k.db"), b"old k").unwrap();
    std::fs::write(old.join("new.db"), b"old new").unwrap();
    let lost_file = r.root.path().join("state.db.lost-20250101T000000Z");
    std::fs::write(&lost_file, b"from an earlier tool version").unwrap();
    let before = (tree_hashes(&old), sha(&lost_file));
    assert_eq!(
        env_run(&r.root, &FailAt::none()).unwrap(),
        Outcome::Done {
            history_complete: true
        }
    );
    assert_eq!((tree_hashes(&old), sha(&lost_file)), before);
}

#[test]
fn t53_only_state_db_present_records_wal_and_shm_absent() {
    let r = root();
    make_backup(&r.root, |f| f.account("acc1", "id-1", 100));
    make_live(&r.root, |f| f.account("acc1", "id-1", 200));
    assert!(!r.root.state_wal().exists() && !r.root.state_shm().exists());
    assert_eq!(
        env_run(&r.root, &FailAt::none()).unwrap(),
        Outcome::Done {
            history_complete: true
        }
    );
    let j = Journal::read(&r.root).unwrap().unwrap();
    let m = j.manifest.unwrap();
    assert!(m[0].present && !m[1].present && !m[2].present);
}

#[test]
fn t53_wal_only_committed_action_in_new_db() {
    let r = root();
    scenario(&r);
    env_run(&r.root, &FailAt::none()).unwrap();
    assert_eq!(
        action_state(&live(&r.root), "rl-wal"),
        ("quarantined".into(), Some("unknown".into()))
    );
}

#[test]
fn t53_disk_full_during_r3_r7a_r7b_fails_step_and_resumes() {
    let want = uninterrupted_digest();
    for p in ["R3:state.db-wal:copy", "R7a:inside", "R7b:inside"] {
        assert_eq!(
            crash_then_resume(p, Fault::DiskFull),
            want,
            "disk full at {p}"
        );
    }
}

#[test]
fn t53_second_initiator_during_each_step_exits_9_and_admissions_fail_closed() {
    let r = root();
    scenario(&r);
    let root2 = r.root.clone();
    let seen = std::cell::RefCell::new(0usize);
    let probe = Probe(|p: &str| {
        if p == "R10" {
            return;
        }
        *seen.borrow_mut() += 1;
        // A second recovery initiator.
        let h = FailAt::none();
        let e = env_run(&root2, &h).unwrap_err();
        assert!(matches!(e, Error::ActivationBusy), "{p}: {e}");
        assert_eq!(e.activate_exit_code(), 9);
        // A second activation initiator.
        let q = NoQuiesce;
        let env = aq_store::activation::Env::new(&q, &h);
        let req = aq_store::activation::Request {
            from: "0.1.0",
            to: "0.2.0",
            target_schema: aq_store::BUILD_SCHEMA,
            owner: 1,
            now: NOW,
        };
        let e = aq_store::activation::activate(&root2, &req, &env).unwrap_err();
        assert_eq!(e.activate_exit_code(), 9, "{p}");
        // Every admission between R1 and R10 fails closed.
        assert!(
            Admission::enter(&root2, Duration::from_millis(50)).is_err(),
            "{p}"
        );
    });
    assert_eq!(
        env_run(&r.root, &probe).unwrap(),
        Outcome::Done {
            history_complete: true
        }
    );
    assert!(*seen.borrow() >= 20);
}

struct NoQuiesce;
impl aq_store::activation::Quiesce for NoQuiesce {
    fn signal_exit(&self, _root: &DataRoot) {}
}

/// A deliberately missing pre-load check (test-only flag) lets a merge defect reach R7b, whose
/// constraints refuse it: the load rolls back, the run ends `blocked`, nothing is promoted.
#[test]
fn t53_missing_preload_check_fails_r7b_constraint_blocked_nothing_promoted() {
    fn duplicate_action(stage: &rusqlite::Connection) {
        stage
            .execute_batch("INSERT INTO action SELECT * FROM action WHERE id = 'rk';")
            .unwrap();
    }
    // With the check: R7a blocks on check 2.
    let r = root();
    scenario(&r);
    let mut h = FailAt::none();
    h.tamper = Some(duplicate_action);
    let out = env_run(&r.root, &h).unwrap();
    assert!(
        matches!(&out, Outcome::Blocked(s) if s.contains("pre-load check failed: [(2,")),
        "{out:?}"
    );
    assert!(!r.root.state_db().exists());

    // Without check 2: R7b's primary key refuses the load.
    let r = root();
    scenario(&r);
    let mut h = FailAt::none();
    h.tamper = Some(duplicate_action);
    h.skip_check = Some(2);
    let out = env_run(&r.root, &h).unwrap();
    assert!(
        matches!(&out, Outcome::Blocked(s) if s.contains("R7b constraint failure")),
        "{out:?}"
    );
    assert!(!r.root.state_db().exists(), "nothing promoted");
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert_eq!(j.state, JournalState::Blocked);
    assert!(j.built.is_none());
    let new = r
        .root
        .recovery_dir(j.recovery_id.as_deref().unwrap())
        .join("new.db");
    let n: i64 = rusqlite::Connection::open(&new)
        .unwrap()
        .query_row("SELECT count(*) FROM action", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0, "the load rolled back");
    assert!(Admission::enter(&r.root, Duration::from_millis(50)).is_err());
}
