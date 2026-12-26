//! T59 and T61, the parts inside a recovery (SPEC 5.12 §6.7 *Merge rules*): ids and login
//! folders, deleted rows, and one wake gate per key.

mod common;

use aq_store::guard::{self, Deleted, Gate};
use aq_store::journal::{Branch, Journal};
use aq_store::marks::{self, Owner};
use aq_store::recovery::{self, Env, Leave, Outcome, blocked, derived_id, preload_checks};
use aq_store::{DataRoot, Error};
use common::*;
use rusqlite::params;
use std::time::Duration;

const RID: &str = "11111111-2222-3333-4444-555555555555";
const X: &str = "codex-acc2";
const BRANCHES: [Branch; 3] = [Branch::MergeForward, Branch::BackupOnly, Branch::Empty];

fn h(identity: &str) -> String {
    marks::identity_hash("codex", identity)
}

/// What a row of the id `X` is in one source.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Is {
    Live,
    Deleted,
    Registered,
}

fn put(f: &Fx, id: &str, identity: &str, is: Is, at: i64) {
    f.account(id, identity, at);
    match is {
        Is::Live => {}
        Is::Registered => {
            f.c.execute("DELETE FROM generation WHERE account_id = ?1", [id])
                .unwrap();
            f.c.execute(
                "UPDATE account SET kind = 'external', external_path = 'C:\\x\\' || ?2,
                   active_generation = NULL WHERE id = ?1",
                params![id, identity],
            )
            .unwrap();
        }
        Is::Deleted => {
            f.c.execute("DELETE FROM generation WHERE account_id = ?1", [id])
                .unwrap();
            let d = Deleted {
                id: id.into(),
                h: h(identity),
                n: None,
            };
            f.c.execute(
                "UPDATE account SET stable_identity = ?2, hidden = 1 WHERE id = ?1",
                params![id, d.text()],
            )
            .unwrap();
        }
    }
}

fn own(root: &DataRoot, id: &str, identity: &str) {
    let dir = root.managed_account_dir("codex", id).unwrap();
    std::fs::create_dir_all(dir.join("g1")).unwrap();
    std::fs::write(dir.join("g1").join("login.txt"), identity).unwrap();
    let o = Owner {
        provider: "codex".into(),
        id: id.into(),
        h: h(identity),
    };
    marks::write_owner(&dir, &o).unwrap();
}

fn start(root: &DataRoot) {
    Journal::new_recovery(EPOCH, RID, NOW)
        .publish(root, Duration::from_secs(1))
        .unwrap();
}

fn go(
    root: &DataRoot,
    branch: Branch,
    hooks: &dyn aq_store::hooks::Hooks,
) -> aq_store::Result<Outcome> {
    let ch = Choose(branch);
    e2e::recovery_run(root, EPOCH + 1, NOW, &Env::new(hooks, &ch))
}

fn recover(root: &DataRoot, branch: Branch) -> rusqlite::Connection {
    if Journal::read(root).unwrap().is_none() {
        start(root);
    }
    let out = go(root, branch, &FailAt::none()).unwrap();
    assert!(matches!(out, Outcome::Done { .. }), "{out:?}");
    let c = live(root);
    let j = Journal::read(root).unwrap().unwrap();
    let folders = recovery::Folders {
        list: j.profiles.unwrap(),
        given: j.transformed.unwrap().given_ids,
    };
    for (n, rows) in preload_checks(&c, "main", &folders).unwrap() {
        assert_eq!(rows, 0, "check {n}");
    }
    c
}

