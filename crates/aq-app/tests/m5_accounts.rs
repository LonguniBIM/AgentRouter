//! M5 · Accounts on fakes, each in a temporary data root: T16, T17 (Re-login), T18 (hide and
//! restore across a restart), T40 (start-up after an interrupted re-login), T47 (no promoted
//! generation is ever deleted), and T56 (the Antigravity isolation protocol of Add and Re-login).

use aq_app::accounts::OldGenerations;
use aq_app::board::{self, Filter, Query, Sort};
use aq_app::docs::rules;
use aq_app::engine::{Cmd, Engine, Flow, FlowKind, Mode, Snapshot, attempt};
use aq_app::inventory::FlowError;
use aq_app::model::{LearnCache, Model};
use aq_app::runtime::now_epoch;
use aq_app::testkit::*;
use aq_core::freshness::AttemptStatus;
use aq_core::model::Provider;
use aq_core::validity::agy_key;
use aq_providers::agy::{AgyLoginFailure, classify_login, find_link};
use aq_providers::codex::LoginError;
use aq_store::lock::WriterLock;
use aq_store::marks;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn start(lab: &Lab) -> Engine {
    let w = WriterLock::try_acquire(&lab.cfg.root, now_epoch()).ok();
    Engine::start(Arc::new(lab.cfg.clone()), w, Arc::new(|| {}))
}

fn settled(e: &Engine) -> bool {
    let s = e.snapshot();
    s.mode == Mode::Normal
        && s.in_flight.is_empty()
        && !matches!(s.flow, Flow::Running(..))
        && [Provider::Codex, Provider::Antigravity]
            .iter()
            .all(|p| s.model.default_login(*p).is_some_and(|u| u.row.is_some()))
}

fn flow(e: &Engine, c: Cmd) -> Flow {
    e.send(Cmd::DismissFlow);
    wait_for("idle flow", 5, || e.snapshot().flow == Flow::Idle);
    e.send(c);
    wait_for("the flow", 60, || {
        !matches!(e.snapshot().flow, Flow::Idle | Flow::Running(..))
    });
    e.snapshot().flow.clone()
}

fn cards(lab: &Lab, s: &Snapshot, tab: Provider) -> Vec<board::Card> {
    let q = Query {
        tab,
        group: "gemini",
        search: "",
        filter: Filter::All,
        sort: Sort::Default,
        pins: &[],
    };
    board::build(
        &s.model,
        &lab.cfg,
        &q,
        &|_| false,
        &rules(&s.settings),
        now_epoch(),
    )
    .cards
}

/// SHA-256 of every file the fakes do not write themselves (their log, counters, scenario).
fn hashes(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                out.insert(p.display().to_string(), "dir".into());
                stack.push(p);
            } else if !name.starts_with("fake-") || name == "fake-agy.login" {
                let h = Sha256::digest(std::fs::read(&p).unwrap());
                out.insert(p.display().to_string(), format!("{h:x}"));
            }
        }
    }
    out
}

fn gdir(lab: &Lab, provider: &str, id: &str, n: u32) -> PathBuf {
    lab.cfg
        .root
        .managed_generation_dir(provider, id, n)
        .unwrap()
}

/// The catalog as the engine left it, read with a reader.
fn account(lab: &Lab, id: &str) -> aq_store::store::AccountRow {
    let s = aq_store::Store::open_reader(&lab.cfg.root, aq_store::BUILD_SCHEMA).unwrap();
    s.account(id).unwrap()
}

fn generations(lab: &Lab, id: &str) -> Vec<(u32, bool)> {
    let s = aq_store::Store::open_reader(&lab.cfg.root, aq_store::BUILD_SCHEMA).unwrap();
    s.generations(id)
        .unwrap()
        .into_iter()
        .map(|g| (g.n, g.promoted_at.is_some()))
        .collect()
}

fn revision(lab: &Lab) -> u64 {
    let s = aq_store::Store::open_reader(&lab.cfg.root, aq_store::BUILD_SCHEMA).unwrap();
    s.gates().unwrap().catalog_revision
}

/// A process whose working folder is `dir`: Windows then refuses to delete `dir`, as with a
/// running CLI that uses it. Killed on drop.
struct Holder(std::process::Child);

