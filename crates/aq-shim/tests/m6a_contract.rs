//! M6a in-process tests of the shim decision (SPEC §4.3, §5.7, §6.2): T31, T32, T39, T46, T52.
//! Each test uses its own temporary data root; the decision's spawn is replaced by a closure, so
//! no child runs here (the process-level tests are in `m6a_forwarding.rs`).

mod common;

use aq_core::shim::PassReason;
use aq_shim::launch::{Context, Hooks, NoHooks, Plan, Why};
use aq_store::journal::Journal;
use aq_store::lock::AdmissionLock;
use common::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn target(lab: &Lab, id: &str, n: u32) -> Plan {
    Plan {
        real: lab.real.clone(),
        codex_home: Some(lab.gen_dir(id, n)),
        why: Why::Target,
    }
}

fn passed(p: &Plan) -> bool {
    p.codex_home.is_none()
}

fn contract(p: &Plan) -> PassReason {
    match &p.why {
        Why::Contract(r) => r.clone(),
        other => panic!("expected a contract failure, got {other:?}"),
    }
}

#[test]
fn routed_lab_launches_with_the_target() {
    let lab = Lab::routed();
    assert_eq!(lab.plan(), target(&lab, ID1, 1));
}

// ---- T31: pass-through, with the real codex and the unchanged environment -------------------

#[test]
fn t31_codex_home_preset_passes_through_without_opening_state() {
    let lab = Lab::routed();
    let ctx = Context {
        codex_home_set: true,
        ..lab.ctx()
    };
    let p = lab.plan_at(&ctx, now(), &NoHooks);
    assert_eq!((p.codex_home, p.why), (None, Why::CodexHomeSet));
    assert_eq!(p.real, lab.real);
}

#[test]
fn t31_bypass_passes_through() {
    let lab = Lab::routed();
    let ctx = Context {
        bypass: true,
        ..lab.ctx()
    };
    assert_eq!(lab.plan_at(&ctx, now(), &NoHooks).why, Why::Bypass);
}

#[test]
fn t31_no_target_passes_through() {
    let lab = Lab::routed();
    lab.store.set_shim_target(None).unwrap();
    assert_eq!(contract(&lab.plan()), PassReason::NoTarget);
}

#[test]
fn t31_missing_state_db_passes_through() {
    let lab = Lab::new();
    let ctx = Context {
        root: Some(lab.dir.join("elsewhere")),
        ..lab.ctx()
    };
    std::fs::create_dir_all(lab.dir.join("elsewhere")).unwrap();
    // No settings there either: the real binary is unknown, so nothing can run.
    assert!(aq_shim::launch::decide_and_spawn(&ctx, now(), &NoHooks, |p| p.clone()).is_err());
    // With settings but no state.db: pass-through.
    let r = aq_store::DataRoot::new(lab.dir.join("elsewhere")).unwrap();
    std::fs::copy(lab.root.settings_json(), r.settings_json()).unwrap();
    let p = lab.plan_at(&ctx, now(), &NoHooks);
    assert_eq!((passed(&p), p.why), (true, Why::NoState));
}

#[test]
fn t31_locked_state_db_passes_through_within_the_limit() {
    let lab = Lab::routed();
    // An exclusive lock on the database: a reader cannot even read the schema version.
    lab.sql("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;");
    let t = Instant::now();
    let p = lab.plan();
    let took = t.elapsed();
    lab.sql("COMMIT; PRAGMA locking_mode = NORMAL;");
    assert!(passed(&p), "{p:?}");
    assert!(took < Duration::from_millis(2_500), "{took:?}");
}

#[test]
fn t31_unreadable_state_db_passes_through() {
    let lab = Lab::new();
    let other = aq_store::DataRoot::new(lab.dir.join("broken")).unwrap();
    std::fs::copy(lab.root.settings_json(), other.settings_json()).unwrap();
    std::fs::write(other.state_db(), b"this is not a database").unwrap();
    let ctx = Context {
        root: Some(other.path().to_path_buf()),
        ..lab.ctx()
    };
    assert_eq!(lab.plan_at(&ctx, now(), &NoHooks).why, Why::NoState);
}

#[test]
fn t31_newer_schema_major_passes_through() {
    let lab = Lab::routed();
    lab.sql("PRAGMA user_version = 200;");
    assert_eq!(lab.plan().why, Why::OtherMajor);
}

// ---- T32: config copy ------------------------------------------------------------------------