/// (id, `<h>`, live) of every row, by `<h>`.
fn rows(c: &rusqlite::Connection) -> Vec<(String, String, bool)> {
    let mut s = c
        .prepare("SELECT id, provider, stable_identity FROM account")
        .unwrap();
    let mut v: Vec<(String, String, bool)> = s
        .query_map([], |r| {
            let (p, i): (String, String) = (r.get(1)?, r.get(2)?);
            Ok((r.get(0)?, guard::row_hash(&p, &i), !guard::is_deleted(&i)))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

fn gates(c: &rusqlite::Connection) -> Vec<Gate> {
    let v = Gate::all(c, "wake_gate").unwrap();
    let who = guard::holders(c, "account").unwrap();
    let mut keys: Vec<_> = v
        .iter()
        .map(|g| (who[&g.unit].clone(), g.grp.clone()))
        .collect();
    keys.sort();
    let n = keys.len();
    keys.dedup();
    assert_eq!(keys.len(), n, "one gate per key");
    v
}

/// One legacy id with two identities, in every mix of kinds, with the folder proven for the one,
/// for the other and for neither: both stay, under different ids, and only the proven one keeps
/// the id with the folder.
#[test]
fn t59_one_id_with_two_identities() {
    use Is::*;
    for (k, l) in [
        (Live, Live),
        (Live, Deleted),
        (Deleted, Live),
        (Deleted, Deleted),
        (Registered, Live),
        (Live, Registered),
        (Registered, Registered),
    ] {
        for proven in [None, Some("A"), Some("B")] {
            let what = format!("{k:?} {l:?} {proven:?}");
            let r = root();
            make_backup(&r.root, |f| {
                put(f, X, "A", k, 100);
                f.gate(X, "open", None, None, None);
                f.action("wa", "wake", X, "A", "unknown", None, 90);
            });
            make_live(&r.root, |f| {
                put(f, X, "B", l, 200);
                f.gate(X, "open", None, None, None);
                f.action("wb", "wake", X, "B", "done", None, 190);
            });
            if let Some(p) = proven {
                own(&r.root, X, p);
            }
            let disk = tree_hashes(&r.root.profiles_dir());
            let c = recover(&r.root, Branch::MergeForward);
            let got = rows(&c);
            assert_eq!(got.len(), 2, "{what}");
            assert_ne!(got[0].0, got[1].0, "{what}");
            for (identity, is) in [("A", k), ("B", l)] {
                let row = got.iter().find(|g| g.1 == h(identity)).unwrap();
                assert_eq!(row.2, is != Deleted, "{what}");
                let keeps = proven == Some(identity) && is != Registered;
                assert_eq!(row.0 == X, keeps, "{what} {identity}: {}", row.0);
                if !keeps {
                    assert_eq!(row.0, derived_id(RID, X, &h(identity), 0), "{what}");
                }
                // Its own action and gate went along: only A had an unknown wake.
                let unit: String = c
                    .query_row(
                        "SELECT unit FROM action WHERE identity = ?1",
                        [identity],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(unit, row.0, "{what}");
                let g = gates(&c).into_iter().find(|g| g.unit == row.0).unwrap();
                assert_eq!(g.state == "open", identity == "B", "{what} {identity}");
            }
            assert_eq!(tree_hashes(&r.root.profiles_dir()), disk, "{what}");
        }
    }
}

/// K alone: a folder that belongs to another account is not bound to the card.
#[test]
fn t59_backup_alone_with_a_folder_of_another_owner() {
    for (owner, moved) in [("A", false), ("B", true)] {
        let r = root();
        make_backup(&r.root, |f| f.account(X, "A", 100));
        make_live(&r.root, |f| f.account(X, "B", 200));
        own(&r.root, X, owner);
        let c = recover(&r.root, Branch::BackupOnly);
        let got = rows(&c);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1, h("A"));
        assert_eq!(got[0].0 != X, moved, "{owner}");
    }
}

/// A candidate that anything has used is passed over, and a repeated R7a gives the same ids and
/// digest, whatever the order of the rows in the sources.
#[test]
fn t59_derived_ids_are_free_and_repeatable() {
    let (a, b) = (h("A"), h("B"));
    let a0 = derived_id(RID, X, &a, 0);
    let b0 = derived_id(RID, X, &b, 0);
    let b1 = derived_id(RID, X, &b, 1);
    let run = |reverse: bool, crash: Option<&str>| {
        let r = root();
        make_backup(&r.root, |f| {
            let mut fill: Vec<Box<dyn Fn()>> = vec![
                Box::new(|| f.account(X, "A", 100)),
                Box::new(|| f.account(&a0, "in K only", 100)),
            ];
            if reverse {
                fill.reverse();
            }
            fill.iter().for_each(|x| x());
        });
        make_live(&r.root, |f| {
            let mut fill: Vec<Box<dyn Fn()>> = vec![
                Box::new(|| f.account(X, "B", 200)),
                Box::new(|| put(f, &b0, "in L only", Is::Deleted, 200)),
                Box::new(|| f.log("other", 1)),
            ];
            if reverse {
                fill.reverse();
            }
            fill.iter().for_each(|x| x());
        });
        // The next candidate of B is a name on disk, in another case.
        std::fs::create_dir_all(r.root.profiles_dir().join("codex").join(b1.to_uppercase()))
            .unwrap();
        start(&r.root);
        if let Some(p) = crash {
            let e = go(&r.root, Branch::MergeForward, &FailAt::new(p, Fault::Crash));
            assert!(matches!(e, Err(Error::Injected(_))), "{p}");
        }
        let c = recover(&r.root, Branch::MergeForward);
        let digest = Journal::read(&r.root)
            .unwrap()
            .unwrap()
            .built
            .unwrap()
            .logical_digest;
        (rows(&c), digest)
    };
    let (want, digest) = run(false, None);
    let id_of = |h: &str| &want.iter().find(|r| r.1 == h).unwrap().0;
    assert_eq!(id_of(&a), &derived_id(RID, X, &a, 1));
    assert_eq!(id_of(&b), &derived_id(RID, X, &b, 2));
    for (reverse, crash) in [
        (true, None),
        (false, Some("R6")),
        (false, Some("R7a:inside")),
        (true, Some("R7a")),
        (false, Some("R7b")),
        (false, Some("R8:before")),
    ] {
        assert_eq!(
            run(reverse, crash),
            (want.clone(), digest.clone()),
            "{reverse} {crash:?}"
        );
    }
}

/// Every kind of name on disk, and an id inside a deleted row, takes a candidate.
#[test]
fn t59_names_on_disk_take_a_candidate() {
    let b0 = derived_id(RID, X, &h("B"), 0);
    for case in 0..6 {
        let r = root();
        let codex = r.root.profiles_dir().join("codex");
        let agy = r.root.profiles_dir().join("agy");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::create_dir_all(&agy).unwrap();
        make_backup(&r.root, |f| f.account(X, "A", 100));
        make_live(&r.root, |f| {
            f.account(X, "B", 200);
            if case == 5 {
                put(f, "codex-acc9", "gone", Is::Deleted, 200);
                f.c.execute(
                    "UPDATE account SET stable_identity = ?1 WHERE id = 'codex-acc9'",
                    [format!("deleted:{b0}:{}", h("gone"))],
                )
                .unwrap();
            }
        });
        match case {
            0 => std::fs::create_dir_all(codex.join(&b0)).unwrap(),
            1 => std::fs::create_dir_all(codex.join(format!("{b0}.deleting-0011223344556677")))
                .unwrap(),
            2 => std::fs::create_dir_all(codex.join(format!("{b0}.purging-0011223344556677")))
                .unwrap(),
            3 => std::fs::write(codex.join(&b0), b"a file").unwrap(),
            4 => std::fs::create_dir_all(agy.join(&b0)).unwrap(),
            _ => {}
        }
        let c = recover(&r.root, Branch::MergeForward);
        let got = rows(&c);
        let b = got.iter().find(|g| g.1 == h("B")).unwrap();
        assert_eq!(b.0, derived_id(RID, X, &h("B"), 1), "case {case}");
    }
}

/// After 100 taken candidates the recovery stops, and Try again works once a name is free.
#[test]
fn t59_every_candidate_taken() {
    let r = root();
    make_backup(&r.root, |f| f.account(X, "A", 100));
    make_live(&r.root, |f| f.account(X, "B", 200));
    let codex = r.root.profiles_dir().join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    for n in 0..100 {
        std::fs::write(codex.join(derived_id(RID, X, &h("B"), n)), b"").unwrap();
    }
    start(&r.root);
    let out = go(&r.root, Branch::MergeForward, &FailAt::none()).unwrap();
    assert!(
        matches!(&out, Outcome::Blocked(w) if w.contains("no free id")),
        "{out:?}"
    );
    assert!(!r.root.state_db().exists());
    let j = Journal::read(&r.root).unwrap().unwrap();
    assert_eq!(
        blocked(&r.root, &j).unwrap().step,
        aq_store::journal::RStep::R7a
    );
    std::fs::remove_file(codex.join(derived_id(RID, X, &h("B"), 42))).unwrap();
    let ch = Choose(Branch::MergeForward);
    let none = FailAt::none();
    e2e::recovery_leave(&r.root, EPOCH, NOW, &Env::new(&none, &ch), Leave::TryAgain).unwrap();
    let got = rows(&live(&r.root));
    assert!(got.iter().any(|g| g.0 == derived_id(RID, X, &h("B"), 42)));
}

/// A deleted row in L wins over the live one of the backup; the backup alone brings the card
/// back with its opt-ins off. The login folder stays in each branch.
#[test]
fn t59_a_deletion_after_the_backup() {
    for is in [Is::Live, Is::Registered] {
        for branch in BRANCHES {
            let r = root();
            make_backup(&r.root, |f| {
                put(f, X, "A", is, 100);
                f.optin(X, "wake");
                f.gate(X, "blocked", None, None, Some(NOW + 60));
            });
            make_live(&r.root, |f| {
                put(f, X, "A", Is::Deleted, 50);
                f.gate(X, "suspended", Some("provider_contradiction"), None, None);
            });
            own(&r.root, X, "A");
            let disk = tree_hashes(&r.root.profiles_dir());
            let c = recover(&r.root, branch);
            let got = rows(&c);
            match branch {
                Branch::MergeForward => {
                    assert_eq!(got, [(X.to_string(), h("A"), false)], "{is:?}");
                    assert_eq!(gates(&c)[0].state, "suspended");
                    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM optin"), 0);
                }
                Branch::BackupOnly => {
                    assert_eq!(got, [(X.to_string(), h("A"), true)], "{is:?}");
                    assert_eq!(q1::<i64>(&c, "SELECT enabled FROM optin"), 0);
                }
                Branch::Empty => assert!(got.is_empty()),
            }
            assert_eq!(tree_hashes(&r.root.profiles_dir()), disk);
        }
    }
}

/// `g2` was unpromoted, or not there, when the backup was made, and is the promoted login now.
#[test]
fn t59_a_backup_older_than_the_promotion_keeps_the_folder() {
    for in_backup in [true, false] {
        let r = root();
        make_backup(&r.root, |f| {
            f.account(X, "A", 100);
            if in_backup {
                f.generation(X, 2, false, 110);
            }
        });
        std::fs::write(r.root.state_db(), b"lost").unwrap();
        own(&r.root, X, "A");
        let g2 = r.root.managed_generation_dir("codex", X, 2).unwrap();
        std::fs::create_dir_all(&g2).unwrap();
        std::fs::write(g2.join("login.txt"), "A again").unwrap();
        let c = recover(&r.root, Branch::BackupOnly);
        assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM generation"), 1);
        drop(c);
        let (_w, s) = writer(&r.root);
        // The start-up cleanup sees no unpromoted row, and a new Re-login takes a free number.
        let (n, _) = s.begin_generation(X, NOW).map(|n| (n, ())).unwrap();
        assert_eq!(n, 3, "{in_backup}");
        s.discard_generation(X, 3).unwrap();
        assert_eq!(std::fs::read(g2.join("login.txt")).unwrap(), b"A again");
    }
}

/// One key under a deleted and a live id, and under several deleted ids, in every branch: one
/// gate, under the live id, never laxer than any of its sources.
#[test]
fn t61_gates_of_one_key_after_a_recovery() {
    let states: [(&str, Option<&str>, Option<i64>); 3] = [
        ("open", None, None),
        ("blocked", None, Some(NOW + 100)),
        ("suspended", Some("provider_contradiction"), None),
    ];
    for old in states {
        for new in states {
            let r = root();
            let fill = |f: &Fx| {
                put(f, "codex-acc1", "me", Is::Deleted, 100);
                put(f, "codex-acc0", "me", Is::Deleted, 90);
                f.account("codex-acc2", "me", 110);
                f.account("codex-acc3", "you", 110);
                f.gate("codex-acc1", old.0, old.1, None, old.2);
                f.gate("codex-acc2", new.0, new.1, None, new.2);
                f.gate("codex-acc3", "open", None, None, None);
            };
            make_backup(&r.root, fill);
            make_live(&r.root, fill);
            let c = recover(&r.root, Branch::MergeForward);
            let g = gates(&c);
            assert_eq!(g.len(), 2, "{old:?} {new:?}");
            let mine = g.iter().find(|g| g.unit == "codex-acc2").unwrap();
            let rank = |s: &str| {
                ["open", "blocked", "suspended"]
                    .iter()
                    .position(|x| *x == s)
            };
            assert_eq!(
                rank(&mine.state),
                rank(old.0).max(rank(new.0)),
                "{old:?} {new:?}"
            );
            let yours = g.iter().find(|g| g.unit == "codex-acc3").unwrap();
            assert_eq!(yours.state, "open");
        }
    }
}

/// An old `unknown` wake under a deleted id, with the identity live again.
#[test]
fn t61_an_unknown_wake_under_a_deleted_id() {
    for branch in BRANCHES {
        let r = root();
        let fill = |f: &Fx| {
            put(f, "codex-acc1", "me", Is::Deleted, 100);
            f.account("codex-acc2", "me", 110);
            f.gate("codex-acc2", "open", None, None, None);
            f.action("w", "wake", "codex-acc1", "me", "unknown", None, 90);
        };
        make_backup(&r.root, fill);
        make_live(&r.root, fill);
        let c = recover(&r.root, branch);
        if branch == Branch::Empty {
            assert!(gates(&c).is_empty());
            continue;
        }
        let g = &gates(&c)[0];
        assert_eq!(
            (g.unit.as_str(), g.state.as_str()),
            ("codex-acc2", "suspended")
        );
        assert_eq!(
            g.reason.as_deref(),
            Some("recovery_reconfirm"),
            "{branch:?}"
        );
    }
}
