//! T61 (store part) — the wake guard belongs to provider, identity and group (SPEC 5.12 §5.10):
//! it survives a deletion and a new Add, and a deleted id is unknown to every change by id.

mod common;

use aq_store::actions::{Claim, WakeOutcome};
use aq_store::admission::{self, Dispatch};
use aq_store::guard::{self, Gate};
use aq_store::store::{AccountRow, NewAccount};
use aq_store::{Error, Store};
use common::*;

const GROUPS: [&str; 2] = ["gemini", "claude"];

fn new(id: &str, provider: &str, identity: &str, path: Option<&str>) -> NewAccount {
    NewAccount {
        id: id.into(),
        provider: provider.into(),
        stable_identity: identity.into(),
        label: id.into(),
        external_path: path.map(str::to_string),
        groups: if provider == "codex" {
            vec!["".into()]
        } else {
            GROUPS.map(str::to_string).to_vec()
        },
    }
}

fn delete(s: &Store, id: &str) {
    let a = s.account(id).unwrap();
    s.mark_deleted(&a, None, NOW).unwrap();
}

/// The gates of the store without unit; at most one per key.
fn gates(s: &Store) -> Vec<Gate> {
    let v = Gate::all(s.conn(), "wake_gate").unwrap();
    let who = guard::holders(s.conn(), "account").unwrap();
    let mut keys: Vec<_> = v
        .iter()
        .map(|g| (who[&g.unit].clone(), g.grp.clone()))
        .collect();
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), n, "one gate per key");
    v
}

fn without_unit(mut v: Vec<Gate>) -> Vec<Gate> {
    v.iter_mut().for_each(|g| g.unit.clear());
    v.sort_by(|a, b| a.grp.cmp(&b.grp));
    v
}

fn claim(id: &str, unit: &str, grp: &str, identity: &str) -> Claim {
    Claim {
        id: id.into(),
        unit: unit.into(),
        grp: grp.into(),
        identity: identity.into(),
        generation: 1,
        binary_id: None,
        cli_version: None,
        observed: None,
        correlation_id: None,
    }
}

fn wake(s: &Store, action: &str, unit: &str, grp: &str, identity: &str, end: WakeOutcome) {
    s.claim_wake(&claim(action, unit, grp, identity), NOW)
        .unwrap();
    assert!(matches!(
        admission::dispatch_wake(s, action, "boot-1", 7, NOW, || ()).unwrap(),
        Dispatch::Sent(())
    ));
    s.finish_wake(action, end, NOW).unwrap();
}

/// Delete and add again with each gate state, for Codex and both Antigravity groups, managed and
/// registered: the new gate equals the old one in every field.
#[test]
fn t61_a_new_add_gets_the_gate_that_the_deletion_left() {
    for (provider, grps) in [("codex", vec![""]), ("antigravity", GROUPS.to_vec())] {
        for state in ["open", "done", "contradicted", "unknown", "ineffective"] {
            let r = root();
            let (_w, s) = writer(&r.root);
            let folder = r._dir.path().join("ext");
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.to_string_lossy().into_owned();
            s.add_account(&new("a0", provider, "me", None), NOW)
                .unwrap();
            for g in &grps {
                let id = format!("w{g}");
                match state {
                    "open" => {}
                    "unknown" => wake(&s, &id, "a0", g, "me", WakeOutcome::Unknown),
                    "ineffective" => wake(&s, &id, "a0", g, "me", WakeOutcome::Ineffective),
                    _ => {
                        wake(
                            &s,
                            &id,
                            "a0",
                            g,
                            "me",
                            WakeOutcome::Done {
                                window_end: NOW + 99,
                            },
                        );
                        if state == "contradicted" {
                            s.contradict_wake("a0", g, NOW).unwrap();
                        }
                    }
                }
            }
            let before = without_unit(gates(&s));
            assert_eq!(before.len(), grps.len());
            // Three times, from managed to registered and back.
            for n in 0..3 {
                delete(&s, &format!("a{n}"));
                assert_eq!(without_unit(gates(&s)), before, "{provider} {state}");
                let p = (n % 2 == 0).then_some(path.as_str());
                s.add_account(&new(&format!("a{}", n + 1), provider, "me", p), NOW + 5)
                    .unwrap();
                assert_eq!(without_unit(gates(&s)), before, "{provider} {state} {n}");
                assert!(gates(&s).iter().all(|g| g.unit == format!("a{}", n + 1)));
            }
            // W8 is needed once, not once per deletion.
            if before[0].state == "suspended" {
                for g in &grps {
                    s.reenable_wake("a3", g, NOW).unwrap();
                }
                delete(&s, "a3");
                s.add_account(&new("a4", provider, "me", None), NOW)
                    .unwrap();
                assert!(gates(&s).iter().all(|g| g.state == "open"));
            }
            // Another identity, and the same identity at the other provider, are not touched.
            let other = if provider == "codex" {
                "antigravity"
            } else {
                "codex"
            };
            s.add_account(&new("o1", provider, "you", None), NOW)
                .unwrap();
            s.add_account(&new("o2", other, "me", None), NOW).unwrap();
            assert!(
                gates(&s)
                    .iter()
                    .filter(|g| g.unit.starts_with('o'))
                    .all(|g| g.state == "open")
            );
        }
    }
}

