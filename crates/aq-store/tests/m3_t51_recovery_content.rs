//! T51 (store part) — recovery content, SPEC §6.7 merge rules, NORMALIZE, completeness,
//! pre-load checks and post-load assertions. PLAN 5.3 §5 T51.

mod common;

use aq_store::admission::Admission;
use aq_store::digest::logical_digest;
use aq_store::journal::{Branch, Classification, Journal};
use aq_store::recovery::{self, Outcome, preload_checks};
use aq_store::store::Store;
use aq_store::{DataRoot, OpenOutcome, RecoveryTrigger};
use common::*;
use std::cell::RefCell;
use std::time::Duration;

/// Run a recovery to the end with `hooks` and a fixed branch.
fn recover_with(root: &DataRoot, branch: Branch, hooks: &dyn aq_store::hooks::Hooks) -> Outcome {
    let ch = Choose(branch);
    let env = recovery::Env::new(hooks, &ch);
    e2e::recovery_run(root, EPOCH + 1, NOW, &env).unwrap()
}

/// Runs to the end; at R8 (promoted, before R9 changes the live file) the live database's
/// logicalDigest must equal the one R7a recorded.
fn recover(root: &DataRoot, branch: Branch) -> Outcome {
    let checked = std::cell::Cell::new(false);
    let probe = Probe(|p: &str| {
        if p == "R8" {
            let j = Journal::read(root).unwrap().unwrap();
            let d = logical_digest(&live(root), "main").unwrap();
            assert_eq!(
                d,
                j.transformed.unwrap().logical_digest,
                "promoted file digest"
            );
            assert_eq!(
                sha(&root.state_db()),
                j.built.unwrap().sha256,
                "promoted the built file"
            );
            checked.set(true);
        }
    });
    let out = recover_with(root, branch, &probe);
    assert!(checked.get());
    out
}

/// Checks that hold for every case (§6.7, PLAN T51 "for every case" and "in every branch").
fn assert_every_case(root: &DataRoot) -> rusqlite::Connection {
    let j = Journal::read(root).unwrap().unwrap();
    assert!(j.is_done());
    let t = j.transformed.clone().unwrap();
    let b = j.built.clone().unwrap();
    let c = live(root);
    // Pre-load checks (recorded by R7a) and the post-load assertions return zero rows.
    for (n, rows) in preload_checks(&c, "main", &recovery::Folders::default()).unwrap() {
        assert_eq!(rows, 0, "check {n}");
    }
    // logicalDigest(new.db) equals R7a's (the promoted file is checked at R8, see `recover`).
    assert_eq!(t.logical_digest, b.logical_digest);
    // No row claimed or dispatched after R7, opt-ins off, automation suspended, no target.
    assert_eq!(
        q1::<i64>(
            &c,
            "SELECT count(*) FROM action WHERE state IN ('claimed','dispatched')"
        ),
        0
    );
    assert_eq!(
        q1::<i64>(&c, "SELECT count(*) FROM optin WHERE enabled <> 0"),
        0
    );
    assert_eq!(q1::<i64>(&c, "SELECT automation_suspended FROM catalog"), 1);
    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM shim_target"), 0);
    assert_eq!(q1::<String>(&c, "SELECT recovery_state FROM meta"), "ok");
    c
}

fn reset_claimable(root: &DataRoot, unit: &str, identity: &str) -> bool {
    let (_w, s) = writer(root);
    s.claim_reset(
        &aq_store::actions::Claim {
            id: format!("probe-{}", uuid::Uuid::new_v4()),
            unit: unit.into(),
            grp: "".into(),
            identity: identity.into(),
            generation: 1,
            binary_id: None,
            cli_version: None,
            observed: None,
            correlation_id: None,
        },
        "key",
        None,
        EPOCH,
        "tok",
        NOW,
    )
    .is_ok()
}

fn base(f: &Fx) {
    f.account("acc1", "id-1", 100);
    f.account("acc2", "id-2", 100);
    f.gate("acc1", "open", None, None, None);
    f.gate("acc2", "open", None, None, None);
    f.optin("acc1", "wake");
    f.optin("acc1", "auto_switch");
}

// --- trigger -----------------------------------------------------------------------------

