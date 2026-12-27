//! T58 and T61, the background thread (SPEC 5.12 §5.10): a deletion with a read in flight, with
//! the routing target, of registered and hidden accounts; refusals; an outcome that cannot be
//! read; and the start-up reconciliation. On fakes in a temporary data root.

use aq_app::engine::{Cmd, Engine, Flow, FlowKind, Mode, attempt};
use aq_app::inventory::FlowError;
use aq_app::runtime::now_epoch;
use aq_app::testkit::*;
use aq_core::freshness::AttemptStatus;
use aq_core::model::Provider;
use aq_store::delete::{Confirmation, Deletion, LoginFolder, Refusal};
use aq_store::hooks::{Hooks, NoHooks};
use aq_store::lock::WriterLock;
use aq_store::{Error, Store};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

struct At(&'static [&'static str]);

impl Hooks for At {
    fn at(&self, point: &str) -> aq_store::Result<()> {
        if self.0.contains(&point) {
            return Err(Error::Injected(point.into()));
        }
        Ok(())
    }
}

fn start_with(lab: &Lab, hooks: Arc<dyn Hooks + Send + Sync>) -> Engine {
    let w = WriterLock::try_acquire(&lab.cfg.root, now_epoch()).ok();
    Engine::start_with(Arc::new(lab.cfg.clone()), w, Arc::new(|| {}), hooks)
}

fn start(lab: &Lab) -> Engine {
    start_with(lab, Arc::new(NoHooks))
}

fn read_ok(e: &Engine, ids: &[&str]) {
    wait_for("the reads", 60, || {
        let s = e.snapshot();
        s.mode == Mode::Normal
            && s.in_flight.is_empty()
            && ids
                .iter()
                .all(|id| attempt(&s, id) == Some(AttemptStatus::Ok))
    });
}

/// What the dialog would confirm.
fn confirm(e: &Engine, id: &str) -> Confirmation {
    let s = e.snapshot();
    let u = s.model.units.iter().find(|u| u.unit == id).unwrap();
    Confirmation {
        account: u.account.clone().unwrap(),
        delete_folder: u.login_folder.deletable(),
    }
}

fn shown(e: &Engine, id: &str) -> bool {
    e.snapshot().model.units.iter().any(|u| u.unit == id)
}

fn ended(e: &Engine) -> Flow {
    wait_for("the deletion", 60, || {
        matches!(
            e.snapshot().flow,
            Flow::Done {
                kind: FlowKind::Delete,
                ..
            } | Flow::Failed(FlowKind::Delete, _)
        )
    });
    e.snapshot().flow.clone()
}

fn dismiss(e: &Engine) {
    e.send(Cmd::DismissFlow);
    wait_for("no flow", 10, || e.snapshot().flow == Flow::Idle);
}

fn delete(e: &Engine, id: &str) {
    e.send(Cmd::Delete(Box::new(confirm(e, id))));
    let f = ended(e);
    assert!(matches!(f, Flow::Done { .. }), "{f:?}");
}

fn dir(lab: &Lab, id: &str) -> PathBuf {
    lab.cfg.root.managed_account_dir("codex", id).unwrap()
}

fn codex(lab: &Lab, s: &Store, n: u32) -> Cx {
    let c = Cx::new(n, (10.0 * f64::from(n), 3), (40.0, 90));
    lab.managed_codex(s, &c.id, &c.label, &c.identity(), &c.scenario());
    c
}

fn reader(lab: &Lab) -> Store {
    Store::open_reader(&lab.cfg.root, aq_store::BUILD_SCHEMA).unwrap()
}