#[test]
fn t61_a_group_first_seen_after_the_add_again_and_an_old_unknown_wake() {
    let r = root();
    let (_w, s) = writer(&r.root);
    let mut a = new("a0", "antigravity", "me", None);
    a.groups = vec!["gemini".into()];
    s.add_account(&a, NOW).unwrap();
    s.set_wake("a0", "claude", true, NOW).unwrap();
    wake(&s, "w1", "a0", "claude", "me", WakeOutcome::Unknown);
    delete(&s, "a0");
    a.id = "a1".into();
    s.add_account(&a, NOW).unwrap();
    // The gate of `claude` is still under the deleted id until wake is turned on for it.
    assert_eq!(gates(&s).len(), 2);
    s.set_wake("a1", "claude", true, NOW).unwrap();
    let g = s.wake_gate("a1", "claude").unwrap();
    assert_eq!(g.suspend_reason.as_deref(), Some("unresolved_outcome"));
    assert_eq!(gates(&s).len(), 2);
    // Without a row, the unknown wake of the key still pauses it.
    s.conn()
        .execute("DELETE FROM wake_gate WHERE grp = 'claude'", [])
        .unwrap();
    s.set_wake("a1", "claude", true, NOW).unwrap();
    let g = s.wake_gate("a1", "claude").unwrap();
    assert_eq!(g.suspend_reason.as_deref(), Some("recovery_reconfirm"));
    // Turning wake on never changes a gate that is there.
    s.reenable_wake("a1", "claude", NOW).unwrap();
    s.set_wake("a1", "claude", true, NOW).unwrap();
    assert_eq!(s.wake_gate("a1", "claude").unwrap().state, "open");
    // Two identities, only one with the unknown wake.
    a.id = "b1".into();
    a.stable_identity = "you".into();
    a.groups = vec!["claude".into()];
    s.add_account(&a, NOW).unwrap();
    assert_eq!(s.wake_gate("b1", "claude").unwrap().state, "open");
}

#[test]
fn t61_while_reset_is_withheld_a_new_gate_is_paused() {
    let r = root();
    let (_w, s) = writer(&r.root);
    s.add_account(&new("a0", "codex", "me", None), NOW).unwrap();
    wake(
        &s,
        "w1",
        "a0",
        "",
        "me",
        WakeOutcome::Done {
            window_end: NOW + 9,
        },
    );
    delete(&s, "a0");
    s.conn()
        .execute("UPDATE meta SET reset_withheld = 1", [])
        .unwrap();
    // The key's own blocked row keeps its columns; a first gate is paused as well.
    s.add_account(&new("a1", "codex", "me", None), NOW).unwrap();
    let g = s.wake_gate("a1", "").unwrap();
    assert_eq!(g.suspend_reason.as_deref(), Some("recovery_incomplete"));
    assert_eq!((g.window_end, g.dispatch_tick), (Some(NOW + 9), Some(7)));
    s.add_account(&new("b1", "codex", "you", None), NOW)
        .unwrap();
    assert_eq!(
        s.wake_gate("b1", "").unwrap().suspend_reason.as_deref(),
        Some("recovery_incomplete")
    );
}