#[test]
fn t32_valid_target_copies_config_and_links_skills() {
    let lab = Lab::routed();
    let g1 = lab.gen_dir(ID1, 1);
    assert_eq!(lab.plan(), target(&lab, ID1, 1));
    assert_eq!(
        std::fs::read(g1.join("config.toml")).unwrap(),
        std::fs::read(lab.home.join("config.toml")).unwrap()
    );
    assert_eq!(
        std::fs::read(g1.join("AGENTS.md")).unwrap(),
        std::fs::read(lab.home.join("AGENTS.md")).unwrap()
    );
    assert!(aq_store::junction::is_junction(&g1.join("skills")));
    assert!(aq_store::junction::points_to(
        &g1.join("skills"),
        &lab.home.join("skills")
    ));
    // Never the token file; and no `rules\` link to a folder that does not exist.
    assert!(!g1.join("auth.json").exists());
    assert!(std::fs::symlink_metadata(g1.join("rules")).is_err());
    // A later change in ~/.codex is copied at the next launch.
    std::fs::write(lab.home.join("config.toml"), "model = \"y\"\n").unwrap();
    lab.plan();
    assert_eq!(
        std::fs::read_to_string(g1.join("config.toml")).unwrap(),
        "model = \"y\"\n"
    );
}

/// Keeps `dst` from being replaced: a share mode without delete makes the rename fail.
fn hold(path: &std::path::Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1) // FILE_SHARE_READ only
        .open(path)
        .unwrap()
}

