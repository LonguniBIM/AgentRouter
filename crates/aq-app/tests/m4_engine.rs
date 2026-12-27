//! The GUI's background thread on fakes: T13c (states), T14, T29, T38b and the start-up modes of
//! SPEC §6.7 (blocked activation, recovery with the R6 question, quiesce).

use aq_app::board::{self, Filter, Query, Sort};
use aq_app::docs::rules;
use aq_app::engine::{Cmd, Engine, Mode, Snapshot};
use aq_app::runtime::now_epoch;
use aq_app::testkit::*;
use aq_core::freshness::AttemptStatus;
use aq_core::model::Provider;
use aq_providers::job::process_alive;
use aq_store::journal::{Branch, Choice, Classification, Journal, JournalState};
use aq_store::lock::WriterLock;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn start(lab: &Lab) -> Engine {
    let w = WriterLock::try_acquire(&lab.cfg.root, now_epoch()).ok();
    Engine::start(Arc::new(lab.cfg.clone()), w, Arc::new(|| {}))
}

fn board(lab: &Lab, s: &Snapshot, tab: Provider) -> board::Board {
    let q = Query {
        tab,
        group: "gemini",
        search: "",
        filter: Filter::All,
        sort: Sort::Default,
        pins: &[],
    };
    let busy = |u: &aq_app::model::Unit| s.in_flight.contains(&u.unit);
    board::build(
        &s.model,
        &lab.cfg,
        &q,
        &busy,
        &rules(&s.settings),
        now_epoch(),
    )
}

fn settled(e: &Engine) -> bool {
    let s = e.snapshot();
    s.mode == Mode::Normal
        && s.in_flight.is_empty()
        && s.model.units.iter().any(|u| u.row.is_some())
}

fn seed(lab: &Lab, n: u32) {
    let (_w, store) = lab.writer();
    for i in 1..=n {
        let c = Cx::new(i, (20.0, 3), (40.0, 90));
        lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
    }
}

/// T29: cards at once from the published state; all stale and no badge when it is too old and
/// both CLIs fail; fresh without a new read when it is 3 minutes old.
#[test]
fn t29_published_state_is_shown_before_any_read() {
    for (age, fresh) in [(4000, false), (180, true)] {
        let lab = Lab::new();
        {
            let (_w, store) = lab.writer();
            for n in 1..=3 {
                let c = Cx::new(n, (0.0, 1), (0.0, 1));
                let hang = json!({ "faults": { "initialize": { "kind": "hang" } } });
                lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &hang);
            }
            // After the last catalog change, so the rows carry the current revision.
            for n in 1..=3 {
                let c = Cx::new(n, (0.0, 1), (0.0, 1));
                publish_codex(&store, &c.id, &c.identity(), 70.0, 60.0, age);
            }
        }
        let t = Instant::now();
        let e = start(&lab);
        wait_for("cards", 5, || !e.snapshot().model.units.is_empty());
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        let s = e.snapshot();
        let b = board(&lab, &s, Provider::Codex);
        assert_eq!(b.cards.len(), 3);
        for c in &b.cards {
            assert_eq!(c.focused().view.fresh, fresh);
            assert_eq!(c.focused().view.weekly.valid_remaining(), Some(60.0));
        }
        assert_eq!(b.recommendation.badge.is_some(), fresh);
        assert_eq!(
            s.model.units[0].row.as_ref().unwrap().attempt_status,
            Some(AttemptStatus::Ok)
        );
    }
}