impl Holder {
    fn new(lab: &Lab, dir: &Path) -> Holder {
        let c = std::process::Command::new(lab.cfg.agy.as_ref().unwrap())
            .arg("__sleep")
            .current_dir(dir)
            .env("USERPROFILE", lab.dir.join("holder"))
            .spawn()
            .unwrap();
        Holder(c)
    }
    fn running(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn assert_failed_relogin(lab: &Lab, provider: &str, id: &str, f: &Flow, want: &FlowError) {
    assert_eq!(f, &Flow::Failed(FlowKind::Relogin, want.clone()));
    assert_eq!(account(lab, id).active_generation, Some(1), "{want:?}");
    assert!(!gdir(lab, provider, id, 2).exists(), "g2 deleted: {want:?}");
    assert_eq!(generations(lab, id), [(1, true)], "{want:?}");
}

/// T16: Re-login that ends with the wrong account, the same e-mail in another workspace, a cancel
/// or a timeout: `g<N+1>` is deleted, `g<N>` stays active, the default logins are unchanged, and a
/// retry is possible (and succeeds).
#[test]
fn t16_failed_relogin_keeps_the_active_generation() {
    let mut lab = Lab::new();
    lab.cfg.login_timeout = Duration::from_secs(3);
    let codex = lab.cfg.codex.clone().unwrap();
    let agy = lab.cfg.agy.clone().unwrap();
    // Both default logins signed in, so "unchanged" means something.
    lab.write(
        &lab.cfg.codex_home,
        "fake-codex.json",
        &Cx::new(14, (40.0, 2), (50.0, 80)).scenario(),
    );
    lab.write(
        &lab.cfg.user_home,
        "fake-agy.json",
        &agy_fixture()[0].scenario(),
    );
    let mine = Cx::new(1, (20.0, 3), (40.0, 90));
    {
        let (_w, store) = lab.writer();
        lab.managed_codex(
            &store,
            &mine.id,
            &mine.label,
            &mine.identity(),
            &mine.scenario(),
        );
        lab.managed_agy(&store, "agy-ag1", "AG 1", "agy-one@example.invalid");
    }
    let before = (hashes(&lab.cfg.codex_home), hashes(&lab.cfg.user_home));
    let g1 = (
        hashes(&gdir(&lab, "codex", "codex-acc1", 1)),
        hashes(&gdir(&lab, "antigravity", "agy-ag1", 1)),
    );
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    let rev = revision(&lab);

    // Codex: another account; the same e-mail and user in another workspace; cancel; timeout.
    let mut workspace = mine.scenario();
    workspace["responses"]["account/read"]["workspaceRouting"]["chatgptAccountId"] =
        json!("acct-9999");
    let wrong = FlowError::WrongAccount {
        label: "acc1".into(),
    };
    for (script, want) in [
        (
            json!({ "scenario": Cx::new(2, (1.0, 1), (1.0, 9)).scenario() }),
            wrong.clone(),
        ),
        (json!({ "scenario": workspace }), wrong.clone()),
        (
            json!({ "ms": 60_000 }),
            FlowError::Login(LoginError::Timeout),
        ),
    ] {
        lab.login_script(&codex, &script);
        let f = flow(&e, Cmd::Relogin("codex-acc1".into()));
        assert_failed_relogin(&lab, "codex", "codex-acc1", &f, &want);
    }
    lab.login_script(&codex, &json!({ "ms": 60_000 }));
    e.send(Cmd::DismissFlow);
    e.send(Cmd::Relogin("codex-acc1".into()));
    wait_for("login running", 5, || {
        matches!(e.snapshot().flow, Flow::Running(FlowKind::Relogin, _))
    });
    assert_eq!(e.snapshot().next_refresh, None, "scheduling pauses");
    e.send(Cmd::CancelFlow);
    wait_for("cancelled", 10, || {
        matches!(e.snapshot().flow, Flow::Failed(FlowKind::Relogin, _))
    });
    assert_failed_relogin(
        &lab,
        "codex",
        "codex-acc1",
        &e.snapshot().flow,
        &FlowError::Login(LoginError::Cancelled),
    );

    // Antigravity: another account; cancel; timeout.
    let wrong = FlowError::WrongAccount {
        label: "AG 1".into(),
    };
    lab.login_script(&agy, &json!({ "email": "someone-else@example.invalid" }));
    let f = flow(&e, Cmd::Relogin("agy-ag1".into()));
    assert_failed_relogin(&lab, "antigravity", "agy-ag1", &f, &wrong);
    lab.login_script(&agy, &json!({ "ms": 60_000 }));
    let f = flow(&e, Cmd::Relogin("agy-ag1".into()));
    assert_failed_relogin(
        &lab,
        "antigravity",
        "agy-ag1",
        &f,
        &FlowError::AgyLogin(AgyLoginFailure::Timeout),
    );
    e.send(Cmd::DismissFlow);
    e.send(Cmd::Relogin("agy-ag1".into()));
    wait_for("login running", 5, || {
        matches!(e.snapshot().flow, Flow::Running(FlowKind::Relogin, _))
    });
    std::thread::sleep(Duration::from_millis(300));
    e.send(Cmd::CancelFlow);
    wait_for("cancelled", 10, || {
        matches!(e.snapshot().flow, Flow::Failed(FlowKind::Relogin, _))
    });
    assert_failed_relogin(
        &lab,
        "antigravity",
        "agy-ag1",
        &e.snapshot().flow,
        &FlowError::AgyLogin(AgyLoginFailure::Cancelled),
    );

    assert_eq!(
        revision(&lab),
        rev,
        "no failed re-login changes the catalog"
    );
    assert_eq!(
        before,
        (hashes(&lab.cfg.codex_home), hashes(&lab.cfg.user_home)),
        "default logins unchanged"
    );
    assert_eq!(
        g1,
        (
            hashes(&gdir(&lab, "codex", "codex-acc1", 1)),
            hashes(&gdir(&lab, "antigravity", "agy-ag1", 1)),
        ),
        "g1 untouched"
    );

    // Retry: possible, and it succeeds.
    lab.login_script(&codex, &json!({ "scenario": mine.scenario() }));
    let f = flow(&e, Cmd::Relogin("codex-acc1".into()));
    assert_eq!(
        f,
        Flow::Done {
            kind: FlowKind::Relogin,
            label: "acc1".into()
        }
    );
    lab.login_script(&agy, &json!({ "email": "agy-one@example.invalid" }));
    let f = flow(&e, Cmd::Relogin("agy-ag1".into()));
    assert_eq!(
        f,
        Flow::Done {
            kind: FlowKind::Relogin,
            label: "AG 1".into()
        }
    );
    // Nothing of the failed attempts was left (rows and folders), so the retry is g2 again.
    assert_eq!(account(&lab, "codex-acc1").active_generation, Some(2));
    assert_eq!(account(&lab, "agy-ag1").active_generation, Some(2));
}

/// T17: a successful re-login for both providers while a process holds `g<N>`: `g<N+1>` becomes
/// active in one transaction (revision + 1), the nickname stays, and `g<N>` is untouched and not
/// deleted.
#[test]
fn t17_successful_relogin_promotes_and_keeps_the_old_generation() {
    let lab = Lab::new();
    let codex = lab.cfg.codex.clone().unwrap();
    let agy = lab.cfg.agy.clone().unwrap();
    let mine = Cx::new(3, (20.0, 3), (40.0, 90));
    {
        let (_w, store) = lab.writer();
        lab.managed_codex(
            &store,
            &mine.id,
            &mine.label,
            &mine.identity(),
            &mine.scenario(),
        );
        lab.managed_agy(&store, "agy-ag1", "AG 1", "agy-one@example.invalid");
        store
            .set_nickname(&mine.id, Some("Studio chính"), now_epoch())
            .unwrap();
        store
            .set_nickname("agy-ag1", Some("Gemini nhà"), now_epoch())
            .unwrap();
    }
    let old = [
        gdir(&lab, "codex", &mine.id, 1),
        gdir(&lab, "antigravity", "agy-ag1", 1),
    ];
    let before: Vec<_> = old.iter().map(|d| hashes(d)).collect();
    let mut holders: Vec<Holder> = old.iter().map(|d| Holder::new(&lab, d)).collect();
    let user_before = (hashes(&lab.cfg.codex_home), hashes(&lab.cfg.user_home));

    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    let rev = revision(&lab);

    lab.login_script(&codex, &json!({ "scenario": mine.scenario() }));
    let f = flow(&e, Cmd::Relogin(mine.id.clone()));
    assert_eq!(
        f,
        Flow::Done {
            kind: FlowKind::Relogin,
            label: "Studio chính".into()
        }
    );
    assert_eq!(revision(&lab), rev + 1);
    lab.login_script(&agy, &json!({ "email": "AGY-ONE@example.invalid " }));
    let f = flow(&e, Cmd::Relogin("agy-ag1".into()));
    assert_eq!(
        f,
        Flow::Done {
            kind: FlowKind::Relogin,
            label: "Gemini nhà".into()
        }
    );
    assert_eq!(revision(&lab), rev + 2);

    for (id, provider) in [(mine.id.as_str(), "codex"), ("agy-ag1", "antigravity")] {
        let a = account(&lab, id);
        assert_eq!(a.active_generation, Some(2), "{id}");
        assert!(a.nickname.is_some(), "{id}: nickname kept");
        assert_eq!(generations(&lab, id), [(1, true), (2, true)], "{id}");
        assert!(gdir(&lab, provider, id, 2).is_dir());
    }
    assert_eq!(
        account(&lab, "agy-ag1").stable_identity,
        agy_key("agy-one@example.invalid")
    );
    // The cards read their new generation.
    wait_for("reads of g2", 30, || {
        let s = e.snapshot();
        [mine.id.as_str(), "agy-ag1"].iter().all(|id| {
            s.model.units.iter().filter(|u| u.unit == *id).all(|u| {
                u.generation == 2 && u.row.as_ref().is_some_and(|r| r.generation == Some(2))
            })
        })
    });
    assert_eq!(attempt(&e.snapshot(), &mine.id), Some(AttemptStatus::Ok));
    // g1 untouched, not deleted, and its process still runs.
    let after: Vec<_> = old.iter().map(|d| hashes(d)).collect();
    assert_eq!(before, after);
    assert!(holders.iter_mut().all(Holder::running));
    assert_eq!(
        user_before,
        (hashes(&lab.cfg.codex_home), hashes(&lab.cfg.user_home))
    );
    // Manage shows the old generation for information only.
    e.send(Cmd::Pause(true));
    wait_for("old generations", 5, || {
        e.snapshot()
            .old_generations
            .get(&mine.id)
            .is_some_and(|o: &OldGenerations| o.count == 1 && o.bytes > 0)
    });
    e.send(Cmd::Pause(false));
}

/// T18: hide, restart, find it in Manage, restore: hidden persists, credentials are untouched, and
/// the right card returns.
#[test]
fn t18_hide_restart_restore() {
    let lab = Lab::new();
    let accs = [
        Cx::new(1, (20.0, 3), (40.0, 90)),
        Cx::new(2, (30.0, 2), (60.0, 50)),
    ];
    {
        let (_w, store) = lab.writer();
        for c in &accs {
            lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
        }
        lab.managed_agy(&store, "agy-ag1", "AG 1", "agy-one@example.invalid");
    }
    let creds = |id: &str, p: &str| hashes(&gdir(&lab, p, id, 1));
    let before = (
        creds("codex-acc2", "codex"),
        creds("agy-ag1", "antigravity"),
    );
    let rev;
    {
        let e = start(&lab);
        wait_for("start", 30, || settled(&e));
        rev = revision(&lab);
        e.send(Cmd::SetHidden("codex-acc2".into(), true));
        e.send(Cmd::SetHidden("agy-ag1".into(), true));
        wait_for("hidden", 10, || {
            let s = e.snapshot();
            cards(&lab, &s, Provider::Codex).len() == 1
                && cards(&lab, &s, Provider::Antigravity).is_empty()
        });
    }
    // Restart: still hidden, still listed for Manage.
    let e = start(&lab);
    wait_for("restart", 30, || settled(&e));
    let s = e.snapshot();
    let ids: Vec<_> = cards(&lab, &s, Provider::Codex)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["codex-acc1"]);
    assert!(cards(&lab, &s, Provider::Antigravity).is_empty());
    let hidden: Vec<_> = s
        .model
        .units
        .iter()
        .filter_map(|u| {
            u.account
                .as_ref()
                .filter(|a| a.hidden)
                .map(|_| u.unit.clone())
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(hidden, ["agy-ag1", "codex-acc2"], "Manage lists them");
    assert_eq!(revision(&lab), rev, "hide is not a catalog change (D8)");
    // Restore: the right cards return, read again.
    e.send(Cmd::SetHidden("codex-acc2".into(), false));
    e.send(Cmd::SetHidden("agy-ag1".into(), false));
    wait_for("restored and read", 30, || {
        let s = e.snapshot();
        let c = cards(&lab, &s, Provider::Codex);
        c.len() == 2
            && c.iter().any(|c| {
                c.id == "codex-acc2" && c.email.as_deref() == Some("member2@example.invalid")
            })
            && cards(&lab, &s, Provider::Antigravity)
                .iter()
                .any(|c| c.id == "agy-ag1")
            && attempt(&s, "codex-acc2") == Some(AttemptStatus::Ok)
    });
    assert_eq!(
        before,
        (
            creds("codex-acc2", "codex"),
            creds("agy-ag1", "antigravity")
        ),
        "credentials untouched"
    );
}

/// T40: start-up after an interrupted re-login: the unpromoted `g<N+1>` is deleted, promoted
/// generations are untouched. An interrupted Add is deleted only by its own mark (D75).
#[test]
fn t40_startup_deletes_the_unpromoted_generation() {
    let lab = Lab::new();
    let mine = Cx::new(1, (20.0, 3), (40.0, 90));
    {
        let (_w, store) = lab.writer();
        lab.managed_codex(
            &store,
            &mine.id,
            &mine.label,
            &mine.identity(),
            &mine.scenario(),
        );
        lab.managed_agy(&store, "agy-ag1", "AG 1", "agy-one@example.invalid");
        // A re-login that was interrupted after its login wrote files.
        for (id, p) in [(mine.id.as_str(), "codex"), ("agy-ag1", "antigravity")] {
            assert_eq!(store.begin_generation(id, now_epoch()).unwrap(), 2);
            let g2 = gdir(&lab, p, id, 2);
            std::fs::create_dir_all(g2.join("sub")).unwrap();
            std::fs::write(g2.join("auth.json"), "{}").unwrap();
            std::fs::write(g2.join("sub").join("x"), "x").unwrap();
        }
        // An interruption before the folder was made.
        lab.managed_codex(
            &store,
            "codex-acc2",
            "acc2",
            &Cx::new(2, (1.0, 1), (1.0, 9)).identity(),
            &Cx::new(2, (1.0, 1), (1.0, 9)).scenario(),
        );
        store.begin_generation("codex-acc2", now_epoch()).unwrap();
    }
    // D33 (Q42): an Add killed during its login left folders whose ids are not in the catalog.
    let profiles = lab.cfg.root.profiles_dir();
    let orphans = [
        profiles.join("codex").join("codex-acc9"),
        profiles.join("agy").join("agy-ag7"),
    ];
    let login = |o: &Path| {
        std::fs::create_dir_all(o.join("g1").join("sub")).unwrap();
        std::fs::write(o.join("g1").join("auth.json"), "{}").unwrap();
    };
    for (o, p, id) in [
        (&orphans[0], "codex", "codex-acc9"),
        (&orphans[1], "antigravity", "agy-ag7"),
    ] {
        login(o);
        marks::write_adding(o, p, id).unwrap();
    }
    // D75: every folder without that mark, or with an owner mark too, is kept and listed.
    let codex_dir = |id: &str| profiles.join("codex").join(id);
    let mark = |id: &str, line: &str| {
        login(&codex_dir(id));
        std::fs::write(codex_dir(id).join(marks::ADDING), line).unwrap();
    };
    login(&codex_dir("codex-k-unmarked"));
    std::fs::create_dir_all(codex_dir("codex-k-empty")).unwrap();
    mark("codex-k-both", "1 codex codex-k-both\n");
    marks::write_owner(
        &codex_dir("codex-k-both"),
        &marks::Owner {
            provider: "codex".into(),
            id: "codex-k-both".into(),
            h: marks::identity_hash("codex", "codex:u:a"),
        },
    )
    .unwrap();
    // Even an owner mark that is no valid one keeps the folder.
    mark("codex-k-badowner", "1 codex codex-k-badowner\n");
    std::fs::write(codex_dir("codex-k-badowner").join(marks::OWNER), "?").unwrap();
    mark("codex-k-malformed", "codex codex-k-malformed\n");
    mark("codex-k-otherid", "1 codex codex-acc9\n");
    mark("codex-k-otherprov", "1 antigravity codex-k-otherprov\n");
    login(&codex_dir("codex-k-dirmark"));
    std::fs::create_dir(codex_dir("codex-k-dirmark").join(marks::ADDING)).unwrap();
    login(&codex_dir("codex-k-linkmark"));
    let kept: Vec<PathBuf> = [
        "codex-k-badowner",
        "codex-k-both",
        "codex-k-dirmark",
        "codex-k-empty",
        "codex-k-linkmark",
        "codex-k-malformed",
        "codex-k-otherid",
        "codex-k-otherprov",
        "codex-k-unmarked",
    ]
    .map(codex_dir)
    .to_vec();
    // Left alone: a name that is not an id, a file, and a junction to a folder outside.
    let odd = profiles.join("agy").join("Not An Id");
    std::fs::create_dir_all(&odd).unwrap();
    let file = profiles.join("codex").join("note-txt");
    std::fs::write(&file, "x").unwrap();
    let outside = lab.cfg.root.path().parent().unwrap().join("outside-target");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("keep.txt"), "keep").unwrap();
    let link = profiles.join("agy").join("agy-link");
    aq_store::junction::create(&link, &outside).unwrap();
    aq_store::junction::create(&codex_dir("codex-k-linkmark").join(marks::ADDING), &outside)
        .unwrap();
    let kept_before: Vec<_> = kept.iter().map(|d| hashes(d)).collect();
    let g1: Vec<_> = [
        gdir(&lab, "codex", &mine.id, 1),
        gdir(&lab, "antigravity", "agy-ag1", 1),
    ]
    .iter()
    .map(|d| hashes(d))
    .collect();
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    for (id, p) in [
        (mine.id.as_str(), "codex"),
        ("agy-ag1", "antigravity"),
        ("codex-acc2", "codex"),
    ] {
        assert!(!gdir(&lab, p, id, 2).exists(), "{id}: g2 deleted");
        assert_eq!(generations(&lab, id), [(1, true)], "{id}");
        assert_eq!(account(&lab, id).active_generation, Some(1));
    }
    let after: Vec<_> = [
        gdir(&lab, "codex", &mine.id, 1),
        gdir(&lab, "antigravity", "agy-ag1", 1),
    ]
    .iter()
    .map(|d| hashes(d))
    .collect();
    assert_eq!(g1, after, "promoted generations untouched");
    assert_eq!(attempt(&e.snapshot(), &mine.id), Some(AttemptStatus::Ok));
    for o in &orphans {
        assert!(!o.exists(), "{}: orphan deleted", o.display());
    }
    for (d, before) in kept.iter().zip(&kept_before) {
        assert!(d.is_dir(), "{}: kept", d.display());
        assert_eq!(*before, hashes(d), "{}: unchanged", d.display());
    }
    let mut listed = e.snapshot().kept_folders.clone();
    listed.sort();
    let mut want = kept.clone();
    want.push(odd.clone());
    want.sort();
    assert_eq!(listed, want, "Manage lists every kept folder");
    assert!(odd.is_dir(), "a name that is not an id is kept");
    assert!(file.is_file(), "a file is kept");
    assert!(link.exists(), "a junction is not removed");
    assert_eq!(
        std::fs::read_to_string(outside.join("keep.txt")).unwrap(),
        "keep",
        "a junction is never followed"
    );
}

/// T47 (R3 DR-006): a long-running process on g1 across promotions to g2 and g3 and a restart; a
/// `codexHome` returned by `pick` and used only after two more promotions; a partially staged g4;
/// a pending reset tied to g2; a backup referencing g1. g1–g3 and the returned path are kept and
/// usable; g4 is deleted at start; no code path deletes a promoted generation.
#[test]
fn t47_promoted_generations_are_never_deleted() {
    let lab = Lab::new();
    let codex = lab.cfg.codex.clone().unwrap();
    let mine = Cx::new(5, (20.0, 3), (40.0, 90));
    {
        let (_w, store) = lab.writer();
        lab.managed_codex(
            &store,
            &mine.id,
            &mine.label,
            &mine.identity(),
            &mine.scenario(),
        );
    }
    let g = |n| gdir(&lab, "codex", &mine.id, n);
    let mut holder = Holder::new(&lab, &g(1));

    // `aq pick` hands out g1.
    let picked = {
        let e = start(&lab);
        wait_for("start", 30, || {
            settled(&e) && attempt(&e.snapshot(), &mine.id) == Some(AttemptStatus::Ok)
        });
        drop(e);
        let (_w, store) = lab.writer();
        let m = Model::load(
            &store,
            now_epoch(),
            &mut LearnCache::default(),
            &HashMap::new(),
        )
        .unwrap();
        let doc = aq_app::docs::pick_doc(
            &m,
            &lab.cfg,
            &store,
            &rules(&aq_store::settings::Settings::default()),
            now_epoch(),
        )
        .expect("pick");
        // A backup that references g1.
        store.backup(now_epoch()).unwrap();
        PathBuf::from(doc.codex_home)
    };
    assert_eq!(picked, g(1));

    // Two promotions, then a reset tied to g2 and a partially staged g4.
    {
        let e = start(&lab);
        wait_for("start", 30, || settled(&e));
        for n in [2, 3] {
            lab.login_script(&codex, &json!({ "scenario": mine.scenario() }));
            let f = flow(&e, Cmd::Relogin(mine.id.clone()));
            assert!(matches!(f, Flow::Done { .. }), "g{n}: {f:?}");
        }
    }
    {
        let (_w, store) = lab.writer();
        store
            .claim_reset(
                &aq_store::actions::Claim {
                    id: "reset-g2".into(),
                    unit: mine.id.clone(),
                    grp: String::new(),
                    identity: mine.identity(),
                    generation: 2,
                    binary_id: None,
                    cli_version: Some("0.179.0".into()),
                    observed: None,
                    correlation_id: None,
                },
                "key-1",
                None,
                1,
                "token-1",
                now_epoch(),
            )
            .unwrap();
        assert_eq!(store.begin_generation(&mine.id, now_epoch()).unwrap(), 4);
        std::fs::create_dir_all(g(4)).unwrap();
        std::fs::write(g(4).join("auth.json"), "{}").unwrap();
    }
    let before: Vec<_> = (1..=3).map(|n| hashes(&g(n))).collect();

    // Restart.
    let e = start(&lab);
    wait_for("restart", 30, || settled(&e));
    assert!(!g(4).exists(), "the staged g4 is deleted at start");
    assert_eq!(
        generations(&lab, &mine.id),
        [(1, true), (2, true), (3, true)]
    );
    assert_eq!(account(&lab, &mine.id).active_generation, Some(3));
    let after: Vec<_> = (1..=3).map(|n| hashes(&g(n))).collect();
    assert_eq!(before, after, "g1–g3 kept, unchanged");
    assert!(holder.running(), "the process on g1 still runs");

    // The handed-out path still works after two more promotions.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let job = Arc::new(aq_providers::job::Job::new().unwrap());
    let reader = aq_providers::codex::CodexReader::new(
        job,
        Arc::new(aq_providers::version::VersionCache::new()),
    );
    let r = rt
        .block_on(reader.read(&codex, &picked, &aq_providers::Cancel::new()))
        .expect("read of the handed-out g1");
    assert!(matches!(
        r.observation.account.identity,
        aq_providers::codex::CodexIdentity::Verified(ref id) if id.key() == mine.identity()
    ));

    // The store refuses to delete a promoted or the active generation.
    drop(e);
    let (_w, store) = lab.writer();
    for n in 1..=3 {
        assert!(store.discard_generation(&mine.id, n).is_err(), "g{n}");
        assert!(g(n).is_dir());
    }
    assert_eq!(store.action_state("reset-g2").unwrap().0, "aborted");
    assert!(
        !aq_store::backup::list_backups(&lab.cfg.root.backups_dir())
            .unwrap()
            .is_empty()
    );
}

/// T47 (static part): the only deletions of folders in the product code are the known ones, and
/// none of them can reach a promoted generation:
/// - `Store::discard_generation` (refuses a promoted or active generation),
/// - `store::remove_added` (an Add of this process, or its own mark at start-up, and never an id
///   that is in the catalog), and the empty `<id>\` a failed Re-login had created,
/// - the activation's `bin\` junction and recovery's own work folder (R5, and the end of a takeover),
/// - `Scratch` of the wake request: the new folder it created itself under the temp directory.
#[test]
fn t47_no_other_code_path_deletes_folders() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = BTreeMap::new();
    // The product crates; `tools/` holds the fakes and the fixture-capture tool, never shipped.
    let mut stack = vec![root.join("crates")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if p.is_dir() {
                if !rel.ends_with("/tests") && !rel.contains("target") {
                    stack.push(p);
                }
            } else if rel.ends_with(".rs") {
                let t = std::fs::read_to_string(&p).unwrap();
                let n = t.matches("remove_dir").count();
                if n > 0 {
                    found.insert(rel, n);
                }
            }
        }
    }
    let want: BTreeMap<String, usize> = [
        ("crates/aq-app/src/accounts.rs", 1),
        ("crates/aq-providers/src/wake.rs", 1),
        // The purge of a deleted account: `login`, then the emptied stage (T58).
        ("crates/aq-store/src/delete.rs", 2),
        ("crates/aq-store/src/fsutil.rs", 2),
        ("crates/aq-store/src/junction.rs", 3),
        ("crates/aq-store/src/recovery.rs", 2),
        ("crates/aq-store/src/store.rs", 4),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    assert_eq!(found, want);
}

fn agy_lab() -> Lab {
    let mut lab = Lab::new();
    lab.cfg.login_timeout = Duration::from_secs(4);
    // The default login is signed in, so a change of it can be seen.
    lab.write(
        &lab.cfg.user_home,
        "fake-agy.json",
        &agy_fixture()[0].scenario(),
    );
    lab
}

/// No folder of an account numbered `n` (`agy-ag<n>-<16 hex>`) exists.
fn ag_gone(lab: &Lab, n: u32) -> bool {
    let base = format!("agy-ag{n}-");
    std::fs::read_dir(lab.cfg.root.profiles_dir().join("agy"))
        .unwrap()
        .all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(&base))
}

