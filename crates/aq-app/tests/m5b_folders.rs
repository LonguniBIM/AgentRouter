//! M5b · T59, the part about folders and ids (SPEC 5.12 §5.4, §5.10 *New ids*, D75), on fakes in a
//! temporary data root: a crash at each point of an Add, new ids with a repeating random
//! generator, the owner mark of older folders, and Re-login beside a later login on disk.

use aq_app::accounts::PendingGeneration;
use aq_app::engine::{Cmd, Engine, Flow, FlowKind, Mode, attempt};
use aq_app::inventory::{FlowError, Pending, Verified};
use aq_app::runtime::now_epoch;
use aq_app::testkit::*;
use aq_core::freshness::AttemptStatus;
use aq_core::model::Provider;
use aq_store::hooks::Hooks;
use aq_store::lock::WriterLock;
use aq_store::{Error, Result, Store, marks};
use serde_json::json;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Stops at one point, as a crash does.
struct CrashAt(&'static str);

impl Hooks for CrashAt {
    fn at(&self, point: &str) -> Result<()> {
        if point == self.0 {
            return Err(Error::Injected(point.into()));
        }
        Ok(())
    }
}

fn start(lab: &Lab) -> Engine {
    let w = WriterLock::try_acquire(&lab.cfg.root, now_epoch()).ok();
    Engine::start(Arc::new(lab.cfg.clone()), w, Arc::new(|| {}))
}

fn verified(c: &Cx) -> Verified {
    Verified {
        provider: Provider::Codex,
        identity: c.identity(),
        groups: vec![String::new()],
    }
}

fn own(lab: &Lab, id: &str) -> PathBuf {
    lab.cfg.root.managed_account_dir("codex", id).unwrap()
}

fn login(g: &Path) {
    std::fs::write(g.join("auth.json"), "{}").unwrap();
}

/// A crash at each point of an Add, then the next start: only the folder of an Add that never
/// said whose login it holds is deleted; every other one is kept and listed, and a committed one
/// is the account's.
#[test]
fn t59_a_crash_at_each_point_of_an_add() {
    for (point, folder) in [
        ("add:folder", "kept"), // empty: nothing says that it is an Add's
        ("add:adding", "deleted"),
        ("add:g1", "deleted"),
        ("login", "deleted"),
        ("add:owner", "kept"),
        ("add:unmarked", "kept"),
        ("done", "account"),
    ] {
        let lab = Lab::new();
        let who = Cx::new(1, (20.0, 3), (40.0, 90));
        let (_w, store) = lab.writer();
        match Pending::create_with(&store, Provider::Codex, &CrashAt(point)) {
            Err(_) => assert!(["add:folder", "add:adding", "add:g1"].contains(&point)),
            Ok(p) => {
                login(&p.dir);
                if point != "login" {
                    let r = p.commit_with(&store, &verified(&who), 1, &CrashAt(point));
                    assert_eq!(r.is_ok(), point == "done", "{point}");
                }
            }
        }
        let dirs = marks::profile_entries(&lab.cfg.root).unwrap();
        assert_eq!(dirs.len(), 1, "{point}");
        let d = dirs[0].path.clone();
        store.cleanup_interrupted_adds().unwrap();
        let kept = store.kept_folders().unwrap();
        assert_eq!(d.exists(), folder != "deleted", "{point}");
        assert_eq!(
            kept,
            if folder == "kept" {
                vec![d.clone()]
            } else {
                vec![]
            },
            "{point}"
        );
        let rows = store.accounts().unwrap();
        assert_eq!(rows.len(), usize::from(folder == "account"), "{point}");
        if let Some(a) = rows.first() {
            assert!(store.folder_proven(a));
            assert!(marks::is_absent(&d.join(marks::ADDING)));
        }
        // The next Add never gets the name of a kept folder.
        let next = Pending::create(&store, Provider::Codex).unwrap();
        assert_ne!(own(&lab, &next.id), d);
        next.discard(&store);
        assert!(!own(&lab, &next.id).exists());
        assert_eq!(d.exists(), folder != "deleted", "{point}");
    }
}

/// A failed owner mark fails the Add, before any catalog change, and its folder is deleted.
#[test]
fn t59_no_row_without_an_owner_mark() {
    let lab = Lab::new();
    let (_w, store) = lab.writer();
    let p = Pending::create(&store, Provider::Codex).unwrap();
    std::fs::create_dir(own(&lab, &p.id).join(marks::OWNER)).unwrap();
    let r = p.commit(&store, &verified(&Cx::new(1, (1.0, 1), (1.0, 9))), 1);
    assert!(matches!(r, Err(FlowError::Store(_))), "{r:?}");
    assert!(store.accounts().unwrap().is_empty());
    assert!(!own(&lab, &p.id).exists());
}

/// New ids: the number is the smallest one that no row uses; a random part that is taken by a
/// row, or by any name on disk that starts with the id, in any case, is drawn again.
#[test]
fn t59_new_ids_never_name_something_that_was_there() {
    let lab = Lab::new();
    let (_w, store) = lab.writer();
    let draws = |v: Vec<u64>| {
        let v = RefCell::new(v.into_iter());
        move || v.borrow_mut().next().unwrap_or(0xffff)
    };
    let new = |v: Vec<u64>| {
        store
            .new_id("codex", "codex-acc", "acc", &draws(v))
            .unwrap()
    };
    assert_eq!(
        new(vec![0x3f9a_0c71_d2e8_5b46]),
        ("codex-acc1-3f9a0c71d2e85b46".into(), "acc1".into())
    );
    // Names on disk: a kept folder, a staged one, one in another case and the other provider's
    // folder, and a file.
    let profiles = lab.cfg.root.profiles_dir();
    std::fs::create_dir_all(profiles.join("codex").join("codex-acc1-0000000000000001")).unwrap();
    std::fs::create_dir_all(
        profiles
            .join("codex")
            .join("codex-acc1-0000000000000002.deleting-0123456789abcdef"),
    )
    .unwrap();
    std::fs::create_dir_all(profiles.join("agy").join("CODEX-ACC1-000000000000000A")).unwrap();
    std::fs::write(profiles.join("agy").join("codex-acc1-0000000000000003"), "").unwrap();
    assert_eq!(
        new(vec![1, 1, 2, 10, 3, 1, 4]).0,
        "codex-acc1-0000000000000004"
    );
    // A generator that only repeats itself ends in an error, never in a taken id.
    assert!(store.new_id("codex", "codex-acc", "acc", &|| 1).is_err());
    // Old and new ids both use their number; 10 is not 1.
    let who = |n| Cx::new(n, (1.0, 1), (1.0, 9)).identity();
    for (id, label, n) in [
        ("codex-acc1", "acc1", 1),
        ("codex-acc2-00000000000000ff", "acc2", 2),
        ("codex-acc40", "acc40", 40),
    ] {
        store
            .add_account(&account("codex", id, label, &who(n), None, &[""]), 1)
            .unwrap();
    }
    assert_eq!(new(vec![5]).1, "acc3");
    for _ in 0..50 {
        let (a, b) = (aq_store::store::os_random(), aq_store::store::os_random());
        assert_ne!(a, b);
    }
}

/// The owner mark of a folder from an older build: only after a read of the active generation
/// returned the card's identity, and only if the folder cannot also hold another login.
#[test]
fn t59_older_folders_are_marked_after_a_verified_read() {
    let lab = Lab::new();
    let ok = Cx::new(1, (20.0, 3), (40.0, 90));
    let two = Cx::new(2, (20.0, 3), (40.0, 90));
    let foreign = Cx::new(3, (20.0, 3), (40.0, 90));
    let stranger = Cx::new(9, (20.0, 3), (40.0, 90));
    {
        let (_w, store) = lab.writer();
        std::fs::create_dir_all(lab.cfg.root.recovery_root()).unwrap();
        for c in [&ok, &two] {
            lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
        }
        lab.managed_codex(
            &store,
            &foreign.id,
            &foreign.label,
            &foreign.identity(),
            &stranger.scenario(),
        );
        // A second generation: after a recovery, nothing says whose login it is.
        std::fs::create_dir_all(own(&lab, &two.id).join("G2")).unwrap();
    }
    let read = |id: &str, want: AttemptStatus| {
        let e = start(&lab);
        wait_for("the read", 30, || {
            let s = e.snapshot();
            s.mode == Mode::Normal && s.in_flight.is_empty() && attempt(&s, id) == Some(want)
        });
        e
    };
    let e = read(&two.id, AttemptStatus::Ok);
    wait_for("the others", 30, || {
        attempt(&e.snapshot(), &ok.id) == Some(AttemptStatus::Ok)
            && attempt(&e.snapshot(), &foreign.id) == Some(AttemptStatus::IdentityChanged)
    });
    // The card of a folder with another login cannot be renewed; nothing is created or deleted.
    e.send(Cmd::Relogin(foreign.id.clone()));
    wait_for("refused", 30, || {
        matches!(e.snapshot().flow, Flow::Failed(..))
    });
    assert_eq!(
        e.snapshot().flow,
        Flow::Failed(
            FlowKind::Relogin,
            FlowError::FolderOfAnother {
                label: foreign.label.clone()
            }
        )
    );
    drop(e);
    let marked = |c: &Cx| marks::owner(&own(&lab, &c.id));
    assert_eq!(
        marked(&ok).map(|o| o.h),
        Some(marks::identity_hash("codex", &ok.identity()))
    );
    assert_eq!(
        marked(&two),
        None,
        "two generations and a recovery\\ folder"
    );
    assert_eq!(marked(&foreign), None);
    assert_eq!(
        marks::generations_on_disk(&own(&lab, &foreign.id)).unwrap(),
        [1]
    );
    // Without a recovery\ folder no id was ever given twice: the same folder is marked.
    std::fs::remove_dir(lab.cfg.root.recovery_root()).unwrap();
    // The row of the earlier read already says `ok`, so wait for what the new read writes.
    let e = read(&two.id, AttemptStatus::Ok);
    wait_for("the mark", 30, || marked(&two).is_some());
    drop(e);
    let (_w, store) = lab.writer();
    assert!(store.folder_proven(&store.account(&two.id).unwrap()));
    assert!(!store.folder_proven(&store.account(&foreign.id).unwrap()));
}

/// Re-login after an older backup was restored: `g2` is on disk but in no row. The new login is
/// `g3`; `g2` is never used or deleted, whether the Re-login is cancelled or completed.
#[test]
fn t59_relogin_goes_above_every_folder_on_disk() {
    let lab = Lab::new();
    let codex = lab.cfg.codex.clone().unwrap();
    let mine = Cx::new(5, (20.0, 3), (40.0, 90));
    let (_w, store) = lab.writer();
    lab.managed_codex(
        &store,
        &mine.id,
        &mine.label,
        &mine.identity(),
        &mine.scenario(),
    );
    let g2 = own(&lab, &mine.id).join("g2");
    std::fs::create_dir(&g2).unwrap();
    login(&g2);
    let p = PendingGeneration::create(&store, &mine.id, 1).unwrap();
    assert_eq!((p.n, p.created_id), (3, false));
    p.discard(&store);
    assert!(!own(&lab, &mine.id).join("g3").exists());
    assert!(g2.join("auth.json").is_file());
    assert_eq!(store.generations(&mine.id).unwrap().len(), 1);
    drop(store);
    drop(_w);

    let e = start(&lab);
    wait_for("start", 30, || {
        attempt(&e.snapshot(), &mine.id) == Some(AttemptStatus::Ok)
    });
    lab.login_script(&codex, &json!({ "scenario": mine.scenario() }));
    e.send(Cmd::Relogin(mine.id.clone()));
    wait_for("renewed", 60, || {
        matches!(e.snapshot().flow, Flow::Done { .. })
    });
    drop(e);
    let s = Store::open_reader(&lab.cfg.root, aq_store::BUILD_SCHEMA).unwrap();
    assert_eq!(s.account(&mine.id).unwrap().active_generation, Some(3));
    assert!(g2.join("auth.json").is_file(), "never used or deleted");
}

/// A Re-login that has to create `<id>\` (the card is not signed in: its folder is gone) marks it
/// when the identity is verified; cancelled, it leaves nothing behind.
#[test]
fn t59_relogin_that_creates_the_folder_marks_it() {
    let lab = Lab::new();
    let mine = Cx::new(5, (20.0, 3), (40.0, 90));
    let (_w, store) = lab.writer();
    store
        .add_account(
            &account("codex", &mine.id, "acc5", &mine.identity(), None, &[""]),
            1,
        )
        .unwrap();
    let dir = own(&lab, &mine.id);
    let p = PendingGeneration::create(&store, &mine.id, 1).unwrap();
    assert!(p.created_id);
    p.discard(&store);
    assert!(!dir.exists());
    let p = PendingGeneration::create(&store, &mine.id, 1).unwrap();
    assert_eq!(marks::owner(&dir), None);
    p.commit(&store, &verified(&mine), 2).unwrap();
    let a = store.account(&mine.id).unwrap();
    assert_eq!(a.active_generation, Some(2));
    assert!(store.folder_proven(&a));
    // A folder that another account's mark names is refused at once.
    let other = marks::Owner {
        h: marks::identity_hash("codex", "codex:u:other"),
        ..Store::owner_of(&a)
    };
    std::fs::remove_file(dir.join(marks::OWNER)).unwrap();
    marks::write_owner(&dir, &other).unwrap();
    assert!(matches!(
        PendingGeneration::create(&store, &mine.id, 3),
        Err(FlowError::FolderOfAnother { .. })
    ));
}