/// T29, second half: both CLIs fail outright and the old values stay, stale, unbadged.
#[test]
fn t29_failed_reads_keep_values_stale_without_badge() {
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        let c = Cx::new(1, (0.0, 1), (0.0, 1));
        let bad = json!({ "faults": { "initialize": { "kind": "exit", "code": 1 } } });
        lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &bad);
        publish_codex(&store, &c.id, &c.identity(), 70.0, 60.0, 4000);
    }
    let e = start(&lab);
    wait_for("the read", 20, || {
        aq_app::engine::attempt(&e.snapshot(), "codex-acc1").is_some_and(|a| a != AttemptStatus::Ok)
    });
    let b = board(&lab, &e.snapshot(), Provider::Codex);
    assert!(!b.cards[0].focused().view.fresh);
    assert_eq!(
        b.cards[0].focused().view.weekly.valid_remaining(),
        Some(60.0)
    );
    assert_eq!(b.recommendation.badge, None);
    assert_eq!(b.failed_units, 1);
}

/// T13c: A ok, B timeout, C malformed, D not signed in: each card says what happened, the footer
/// counts three, and only A can carry the badge.
#[test]
fn t13c_mixed_outcomes_show_stale_labels_and_failure_count() {
    let mut lab = Lab::new();
    // Only the hanging account may reach it; under load Windows needs seconds to start the others.
    lab.cfg.codex_timeout = Duration::from_secs(20);
    {
        let (_w, store) = lab.writer();
        let fault = |k: &str| json!({ "faults": { "account/rateLimits/read": { "kind": k } } });
        for (n, sc) in [
            (1, Cx::new(1, (20.0, 3), (40.0, 90)).scenario()),
            (2, fault("hang")),
            (3, fault("malformed")),
            (4, signed_out_codex()),
        ] {
            let c = Cx::new(n, (0.0, 1), (0.0, 1));
            lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &sc);
            publish_codex(&store, &c.id, &c.identity(), 90.0, 95.0, 30);
        }
    }
    let e = start(&lab);
    wait_for("three failures", 60, || {
        settled(&e) && board(&lab, &e.snapshot(), Provider::Codex).failed_units == 3
    });
    let b = board(&lab, &e.snapshot(), Provider::Codex);
    let status: Vec<&str> = b
        .cards
        .iter()
        .map(|c| c.focused().status.as_str())
        .collect();
    assert_eq!(
        status,
        [
            "Available",
            "Read failed: timeout",
            "Read failed: malformed response",
            "Not signed in"
        ]
    );
    assert_eq!(
        b.cards.iter().map(|c| c.recommended).collect::<Vec<_>>(),
        [true, false, false, false]
    );
    assert_eq!(
        b.cards[1].focused().view.weekly.valid_remaining(),
        Some(95.0),
        "values kept"
    );
}

/// T14: rapid clicks give one read in flight per unit (plus one again); no overlap.
#[test]
fn t14_rapid_refresh_never_overlaps_reads_of_one_unit() {
    let lab = Lab::new();
    seed(&lab, 1);
    let home = lab
        .cfg
        .root
        .managed_generation_dir("codex", "codex-acc1", 1)
        .unwrap();
    let mut sc = Cx::new(1, (20.0, 3), (40.0, 90)).scenario();
    sc["latency"] = json!({ "dist": "fixed", "ms": 300 });
    sc["latencyOn"] = json!("account/read");
    lab.write(&home, "fake-codex.json", &sc);
    let e = start(&lab);
    wait_for("first read", 20, || starts(&home, "fake-codex.log") == 1);
    for _ in 0..30 {
        e.send(Cmd::Refresh(None));
    }
    wait_for("settled", 20, || settled(&e));
    std::thread::sleep(Duration::from_millis(300));
    assert!(settled(&e), "no stuck unit");
    // The running read, and once more on completion.
    assert_eq!(starts(&home, "fake-codex.log"), 2);
}

/// T14: no scheduled read while Manage (or another pausing dialog) is open; it runs afterwards.
#[test]
fn t14_timer_pauses_during_manage() {
    let lab = Lab::new();
    seed(&lab, 1);
    lab.save_settings(|s| s.interval_minutes = 1);
    let e = start(&lab);
    wait_for("settled", 20, || settled(&e));
    assert!(e.snapshot().next_refresh.is_some());
    e.send(Cmd::Pause(true));
    wait_for("paused", 5, || e.snapshot().next_refresh.is_none());
    e.send(Cmd::Pause(false));
    wait_for("running again", 5, || e.snapshot().next_refresh.is_some());
    let mut s = e.snapshot().settings.clone();
    s.auto_refresh = false;
    e.send(Cmd::Settings(Box::new(s)));
    wait_for("off", 5, || e.snapshot().next_refresh.is_none());
}