/// T56: Antigravity Add with the isolation protocol (fakes): success binds the key; `PROFILE`,
/// `MAIN_CHANGED` and a duplicate delete `g1`; a verification link is shown as text.
#[test]
fn t56_agy_add_protocol() {
    let lab = agy_lab();
    let agy = lab.cfg.agy.clone().unwrap();
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    let default_before = hashes(&lab.cfg.user_home);

    // Success, with a verification link printed while the login waits.
    let link = "https://accounts.google.com/o/oauth2/auth?client_id=x&state=y";
    lab.login_script(
        &agy,
        &json!({
            "ms": 2500,
            "stdout": format!("Open the following URL in your local browser to authenticate:\n{link}\n"),
            "email": "New.Person@example.invalid",
        }),
    );
    e.send(Cmd::DismissFlow);
    e.send(Cmd::Add(Provider::Antigravity));
    wait_for("the link", 10, || {
        e.snapshot().flow_link.as_deref() == Some(link)
    });
    assert!(matches!(e.snapshot().flow, Flow::Running(FlowKind::Add, _)));
    wait_for("added", 20, || {
        matches!(e.snapshot().flow, Flow::Done { .. })
    });
    assert_eq!(
        e.snapshot().flow,
        Flow::Done {
            kind: FlowKind::Add,
            label: "AG 1".into()
        }
    );
    assert_eq!(e.snapshot().flow_link, None);
    // The id has a random part (D75); the label keeps its number.
    let id1 = e
        .snapshot()
        .model
        .units
        .iter()
        .find(|u| u.account.as_ref().is_some_and(|a| a.label == "AG 1"))
        .unwrap()
        .unit
        .clone();
    assert!(
        id1.strip_prefix("agy-ag1-")
            .is_some_and(|r| marks::is_hex(r, 16)),
        "{id1}"
    );
    let own = lab
        .cfg
        .root
        .managed_account_dir("antigravity", &id1)
        .unwrap();
    assert_eq!(marks::adding(&own), None, "the Add mark is gone");
    assert!(marks::is_absent(&own.join(marks::ADDING)));
    let a = account(&lab, &id1);
    assert_eq!(marks::owner(&own), Some(aq_store::Store::owner_of(&a)));
    assert_eq!(
        (
            a.kind.as_str(),
            a.stable_identity.as_str(),
            a.active_generation
        ),
        (
            "managed",
            agy_key("new.person@example.invalid").as_str(),
            Some(1)
        )
    );
    assert!(gdir(&lab, "antigravity", &id1, 1).join(".gemini").is_dir());
    wait_for("the new card", 20, || {
        attempt(&e.snapshot(), &id1) == Some(AttemptStatus::Ok)
    });
    // Every run in g1 was a profile run; no run of the default login set the variable.
    let g1_log = log_lines(&gdir(&lab, "antigravity", &id1, 1), "fake-agy.log");
    assert!(
        g1_log
            .iter()
            .filter(|l| l["event"] == "start")
            .all(|l| l["isolated"] == "true")
    );
    let default_log = log_lines(&lab.cfg.user_home, "fake-agy.log");
    assert!(
        default_log
            .iter()
            .filter(|l| l["event"] == "start")
            .all(|l| l["isolated"].is_null())
    );
    assert_eq!(default_before, hashes(&lab.cfg.user_home));

    // The new folder is already signed in: PROFILE, before any login runs.
    lab.agy_leak(Some("leaked@example.invalid"));
    lab.login_script(&agy, &json!({ "email": "other@example.invalid" }));
    assert_eq!(
        flow(&e, Cmd::Add(Provider::Antigravity)),
        Flow::Failed(FlowKind::Add, FlowError::Profile)
    );
    assert!(ag_gone(&lab, 2), "PROFILE deletes g1");
    lab.agy_leak(None);

    // The default login changes during the login: MAIN_CHANGED, and the user is told.
    lab.login_script(
        &agy,
        &json!({
            "email": "second@example.invalid",
            "alsoDefault": "intruder@example.invalid",
            "defaultStore": lab.cfg.user_home,
        }),
    );
    let f = flow(&e, Cmd::Add(Provider::Antigravity));
    assert_eq!(f, Flow::Failed(FlowKind::Add, FlowError::MainChanged));
    assert!(
        FlowError::MainChanged
            .text()
            .contains("default Antigravity login")
    );
    assert!(ag_gone(&lab, 2), "MAIN_CHANGED deletes g1");
    std::fs::remove_file(lab.cfg.user_home.join("fake-agy.login")).unwrap();

    // A duplicate points to the existing card.
    lab.login_script(&agy, &json!({ "email": "new.person@example.invalid" }));
    let f = flow(&e, Cmd::Add(Provider::Antigravity));
    let Flow::Failed(FlowKind::Add, FlowError::AlreadyKnown { id, .. }) = &f else {
        panic!("{f:?}")
    };
    assert_eq!(*id, id1);
    assert!(ag_gone(&lab, 2), "a duplicate deletes g1");

    // Signing in to the default login's own account is a duplicate of nothing in the catalog: it
    // becomes a profile, and the default login's card is marked PRIMARY APP by the board.
    lab.login_script(&agy, &json!({ "email": agy_fixture()[0].email }));
    let f = flow(&e, Cmd::Add(Provider::Antigravity));
    assert!(matches!(f, Flow::Done { .. }), "{f:?}");
    assert_eq!(default_before, hashes(&lab.cfg.user_home));
}