fn one(s: &Store, sql: &str) -> String {
    s.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Every file of `d`, without what the fakes write there at each run.
fn files(d: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![d.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                stack.push(p);
            } else if !name.ends_with(".log") && !name.contains("count") && !name.ends_with("jsonl")
            {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// The routing target is deleted: the next decision takes another account. A deletion of an
/// account that is not the target leaves the target. The log names the id and nothing else.
#[test]
fn t58_the_target_and_another_account() {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        for n in 1..=3 {
            let c = codex(&lab, &s, n);
            s.set_auto_switch(&c.id, true, now_epoch()).unwrap();
            s.set_wake(&c.id, "", true, now_epoch()).unwrap();
        }
        s.set_nickname("codex-acc1", Some("Studio"), now_epoch())
            .unwrap();
    }
    let e = start(&lab);
    read_ok(&e, &["codex-acc1", "codex-acc2", "codex-acc3"]);
    let target = || reader(&lab).shim_target().unwrap().map(|t| t.account_ref);
    wait_for("a target", 20, || target().is_some());
    let first = target().unwrap();
    let other = if first == "codex-acc3" {
        "codex-acc2"
    } else {
        "codex-acc3"
    };
    let default = files(&lab.cfg.codex_home);
    let user = files(&lab.cfg.user_home);

    delete(&e, other);
    assert!(!shown(&e, other) && !dir(&lab, other).exists());
    assert_eq!(target().as_ref(), Some(&first), "the target stays");
    dismiss(&e);

    delete(&e, &first);
    assert!(!shown(&e, &first) && !dir(&lab, &first).exists());
    let left = ["codex-acc1", "codex-acc2", "codex-acc3"]
        .into_iter()
        .find(|i| *i != first && *i != other)
        .unwrap();
    wait_for("the next target", 20, || target().as_deref() == Some(left));
    read_ok(&e, &[left]);
    assert!(e.snapshot().cleanup_pending.is_empty());
    assert_eq!(files(&lab.cfg.codex_home), default);
    assert_eq!(files(&lab.cfg.user_home), user);
    drop(e);

    let s = reader(&lab);
    let log = one(
        &s,
        "SELECT group_concat(unit || ':' || outcome || coalesce(reason, '') ||
           coalesce(stage, '') || coalesce(attempt, ''), ' ') FROM log WHERE event = 'account.delete'",
    );
    assert_eq!(log, format!("{other}:deleted {first}:deleted"));
    let all = one(
        &s,
        "SELECT group_concat(coalesce(unit, '') || coalesce(reason, '') || coalesce(outcome, '') ||
           coalesce(stage, '') || coalesce(attempt, ''), ' ') FROM log",
    );
    for n in 1..=3 {
        assert!(!all.contains(&Cx::new(n, (0.0, 1), (0.0, 1)).identity()));
    }
    assert!(!all.contains('@') && !all.contains("Studio"));
}

/// A registered folder of each provider, one of them in use, and a hidden managed account: no CLI
/// runs for them after the deletion, and the registered folders keep every byte.
#[test]
fn t58_registered_and_hidden_accounts() {
    let lab = Lab::new();
    let cx = Cx::new(5, (20.0, 3), (40.0, 90));
    let ag = &agy_fixture()[1];
    let (cd, ad);
    {
        let (_w, s) = lab.writer();
        let hidden = codex(&lab, &s, 1);
        codex(&lab, &s, 2);
        cd = lab.codex_folder("mine", &cx.scenario());
        let a = account("codex", "cx", "Ext c", &cx.identity(), Some(&cd), &[""]);
        s.add_account(&a, now_epoch()).unwrap();
        ad = lab.agy_folder("ours", &ag.scenario());
        let a = account(
            "antigravity",
            "ag",
            "Ext a",
            &aq_core::validity::agy_key(&ag.email),
            Some(&ad),
            &["gemini", "claude"],
        );
        s.add_account(&a, now_epoch()).unwrap();
        s.set_hidden(&hidden.id, true, now_epoch()).unwrap();
    }
    let e = start(&lab);
    read_ok(&e, &["codex-acc2", "cx", "ag"]);
    let _in_use = std::fs::File::open(cd.join("auth.json")).unwrap();
    let (c0, a0) = (files(&cd), files(&ad));
    let started = |p: &Path| starts(p, "fake-codex.log") + starts(p, "fake-agy.log");
    let mut before = None;
    for id in ["cx", "ag", "codex-acc1"] {
        let c = confirm(&e, id);
        // An unread hidden folder has no owner mark: it stays, and the user was told so.
        assert!(!c.delete_folder, "{id}");
        delete(&e, id);
        assert!(!shown(&e, id));
        dismiss(&e);
        before = before.or_else(|| Some(started(&cd)));
    }
    let a1 = started(&ad);
    e.send(Cmd::Refresh(None));
    std::thread::sleep(Duration::from_millis(300));
    read_ok(&e, &["codex-acc2"]);
    assert_eq!((started(&cd), started(&ad)), (before.unwrap(), a1));
    assert_eq!((files(&cd), files(&ad)), (c0, a0));
    let kept = dir(&lab, "codex-acc1");
    assert!(kept.join("g1").join("auth.json").is_file());
    assert_eq!(e.snapshot().kept_folders, [kept]);
}

