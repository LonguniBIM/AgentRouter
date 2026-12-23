//! Schema 1.0 invariants enforced by the database itself (SPEC §6.6, §5.6 W4, §5.8), and the
//! admission/publication boundary of §6.2. Support for T48/T51/T53; no T-id of its own.

mod common;

use aq_store::actions::{Claim, ResetOutcome, WakeOutcome};
use aq_store::admission::{self, Admission, Dispatch, Refusal};
use aq_store::journal::Journal;
use aq_store::{Error, Store};
use common::*;
use std::time::Duration;

fn claim(id: &str, unit: &str, identity: &str) -> Claim {
    Claim {
        id: id.into(),
        unit: unit.into(),
        grp: "".into(),
        identity: identity.into(),
        generation: 1,
        binary_id: None,
        cli_version: None,
        observed: None,
        correlation_id: None,
    }
}

fn setup() -> (Root, aq_store::lock::WriterLock, Store) {
    let r = root();
    let (w, s) = writer(&r.root);
    s.add_account(&codex("acc1", "id-1"), NOW).unwrap();
    s.add_account(&codex("acc2", "id-2"), NOW).unwrap();
    (r, w, s)
}

#[test]
fn reset_one_open_intent_per_identity_and_none_while_quarantined() {
    let (_r, _w, s) = setup();
    s.claim_reset(&claim("r1", "acc1", "id-1"), "k1", None, EPOCH, "t1", NOW)
        .unwrap();
    assert!(
        s.claim_reset(&claim("r2", "acc1", "id-1"), "k2", None, EPOCH, "t2", NOW)
            .is_err()
    );
    // Dispatch needs the creator's epoch and the dialog's token.
    assert!(matches!(
        admission::dispatch_reset(&s, "r1", EPOCH + 1, "t1", NOW, || ()),
        Err(Error::NoRowChanged(_))
    ));
    assert!(matches!(
        admission::dispatch_reset(&s, "r1", EPOCH, "other", NOW, || ()),
        Err(Error::NoRowChanged(_))
    ));
    assert_eq!(
        admission::dispatch_reset(&s, "r1", EPOCH, "t1", NOW, || 1).unwrap(),
        Dispatch::Sent(1)
    );
    // Dispatch once.
    assert!(admission::dispatch_reset(&s, "r1", EPOCH, "t1", NOW, || ()).is_err());
    s.quarantine_reset("r1", "timeout", NOW).unwrap();
    assert!(
        s.claim_reset(&claim("r3", "acc1", "id-1"), "k3", None, EPOCH, "t3", NOW)
            .is_err()
    );
    s.acknowledge_reset("r1", "don't know", NOW).unwrap();
    assert_eq!(
        s.action_state("r1").unwrap(),
        ("acknowledged".into(), Some("unknown".into()))
    );
    s.claim_reset(&claim("r4", "acc1", "id-1"), "k4", None, EPOCH, "t4", NOW)
        .unwrap();
    admission::dispatch_reset(&s, "r4", EPOCH, "t4", NOW, || ()).unwrap();
    s.finish_reset("r4", ResetOutcome::NoCredit, NOW).unwrap();
    assert_eq!(
        s.action_state("r4").unwrap(),
        ("done_no_debit".into(), Some("noCredit".into()))
    );
}

#[test]
fn transitions_outside_the_tables_are_refused_by_triggers() {
    let (_r, _w, s) = setup();
    s.claim_reset(&claim("r1", "acc1", "id-1"), "k1", None, EPOCH, "t1", NOW)
        .unwrap();
    let c = s.conn();
    for sql in [
        "UPDATE action SET state = 'done', provider_outcome = 'reset' WHERE id = 'r1'",
        "UPDATE action SET state = 'quarantined', provider_outcome = 'unknown' WHERE id = 'r1'",
        "UPDATE action SET identity = 'id-2' WHERE id = 'r1'",
        "UPDATE action SET confirmation_token = 'x' WHERE id = 'r1'",
        "UPDATE wake_gate SET state = 'blocked', window_end = 1 WHERE unit = 'acc1'",
        "UPDATE wake_gate SET state = 'suspended', suspend_reason = 'ineffective' WHERE unit = 'acc1'",
        "INSERT INTO action (id, kind, unit, identity, generation, state, created_at, updated_at)
           VALUES ('w9', 'wake', 'acc1', 'id-1', 1, 'done', 0, 0)",
        "INSERT INTO action (id, kind, unit, identity, generation, state, created_at, updated_at)
           VALUES ('w9', 'wake', 'acc1', 'id-1', 1, 'claimed', 0, 0)",
    ] {
        assert!(c.execute(sql, []).is_err(), "{sql}");
    }
}