/// `blocked`, G7, W8, delete and add; `blocked`, delete, add, G7, W8, delete, add: open.
#[test]
fn t61_what_ends_a_guard() {
    for first in [true, false] {
        let r = root();
        let (_w, s) = writer(&r.root);
        s.add_account(&new("a0", "codex", "me", None), NOW).unwrap();
        wake(
            &s,
            "w1",
            "a0",
            "",
            "me",
            WakeOutcome::Done {
                window_end: NOW + 9,
            },
        );
        let mut id = "a0";
        if !first {
            delete(&s, "a0");
            s.add_account(&new("a1", "codex", "me", None), NOW).unwrap();
            id = "a1";
        }
        s.contradict_wake(id, "", NOW).unwrap();
        s.reenable_wake(id, "", NOW).unwrap();
        delete(&s, id);
        s.add_account(&new("a2", "codex", "me", None), NOW).unwrap();
        assert_eq!(gates(&s).len(), 1);
        assert_eq!(s.wake_gate("a2", "").unwrap().state, "open");
        // The claim works on the moved row, with its own pairing.
        wake(&s, "w2", "a2", "", "me", WakeOutcome::Unknown);
    }
}

#[test]
fn t61_a_second_gate_of_the_key_refuses_a_claim() {
    let r = root();
    let (_w, s) = writer(&r.root);
    s.add_account(&new("a0", "codex", "me", None), NOW).unwrap();
    delete(&s, "a0");
    s.add_account(&new("a1", "codex", "me", None), NOW).unwrap();
    s.conn()
        .execute(
            "INSERT INTO wake_gate (unit, grp, state, updated_at) VALUES ('a0', '', 'open', 0)",
            [],
        )
        .unwrap();
    let e = s.claim_wake(&claim("w", "a1", "", "me"), NOW).unwrap_err();
    assert!(matches!(e, Error::NoRowChanged(_)), "{e}");
    s.conn()
        .execute("DELETE FROM wake_gate WHERE unit = 'a0'", [])
        .unwrap();
    s.claim_wake(&claim("w", "a1", "", "me"), NOW).unwrap();
}

/// A quarantined reset counts for the identity whatever its account id, and an account with an
/// open action is not deleted.
#[test]
fn t61_a_quarantined_identity_stays_unclaimable() {
    let r = root();
    let (_w, s) = writer(&r.root);
    s.add_account(&new("a0", "codex", "me", None), NOW).unwrap();
    let reset =
        |id: &str, unit: &str| s.claim_reset(&claim(id, unit, "", "me"), id, None, EPOCH, "t", NOW);
    let row = s.account("a0").unwrap();
    reset("r1", "a0").unwrap();
    assert!(s.mark_deleted(&row, None, NOW).is_err(), "claimed");
    admission::dispatch_reset(&s, "r1", EPOCH, "t", NOW, || ()).unwrap();
    assert!(s.mark_deleted(&row, None, NOW).is_err(), "dispatched");
    s.quarantine_reset("r1", "e", NOW).unwrap();
    assert!(s.mark_deleted(&row, None, NOW).is_err(), "quarantined");
    assert_eq!(s.account("a0").unwrap(), row, "nothing changed");
    s.acknowledge_reset("r1", "don't know", NOW).unwrap();
    s.mark_deleted(&row, None, NOW).unwrap();
    // As a recovery can leave it: quarantined under a deleted id.
    s.conn()
        .execute_batch(
            "UPDATE meta SET recovery_state = 'recovering';
             INSERT INTO action (id, kind, unit, grp, identity, generation, idempotency_key,
               creator_epoch, confirmation_token, state, provider_outcome, created_at, updated_at)
             VALUES ('r2', 'reset', 'a0', '', 'me', 1, 'k', 1, 't', 'quarantined', 'unknown', 1, 1);
             UPDATE meta SET recovery_state = 'ok';",
        )
        .unwrap();
    s.add_account(&new("a1", "codex", "me", None), NOW).unwrap();
    assert!(reset("r3", "a1").is_err());
}