#[test]
fn t51_missing_state_db_after_earlier_use_requires_recovery() {
    let r = root();
    std::fs::create_dir_all(r.root.profiles_dir()).unwrap();
    let w = aq_store::lock::WriterLock::try_acquire(&r.root, EPOCH).unwrap();
    match Store::open_writer(&r.root, &w, aq_store::BUILD_SCHEMA, NOW).unwrap() {
        OpenOutcome::RecoveryRequired(RecoveryTrigger::Missing) => {}
        other => panic!("{other:?}"),
    }
    assert!(!r.root.state_db().exists(), "nothing silently recreated");
    drop(w);
    // Branch (c): start empty; history incomplete.
    assert_eq!(
        recover(&r.root, Branch::Empty),
        Outcome::Done {
            history_complete: false
        }
    );
    let c = assert_every_case(&r.root);
    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM account"), 0);
    assert_eq!(q1::<i64>(&c, "SELECT reset_withheld FROM meta"), 1);
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert_eq!(j.classification, Some(Classification::Unreadable));
}

// --- branch (a), L readable-complete -------------------------------------------------------

#[test]
fn t51_a1_done_reset_kept_dispatched_reset_quarantined() {
    let r = root();
    make_backup(&r.root, base);
    make_live(&r.root, |f| {
        base(f);
        f.action(
            "r-done",
            "reset",
            "acc1",
            "id-1",
            "done",
            Some("reset"),
            200,
        );
        f.action("r-disp", "reset", "acc2", "id-2", "dispatched", None, 210);
    });
    assert_eq!(
        recover(&r.root, Branch::MergeForward),
        Outcome::Done {
            history_complete: true
        }
    );
    let c = assert_every_case(&r.root);
    assert_eq!(
        action_state(&c, "r-done"),
        ("done".into(), Some("reset".into()))
    );
    assert_eq!(
        action_state(&c, "r-disp"),
        ("quarantined".into(), Some("unknown".into()))
    );
    assert_eq!(q1::<i64>(&c, "SELECT reset_withheld FROM meta"), 0);
}

#[test]
fn t51_a2_dispatched_wake_unknown_gate_recovery_in_flight() {
    let r = root();
    make_backup(&r.root, base);
    make_live(&r.root, |f| {
        f.account("acc1", "id-1", 100);
        f.gate("acc1", "in_flight", None, Some("w1"), None);
        f.action("w1", "wake", "acc1", "id-1", "dispatched", None, 200);
    });
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(action_state(&c, "w1").0, "unknown");
    assert_eq!(
        gate_state(&c, "acc1"),
        ("suspended".into(), Some("recovery_in_flight".into()), None)
    );
}

/// **A11** (§5.10): the later attempt wins only when it is clearly another window, at least 290
/// min later; closer ends with other dispatch data contradict each other.
#[test]
fn t51_a3_blocked_gate_keeps_later_window_end() {
    for (end, want) in [
        (1_000 + 290 * 60, ("blocked", None)),
        (2_000, ("suspended", Some("recovery_reconfirm"))),
    ] {
        let r = root();
        make_backup(&r.root, |f| {
            f.account("acc1", "id-1", 100);
            f.gate("acc1", "blocked", None, Some("w0"), Some(1_000));
        });
        make_live(&r.root, |f| {
            f.account("acc1", "id-1", 100);
            f.gate("acc1", "blocked", None, Some("w0"), Some(end));
        });
        recover(&r.root, Branch::MergeForward);
        let c = assert_every_case(&r.root);
        assert_eq!(
            gate_state(&c, "acc1"),
            (want.0.into(), want.1.map(str::to_string), Some(end))
        );
    }
}

#[test]
fn t51_a4_claimed_wake_and_reset_aborted_gate_suspended() {
    let r = root();
    make_backup(&r.root, base);
    make_live(&r.root, |f| {
        f.account("acc1", "id-1", 100);
        f.account("acc2", "id-2", 100);
        f.gate("acc1", "in_flight", None, Some("w4"), None);
        f.gate("acc2", "open", None, None, None);
        f.action("w4", "wake", "acc1", "id-1", "claimed", None, 200);
        f.action("r4", "reset", "acc2", "id-2", "claimed", None, 200);
    });
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(action_state(&c, "w4").0, "aborted");
    assert_eq!(action_state(&c, "r4").0, "aborted");
    assert_eq!(gate_state(&c, "acc1").0, "suspended");
    assert_eq!(
        gate_state(&c, "acc1").1.as_deref(),
        Some("recovery_in_flight")
    );
}

