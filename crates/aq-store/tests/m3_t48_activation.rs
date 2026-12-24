//! T48 (store part) — activation steps 1–8 of SPEC §6.7 with failure injection, the action
//! gate and blocked mode, quiesce and admission timeouts, two initiators, rollback, and WAL
//! content at backup. PLAN 5.3 §5 T48.

mod common;

use aq_store::actions::{Claim, WakeOutcome};
use aq_store::activation::{BlockedMode, Env, Outcome, Quiesce, Request};
use aq_store::admission::{self, Admission, Dispatch, Refusal};
use aq_store::journal::{Journal, JournalState};
use aq_store::lock::{AdmissionLock, WriterLock};
use aq_store::store::Store;
use aq_store::{DataRoot, Error, OpenOutcome, ReadOnlyReason, SchemaVersion};
use common::*;
use std::cell::RefCell;
use std::time::Duration;

const OWNER: i64 = EPOCH + 50;

/// The running GUI: its writer lock and store. Quiesce makes it exit.
struct Gui(RefCell<Option<(WriterLock, Store)>>);

impl Quiesce for Gui {
    fn signal_exit(&self, _root: &DataRoot) {
        self.0.borrow_mut().take();
    }
}

impl Gui {
    fn start(root: &DataRoot) -> Gui {
        Gui(RefCell::new(Some(writer(root))))
    }
    fn with<T>(&self, f: impl FnOnce(&Store) -> T) -> T {
        f(&self.0.borrow().as_ref().expect("GUI running").1)
    }
}

struct Ignore;
impl Quiesce for Ignore {
    fn signal_exit(&self, _root: &DataRoot) {}
}

fn req<'a>(to: &'a str) -> Request<'a> {
    Request {
        from: "0.1.0",
        to,
        target_schema: aq_store::BUILD_SCHEMA,
        owner: OWNER,
        now: NOW,
    }
}

fn fast<'a>(q: &'a dyn Quiesce, h: &'a dyn aq_store::hooks::Hooks) -> Env<'a> {
    let mut e = Env::new(q, h);
    e.quiesce_wait = Duration::from_millis(300);
    e.publication_wait = Duration::from_millis(300);
    e
}

fn claim(id: &str, unit: &str, identity: &str) -> Claim {
    Claim {
        id: id.into(),
        unit: unit.into(),
        grp: "".into(),
        identity: identity.into(),
        generation: 1,
        binary_id: Some("codex.exe|1|1".into()),
        cli_version: Some("0.179.0".into()),
        observed: None,
        correlation_id: None,
    }
}

/// A data root with two accounts, opt-ins on, and builds 0.1.0 and 0.2.0 installed.
fn setup() -> Root {
    let r = root();
    {
        let (_w, s) = writer(&r.root);
        s.add_account(&codex("acc1", "id-1"), NOW).unwrap();
        s.add_account(&codex("acc2", "id-2"), NOW).unwrap();
        s.set_optin("acc1", "", "auto_switch", true, NOW).unwrap();
        s.set_optin("acc1", "", "wake", true, NOW).unwrap();
    }
    for v in ["0.1.0", "0.2.0"] {
        std::fs::create_dir_all(r.root.versions_dir().join(v)).unwrap();
        std::fs::write(r.root.versions_dir().join(v).join("aq.exe"), v).unwrap();
    }
    r
}

fn bin_version(root: &DataRoot) -> String {
    std::fs::read_to_string(root.bin_dir().join("aq.exe")).unwrap()
}

fn reader(root: &DataRoot) -> Store {
    Store::open_reader(root, aq_store::BUILD_SCHEMA).unwrap()
}

#[test]
fn t48_activation_done_suspends_automation_and_switches_bin() {
    let r = setup();
    let h = FailAt::none();
    assert_eq!(
        e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap(),
        Outcome::Done
    );
    assert_eq!(bin_version(&r.root), "0.2.0");
    let s = reader(&r.root);
    let g = s.gates().unwrap();
    assert!(g.automation_suspended, "OD-3");
    assert!(!s.optin("acc1", "", "wake").unwrap() && !s.optin("acc1", "", "auto_switch").unwrap());
    assert_eq!(
        Journal::read(&r.root).unwrap().unwrap().state,
        JournalState::Done
    );
    assert_eq!(
        aq_store::backup::list_backups(&r.root.backups_dir())
            .unwrap()
            .len(),
        1
    );
    // Rollback to 0.1.0 within the same major: no restore, nothing lost.
    assert_eq!(
        e2e::activate(&r.root, &req("0.1.0"), &fast(&Ignore, &h)).unwrap(),
        Outcome::Done
    );
    assert_eq!(bin_version(&r.root), "0.1.0");
    assert_eq!(reader(&r.root).accounts().unwrap().len(), 2);
}