/// T56 (cont.): Re-login with the wrong account deletes `g<N+1>`; each failure fixture maps to its
/// reason and deletes `g1`; no session saved.
#[test]
fn t56_agy_failure_reasons() {
    let lab = agy_lab();
    let agy = lab.cfg.agy.clone().unwrap();
    {
        let (_w, store) = lab.writer();
        lab.managed_agy(&store, "agy-ag1", "AG 1", "agy-one@example.invalid");
    }
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    lab.login_script(&agy, &json!({ "email": "agy-two@example.invalid" }));
    let f = flow(&e, Cmd::Relogin("agy-ag1".into()));
    assert_failed_relogin(
        &lab,
        "antigravity",
        "agy-ag1",
        &f,
        &FlowError::WrongAccount {
            label: "AG 1".into(),
        },
    );

    use AgyLoginFailure as F;
    let fixtures: [(&str, F); 14] = [
        (
            "Error: rate limit exceeded (429 Too Many Requests)",
            F::RateLimit,
        ),
        (
            "Verification required: verify it's you in your browser",
            F::VerificationRequired,
        ),
        (
            "This account is not eligible for Antigravity",
            F::Ineligible,
        ),
        (
            "Sign-in blocked by your workspace administrator",
            F::WorkspacePolicy,
        ),
        (
            "Setup required: accept the terms of service first",
            F::SetupRequired,
        ),
        ("The authorization code has expired", F::ExpiredCode),
        ("error=access_denied", F::Denied),
        ("No code in callback", F::Callback),
        ("login timed out waiting for the browser", F::Timeout),
        ("could not open browser: no display", F::Browser),
        (
            "dial tcp: lookup oauth2.googleapis.com: no such host",
            F::Network,
        ),
        ("failed to write token storage file", F::Storage),
        ("token exchange failed", F::CodeExchange),
        ("Login cancelled", F::Cancelled),
    ];
    for (stderr, want) in fixtures {
        assert_eq!(classify_login(stderr, Some(1)), want, "{stderr}");
        lab.login_script(&agy, &json!({ "exit": 1, "stderr": stderr }));
        let f = flow(&e, Cmd::Add(Provider::Antigravity));
        assert_eq!(
            f,
            Flow::Failed(FlowKind::Add, FlowError::AgyLogin(want.clone())),
            "{stderr}"
        );
        assert!(ag_gone(&lab, 2), "{stderr}: g1 deleted");
    }
    // Unknown text, and a login that "succeeds" without leaving a session.
    lab.login_script(&agy, &json!({ "exit": 3, "stderr": "something new" }));
    assert_eq!(
        flow(&e, Cmd::Add(Provider::Antigravity)),
        Flow::Failed(FlowKind::Add, FlowError::AgyLogin(F::Unknown(Some(3))))
    );
    lab.login_script(&agy, &json!({ "exit": 0 }));
    assert_eq!(
        flow(&e, Cmd::Add(Provider::Antigravity)),
        Flow::Failed(FlowKind::Add, FlowError::NoSession)
    );
    assert!(ag_gone(&lab, 2));
    for r in [
        F::RateLimit,
        F::Unknown(None),
        F::Spawn("x".into()),
        F::Cancelled,
    ] {
        assert!(!FlowError::AgyLogin(r).text().is_empty());
    }
    // Links are taken from the text as text.
    assert_eq!(
        find_link("visit https://example.invalid/a?b=c. then"),
        Some("https://example.invalid/a?b=c".into())
    );
    assert_eq!(find_link("no link here"), None);
    assert_eq!(account(&lab, "agy-ag1").active_generation, Some(1));
}