/// T14: closing during a read ends at once and leaves no child, and frees the lock.
#[test]
fn t14_close_during_a_read_leaves_no_orphans() {
    let lab = Lab::new();
    seed(&lab, 1);
    let home = lab
        .cfg
        .root
        .managed_generation_dir("codex", "codex-acc1", 1)
        .unwrap();
    lab.write(
        &home,
        "fake-codex.json",
        &json!({ "spawnChild": true, "faults": { "account/read": { "kind": "hang" } } }),
    );
    let mut e = start(&lab);
    wait_for("the read", 10, || {
        log_lines(&home, "fake-codex.log")
            .iter()
            .any(|l| l["event"] == "call")
    });
    let pids: Vec<u32> = log_lines(&home, "fake-codex.log")
        .iter()
        .flat_map(|l| [l["pid"].as_u64(), l["childPid"].as_u64()])
        .flatten()
        .map(|p| p as u32)
        .collect();
    assert!(!pids.is_empty());
    let t = Instant::now();
    e.stop();
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    wait_for("children gone", 5, || {
        pids.iter().all(|p| !process_alive(*p))
    });
    WriterLock::try_acquire(&lab.cfg.root, 1).expect("lock released");
}

/// T38b: hide during a read; the late result never brings the card back, nor does a restart.
#[test]
fn t38b_hidden_account_never_reappears() {
    let lab = Lab::new();
    seed(&lab, 2);
    let home = lab
        .cfg
        .root
        .managed_generation_dir("codex", "codex-acc2", 1)
        .unwrap();
    let mut sc = Cx::new(2, (20.0, 3), (40.0, 90)).scenario();
    sc["latency"] = json!({ "dist": "fixed", "ms": 800 });
    sc["latencyOn"] = json!("account/read");
    lab.write(&home, "fake-codex.json", &sc);
    let ids = |e: &Engine| -> Vec<String> {
        board(&lab, &e.snapshot(), Provider::Codex)
            .cards
            .into_iter()
            .map(|c| c.id)
            .collect()
    };
    let mut e = start(&lab);
    wait_for("the slow read", 10, || starts(&home, "fake-codex.log") == 1);
    e.send(Cmd::SetHidden("codex-acc2".into(), true));
    wait_for("hidden", 5, || ids(&e) == ["codex-acc1"]);
    e.send(Cmd::Refresh(None));
    let end = Instant::now() + Duration::from_millis(1800);
    while Instant::now() < end {
        assert_eq!(ids(&e), ["codex-acc1"]);
        std::thread::sleep(Duration::from_millis(30));
    }
    let s = e.snapshot();
    assert!(
        s.model
            .units
            .iter()
            .find(|u| u.unit == "codex-acc2")
            .unwrap()
            .row
            .is_none(),
        "late result discarded"
    );
    e.stop();
    let e = start(&lab);
    wait_for("settled", 20, || settled(&e));
    assert_eq!(ids(&e), ["codex-acc1"]);
    // Restore brings it back, read again.
    e.send(Cmd::SetHidden("codex-acc2".into(), false));
    wait_for("restored", 10, || {
        ids(&e).len() == 2
            && aq_app::engine::attempt(&e.snapshot(), "codex-acc2") == Some(AttemptStatus::Ok)
    });
}

