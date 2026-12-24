//! M6a · T33 through the routing writer (SPEC §4.3), with a fake clock in a temporary data root:
//! set, renewal at minute 5 (`lastSwitchedAt` kept), low 5h within the dwell (renewed), low after
//! the dwell measured from `lastSwitchedAt` (switch), revocation on opt-out, a renewal re-bound to
//! a new catalog revision, and a clear while automation is suspended.

use aq_app::model::{LearnCache, Model};
use aq_app::routing::{Routed, route};
use aq_app::runtime::now_epoch;
use aq_app::testkit::*;
use aq_core::model::Settings;
use aq_core::routing::{Row, ShimTarget};
use aq_store::Store;
use std::collections::HashMap;

const A: &str = "codex-acc1";
const B: &str = "codex-acc2";

fn ident(n: u32) -> String {
    Cx::new(n, (0.0, 1), (0.0, 1)).identity()
}

/// Publishes a read `at` (a fake-clock time) for `unit` with 5h and weekly remaining percent.
fn read_at(store: &Store, unit: &str, n: u32, five: f64, week: f64, at: i64) {
    publish_codex(store, unit, &ident(n), five, week, now_epoch() - at);
}

fn step(lab: &Lab, store: &Store, at: i64) -> Routed {
    let model = Model::load(store, at, &mut LearnCache::default(), &HashMap::new()).unwrap();
    route(store, &model, &lab.cfg, &Settings::default(), at).unwrap()
}

fn row(r: &Routed) -> Option<Row> {
    r.decision.as_ref().map(|d| d.row)
}

fn target(store: &Store) -> Option<ShimTarget> {
    store.shim_target().unwrap()
}

#[test]
fn t33_writer_sets_renews_switches_after_dwell_and_revokes() {
    let lab = Lab::new();
    let (_w, store) = lab.writer();
    for (id, n) in [(A, 1), (B, 2)] {
        let c = Cx::new(n, (20.0, 3), (40.0, 90));
        lab.managed_codex(&store, id, &c.label, &c.identity(), &c.scenario());
        store.set_auto_switch(id, true, now_epoch()).unwrap();
    }
    let t0 = now_epoch();

    // No read yet: no eligible unit, no target.
    let r = step(&lab, &store, t0);
    assert_eq!((row(&r), r.target.clone()), (Some(Row::Idle), None));

    // Set: the best unit (more 5h left) becomes the target.
    read_at(&store, A, 1, 80.0, 80.0, t0);
    read_at(&store, B, 2, 60.0, 60.0, t0);
    let r = step(&lab, &store, t0);
    assert_eq!(row(&r), Some(Row::Set));
    assert_eq!(r.decision.as_ref().unwrap().log, Some("switch.set"));
    let t = target(&store).unwrap();
    assert_eq!(t.account_ref, A);
    assert_eq!(t.stable_identity, ident(1));
    assert_eq!(t.generation, 1);
    assert_eq!(
        (t.last_switched_at, t.renewed_at, t.valid_until),
        (t0, t0, t0 + 1800)
    );

    // Minute 5: healthy renewal; lastSwitchedAt kept.
    read_at(&store, A, 1, 70.0, 80.0, t0 + 300);
    read_at(&store, B, 2, 60.0, 60.0, t0 + 300);
    let r = step(&lab, &store, t0 + 300);
    assert_eq!(row(&r), Some(Row::Healthy));
    assert_eq!(r.decision.as_ref().unwrap().log, None);
    let t = target(&store).unwrap();
    assert_eq!(t.account_ref, A);
    assert_eq!(
        (t.last_switched_at, t.renewed_at, t.valid_until),
        (t0, t0 + 300, t0 + 2100)
    );

    // Minute 10: 5h low (≤ 10 %) but the dwell (15 min from lastSwitchedAt) has not elapsed.
    read_at(&store, A, 1, 5.0, 80.0, t0 + 600);
    read_at(&store, B, 2, 60.0, 60.0, t0 + 600);
    let r = step(&lab, &store, t0 + 600);
    assert_eq!(row(&r), Some(Row::LowWithinDwell));
    let t = target(&store).unwrap();
    assert_eq!(
        (t.account_ref.as_str(), t.last_switched_at, t.renewed_at),
        (A, t0, t0 + 600)
    );

    // Minute 16: still low, dwell elapsed since lastSwitchedAt (not renewedAt) → switch.
    read_at(&store, A, 1, 5.0, 80.0, t0 + 960);
    read_at(&store, B, 2, 60.0, 60.0, t0 + 960);
    let r = step(&lab, &store, t0 + 960);
    assert_eq!(row(&r), Some(Row::LowDwellElapsed));
    assert_eq!(r.decision.as_ref().unwrap().log, Some("switch.low"));
    let t = target(&store).unwrap();
    assert_eq!((t.account_ref.as_str(), t.last_switched_at), (B, t0 + 960));
    assert_eq!(t.stable_identity, ident(2));

    // A catalog change: the next renewal binds the row to the new revision.
    let before = store.gates().unwrap().catalog_revision;
    let c3 = Cx::new(3, (20.0, 3), (40.0, 90));
    lab.managed_codex(
        &store,
        "codex-acc3",
        &c3.label,
        &c3.identity(),
        &c3.scenario(),
    );
    let after = store.gates().unwrap().catalog_revision;
    assert!(after > before);
    read_at(&store, A, 1, 5.0, 80.0, t0 + 1200);
    read_at(&store, B, 2, 60.0, 60.0, t0 + 1200);
    let r = step(&lab, &store, t0 + 1200);
    assert_eq!(row(&r), Some(Row::Healthy));
    let t = target(&store).unwrap();
    assert_eq!((t.account_ref.as_str(), t.catalog_revision), (B, after));
    assert_eq!(t.last_switched_at, t0 + 960);

    // Opt-out of the target: row 1 revokes it; the other opted-in unit is low, so it is only
    // chosen if eligible; either way B is no longer the target.
    store.set_auto_switch(B, false, now_epoch()).unwrap();
    read_at(&store, A, 1, 50.0, 80.0, t0 + 1300);
    read_at(&store, B, 2, 60.0, 60.0, t0 + 1300);
    let r = step(&lab, &store, t0 + 1300);
    assert_eq!(row(&r), Some(Row::Revoked));
    assert_eq!(r.decision.as_ref().unwrap().log, Some("switch.revoked"));
    let t = target(&store).unwrap();
    assert_eq!((t.account_ref.as_str(), t.last_switched_at), (A, t0 + 1300));
}