#[test]
fn t48_failure_after_each_step_resumes_never_skipping_step_3() {
    let points = [
        "A1",
        "A2:before",
        "A2",
        "A3:before",
        "A3",
        "A4",
        "A5:before-backup",
        "A5",
        "A6",
        "A7:retarget",
        "A7",
    ];
    for p in points {
        let r = setup();
        // An earlier build at bin\ so that A7 replaces a link.
        let h0 = FailAt::none();
        e2e::activate(&r.root, &req("0.1.0"), &fast(&Ignore, &h0)).unwrap();
        {
            let (_w, s) = writer(&r.root);
            s.conn()
                .execute("UPDATE catalog SET automation_suspended = 0", [])
                .unwrap();
            s.set_optin("acc1", "", "wake", true, NOW).unwrap();
        }
        let h = FailAt::new(p, Fault::Crash);
        let e = e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap_err();
        assert!(matches!(e, Error::Injected(_)), "{p}: {e}");
        let j = Journal::read(&r.root).unwrap().unwrap();
        assert!(!j.is_done(), "{p}");
        let recorded = j.activation_step().unwrap();
        // Gates stay closed while the journal is not done.
        assert!(
            Admission::enter(&r.root, Duration::from_millis(50)).is_err(),
            "{p}"
        );
        // Someone turns an opt-in back on behind the journal's back; step 3 must run again.
        {
            let c = rusqlite::Connection::open(r.root.state_db()).unwrap();
            c.execute("UPDATE optin SET enabled = 1", []).unwrap();
        }
        // A new owner resumes from the recorded step.
        let resumed = FailAt::none();
        assert_eq!(
            e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &resumed)).unwrap(),
            Outcome::Done,
            "{p}"
        );
        let seen = resumed.seen.borrow().clone();
        assert!(
            seen.contains(&"A3".to_string()),
            "{p}: step 3 skipped on resume"
        );
        assert!(
            !seen.contains(&"A1".to_string()),
            "{p}: resumed from step {recorded}, not 1"
        );
        assert!(!reader(&r.root).optin("acc1", "", "wake").unwrap(), "{p}");
        assert_eq!(bin_version(&r.root), "0.2.0", "{p}");
        let j = Journal::read(&r.root).unwrap().unwrap();
        assert_eq!(j.owner, OWNER);
        assert!(j.is_done());
    }
}

/// Q16 (Owner decision): with `bin\` already a junction, step 7 rewrites its target in place;
/// `bin\` exists at every hook point and no temporary or aside name is used.
#[test]
fn t48_q16_bin_junction_retargeted_in_place_never_absent() {
    let r = setup();
    e2e::activate(&r.root, &req("0.1.0"), &fast(&Ignore, &FailAt::none())).unwrap();
    assert!(aq_store::junction::is_junction(&r.root.bin_dir()));
    let root = r.root.clone();
    let probe = Probe(move |p: &str| {
        assert!(
            root.bin_dir().join("aq.exe").is_file(),
            "bin\\ absent at {p}"
        );
        assert!(
            root.path().join("bin.new").symlink_metadata().is_err(),
            "{p}"
        );
        assert!(
            root.path().join("bin.old").symlink_metadata().is_err(),
            "{p}"
        );
    });
    assert_eq!(
        e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &probe)).unwrap(),
        Outcome::Done
    );
    assert!(aq_store::junction::is_junction(&r.root.bin_dir()));
    assert_eq!(bin_version(&r.root), "0.2.0");
}