/// §6.7 step 2: the exit event is how `aq activate` closes the window; the lock is then free.
#[test]
fn quiesce_event_reaches_the_listener() {
    use aq_store::activation::{NamedEventQuiesce, Quiesce, exit_event_name, focus_event_name};
    let lab = Lab::new();
    let exit = aq_store::events::NamedEvent::create(&exit_event_name(&lab.cfg.root)).unwrap();
    assert!(
        !aq_store::events::signal(&focus_event_name(&lab.cfg.root)),
        "no such event yet"
    );
    assert!(!exit.wait(Duration::ZERO));
    NamedEventQuiesce.signal_exit(&lab.cfg.root);
    assert!(exit.wait(Duration::from_secs(1)));
}

/// §6.7 step 4: a quarantined reset blocks the activation; the window acknowledges and resumes.
#[test]
fn blocked_activation_acknowledge_then_resume() {
    let lab = Lab::new();
    seed(&lab, 1);
    {
        let (w, store) = lab.writer();
        store
            .conn()
            .execute(
                "INSERT INTO action (id, kind, unit, grp, identity, generation, idempotency_key,
                    creator_epoch, confirmation_token, state, created_at, updated_at)
                 VALUES ('r1','reset','codex-acc1','','i1',1,'k1',1,'t1','claimed',1,1)",
                [],
            )
            .unwrap();
        store
            .conn()
            .execute(
                "UPDATE action SET state = 'dispatched', dispatched_at = 2 WHERE id = 'r1'",
                [],
            )
            .unwrap();
        store
            .conn()
            .execute("UPDATE action SET state = 'quarantined', provider_outcome = 'unknown' WHERE id = 'r1'", [])
            .unwrap();
        drop((store, w));
    }
    std::fs::create_dir_all(lab.cfg.root.versions_dir().join("0.9.0")).unwrap();
    let mut j = Journal::new_activation(1, "0.1.0", "0.9.0");
    j.step = aq_store::journal::Step::Activation(4);
    j.state = JournalState::Blocked;
    j.reason = Some("1 action row(s) not terminal".into());
    j.publish(&lab.cfg.root, Duration::from_secs(2)).unwrap();

    let e = start(&lab);
    wait_for("blocked mode", 10, || {
        matches!(e.snapshot().mode, Mode::Blocked { .. })
    });
    assert_eq!(
        e.snapshot().model.quarantined,
        [("r1".to_string(), "codex-acc1".to_string())]
    );
    // Reads and every other command are refused here.
    e.send(Cmd::Refresh(None));
    e.send(Cmd::ResumeActivation);
    wait_for("blocked again", 10, || {
        matches!(e.snapshot().mode, Mode::Blocked { .. })
    });
    e.send(Cmd::Acknowledge("r1".into(), "don't know".into()));
    wait_for("acknowledged", 10, || {
        matches!(e.snapshot().mode, Mode::Blocked { .. })
            && e.snapshot().model.quarantined.is_empty()
    });
    assert_eq!(e.snapshot().notice, None);
    e.send(Cmd::ResumeActivation);
    wait_for("normal", 15, || e.snapshot().mode == Mode::Normal);
    assert!(Journal::read(&lab.cfg.root).unwrap().unwrap().is_done());
}

/// §6.7 recovery from the window: required → R6 question → done. Closing at R6 loses nothing.
#[test]
fn recovery_asks_r6_and_survives_a_close() {
    let lab = Lab::new();
    seed(&lab, 1);
    {
        let (_w, store) = lab.writer();
        store.backup(now_epoch()).unwrap();
    }
    for f in ["state.db-wal", "state.db-shm"] {
        let _ = std::fs::remove_file(lab.cfg.root.path().join(f));
    }
    std::fs::write(
        lab.cfg.root.state_db(),
        b"this is not a database, not at all",
    )
    .unwrap();

    let mut e = start(&lab);
    wait_for("recovery required", 10, || {
        matches!(e.snapshot().mode, Mode::RecoveryRequired(_))
    });
    assert!(
        Journal::read(&lab.cfg.root).unwrap().is_none(),
        "nothing starts by itself"
    );
    e.send(Cmd::StartRecovery);
    wait_for("R6", 15, || {
        matches!(e.snapshot().mode, Mode::Choose { .. })
    });
    e.stop();
    assert!(!Journal::read(&lab.cfg.root).unwrap().unwrap().is_done());

    let e = start(&lab);
    wait_for("R6 again", 15, || {
        matches!(e.snapshot().mode, Mode::Choose { .. })
    });
    let Mode::Choose {
        classification,
        backups,
    } = e.snapshot().mode.clone()
    else {
        unreachable!()
    };
    assert_eq!(classification, Classification::Unreadable);
    assert_eq!(backups.len(), 1);
    e.send(Cmd::Choose(Choice {
        branch: Branch::BackupOnly,
        backup: Some(backups[0].clone()),
        backup_sha256: None,
    }));
    wait_for("normal", 20, || settled(&e));
    let s = e.snapshot();
    assert!(s.model.units.iter().any(|u| u.unit == "codex-acc1"));
    assert!(s.model.gates.unwrap().automation_suspended);
}