#[test]
fn t51_a5_same_action_id_more_advanced_state_wins() {
    let r = root();
    make_backup(&r.root, |f| {
        base(f);
        f.action("r5", "reset", "acc1", "id-1", "dispatched", None, 100);
        f.action(
            "r5b",
            "reset",
            "acc2",
            "id-2",
            "done_no_debit",
            Some("noCredit"),
            300,
        );
    });
    make_live(&r.root, |f| {
        base(f);
        f.action(
            "r5",
            "reset",
            "acc1",
            "id-1",
            "done",
            Some("alreadyRedeemed"),
            200,
        );
        f.action("r5b", "reset", "acc2", "id-2", "dispatched", None, 400);
    });
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(
        action_state(&c, "r5"),
        ("done".into(), Some("alreadyRedeemed".into()))
    );
    assert_eq!(
        action_state(&c, "r5b"),
        ("done_no_debit".into(), Some("noCredit".into()))
    );
}

#[test]
fn t51_a6_quarantined_in_k_dispatched_in_l_both_quarantined_not_claimable() {
    let r = root();
    make_backup(&r.root, |f| {
        base(f);
        f.action(
            "r6k",
            "reset",
            "acc1",
            "id-1",
            "quarantined",
            Some("unknown"),
            100,
        );
    });
    make_live(&r.root, |f| {
        base(f);
        f.action("r6l", "reset", "acc1", "id-1", "dispatched", None, 200);
    });
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(
        action_state(&c, "r6k"),
        ("quarantined".into(), Some("unknown".into()))
    );
    assert_eq!(
        action_state(&c, "r6l"),
        ("quarantined".into(), Some("unknown".into()))
    );
    drop(c);
    assert!(!reset_claimable(&r.root, "acc1", "id-1"));
    assert!(
        reset_claimable(&r.root, "acc2", "id-2"),
        "other identities stay claimable"
    );
}

#[test]
fn t51_a7_wal_only_actions_present_in_new_db() {
    let r = root();
    make_backup(&r.root, base);
    // L with committed rows only in its WAL: copy the trio while the writer is still open.
    let scratch = r._dir.path().join("l-scratch.db");
    let conn = open_fixture(&scratch);
    {
        let f = Fx { c: &conn };
        base(&f);
        conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        f.action(
            "r7-wal",
            "reset",
            "acc1",
            "id-1",
            "done",
            Some("reset"),
            300,
        );
        conn.execute("UPDATE meta SET recovery_state = 'ok'", [])
            .unwrap();
    }
    let wal_len = std::fs::metadata(scratch.with_extension("db-wal"))
        .unwrap()
        .len();
    assert!(wal_len > 0, "the action is only in the WAL");
    for (src, dst) in [
        (scratch.clone(), r.root.state_db()),
        (scratch.with_extension("db-wal"), r.root.state_wal()),
        (scratch.with_extension("db-shm"), r.root.state_shm()),
    ] {
        std::fs::copy(src, dst).unwrap();
    }
    drop(conn);
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(
        action_state(&c, "r7-wal"),
        ("done".into(), Some("reset".into()))
    );
}

/// R6 (a8) — binding per the design approval.
#[test]
fn t51_a8_two_dispatched_resets_one_identity_merge_succeeds_both_quarantined() {
    let r = root();
    make_backup(&r.root, |f| {
        base(f);
        f.action("r8-k", "reset", "acc1", "id-1", "dispatched", None, 100);
    });
    make_live(&r.root, |f| {
        base(f);
        f.action("r8-l", "reset", "acc1", "id-1", "dispatched", None, 200);
    });
    // Every gate closed until R10: probe an admission at every point before the journal is done.
    let root2 = r.root.clone();
    let probed = RefCell::new(vec![]);
    let probe = Probe(|p: &str| {
        if p != "R10" {
            assert!(
                Admission::enter(&root2, Duration::from_millis(50)).is_err(),
                "admitted at {p}"
            );
            probed.borrow_mut().push(p.to_string());
        }
    });
    let out = recover_with(&r.root, Branch::MergeForward, &probe);
    assert_eq!(
        out,
        Outcome::Done {
            history_complete: true
        }
    );
    assert!(
        probed.borrow().iter().any(|p| p == "R7b"),
        "R7b ran without a constraint error"
    );
    let c = assert_every_case(&r.root);
    for id in ["r8-k", "r8-l"] {
        assert_eq!(
            action_state(&c, id),
            ("quarantined".into(), Some("unknown".into()))
        );
    }
    drop(c);
    // The identity is not claimable; admissions pass again after R10.
    assert!(!reset_claimable(&r.root, "acc1", "id-1"));
    assert!(Admission::enter(&r.root, Duration::from_millis(50)).is_ok());
}