/// Q20 (Owner decision): G9 — any state to `suspended` with a `recovery_*` reason — is
/// allowed only while `meta.recovery_state = 'recovering'`.
#[test]
fn q20_g9_recovery_reason_refused_outside_recovery() {
    let (_r, _w, s) = setup();
    let c = s.conn();
    for reason in [
        "recovery_in_flight",
        "recovery_reconfirm",
        "recovery_incomplete",
    ] {
        let sql = format!(
            "UPDATE wake_gate SET state = 'suspended', suspend_reason = '{reason}' WHERE unit = 'acc1'"
        );
        assert!(c.execute(&sql, []).is_err(), "{reason}");
    }
    assert_eq!(s.wake_gate("acc1", "").unwrap().state, "open");
    c.execute("UPDATE meta SET recovery_state = 'recovering'", [])
        .unwrap();
    c.execute(
        "UPDATE wake_gate SET state = 'suspended', suspend_reason = 'recovery_reconfirm' WHERE unit = 'acc1'",
        [],
    )
    .unwrap();
}

#[test]
fn wake_state_pairs_with_its_gate_transition() {
    let (_r, _w, s) = setup();
    s.claim_wake(&claim("w1", "acc1", "id-1"), NOW).unwrap();
    assert_eq!(s.wake_gate("acc1", "").unwrap().state, "in_flight");
    // A second claim for the unit: G1 changes no row.
    assert!(matches!(
        s.claim_wake(&claim("w2", "acc1", "id-1"), NOW),
        Err(Error::NoRowChanged(_))
    ));
    // The row cannot reach `done` without G3.
    assert!(
        s.conn()
            .execute(
                "UPDATE action SET state = 'dispatched', dispatched_at = 1 WHERE id = 'w1'",
                []
            )
            .is_ok()
    );
    assert!(
        s.conn()
            .execute("UPDATE action SET state = 'done' WHERE id = 'w1'", [])
            .is_err()
    );
    s.finish_wake("w1", WakeOutcome::Unknown, NOW).unwrap();
    let g = s.wake_gate("acc1", "").unwrap();
    assert_eq!(
        (g.state.as_str(), g.suspend_reason.as_deref()),
        ("suspended", Some("unresolved_outcome"))
    );
    // No time-based way out; only W8.
    assert!(s.reopen_wake("acc1", "", NOW).is_err());
    s.reenable_wake("acc1", "", NOW).unwrap();
}

#[test]
fn gates_refuse_claims_and_dispatch_when_closed() {
    let (_r, _w, s) = setup();
    s.claim_wake(&claim("w1", "acc1", "id-1"), NOW).unwrap();
    s.suspend_automation(NOW).unwrap();
    // Dispatch after suspension: aborted, G2, nothing sent.
    let d = admission::dispatch_wake(&s, "w1", "b", 1, NOW, || panic!("sent")).unwrap();
    assert_eq!(d, Dispatch::Aborted(Refusal::AutomationSuspended));
    assert_eq!(s.wake_gate("acc1", "").unwrap().state, "open");
    assert!(
        s.claim_wake(&claim("w2", "acc1", "id-1"), NOW).is_err(),
        "G1 while suspended"
    );
    s.conn()
        .execute("UPDATE meta SET reset_withheld = 1", [])
        .unwrap();
    assert!(
        s.claim_reset(&claim("r1", "acc2", "id-2"), "k", None, EPOCH, "t", NOW)
            .is_err()
    );
}

#[test]
fn publication_waits_for_admissions_and_later_admissions_see_the_journal() {
    let (r, _w, _s) = setup();
    // (i) a running admission holds publication off.
    let adm = Admission::enter(&r.root, Duration::from_millis(100)).unwrap();
    let j = Journal::new_activation(1, "0.1.0", "0.2.0");
    assert!(matches!(
        j.publish(&r.root, Duration::from_millis(100)),
        Err(Error::AdmissionTimeout)
    ));
    drop(adm);
    j.publish(&r.root, Duration::from_millis(100)).unwrap();
    // (ii) after publication nothing is admitted.
    assert_eq!(
        Admission::enter(&r.root, Duration::from_millis(100)).unwrap_err(),
        Refusal::JournalNotDone
    );
    // An unreadable journal fails closed as well.
    std::fs::write(r.root.activation_json(), b"{").unwrap();
    assert!(matches!(
        Admission::enter(&r.root, Duration::from_millis(100)).unwrap_err(),
        Refusal::JournalUnreadable(_)
    ));
    assert_eq!(aq_store::lock::ADMISSION_WAIT, Duration::from_secs(2));
}

#[test]
fn log_rows_are_sanitized_and_pruned_after_30_days() {
    let (_r, _w, s) = setup();
    let e = aq_store::log::LogEntry {
        ts: NOW - 31 * 86_400,
        app_version: "0.1.0".into(),
        component: "store".into(),
        event: "old".into(),
        ..Default::default()
    };
    s.log(&e).unwrap();
    s.log(&aq_store::log::LogEntry {
        ts: NOW,
        correlation_id: Some("c1".into()),
        app_version: "0.1.0".into(),
        component: "store".into(),
        event: "read".into(),
        reason: Some("login for someone@example.com code=XYZ".into()),
        outcome: Some("ok".into()),
        ..Default::default()
    })
    .unwrap();
    let c = s.conn();
    assert_eq!(q1::<i64>(c, "SELECT count(*) FROM log"), 1);
    assert_eq!(
        q1::<String>(c, "SELECT reason FROM log"),
        "login for <email> code=<redacted>"
    );
}