/// T57 in the engine: a blocked recovery waits for a click; Try again goes on to R6 and ends.
#[test]
fn t57_blocked_recovery_is_left_only_by_a_command() {
    struct ForeignFile(std::path::PathBuf);
    impl aq_store::hooks::Hooks for ForeignFile {
        fn at(&self, point: &str) -> aq_store::Result<()> {
            if point == "R3" {
                std::fs::write(&self.0, b"written by someone else")?;
            }
            Ok(())
        }
    }
    struct Never;
    impl aq_store::recovery::Chooser for Never {
        fn choose(&self, _: Classification, _: &[String]) -> Choice {
            unreachable!("blocked before R6")
        }
    }
    let lab = Lab::new();
    seed(&lab, 1);
    let root = lab.cfg.root.clone();
    {
        let (_w, store) = lab.writer();
        store.backup(now_epoch()).unwrap();
    }
    for f in ["state.db-wal", "state.db-shm"] {
        let _ = std::fs::remove_file(root.path().join(f));
    }
    std::fs::write(root.state_db(), b"damaged, not a database").unwrap();
    let hook = ForeignFile(root.state_db());
    let env = aq_store::recovery::Env::new(&hook, &Never);
    aq_store::recovery::run(&root, 1, now_epoch(), None, &env).unwrap();

    let e = start(&lab);
    wait_for(
        "blocked",
        10,
        || matches!(&e.snapshot().mode, Mode::RecoveryBlocked(b) if b.files == ["state.db"] && b.start_over),
    );
    e.send(Cmd::Refresh(None));
    std::thread::sleep(Duration::from_millis(500));
    assert!(matches!(e.snapshot().mode, Mode::RecoveryBlocked(_)));
    std::fs::rename(root.state_db(), lab.dir.join("moved.db")).unwrap();
    e.send(Cmd::LeaveBlockedRecovery(
        aq_store::recovery::Leave::TryAgain,
    ));
    wait_for("R6", 15, || {
        matches!(e.snapshot().mode, Mode::Choose { .. })
    });
    let Mode::Choose { backups, .. } = e.snapshot().mode.clone() else {
        unreachable!()
    };
    e.send(Cmd::Choose(Choice {
        branch: Branch::BackupOnly,
        backup: Some(backups[0].clone()),
        backup_sha256: None,
    }));
    wait_for("normal", 20, || settled(&e));
    assert!(lab.dir.join("moved.db").exists());
}

/// Makes the state one that v0.2.0 wrote.
fn to_1_0(lab: &Lab) {
    let (_w, store) = lab.writer();
    let c = store.conn();
    c.execute("UPDATE meta SET min_writer_minor = 0", [])
        .unwrap();
    c.pragma_update(None, "user_version", 100).unwrap();
}