/// Every store call by id treats a deleted id as unknown, also when its `hidden` was cleared.
#[test]
fn t61_a_deleted_id_is_unknown_everywhere() {
    let r = root();
    let (_w, s) = writer(&r.root);
    let ext = r._dir.path().join("ext");
    std::fs::create_dir_all(&ext).unwrap();
    let ext = ext.to_string_lossy().into_owned();
    s.add_account(&new("m", "codex", "me", None), NOW).unwrap();
    s.add_account(&new("e", "antigravity", "me", Some(&ext)), NOW)
        .unwrap();
    s.set_nickname("m", Some("name"), NOW).unwrap();
    s.set_wake("m", "", true, NOW).unwrap();
    let shown: Vec<AccountRow> = s.accounts().unwrap();
    for a in &shown {
        s.mark_deleted(a, None, NOW + 1).unwrap();
        assert!(s.mark_deleted(a, None, NOW + 1).is_err(), "twice");
    }
    s.conn()
        .execute("UPDATE account SET hidden = 0", [])
        .unwrap();
    assert!(s.accounts().unwrap().is_empty());
    let gone = s.deleted_accounts().unwrap();
    assert_eq!(gone.len(), 2);
    for (a, was) in gone.iter().zip(&shown) {
        let d = guard::Deleted::parse(&a.stable_identity).unwrap();
        assert_eq!((&d.id, d.n), (&a.id, None));
        assert_eq!(d.h, aq_store::marks::identity_hash(&was.provider, "me"));
        assert_eq!((&a.label, &a.kind), (&was.label, &was.kind));
        assert_eq!(a.active_generation, was.active_generation);
        assert_eq!(a.nickname, None);
        assert_eq!(a.updated_at, NOW + 1);
        assert_eq!(
            a.external_path.as_deref(),
            was.external_path.as_ref().map(|_| "")
        );
    }
    for t in ["generation", "optin", "unit_state", "sample"] {
        assert_eq!(
            q1::<i64>(s.conn(), &format!("SELECT count(*) FROM {t}")),
            0,
            "{t}"
        );
    }
    let dump = || aq_store::digest::logical_digest(s.conn(), "main").unwrap();
    let before = dump();
    let read = aq_core::learning::LearnRead {
        at: 1,
        generation: 1,
        fresh: true,
        idle: false,
        five_hour_remaining: 1.0,
        five_hour_resets_at: None,
        weekly_remaining: None,
    };
    let attempt = aq_store::unit_state::Attempt {
        unit: "m".into(),
        grp: "".into(),
        provider: "codex".into(),
        attempt_at: 1,
        status: "timeout".into(),
        ttl_seconds: 1,
        generation: None,
        catalog_revision: 1,
        cli_version: None,
        binary: None,
        values: None,
    };
    let calls: Vec<(&str, aq_store::Result<()>)> = vec![
        ("account", s.account("m").map(drop)),
        ("nickname", s.set_nickname("m", Some("x"), NOW)),
        ("hidden", s.set_hidden("m", false, NOW)),
        ("optin", s.set_optin("m", "", "wake", true, NOW)),
        ("auto", s.set_auto_switch("m", true, NOW)),
        ("wake", s.set_wake("m", "", true, NOW)),
        ("path", s.set_external_path("e", &ext, NOW)),
        ("dir", s.generation_dir("m", 1).map(drop)),
        ("begin", s.begin_generation("m", NOW).map(drop)),
        ("promote", s.promote_generation("m", 1, NOW)),
        ("discard", s.discard_generation("m", 1)),
        ("mark", s.mark_after_read("m", 1).map(drop)),
        ("claim", s.claim_wake(&claim("w", "m", "", "me"), NOW)),
        ("reopen", s.reopen_wake("m", "", NOW)),
        ("contradict", s.contradict_wake("m", "", NOW)),
        ("reenable", s.reenable_wake("m", "", NOW)),
        (
            "reset",
            s.claim_reset(&claim("r", "m", "", "me"), "k", None, 1, "t", NOW),
        ),
        ("publish", s.publish(&attempt)),
        ("sample", s.add_sample("m", "", &read, None)),
    ];
    for (name, r) in calls {
        assert!(r.is_err(), "{name} knows a deleted id");
    }
    assert_eq!(dump(), before, "nothing was written");
    assert_eq!(s.freshness_context("m").unwrap().active_generation, 0);
    // The id is never given again, and an identity cannot pretend to be deleted.
    assert!(s.add_account(&new("m", "codex", "new", None), NOW).is_err());
    assert!(
        s.add_account(&new("x", "codex", "deleted:x", None), NOW)
            .is_err()
    );
}

/// An inner id of a deleted row counts as taken (a recovery can have moved the row).
#[test]
fn t59_new_ids_never_repeat_the_id_inside_a_deleted_row() {
    let r = root();
    let (_w, s) = writer(&r.root);
    s.add_account(&new("codex-acc7", "codex", "me", None), NOW)
        .unwrap();
    delete(&s, "codex-acc7");
    let first = "codex-acc1-0000000000000001";
    s.conn()
        .execute(
            "UPDATE account SET stable_identity = replace(stable_identity, 'codex-acc7', ?1)",
            [first],
        )
        .unwrap();
    let n = std::cell::Cell::new(0);
    let (id, _) = s
        .new_id("codex", "codex-acc", "acc", &|| {
            n.set(n.get() + 1);
            n.get()
        })
        .unwrap();
    assert_eq!(id, "codex-acc1-0000000000000002");
}