/// The deletion waits for the read in flight of its account and drops the result; a queued read
/// never starts. A second confirmation changes nothing.
#[test]
fn t58_a_read_in_flight_and_a_queued_one() {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        for n in 1..=8 {
            codex(&lab, &s, n);
        }
    }
    // Once, so that the folders are marked.
    let ids: Vec<String> = (1..=8).map(|n| format!("codex-acc{n}")).collect();
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    let e = start(&lab);
    read_ok(&e, &all);
    drop(e);
    for n in 1..=8 {
        let c = Cx::new(n, (20.0, 3), (40.0, 90));
        let mut v = c.scenario();
        v["latency"] = json!(1500);
        v["latencyOn"] = json!("account/rateLimits/read");
        lab.write(&dir(&lab, &c.id).join("g1"), "fake-codex.json", &v);
    }
    let e = start(&lab);
    wait_for("normal", 20, || e.snapshot().mode == Mode::Normal);
    e.send(Cmd::Refresh(None));
    wait_for("a read in flight", 20, || {
        let s = e.snapshot();
        ids.iter().any(|i| s.in_flight.contains(i))
    });
    let s = e.snapshot();
    let flying = ids.iter().find(|i| s.in_flight.contains(*i)).unwrap();
    let flying = flying.clone();
    let last = ids.iter().rev().find(|i| **i != flying).unwrap().clone();
    let c = confirm(&e, &flying);
    e.send(Cmd::Delete(Box::new(c.clone())));
    e.send(Cmd::Delete(Box::new(c.clone())));
    let f = ended(&e);
    match f {
        Flow::Done { .. } => {}
        f => assert_eq!(
            f,
            Flow::Failed(
                FlowKind::Delete,
                FlowError::NotDeleted(Refusal::Changed.text())
            )
        ),
    }
    assert!(!shown(&e, &flying) && !dir(&lab, &flying).exists());
    dismiss(&e);
    delete(&e, &last);
    assert!(!dir(&lab, &last).exists());
    let rest: Vec<&str> = all
        .into_iter()
        .filter(|i| *i != flying && *i != last)
        .collect();
    read_ok(&e, &rest);
    drop(e);
    let s = reader(&lab);
    assert_eq!(s.accounts().unwrap().len(), 6);
    let late = one(
        &s,
        "SELECT count(*) || '' FROM unit_state WHERE unit IN
           (SELECT id FROM account WHERE stable_identity LIKE 'deleted:%')",
    );
    assert_eq!(late, "0", "no late result was stored");
}