#[test]
fn t33_writer_clears_the_target_while_automation_is_suspended() {
    let lab = Lab::new();
    let (_w, store) = lab.writer();
    let c = Cx::new(1, (20.0, 3), (40.0, 90));
    lab.managed_codex(&store, A, &c.label, &c.identity(), &c.scenario());
    store.set_auto_switch(A, true, now_epoch()).unwrap();
    let t0 = now_epoch();
    read_at(&store, A, 1, 80.0, 80.0, t0);
    step(&lab, &store, t0);
    assert!(target(&store).is_some());

    // What recovery's suspension writes (store::suspend_automation is crate-private), except
    // that the target is left in place so that the writer must clear it.
    let db = rusqlite::Connection::open(lab.cfg.root.path().join("state.db")).unwrap();
    db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    db.execute(
        "UPDATE catalog SET automation_suspended = 1 WHERE id = 1",
        [],
    )
    .unwrap();
    drop(db);
    let r = step(&lab, &store, t0 + 60);
    assert_eq!((r.decision, r.target), (None, None));
    assert_eq!(target(&store), None);

    // Opting in again lifts the suspension (§6.7 step 8, Q-raised) and the next decision sets.
    store.set_auto_switch(A, true, now_epoch()).unwrap();
    read_at(&store, A, 1, 80.0, 80.0, t0 + 120);
    let r = step(&lab, &store, t0 + 120);
    assert_eq!(row(&r), Some(Row::Set));
}

#[test]
fn t33_a_stale_target_is_replaced_and_an_expired_view_never_kept() {
    let lab = Lab::new();
    let (_w, store) = lab.writer();
    for (id, n) in [(A, 1), (B, 2)] {
        let c = Cx::new(n, (20.0, 3), (40.0, 90));
        lab.managed_codex(&store, id, &c.label, &c.identity(), &c.scenario());
        store.set_auto_switch(id, true, now_epoch()).unwrap();
    }
    let t0 = now_epoch();
    read_at(&store, A, 1, 80.0, 80.0, t0);
    read_at(&store, B, 2, 60.0, 60.0, t0);
    step(&lab, &store, t0);
    assert_eq!(target(&store).unwrap().account_ref, A);
    // A's read ages past its TTL (615 s); B is read again.
    read_at(&store, B, 2, 60.0, 60.0, t0 + 700);
    let r = step(&lab, &store, t0 + 700);
    assert_eq!(row(&r), Some(Row::Stale));
    assert_eq!(target(&store).unwrap().account_ref, B);
}