/// T56 (cont.): on an `agy` that is not isolation-verified, Add and Re-login are refused and make
/// no folder; the default login is still read.
#[test]
fn t56_unverified_agy_offers_no_add_or_relogin() {
    for version in [AGY_SHARED, "9.9.9"] {
        let lab = agy_lab();
        {
            let (_w, store) = lab.writer();
            lab.managed_agy(&store, "agy-ag1", "AG 1", "agy-one@example.invalid");
        }
        lab.agy_version(version);
        let e = start(&lab);
        wait_for("start", 30, || {
            settled(&e)
                && e.snapshot()
                    .versions
                    .get(&Provider::Antigravity)
                    .map(String::as_str)
                    == Some(version)
        });
        let s = e.snapshot();
        assert!(!s.agy_isolated(&lab.cfg));
        assert_eq!(
            attempt(&s, "agy-ag1"),
            Some(AttemptStatus::IsolationUnverified)
        );
        let refused = FlowError::NotIsolated(version.into());
        assert_eq!(
            flow(&e, Cmd::Add(Provider::Antigravity)),
            Flow::Failed(FlowKind::Add, refused.clone())
        );
        assert_eq!(
            flow(&e, Cmd::Relogin("agy-ag1".into())),
            Flow::Failed(FlowKind::Relogin, refused)
        );
        assert!(ag_gone(&lab, 2));
        assert_eq!(generations(&lab, "agy-ag1"), [(1, true)]);
        // The Codex flows are not affected.
        assert!(s.model.default_login(Provider::Antigravity).is_some());
    }
}