/// Q16: an older plain `bin\` directory is replaced by the junction once; a crash at each
/// intermediate point resumes to `bin\` → the target with no leftover names.
#[test]
fn t48_q16_plain_bin_directory_replaced_by_junction_resumable() {
    for p in ["A7:created", "A7:aside"] {
        let r = setup();
        std::fs::create_dir_all(r.root.bin_dir()).unwrap();
        std::fs::write(r.root.bin_dir().join("aq.exe"), "legacy").unwrap();
        let e = e2e::activate(
            &r.root,
            &req("0.2.0"),
            &fast(&Ignore, &FailAt::new(p, Fault::Crash)),
        )
        .unwrap_err();
        assert!(matches!(e, Error::Injected(_)), "{p}: {e}");
        assert_eq!(
            e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &FailAt::none())).unwrap(),
            Outcome::Done,
            "{p}"
        );
        assert!(aq_store::junction::is_junction(&r.root.bin_dir()), "{p}");
        assert_eq!(bin_version(&r.root), "0.2.0", "{p}");
        assert!(
            r.root.path().join("bin.new").symlink_metadata().is_err(),
            "{p}"
        );
        assert!(
            r.root.path().join("bin.old").symlink_metadata().is_err(),
            "{p}"
        );
        // The versions\ tree is untouched by removing the old link.
        assert!(
            r.root.versions_dir().join("0.1.0").join("aq.exe").is_file(),
            "{p}"
        );
    }
}

#[test]
fn t48_dispatches_between_step_1_and_3_are_aborted_nothing_sent() {
    let r = setup();
    let gui = Gui::start(&r.root);
    gui.with(|s| {
        s.claim_wake(&claim("w1", "acc1", "id-1"), NOW).unwrap();
        s.claim_reset(
            &claim("r1", "acc2", "id-2"),
            "key-r1",
            Some("credit-1"),
            EPOCH,
            "tok-r1",
            NOW,
        )
        .unwrap();
    });
    let sent = RefCell::new(0);
    let probe = Probe(|p: &str| {
        if p == "A1" {
            gui.with(|s| {
                let d =
                    admission::dispatch_wake(s, "w1", "boot", 1, NOW, || *sent.borrow_mut() += 1)
                        .unwrap();
                assert_eq!(d, Dispatch::Aborted(Refusal::JournalNotDone));
                let d = admission::dispatch_reset(s, "r1", EPOCH, "tok-r1", NOW, || {
                    *sent.borrow_mut() += 1
                })
                .unwrap();
                assert_eq!(d, Dispatch::Aborted(Refusal::JournalNotDone));
            });
        }
    });
    assert_eq!(
        e2e::activate(&r.root, &req("0.2.0"), &fast(&gui, &probe)).unwrap(),
        Outcome::Done
    );
    assert_eq!(*sent.borrow(), 0, "nothing sent");
    let s = reader(&r.root);
    assert_eq!(s.action_state("w1").unwrap().0, "aborted");
    assert_eq!(s.action_state("r1").unwrap().0, "aborted");
    assert_eq!(s.wake_gate("acc1", "").unwrap().state, "open", "G2");
}

#[test]
fn t48_non_terminal_action_blocks_resolved_in_blocked_mode_then_resumes() {
    let r = setup();
    {
        let (_w, s) = writer(&r.root);
        // A wake dispatched (outcome pending), a reset dispatched, an older quarantined reset.
        s.claim_wake(&claim("w1", "acc1", "id-1"), NOW).unwrap();
        admission::dispatch_wake(&s, "w1", "boot", 1, NOW, || ()).unwrap();
        s.claim_reset(&claim("r0", "acc2", "id-2"), "k0", None, EPOCH, "t0", NOW)
            .unwrap();
        admission::dispatch_reset(&s, "r0", EPOCH, "t0", NOW, || ()).unwrap();
        s.quarantine_reset("r0", "timeout", NOW).unwrap();
    }
    let h = FailAt::none();
    let out = e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap();
    assert!(
        matches!(&out, Outcome::Blocked(s) if s.contains("not terminal")),
        "{out:?}"
    );
    assert_eq!(out.exit_code(), 8);
    assert!(Admission::enter(&r.root, Duration::from_millis(50)).is_err());
    assert_eq!(bin_version_or_none(&r.root), None, "step 7 not reached");

    // A GUI started in blocked mode: restart rules and Acknowledge only.
    let bm = BlockedMode::take_over(&r.root, OWNER, NOW).unwrap();
    // A second initiator meanwhile → exit 9.
    let e = e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap_err();
    assert_eq!(e.activate_exit_code(), 9);
    // No new dispatch is admitted in blocked mode.
    bm.store()
        .claim_reset(&claim("r9", "acc1", "id-1"), "k9", None, OWNER, "t9", NOW)
        .unwrap();
    let d =
        admission::dispatch_reset(bm.store(), "r9", OWNER, "t9", NOW, || panic!("sent")).unwrap();
    assert_eq!(d, Dispatch::Aborted(Refusal::JournalNotDone));
    let rep = bm.apply_restart_rules(NOW).unwrap();
    assert_eq!(rep.wake_unknown, 1);
    bm.acknowledge_reset("r0", "believe not used", NOW).unwrap();
    assert_eq!(
        bm.store()
            .wake_gate("acc1", "")
            .unwrap()
            .suspend_reason
            .as_deref(),
        Some("unresolved_outcome")
    );
    // The user resumes.
    assert_eq!(
        bm.resume(&r.root, &req("0.2.0"), &fast(&Ignore, &h))
            .unwrap(),
        Outcome::Done
    );
    let s = reader(&r.root);
    assert_eq!(s.action_state("w1").unwrap().0, "unknown");
    assert_eq!(
        s.action_state("r0").unwrap(),
        ("acknowledged".into(), Some("unknown".into()))
    );
    assert_eq!(bin_version(&r.root), "0.2.0");
}