/// A refusal says why, changes nothing, and the account is read again; while a sign-in runs
/// nothing is deleted.
#[test]
fn t58_refusals_say_why_and_reading_goes_on() {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        codex(&lab, &s, 1);
    }
    let id = "codex-acc1";
    let e = start(&lab);
    read_ok(&e, &[id]);
    let g1 = dir(&lab, id).join("g1");
    let row = reader(&lab).account(id).unwrap();
    let log = "fake-codex.log";
    let n = starts(&g1, log);
    assert!(n > 0);
    {
        let _open = std::fs::File::open(g1.join("auth.json")).unwrap();
        e.send(Cmd::Delete(Box::new(confirm(&e, id))));
        assert_eq!(
            ended(&e),
            Flow::Failed(
                FlowKind::Delete,
                FlowError::NotDeleted(Refusal::InUse.text())
            )
        );
    }
    wait_for("read again", 30, || starts(&g1, log) > n);
    read_ok(&e, &[id]);
    assert_eq!(reader(&lab).account(id).unwrap(), row);
    dismiss(&e);

    lab.login_script(lab.cfg.codex.as_ref().unwrap(), &json!({ "ms": 60_000 }));
    e.send(Cmd::Add(Provider::Codex));
    wait_for("the sign-in", 20, || {
        matches!(e.snapshot().flow, Flow::Running(FlowKind::Add, _))
    });
    e.send(Cmd::Delete(Box::new(confirm(&e, id))));
    wait_for("the notice", 10, || {
        e.snapshot()
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("was not deleted"))
    });
    e.send(Cmd::CancelFlow);
    wait_for("cancelled", 20, || {
        matches!(e.snapshot().flow, Flow::Failed(FlowKind::Add, _))
    });
    dismiss(&e);
    assert_eq!(reader(&lab).account(id).unwrap(), row);
    delete(&e, id);
}

/// Nothing says whether the account was deleted: nothing is read, targeted or woken until the
/// next start, which puts the folder back or finishes the deletion.
#[test]
fn t58_an_outcome_that_cannot_be_read() {
    for (points, deleted) in [
        (&["delete:tx", "delete:reread"] as &'static [_], false),
        (&["delete:committed", "delete:reread"], true),
    ] {
        let lab = Lab::new();
        {
            let (_w, s) = lab.writer();
            codex(&lab, &s, 1);
            codex(&lab, &s, 2);
        }
        let log = "fake-codex.log";
        let other = dir(&lab, "codex-acc2").join("g1");
        let e = start_with(&lab, Arc::new(At(points)));
        read_ok(&e, &["codex-acc1", "codex-acc2"]);
        e.send(Cmd::Delete(Box::new(confirm(&e, "codex-acc1"))));
        wait_for(
            "read-only",
            30,
            || matches!(&e.snapshot().mode, Mode::ReadOnly(t) if t.contains("could not be read")),
        );
        assert!(!dir(&lab, "codex-acc1").exists(), "staged, and left alone");
        let (n, target) = (starts(&other, log), reader(&lab).shim_target().unwrap());
        e.send(Cmd::Refresh(None));
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(starts(&other, log), n, "nothing is read");
        assert_eq!(reader(&lab).shim_target().unwrap(), target);
        assert!(e.snapshot().in_flight.is_empty());
        assert!(WriterLock::try_acquire(&lab.cfg.root, now_epoch()).is_err());
        drop(e);

        let e = start(&lab);
        read_ok(&e, &["codex-acc2"]);
        if deleted {
            assert!(!shown(&e, "codex-acc1"));
        } else {
            read_ok(&e, &["codex-acc1"]);
        }
        assert_eq!(dir(&lab, "codex-acc1").exists(), !deleted);
        assert!(e.snapshot().cleanup_pending.is_empty());
        assert!(e.snapshot().kept_folders.is_empty());
    }
}

/// A purge that cannot go on is pending in the window, and finished by a later start. A live
/// card whose folder is half purged is "not signed in", and no CLI runs for it.
#[test]
fn t58_cleanup_pending_and_a_partly_deleted_folder() {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        codex(&lab, &s, 1);
        codex(&lab, &s, 2);
    }
    let e = start_with(&lab, Arc::new(At(&["purge:c"])));
    read_ok(&e, &["codex-acc1", "codex-acc2"]);
    delete(&e, "codex-acc1");
    let s = e.snapshot();
    assert_eq!(s.cleanup_pending.len(), 1);
    let half = s.cleanup_pending[0].path.clone();
    assert!(half.join("login").join("g1").is_dir());
    assert!(s.kept_folders.contains(&half));
    drop(e);
    // Another start with the same trouble, then one without.
    let e = start_with(&lab, Arc::new(At(&["purge:c"])));
    wait_for("normal", 20, || e.snapshot().mode == Mode::Normal);
    assert_eq!(e.snapshot().cleanup_pending.len(), 1);
    drop(e);

    // The card is back from an older backup, while its folder is half purged.
    let lab2 = Lab::new();
    {
        let (_w, s) = lab2.writer();
        let c = codex(&lab2, &s, 1);
        let c1 = dir(&lab2, &c.id);
        std::fs::rename(
            &c1,
            c1.with_file_name(format!("{}.purging-0123456789abcdef", c.id)),
        )
        .unwrap();
    }
    let before = files(&lab2.cfg.root.profiles_dir());
    let e2 = start(&lab2);
    wait_for("the card", 20, || {
        let s = e2.snapshot();
        s.mode == Mode::Normal && s.in_flight.is_empty() && !s.model.units.is_empty()
    });
    e2.send(Cmd::Refresh(None));
    std::thread::sleep(Duration::from_millis(500));
    let s = e2.snapshot();
    let u = s
        .model
        .units
        .iter()
        .find(|u| u.unit == "codex-acc1")
        .unwrap();
    assert_eq!(u.login_folder, LoginFolder::PartlyDeleted);
    assert!(
        aq_app::board::folder_text(u)
            .unwrap()
            .contains("partly deleted")
    );
    assert_ne!(attempt(&s, "codex-acc1"), Some(AttemptStatus::Ok));
    assert_eq!(files(&lab2.cfg.root.profiles_dir()), before);
    drop(e2);

    let e = start(&lab);
    wait_for("normal", 20, || e.snapshot().mode == Mode::Normal);
    assert!(e.snapshot().cleanup_pending.is_empty());
    assert!(!half.exists());
}