#[test]
fn t32_copy_fails_with_an_old_copy_uses_it() {
    let lab = Lab::routed();
    let g1 = lab.gen_dir(ID1, 1);
    lab.plan();
    std::fs::write(lab.home.join("config.toml"), "model = \"new\"\n").unwrap();
    let held = hold(&g1.join("config.toml"));
    let p = lab.plan();
    drop(held);
    assert_eq!(p, target(&lab, ID1, 1));
    assert_eq!(
        std::fs::read_to_string(g1.join("config.toml")).unwrap(),
        "model = \"x\"\n"
    );
    // No temp file is left behind.
    let leftovers: Vec<_> = std::fs::read_dir(&g1)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn t32_copy_fails_with_no_copy_passes_through() {
    let lab = Lab::routed();
    // The source cannot be read: held with no sharing at all.
    use std::os::windows::fs::OpenOptionsExt;
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(lab.home.join("config.toml"))
        .unwrap();
    let p = lab.plan();
    drop(held);
    assert_eq!((passed(&p), p.why), (true, Why::ConfigCopyFailed));
    assert!(!lab.gen_dir(ID1, 1).join("config.toml").exists());
}

// ---- T46: every failing condition of §4.3 passes through ------------------------------------

#[test]
fn t46_journal_not_done_passes_through() {
    let lab = Lab::routed();
    Journal::new_activation(1, "0.1.0", "0.2.0")
        .publish(&lab.root, Duration::from_secs(2))
        .unwrap();
    assert_eq!(lab.plan().why, Why::Admission("journal_not_done".into()));
}

#[test]
fn t46_recovery_pending_passes_through() {
    let lab = Lab::routed();
    lab.sql("UPDATE meta SET recovery_state = 'recovering'");
    assert_eq!(contract(&lab.plan()), PassReason::RecoveryPending);
}

#[test]
fn t46_automation_suspended_passes_through() {
    let lab = Lab::routed();
    lab.sql("UPDATE catalog SET automation_suspended = 1");
    assert_eq!(contract(&lab.plan()), PassReason::AutomationSuspended);
}

#[test]
fn t46_catalog_revision_changed_passes_through() {
    let lab = Lab::routed();
    lab.add(ID2, IDENT2); // a structural change: revision + 1
    assert_eq!(contract(&lab.plan()), PassReason::RevisionChanged);
}

#[test]
fn t46_generation_changed_passes_through() {
    let lab = Lab::routed();
    let n = lab.store.begin_generation(ID1, now()).unwrap();
    std::fs::create_dir_all(lab.gen_dir(ID1, n)).unwrap();
    lab.store.promote_generation(ID1, n, now()).unwrap();
    // The writer has not re-decided: the row still names g1 and the old revision.
    lab.sql("UPDATE shim_target SET catalog_revision = (SELECT revision FROM catalog)");
    assert_eq!(contract(&lab.plan()), PassReason::GenerationChanged);
}

#[test]
fn t46_generation_directory_missing_passes_through() {
    let lab = Lab::routed();
    std::fs::remove_dir_all(lab.gen_dir(ID1, 1)).unwrap();
    assert_eq!(contract(&lab.plan()), PassReason::GenerationMissing);
}

#[test]
fn t46_identity_mismatch_and_unverified_pass_through() {
    let lab = Lab::routed();
    lab.sql("UPDATE shim_target SET stable_identity = 'codex:other:other'");
    assert_eq!(contract(&lab.plan()), PassReason::IdentityMismatch);
    let lab = Lab::routed();
    lab.publish(ID1, "codex:someone-else:x", 60.0, now());
    assert_eq!(contract(&lab.plan()), PassReason::IdentityUnverified);
}

#[test]
fn t46_opt_out_and_hidden_pass_through() {
    let lab = Lab::routed();
    lab.store.set_auto_switch(ID1, false, now()).unwrap();
    assert_eq!(contract(&lab.plan()), PassReason::NotOptedIn);
    let lab = Lab::routed();
    lab.store.set_hidden(ID1, true, now()).unwrap();
    assert_eq!(contract(&lab.plan()), PassReason::Hidden);
}

#[test]
fn t46_expiry_and_future_renewal_pass_through() {
    let lab = Lab::routed();
    let t = now();
    assert_eq!(lab.plan_at(&lab.ctx(), t + 1799, &NoHooks).why, Why::Target);
    assert_eq!(
        contract(&lab.plan_at(&lab.ctx(), t + 1800, &NoHooks)),
        PassReason::Expired
    );
    let lab = Lab::routed();
    lab.set_target(ID1, IDENT1, 1, now() + 61);
    assert_eq!(contract(&lab.plan()), PassReason::RenewedInFuture);
    let lab = Lab::routed();
    lab.set_target(ID1, IDENT1, 1, now() + 59);
    assert_eq!(lab.plan().why, Why::Target);
}

#[test]
fn t46_stale_or_exhausted_unit_state_passes_through() {
    let lab = Lab::routed();
    lab.fail_attempt(ID1, "authFailure", now());
    assert!(matches!(contract(&lab.plan()), PassReason::Stale(_)));
    let lab = Lab::routed();
    lab.publish(ID1, IDENT1, 0.0, now());
    assert_eq!(contract(&lab.plan()), PassReason::FiveHourNotPositive);
}

#[test]
fn t46_unsupported_version_passes_through() {
    let lab = Lab::routed();
    // The built-in matrix wraps 0.179.0 since V6a/V6b passed (D45)…
    let ctx = Context {
        matrix: aq_shim::capabilities::Matrix::builtin(),
        ..lab.ctx()
    };
    assert_eq!(lab.plan_at(&ctx, now(), &NoHooks).why, Why::Target);
    // …and no Codex version without its own row.
    lab.publish_as(ID1, IDENT1, 60.0, now(), "0.181.0", Some(lab.binary()));
    assert_eq!(
        contract(&lab.plan_at(&ctx, now(), &NoHooks)),
        PassReason::VersionNotWrapped
    );
    // The npm version is never wrapped, whatever the matrix says.
    let lab = Lab::routed();
    lab.publish_as(ID1, IDENT1, 60.0, now(), "0.170.0", Some(lab.binary()));
    assert_eq!(contract(&lab.plan()), PassReason::VersionNotWrapped);
}

#[test]
fn t46_gui_closed_for_31_minutes_passes_through() {
    let lab = Lab::routed();
    // The last read keeps a long TTL, so only validUntil ends the target.
    let t = now();
    lab.sql(&format!(
        "UPDATE unit_state SET ttl_seconds = 7200, observed_at = {t}, attempt_at = {t}"
    ));
    assert_eq!(
        lab.plan_at(&lab.ctx(), t + 29 * 60, &NoHooks).why,
        Why::Target
    );
    assert_eq!(
        contract(&lab.plan_at(&lab.ctx(), t + 31 * 60, &NoHooks)),
        PassReason::Expired
    );
}

#[test]
fn t46_gui_closed_while_state_ages_past_ttl_ends_before_valid_until() {
    let lab = Lab::routed();
    // Published 25 minutes ago with a 1 820 s TTL; the target was renewed just now.
    let t = now();
    lab.sql(&format!(
        "UPDATE unit_state SET observed_at = {0}, attempt_at = {0}",
        t - 25 * 60
    ));
    assert_eq!(
        lab.plan_at(&lab.ctx(), t + 4 * 60, &NoHooks).why,
        Why::Target
    );
    assert!(matches!(
        contract(&lab.plan_at(&lab.ctx(), t + 6 * 60, &NoHooks)),
        PassReason::Stale(aq_core::freshness::StaleReason::Expired)
    ));
}

// ---- T46 interleavings -----------------------------------------------------------------------

struct OnAdmitted<F: Fn()>(F);
impl<F: Fn()> Hooks for OnAdmitted<F> {
    fn admitted(&self) {
        (self.0)()
    }
}

#[test]
fn t46_i_publication_waits_for_a_running_launch() {
    let lab = Lab::routed();
    let root = lab.root.clone();
    let events = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    let publisher = Mutex::new(None);
    let ev = events.clone();
    let hooks = OnAdmitted(|| {
        let (root, ev) = (root.clone(), ev.clone());
        *publisher.lock().unwrap() = Some(std::thread::spawn(move || {
            Journal::new_activation(1, "0.1.0", "0.2.0")
                .publish(&root, Duration::from_secs(10))
                .unwrap();
            ev.lock().unwrap().push("published");
        }));
        // Give the publication every chance to jump in while this launch holds the lock.
        std::thread::sleep(Duration::from_millis(300));
    });
    let ev = events.clone();
    let (plan, (), _lease) = aq_shim::launch::decide_and_spawn(&lab.ctx(), now(), &hooks, |_| {
        ev.lock().unwrap().push("spawned");
    })
    .unwrap();
    publisher.lock().unwrap().take().unwrap().join().unwrap();
    assert_eq!(plan, target(&lab, ID1, 1), "the admitted launch completes");
    assert_eq!(*events.lock().unwrap(), ["spawned", "published"]);
    // A launch that starts after the publication passes through.
    assert_eq!(lab.plan().why, Why::Admission("journal_not_done".into()));
}

#[test]
fn t46_ii_publication_before_the_launch_passes_through() {
    let lab = Lab::routed();
    Journal::new_activation(1, "0.1.0", "0.2.0")
        .publish(&lab.root, Duration::from_secs(2))
        .unwrap();
    let p = lab.plan();
    assert!(passed(&p));
    assert_eq!(p.why, Why::Admission("journal_not_done".into()));
}

struct BeforeSpawn<F: Fn()>(F);
impl<F: Fn()> Hooks for BeforeSpawn<F> {
    fn before_spawn(&self, _: &Plan) {
        (self.0)()
    }
}

#[test]
fn t46_iii_relogin_after_the_snapshot_does_not_redirect() {
    let lab = Lab::routed();
    // A second connection plays the GUI committing a re-login between snapshot and spawn.
    let hooks = BeforeSpawn(|| {
        let n = lab.store.begin_generation(ID1, now()).unwrap();
        std::fs::create_dir_all(lab.gen_dir(ID1, n)).unwrap();
        lab.store.promote_generation(ID1, n, now()).unwrap();
    });
    let p = lab.plan_at(&lab.ctx(), now(), &hooks);
    assert_eq!(p, target(&lab, ID1, 1), "the snapshot's generation is used");
    assert!(
        lab.gen_dir(ID1, 1).is_dir(),
        "g1 still exists (never deleted, §5.9)"
    );
    assert_eq!(lab.store.account(ID1).unwrap().active_generation, Some(2));
    // The next launch sees the re-login and passes through until the writer re-decides.
    assert!(passed(&lab.plan()));
}

#[test]
fn t46_admission_lock_timeout_passes_through() {
    let lab = Lab::routed();
    let held = AdmissionLock::exclusive(&lab.root, Duration::from_secs(1)).unwrap();
    let t = Instant::now();
    let p = lab.plan();
    let took = t.elapsed();
    drop(held);
    assert_eq!(p.why, Why::Admission("lock_timeout".into()));
    assert!(
        took >= Duration::from_millis(1_900) && took < Duration::from_secs(4),
        "{took:?}"
    );
}

#[test]
fn t46_second_activation_initiator_is_refused_with_nothing_written() {
    let lab = Lab::routed();
    let first = aq_store::lock::ActivationLock::try_acquire(&lab.root).unwrap();
    assert!(matches!(
        aq_store::lock::ActivationLock::try_acquire(&lab.root),
        Err(aq_store::Error::ActivationBusy)
    ));
    assert!(!lab.root.activation_json().exists());
    drop(first);
    assert_eq!(lab.plan().why, Why::Target);
}

// ---- T39: consistent snapshots while the writer rewrites the target -------------------------

struct InSnapshot<F: Fn()>(F);
impl<F: Fn()> Hooks for InSnapshot<F> {
    fn in_snapshot(&self) {
        (self.0)()
    }
}

#[test]
fn t39_a_commit_inside_the_snapshot_is_not_seen() {
    let lab = Lab::routed();
    lab.add(ID2, IDENT2);
    lab.publish(ID1, IDENT1, 60.0, now());
    lab.publish(ID2, IDENT2, 80.0, now());
    lab.store.set_auto_switch(ID2, true, now()).unwrap();
    lab.set_target(ID1, IDENT1, 1, now());
    // The GUI switches to acc2 and marks acc1 failed, in one transaction, while the shim reads.
    let hooks = InSnapshot(|| {
        let tx = lab.store.conn().unchecked_transaction().unwrap();
        tx.execute(
            "UPDATE shim_target SET account_ref = ?1, stable_identity = ?2",
            [ID2, IDENT2],
        )
        .unwrap();
        tx.execute(
            "UPDATE unit_state SET attempt_status = 'timeout' WHERE unit = ?1",
            [ID1],
        )
        .unwrap();
        tx.commit().unwrap();
    });
    // A torn read would pair the old target with the new failed state and pass through.
    let p = lab.plan_at(&lab.ctx(), now(), &hooks);
    assert_eq!(p, target(&lab, ID1, 1));
    // The next launch sees the new state as a whole.
    assert_eq!(lab.plan(), target(&lab, ID2, 1));
}

#[test]
fn t39_two_shells_while_the_gui_rewrites_and_the_shim_never_writes() {
    let lab = Lab::routed();
    lab.add(ID2, IDENT2);
    for (id, ident) in [(ID1, IDENT1), (ID2, IDENT2)] {
        lab.publish(id, ident, 70.0, now());
        lab.store.set_auto_switch(id, true, now()).unwrap();
    }
    lab.set_target(ID1, IDENT1, 1, now());
    let digest = || aq_store::digest::logical_digest(lab.store.conn(), "main").unwrap();
    let ctx = lab.ctx();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let (a, b) = (lab.gen_dir(ID1, 1), lab.gen_dir(ID2, 1));
    std::thread::scope(|s| {
        let shells: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    let mut seen = Vec::new();
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        seen.push(
                            aq_shim::launch::decide_and_spawn(&ctx, now(), &NoHooks, |p| p.clone())
                                .unwrap()
                                .0,
                        );
                    }
                    seen
                })
            })
            .collect();
        // The writer alternates the target 40 times, each a whole row.
        let w = rusqlite::Connection::open(lab.root.state_db()).unwrap();
        w.busy_timeout(Duration::from_secs(5)).unwrap();
        for i in 0..40 {
            let (id, ident) = if i % 2 == 0 {
                (ID2, IDENT2)
            } else {
                (ID1, IDENT1)
            };
            w.execute(
                "UPDATE shim_target SET account_ref = ?1, stable_identity = ?2",
                [id, ident],
            )
            .unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        for h in shells {
            let seen = h.join().unwrap();
            assert!(!seen.is_empty());
            for p in seen {
                assert_eq!(p.why, Why::Target, "{p:?}");
                let home = p.codex_home.unwrap();
                assert!(home == a || home == b, "{home:?}");
            }
        }
    });
    // The shim wrote nothing to the database: its logical content is what the writer left.
    let before = digest();
    for _ in 0..5 {
        lab.plan();
    }
    assert_eq!(digest(), before);
}

// ---- T52: binary replaced between the published read and a launch --------------------------

#[test]
fn t52_replaced_binary_passes_through_until_a_new_read_publishes() {
    let lab = Lab::routed();
    assert_eq!(lab.plan().why, Why::Target);
    // Replaced: one byte more (size and mtime change).
    let mut bytes = std::fs::read(&lab.real).unwrap();
    bytes.push(0);
    std::thread::sleep(Duration::from_millis(1_100));
    std::fs::write(&lab.real, &bytes).unwrap();
    assert_eq!(contract(&lab.plan()), PassReason::BinaryChanged);
    // The next published read observes the new binary.
    lab.publish(ID1, IDENT1, 60.0, now());
    assert_eq!(lab.plan().why, Why::Target);
}