fn bin_version_or_none(root: &DataRoot) -> Option<String> {
    std::fs::read_to_string(root.bin_dir().join("aq.exe")).ok()
}

#[test]
fn t48_quiesce_timeout_blocked_nothing_changed() {
    let r = setup();
    let gui = Gui::start(&r.root); // never exits
    let h = FailAt::none();
    let out = e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap();
    assert!(
        matches!(&out, Outcome::Blocked(s) if s.contains("quiesce timeout")),
        "{out:?}"
    );
    gui.with(|s| {
        let g = s.gates().unwrap();
        assert!(!g.automation_suspended, "nothing changed");
        assert!(s.optin("acc1", "", "wake").unwrap());
    });
    assert!(r.root.bin_dir().symlink_metadata().is_err());
    assert_eq!(aq_store::activation::QUIESCE_WAIT, Duration::from_secs(30));
}

#[test]
fn t48_admission_lock_timeout_exit_8_no_journal() {
    let r = setup();
    let held = AdmissionLock::shared(&r.root, Duration::from_secs(1)).unwrap();
    let h = FailAt::none();
    let e = e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap_err();
    assert!(matches!(e, Error::AdmissionTimeout));
    assert_eq!(e.activate_exit_code(), 8);
    assert!(!r.root.activation_json().exists(), "no journal");
    drop(held);
    assert_eq!(aq_store::lock::PUBLICATION_WAIT, Duration::from_secs(10));
    // Nothing changed: a later activation starts from step 1.
    assert_eq!(
        e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap(),
        Outcome::Done
    );
}

#[test]
fn t48_two_initiators_second_exits_9() {
    let r = setup();
    let root2 = r.root.clone();
    let checked = RefCell::new(0);
    let probe = Probe(|p: &str| {
        if p.starts_with('A') && p != "A8" {
            let h = FailAt::none();
            // `aq activate` again.
            let e = e2e::activate(&root2, &req("0.2.0"), &fast(&Ignore, &h)).unwrap_err();
            assert_eq!(e.activate_exit_code(), 9, "{p}");
            // A GUI trying to resume.
            assert!(
                matches!(
                    BlockedMode::take_over(&root2, 1, NOW),
                    Err(Error::ActivationBusy)
                ),
                "{p}"
            );
            *checked.borrow_mut() += 1;
        }
    });
    assert_eq!(
        e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &probe)).unwrap(),
        Outcome::Done
    );
    assert!(*checked.borrow() >= 8);
}

#[test]
fn t48_cross_major_rollback_opens_read_only() {
    let r = setup();
    // The database was migrated by a 2.x build; this 1.0 build is the rollback target.
    rusqlite::Connection::open(r.root.state_db())
        .unwrap()
        .pragma_update(None, "user_version", 200)
        .unwrap();
    let w = WriterLock::try_acquire(&r.root, EPOCH).unwrap();
    match Store::open_writer(&r.root, &w, aq_store::BUILD_SCHEMA, NOW).unwrap() {
        OpenOutcome::Opened(s) => {
            assert_eq!(
                s.access(),
                &aq_store::Access::ReadOnly(ReadOnlyReason::OtherMajor {
                    found: SchemaVersion { major: 2, minor: 0 }
                })
            );
            assert!(s.set_nickname("acc1", Some("x"), NOW).is_err());
        }
        other => panic!("{other:?}"),
    }
}