/// T62 in the engine (§6.7 *A 1.0 state is never used by v0.2.1*): the window that `bin\` points
/// to finishes the update before anything else; any other window only names `aq activate`.
#[test]
fn t62_a_1_0_state_is_activated_only_by_the_active_build() {
    let own = env!("CARGO_PKG_VERSION");
    for active in [false, true] {
        let mut lab = Lab::new();
        seed(&lab, 1);
        to_1_0(&lab);
        let root = lab.cfg.root.clone();
        let dir = root.versions_dir().join(own);
        std::fs::create_dir_all(&dir).unwrap();
        let old = root.versions_dir().join("0.2.0");
        std::fs::create_dir_all(&old).unwrap();
        let target = if active { &dir } else { &old };
        aq_store::junction::create(&root.bin_dir(), target).unwrap();
        lab.cfg.exe_dir = Some(dir);
        let e = start(&lab);
        if active {
            wait_for("normal", 20, || settled(&e));
            let (v, min): (i64, i64) = {
                let s = aq_store::Store::open_reader(&root, aq_store::BUILD_SCHEMA).unwrap();
                let q = |sql| s.conn().query_row(sql, [], |r| r.get(0)).unwrap();
                (
                    q("PRAGMA user_version"),
                    q("SELECT min_writer_minor FROM meta"),
                )
            };
            assert_eq!((v, min), (101, 1));
            continue;
        }
        wait_for(
            "read-only",
            10,
            || matches!(&e.snapshot().mode, Mode::ReadOnly(w) if w.contains("aq activate")),
        );
        e.send(Cmd::Refresh(None));
        e.send(Cmd::Add(Provider::Codex));
        std::thread::sleep(Duration::from_millis(500));
        assert!(matches!(e.snapshot().mode, Mode::ReadOnly(_)));
        assert!(Journal::read(&root).unwrap().is_none(), "nothing written");
        assert_eq!(starts(&lab.cfg.codex_home, "fake-codex.log"), 0);
    }
}

/// T62 in the engine: an old build's recovery waits for *Rebuild*, and the end names
/// `aq activate` while `bin\` still points to that build.
#[test]
fn t62_an_old_recovery_waits_for_the_click() {
    let lab = Lab::new();
    seed(&lab, 1);
    let root = lab.cfg.root.clone();
    {
        let (_w, store) = lab.writer();
        store.backup(now_epoch()).unwrap();
    }
    let old = root.versions_dir().join("0.2.0");
    std::fs::create_dir_all(&old).unwrap();
    aq_store::junction::create(&root.bin_dir(), &old).unwrap();
    std::fs::write(
        root.activation_json(),
        format!(
            r#"{{"state":"in_progress","kind":"recovery","owner":1,"step":"R1",
                "recoveryId":"11111111-2222-3333-4444-555555555555","startedAt":{}}}"#,
            now_epoch()
        ),
    )
    .unwrap();
    let before = std::fs::read(root.activation_json()).unwrap();
    let e = start(&lab);
    wait_for("old recovery", 10, || {
        matches!(e.snapshot().mode, Mode::OldRecovery(_))
    });
    for c in [
        Cmd::Refresh(None),
        Cmd::StartRecovery,
        Cmd::LeaveBlockedRecovery(aq_store::recovery::Leave::TryAgain),
        Cmd::LeaveBlockedRecovery(aq_store::recovery::Leave::StartOver),
    ] {
        e.send(c);
    }
    std::thread::sleep(Duration::from_millis(500));
    assert!(matches!(e.snapshot().mode, Mode::OldRecovery(_)));
    assert_eq!(std::fs::read(root.activation_json()).unwrap(), before);
    e.send(Cmd::LeaveBlockedRecovery(
        aq_store::recovery::Leave::Rebuild,
    ));
    wait_for("R6", 15, || {
        matches!(e.snapshot().mode, Mode::Choose { .. })
    });
    let Mode::Choose {
        classification,
        backups,
    } = e.snapshot().mode.clone()
    else {
        unreachable!()
    };
    assert_eq!(classification, Classification::ReadableComplete);
    e.send(Cmd::Choose(Choice {
        branch: Branch::MergeForward,
        backup: Some(backups[0].clone()),
        backup_sha256: None,
    }));
    wait_for("normal", 20, || e.snapshot().mode == Mode::Normal);
    let notice = e.snapshot().notice.clone().unwrap();
    assert!(notice.contains("aq activate"), "{notice}");
}