#[test]
fn t51_a9_two_claimed_resets_one_identity_both_aborted() {
    let r = root();
    make_backup(&r.root, |f| {
        base(f);
        f.action("r9-k", "reset", "acc1", "id-1", "claimed", None, 100);
    });
    make_live(&r.root, |f| {
        base(f);
        f.action("r9-l", "reset", "acc1", "id-1", "claimed", None, 200);
    });
    assert_eq!(
        recover(&r.root, Branch::MergeForward),
        Outcome::Done {
            history_complete: true
        }
    );
    let c = assert_every_case(&r.root);
    assert_eq!(action_state(&c, "r9-k").0, "aborted");
    assert_eq!(action_state(&c, "r9-l").0, "aborted");
}

#[test]
fn t51_a10_two_ids_one_identity_remapped_no_fk_or_unique_error() {
    let r = root();
    make_backup(&r.root, |f| {
        f.account("acc-a", "same", 100);
        f.generation("acc-a", 2, true, 110);
        f.optin("acc-a", "wake");
        f.gate("acc-a", "open", None, Some("wa"), None);
        f.action("wa", "wake", "acc-a", "same", "done", None, 105);
        f.action(
            "ra",
            "reset",
            "acc-a",
            "same",
            "acknowledged",
            Some("unknown"),
            106,
        );
    });
    make_live(&r.root, |f| {
        f.account("acc-b", "same", 200);
        f.optin("acc-b", "auto_switch");
        f.gate("acc-b", "blocked", None, Some("wb"), Some(5_000));
        f.action("wb", "wake", "acc-b", "same", "done", None, 205);
    });
    // The kept account's g1 directory exists. acc-a's generations are not re-keyed (Q14).
    std::fs::create_dir_all(r.root.managed_generation_dir("codex", "acc-b", 1).unwrap()).unwrap();
    let dropped_dir = r.root.managed_generation_dir("codex", "acc-a", 2).unwrap();
    std::fs::create_dir_all(&dropped_dir).unwrap();
    assert_eq!(
        recover(&r.root, Branch::MergeForward),
        Outcome::Done {
            history_complete: true
        }
    );
    let c = assert_every_case(&r.root);
    assert_eq!(
        q1::<String>(&c, "SELECT group_concat(id) FROM account"),
        "acc-b"
    );
    for t in [
        "generation WHERE account_id",
        "optin WHERE unit",
        "wake_gate WHERE unit",
        "action WHERE unit",
    ] {
        assert_eq!(
            q1::<i64>(&c, &format!("SELECT count(*) FROM {t} <> 'acc-b'")),
            0,
            "{t} remapped"
        );
    }
    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM action"), 3);
    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM optin"), 2);
    assert_eq!(
        gate_state(&c, "acc-b"),
        ("blocked".into(), None, Some(5_000))
    );
    assert_eq!(
        q1::<i64>(&c, "SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );
    assert_eq!(q1::<i64>(&c, "SELECT active_generation FROM account"), 1);
    assert_eq!(
        q1::<String>(&c, "SELECT group_concat(n) FROM generation"),
        "1",
        "acc-a's g2 not re-keyed onto acc-b"
    );
    assert!(
        dropped_dir.is_dir(),
        "the dropped id's directory stays on disk"
    );
}

/// Q14 (Owner decision): the kept id has no generation directory, the dropped id has one.
/// activeGeneration never points at the dropped id's generation; it stays on the kept id's
/// own highest promoted generation, whose missing directory means "log in again".
#[test]
fn t51_q14_active_generation_never_taken_from_dropped_id() {
    let r = root();
    make_backup(&r.root, |f| {
        f.account("acc-a", "same", 100);
        f.generation("acc-a", 3, true, 110);
    });
    make_live(&r.root, |f| {
        f.account("acc-b", "same", 200);
        f.generation("acc-b", 2, false, 210);
    });
    std::fs::create_dir_all(r.root.managed_generation_dir("codex", "acc-a", 3).unwrap()).unwrap();
    assert_eq!(
        recover(&r.root, Branch::MergeForward),
        Outcome::Done {
            history_complete: true
        }
    );
    let c = assert_every_case(&r.root);
    assert_eq!(
        q1::<String>(&c, "SELECT group_concat(id) FROM account"),
        "acc-b"
    );
    assert_eq!(q1::<i64>(&c, "SELECT active_generation FROM account"), 1);
    assert_eq!(
        q1::<String>(
            &c,
            "SELECT group_concat(n, ',') FROM (SELECT n FROM generation ORDER BY n)"
        ),
        "1",
        "**A11** a generation that is still unpromoted after the merge is removed"
    );
    assert!(
        !r.root
            .managed_generation_dir("codex", "acc-b", 1)
            .unwrap()
            .exists()
    );
}

#[test]
fn t51_a11_blocked_in_k_in_flight_in_l_suspended() {
    let r = root();
    make_backup(&r.root, |f| {
        f.account("acc1", "id-1", 100);
        f.gate("acc1", "blocked", None, Some("w0"), Some(1_000));
    });
    make_live(&r.root, |f| {
        f.account("acc1", "id-1", 100);
        f.gate("acc1", "in_flight", None, Some("w11"), None);
        f.action("w11", "wake", "acc1", "id-1", "dispatched", None, 200);
    });
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(gate_state(&c, "acc1").0, "suspended");
    assert_eq!(action_state(&c, "w11").0, "unknown");
}

/// R7 (a12) — binding per the design approval.
#[test]
fn t51_a12_historical_unknown_reenabled_gate_open_becomes_recovery_reconfirm() {
    let r = root();
    let history = |f: &Fx| {
        f.account("u", "id-u", 100);
        f.optin("u", "wake");
        f.gate("u", "open", None, Some("w-old"), None);
        f.action("w-old", "wake", "u", "id-u", "unknown", None, 90);
    };
    make_backup(&r.root, history);
    make_live(&r.root, history);
    let root2 = r.root.clone();
    let probe = Probe(|p: &str| {
        if p != "R10" {
            assert!(
                Admission::enter(&root2, Duration::from_millis(50)).is_err(),
                "admitted at {p}"
            );
        }
    });
    assert_eq!(
        recover_with(&r.root, Branch::MergeForward, &probe),
        Outcome::Done {
            history_complete: true
        }
    );
    let c = assert_every_case(&r.root);
    assert_eq!(
        action_state(&c, "w-old").0,
        "unknown",
        "action rows kept unchanged"
    );
    assert_eq!(
        gate_state(&c, "u"),
        ("suspended".into(), Some("recovery_reconfirm".into()), None)
    );
    drop(c);
    // After R10, U needs W8 again.
    let (_w, s) = writer(&r.root);
    s.reenable_wake("u", "", NOW).unwrap();
    assert_eq!(s.wake_gate("u", "").unwrap().state, "open");
}

/// R7 (a13) — binding per the design approval.
#[test]
fn t51_a13_reenabled_then_later_done_gate_blocked_becomes_recovery_reconfirm() {
    let r = root();
    let history = |f: &Fx| {
        f.account("u", "id-u", 100);
        f.gate("u", "blocked", None, Some("w-done"), Some(9_000));
        f.action("w-old", "wake", "u", "id-u", "unknown", None, 90);
        f.action("w-done", "wake", "u", "id-u", "done", None, 95);
    };
    make_backup(&r.root, history);
    make_live(&r.root, history);
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(action_state(&c, "w-old").0, "unknown");
    assert_eq!(action_state(&c, "w-done").0, "done");
    assert_eq!(gate_state(&c, "u").0, "suspended");
    assert_eq!(gate_state(&c, "u").1.as_deref(), Some("recovery_reconfirm"));
}

/// R7 (a14) — binding per the design approval.
#[test]
fn t51_a14_open_in_k_suspended_unresolved_in_l_both_unknown_rows_kept() {
    let r = root();
    make_backup(&r.root, |f| {
        f.account("u", "id-u", 100);
        f.gate("u", "open", None, Some("w-1"), None);
        f.action("w-1", "wake", "u", "id-u", "unknown", None, 90);
    });
    make_live(&r.root, |f| {
        f.account("u", "id-u", 100);
        f.gate(
            "u",
            "suspended",
            Some("unresolved_outcome"),
            Some("w-2"),
            None,
        );
        f.action("w-1", "wake", "u", "id-u", "unknown", None, 90);
        f.action("w-2", "wake", "u", "id-u", "unknown", None, 120);
    });
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(action_state(&c, "w-1").0, "unknown");
    assert_eq!(action_state(&c, "w-2").0, "unknown");
    assert_eq!(gate_state(&c, "u").0, "suspended");
}

/// R7 (a15) — binding per the design approval.
#[test]
fn t51_a15_only_done_and_aborted_history_gate_stays_open() {
    let r = root();
    let history = |f: &Fx| {
        f.account("u", "id-u", 100);
        f.optin("u", "wake");
        f.gate("u", "open", None, Some("w-b"), None);
        f.action("w-a", "wake", "u", "id-u", "done", None, 90);
        f.action("w-b", "wake", "u", "id-u", "aborted", None, 95);
    };
    make_backup(&r.root, history);
    make_live(&r.root, history);
    recover(&r.root, Branch::MergeForward);
    let c = assert_every_case(&r.root);
    assert_eq!(gate_state(&c, "u"), ("open".into(), None, None));
    assert_eq!(
        q1::<i64>(&c, "SELECT enabled FROM optin WHERE unit = 'u'"),
        0
    );
}

// --- L readable-partial and unreadable ------------------------------------------------------

/// Zero the root page of the `log_ts` index: tables stay readable, integrity_check fails.
fn corrupt_index(db: &std::path::Path) {
    let page: i64 = {
        let c = rusqlite::Connection::open(db).unwrap();
        let p = c
            .query_row(
                "SELECT rootpage FROM sqlite_master WHERE name = 'log_ts'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        c.pragma_update(None, "journal_mode", "DELETE").unwrap();
        p
    };
    let mut bytes = std::fs::read(db).unwrap();
    let ps = 4096usize;
    let start = (page as usize - 1) * ps;
    bytes[start..start + ps].fill(0xAB);
    std::fs::write(db, bytes).unwrap();
}

#[test]
fn t51_l_readable_partial_merges_and_history_incomplete() {
    let r = root();
    make_backup(&r.root, base);
    make_live(&r.root, |f| {
        base(f);
        f.action("r-p", "reset", "acc1", "id-1", "dispatched", None, 200);
        for i in 0..50 {
            f.log(&format!("log-{i:03}"), 100 + i);
        }
    });
    corrupt_index(&r.root.state_db());
    assert_eq!(
        recover(&r.root, Branch::MergeForward),
        Outcome::Done {
            history_complete: false
        }
    );
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert_eq!(j.classification, Some(Classification::ReadablePartial));
    let c = assert_every_case(&r.root);
    assert_eq!(
        action_state(&c, "r-p"),
        ("quarantined".into(), Some("unknown".into()))
    );
    assert_eq!(q1::<i64>(&c, "SELECT reset_withheld FROM meta"), 1);
    assert_eq!(
        q1::<i64>(
            &c,
            "SELECT count(*) FROM wake_gate WHERE state <> 'suspended' OR suspend_reason <> 'recovery_incomplete'"
        ),
        0
    );
}

#[test]
fn t51_l_unreadable_restores_k_only() {
    let r = root();
    make_backup(&r.root, base);
    std::fs::write(
        r.root.state_db(),
        b"this is not a database at all, just bytes",
    )
    .unwrap();
    std::fs::create_dir_all(r.root.profiles_dir()).unwrap();
    assert_eq!(
        recover(&r.root, Branch::BackupOnly),
        Outcome::Done {
            history_complete: false
        }
    );
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert_eq!(j.classification, Some(Classification::Unreadable));
    let c = assert_every_case(&r.root);
    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM account"), 2);
}

#[test]
fn t51_l_unreadable_refuses_merge_forward() {
    let r = root();
    make_backup(&r.root, base);
    std::fs::write(r.root.state_db(), b"garbage").unwrap();
    let ch = Choose(Branch::MergeForward);
    let hooks = FailAt::none();
    let env = recovery::Env::new(&hooks, &ch);
    assert!(e2e::recovery_run(&r.root, EPOCH, NOW, &env).is_err());
    // Nothing promoted; the gates stay closed.
    assert!(!r.root.state_db().exists());
    assert!(Admission::enter(&r.root, Duration::from_millis(50)).is_err());
}

// --- branch (b) and (c) ---------------------------------------------------------------------

#[test]
fn t51_b_k_only_normalized_history_incomplete_keeps_specific_suspend_reasons() {
    let r = root();
    make_backup(&r.root, |f| {
        f.account("acc1", "id-1", 100);
        f.account("acc2", "id-2", 100);
        f.account("acc3", "id-3", 100);
        f.account("acc4", "id-4", 100);
        f.gate("acc1", "in_flight", None, Some("wb-disp"), None);
        f.action("wb-disp", "wake", "acc1", "id-1", "dispatched", None, 100);
        f.gate("acc2", "in_flight", None, Some("wb-claim"), None);
        f.action("wb-claim", "wake", "acc2", "id-2", "claimed", None, 100);
        f.gate("acc3", "in_flight", None, Some("ghost"), None);
        f.gate("acc4", "open", None, None, None);
        f.action("rb", "reset", "acc4", "id-4", "dispatched", None, 100);
        f.optin("acc4", "auto_switch");
    });
    std::fs::write(r.root.state_db(), b"lost").unwrap();
    assert_eq!(
        recover(&r.root, Branch::BackupOnly),
        Outcome::Done {
            history_complete: false
        }
    );
    let c = assert_every_case(&r.root);
    assert_eq!(action_state(&c, "wb-disp").0, "unknown");
    assert_eq!(action_state(&c, "wb-claim").0, "aborted");
    assert_eq!(
        action_state(&c, "rb"),
        ("quarantined".into(), Some("unknown".into()))
    );
    // Same NORMALIZE results as (a); incompleteness suspends only the gates not already
    // suspended, which keep their more specific reason (Q15, Owner decision).
    for u in ["acc1", "acc2", "acc3"] {
        assert_eq!(
            gate_state(&c, u),
            ("suspended".into(), Some("recovery_in_flight".into()), None),
            "{u}"
        );
    }
    assert_eq!(
        gate_state(&c, "acc4"),
        ("suspended".into(), Some("recovery_incomplete".into()), None)
    );
    assert_eq!(q1::<i64>(&c, "SELECT reset_withheld FROM meta"), 1);
    drop(c);
    // reset withheld until acknowledged; the acknowledgment clears only that flag.
    assert!(!reset_claimable(&r.root, "acc2", "id-2"));
    {
        let (_w, s) = writer(&r.root);
        s.acknowledge_state_loss().unwrap();
        assert_eq!(s.wake_gate("acc2", "").unwrap().state, "suspended");
    }
    assert!(reset_claimable(&r.root, "acc2", "id-2"));
}

#[test]
fn t51_c_start_empty_history_incomplete() {
    let r = root();
    make_backup(&r.root, base);
    make_live(&r.root, base);
    assert_eq!(
        recover(&r.root, Branch::Empty),
        Outcome::Done {
            history_complete: false
        }
    );
    let c = assert_every_case(&r.root);
    for t in aq_store::schema::TABLES
        .iter()
        .filter(|t| !["meta", "catalog"].contains(t))
    {
        assert_eq!(
            q1::<i64>(&c, &format!("SELECT count(*) FROM {t}")),
            0,
            "{t}"
        );
    }
    assert_eq!(q1::<i64>(&c, "SELECT reset_withheld FROM meta"), 1);
}

#[test]
fn t51_same_inputs_same_logical_digest() {
    let digest = |branch| {
        let r = root();
        make_backup(&r.root, |f| {
            base(f);
            f.action("x1", "reset", "acc1", "id-1", "dispatched", None, 100);
        });
        make_live(&r.root, |f| {
            base(f);
            f.action("x2", "reset", "acc1", "id-1", "dispatched", None, 200);
            f.log("l1", 5);
        });
        recover(&r.root, branch);
        Journal::read(&r.root)
            .unwrap()
            .unwrap()
            .built
            .unwrap()
            .logical_digest
    };
    assert_eq!(digest(Branch::MergeForward), digest(Branch::MergeForward));
    assert_ne!(digest(Branch::MergeForward), digest(Branch::BackupOnly));
}