/// M8 finding: the first activation on a clean data root (no `state.db`, no earlier use)
/// finishes. Before the fix its own journal counted as earlier use and step 3 asked for recovery.
#[test]
fn t48_first_activation_on_a_clean_root_finishes() {
    let r = root();
    std::fs::create_dir_all(r.root.versions_dir().join("0.1.0")).unwrap();
    let h = FailAt::none();
    let out = e2e::activate(&r.root, &req("0.1.0"), &fast(&Ignore, &h)).unwrap();
    assert_eq!(out, Outcome::Done);
    assert!(r.root.state_db().exists());
    assert!(Journal::read(&r.root).unwrap().unwrap().is_done());
    // A data root that shows earlier use but has no database still asks for recovery.
    let r = root();
    std::fs::create_dir_all(r.root.versions_dir().join("0.1.0")).unwrap();
    std::fs::create_dir_all(r.root.backups_dir()).unwrap();
    let e = e2e::activate(&r.root, &req("0.1.0"), &fast(&Ignore, &h));
    assert!(!matches!(e, Ok(Outcome::Done)), "{e:?}");
    assert!(!r.root.state_db().exists());
}

/// D25: a build that would open the state read-only (a later writer minor, another major)
/// refuses `activate` before step 1: exit 7, no journal, nothing changed.
#[test]
fn t48_d25_read_only_build_refuses_before_step_1() {
    for (sql, why) in [
        (
            "UPDATE meta SET min_writer_minor = 2",
            "needs a writer of schema 1.2",
        ),
        ("PRAGMA user_version = 200", "the state has schema 2.0"),
    ] {
        let r = setup();
        rusqlite::Connection::open(r.root.state_db())
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        let before = std::fs::read(r.root.state_db()).unwrap();
        let h = FailAt::none();
        let e = e2e::activate(&r.root, &req("0.2.0"), &fast(&Ignore, &h)).unwrap_err();
        assert_eq!(e.activate_exit_code(), 7, "{e}");
        assert!(e.to_string().contains(why), "{e}");
        assert!(Journal::read(&r.root).unwrap().is_none());
        assert_eq!(std::fs::read(r.root.state_db()).unwrap(), before);
    }
}

#[test]
fn t48_step_6_without_migration_path_blocks() {
    let r = setup();
    let h = FailAt::none();
    let mut rq = req("0.2.0");
    rq.target_schema = SchemaVersion { major: 1, minor: 1 };
    let out = e2e::activate(&r.root, &rq, &fast(&Ignore, &h)).unwrap();
    assert!(
        matches!(&out, Outcome::Blocked(s) if s.contains("no migration")),
        "{out:?}"
    );
}

#[test]
fn t48_wal_present_at_backup_contains_committed_wal_data() {
    let r = setup();
    let (_w, s) = writer(&r.root);
    s.conn()
        .pragma_update(None, "wal_autocheckpoint", 0)
        .unwrap();
    s.conn()
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    s.add_account(&codex("acc-wal", "id-wal"), NOW).unwrap();
    s.claim_wake(&claim("w-wal", "acc-wal", "id-wal"), NOW)
        .unwrap();
    admission::dispatch_wake(&s, "w-wal", "boot", 1, NOW, || ()).unwrap();
    s.finish_wake(
        "w-wal",
        WakeOutcome::Done {
            window_end: NOW + 18_000,
        },
        NOW,
    )
    .unwrap();
    assert!(
        std::fs::metadata(r.root.state_wal()).unwrap().len() > 0,
        "WAL present"
    );
    let p = s.backup(NOW).unwrap();
    let b = rusqlite::Connection::open(&p).unwrap();
    assert_eq!(q1::<String>(&b, "PRAGMA integrity_check"), "ok");
    assert_eq!(
        q1::<i64>(&b, "SELECT count(*) FROM account WHERE id = 'acc-wal'"),
        1
    );
    assert_eq!(
        q1::<String>(&b, "SELECT state FROM action WHERE id = 'w-wal'"),
        "done"
    );
}