/// T44, last case: a corrupt catalog opens the recovery flow, and every action is withheld.
#[test]
fn t44_corrupt_catalog_opens_recovery_and_withholds_actions() {
    let lab = Lab::new();
    seed(&lab, 1);
    for f in ["state.db-wal", "state.db-shm"] {
        let _ = std::fs::remove_file(lab.cfg.root.path().join(f));
    }
    std::fs::write(lab.cfg.root.state_db(), b"damaged, not a database").unwrap();
    let folder = lab.codex_folder("late", &Cx::new(5, (1.0, 1), (1.0, 9)).scenario());
    let e = start(&lab);
    wait_for("recovery required", 10, || {
        matches!(e.snapshot().mode, Mode::RecoveryRequired(_))
    });
    e.send(Cmd::Refresh(None));
    e.send(Cmd::Register(Provider::Codex, folder.clone()));
    e.send(Cmd::Add(Provider::Codex));
    std::thread::sleep(Duration::from_millis(800));
    let s = e.snapshot();
    assert!(matches!(s.mode, Mode::RecoveryRequired(_)));
    assert!(s.model.units.is_empty() && s.in_flight.is_empty());
    assert_eq!(starts(&folder, "fake-codex.log"), 0, "no CLI ran");
    assert_eq!(starts(&lab.cfg.codex_home, "fake-codex.log"), 0);
}

/// T09: weekly ascending puts 0 before positive values and missing last; next reset ignores past
/// resets; ties go by id.
#[test]
fn t09_sort_missing_last_past_resets_ignored_ties_by_id() {
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        for n in 1..=6 {
            let c = Cx::new(n, (0.0, 1), (0.0, 1));
            lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
        }
        for (n, week) in [(1, 40.0), (2, 0.0), (3, 40.0), (4, 12.0), (5, 90.0)] {
            let c = Cx::new(n, (0.0, 1), (0.0, 1));
            publish_codex(&store, &c.id, &c.identity(), 50.0, week, 10);
        }
    }
    let mut m = aq_app::model::Model::load(
        &aq_store::Store::open_reader(&lab.cfg.root, aq_store::BUILD_SCHEMA).unwrap(),
        now_epoch(),
        &mut Default::default(),
        &Default::default(),
    )
    .unwrap();
    // Resets: acc1 in 9 h; acc2's 5h reset has passed (its weekly one counts, in 20 h); acc3 and
    // acc4 tie at 2 h; acc5 has only past ones; acc6 has none.
    let h = 3600;
    let now = now_epoch();
    for (id, five, week) in [
        ("codex-acc1", 9, 50),
        ("codex-acc2", -1, 20),
        ("codex-acc3", 2, 50),
        ("codex-acc4", 2, 60),
        ("codex-acc5", -1, -2),
    ] {
        let u = m.units.iter_mut().find(|u| u.unit == id).unwrap();
        let v = u.row.as_mut().unwrap().values.as_mut().unwrap();
        v.five_hour.resets_at = Some(now + five * h);
        v.weekly.resets_at = Some(now + week * h);
    }
    let order = |sort| {
        let q = Query {
            tab: Provider::Codex,
            group: "gemini",
            search: "",
            filter: Filter::All,
            sort,
            pins: &[],
        };
        let b = board::build(
            &m,
            &lab.cfg,
            &q,
            &|_| false,
            &rules(&Default::default()),
            now,
        );
        b.cards
            .iter()
            .filter(|c| c.id.starts_with("codex-acc"))
            .map(|c| c.id.trim_start_matches("codex-acc").to_string())
            .collect::<String>()
    };
    assert_eq!(order(Sort::WeeklyAsc), "241356");
    assert_eq!(order(Sort::WeeklyDesc), "513426");
    assert_eq!(order(Sort::NextReset), "341256");
}