/// T61: deleted and added again, the account gets a new id and folder, its opt-ins are off, and
/// the wake guard of its identity is the old one.
#[test]
fn t61_added_again_after_a_deletion() {
    let lab = Lab::new();
    let c;
    {
        let (_w, s) = lab.writer();
        c = codex(&lab, &s, 1);
        s.set_auto_switch(&c.id, true, now_epoch()).unwrap();
        s.set_wake(&c.id, "", true, now_epoch()).unwrap();
        s.conn()
            .execute_batch(
                "UPDATE wake_gate SET state = 'in_flight', attempt_id = 'w';
                 UPDATE wake_gate SET state = 'suspended', suspend_reason = 'ineffective'",
            )
            .unwrap();
    }
    let e = start(&lab);
    read_ok(&e, &[&c.id]);
    delete(&e, &c.id);
    dismiss(&e);
    lab.login_script(
        lab.cfg.codex.as_ref().unwrap(),
        &json!({ "scenario": c.scenario() }),
    );
    e.send(Cmd::Add(Provider::Codex));
    wait_for("added", 60, || {
        matches!(
            e.snapshot().flow,
            Flow::Done {
                kind: FlowKind::Add,
                ..
            }
        )
    });
    drop(e);
    let s = reader(&lab);
    let a = s.accounts().unwrap().pop().unwrap();
    assert_ne!(a.id, c.id);
    assert_eq!(a.stable_identity, c.identity());
    assert!(!s.optin(&a.id, "", "auto_switch").unwrap());
    assert!(!s.optin(&a.id, "", "wake").unwrap());
    assert_eq!(
        s.wake_gate(&a.id, "").unwrap().suspend_reason.as_deref(),
        Some("ineffective")
    );
    assert_eq!(one(&s, "SELECT count(*) || '' FROM wake_gate"), "1");
    // The old id is unknown, also to the deletion itself.
    let (_w, s) = lab.writer();
    let old = Confirmation {
        account: aq_store::store::AccountRow { id: c.id, ..a },
        delete_folder: true,
    };
    assert_eq!(
        s.delete_account(&old, now_epoch(), &NoHooks),
        Deletion::Refused(Refusal::Changed)
    );
}
