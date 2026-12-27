//! M4b on fakes: T15 (Add), T44 (Discover, Register), T54 and T55 (Antigravity run kinds).

use aq_app::board::{self, Filter, Primary, Query, Sort};
use aq_app::docs::rules;
use aq_app::engine::{Cmd, Engine, Flow, FlowKind, Mode, Snapshot, attempt};
use aq_app::inventory::FlowError;
use aq_app::runtime::now_epoch;
use aq_app::testkit::*;
use aq_core::freshness::AttemptStatus;
use aq_core::model::{ProfileKind, Provider};
use aq_core::validity::agy_key;
use aq_providers::codex::LoginError;
use aq_store::lock::WriterLock;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

fn start(lab: &Lab) -> Engine {
    let w = WriterLock::try_acquire(&lab.cfg.root, now_epoch()).ok();
    Engine::start(Arc::new(lab.cfg.clone()), w, Arc::new(|| {}))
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

/// First reads of both default logins finished and nothing is running.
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
    wait_for("the flow", 40, || {
        !matches!(e.snapshot().flow, Flow::Idle | Flow::Running(..))
    });
    e.snapshot().flow.clone()
}

/// SHA-256 of every file the fakes do not write themselves (their log, counter and scenario).
fn hashes(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                out.insert(p.display().to_string(), "dir".into());
                stack.push(p);
            } else if !p
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("fake-")
            {
                let h = Sha256::digest(std::fs::read(&p).unwrap());
                out.insert(p.display().to_string(), format!("{h:x}"));
            }
        }
    }
    out
}

fn no_leftovers(lab: &Lab, id: &str) {
    for e in std::fs::read_dir(lab.cfg.root.profiles_dir().join("codex")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with(id), "{name}: a failed Add is deleted");
    }
}

/// T15: a new login; one already visible; hidden; registered external; and every way to fail.
#[test]
fn t15_add_account_and_duplicates() {
    let mut lab = Lab::new();
    lab.cfg.login_timeout = std::time::Duration::from_secs(2);
    let codex = lab.cfg.codex.clone().unwrap();
    {
        let (_w, store) = lab.writer();
        let hidden = Cx::new(2, (20.0, 3), (40.0, 90));
        lab.managed_codex(
            &store,
            &hidden.id,
            &hidden.label,
            &hidden.identity(),
            &hidden.scenario(),
        );
        store.set_hidden(&hidden.id, true, 1).unwrap();
        let ext = Cx::new(3, (20.0, 3), (40.0, 90));
        let home = lab.codex_folder("three", &ext.scenario());
        store
            .add_account(
                &account(
                    "codex",
                    "codex-ext1",
                    "Ext 1",
                    &ext.identity(),
                    Some(&home),
                    &[""],
                ),
                1,
            )
            .unwrap();
    }
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    let login = |n: u32| {
        lab.login_script(
            &codex,
            &json!({ "scenario": Cx::new(n, (20.0, 3), (40.0, 90)).scenario() }),
        );
    };

    // New.
    login(1);
    let done = flow(&e, Cmd::Add(Provider::Codex));
    assert_eq!(
        done,
        Flow::Done {
            kind: FlowKind::Add,
            label: "acc1".into()
        }
    );
    wait_for("the new card", 20, || {
        let s = e.snapshot();
        attempt(&s, &id_of(&s.model, "acc1")) == Some(AttemptStatus::Ok)
    });
    let acc1 = id_of(&e.snapshot().model, "acc1");
    let c = cards(&lab, &e.snapshot(), Provider::Codex);
    assert_eq!(
        c.iter().filter(|c| c.kind == ProfileKind::Managed).count(),
        1
    );
    assert!(
        lab.cfg
            .root
            .managed_generation_dir("codex", &acc1, 1)
            .unwrap()
            .is_dir()
    );
    // D23 (SPEC §6.8): `profiles\` keeps only the user's entry, and nothing is inherited from
    // the parent folder; g1 and the files the CLI wrote there inherit only that entry.
    let profiles = aq_store::acl::access_of(&lab.cfg.root.profiles_dir()).unwrap();
    assert!(
        profiles.protected && profiles.user_only && profiles.entries == 1,
        "{profiles:?}"
    );
    let g1 = lab
        .cfg
        .root
        .managed_generation_dir("codex", &acc1, 1)
        .unwrap();
    assert!(aq_store::acl::access_of(&g1).unwrap().user_only);
    for f in std::fs::read_dir(&g1).unwrap() {
        let f = f.unwrap().path();
        assert!(
            aq_store::acl::access_of(&f).unwrap().user_only,
            "{}",
            f.display()
        );
    }

    // Duplicates point to the existing card, or to the restore path.
    for (n, id, hidden, external) in [
        (1, acc1.as_str(), false, false),
        (2, "codex-acc2", true, false),
        (3, "codex-ext1", false, true),
    ] {
        login(n);
        let f = flow(&e, Cmd::Add(Provider::Codex));
        let Flow::Failed(FlowKind::Add, err) = f else {
            panic!("{f:?}")
        };
        match &err {
            FlowError::AlreadyKnown {
                id: i,
                hidden: h,
                external: x,
                ..
            } => {
                assert_eq!((i.as_str(), *h, *x), (id, hidden, external));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(err.text().contains("Restore"), hidden);
        no_leftovers(&lab, "codex-acc3");
    }

    // Failures are told apart, and each one removes its folder.
    for (script, want) in [
        (
            json!({ "exit": 1, "stderr": "Error: address already in use" }),
            LoginError::PortBusy,
        ),
        (
            json!({ "exit": 1, "stderr": "error sending request: dns error" }),
            LoginError::Network,
        ),
        (
            json!({ "exit": 7, "stderr": "boom" }),
            LoginError::Failed(Some(7)),
        ),
        (json!({ "ms": 60_000 }), LoginError::Timeout),
        (
            json!({ "scenario": signed_out_codex() }),
            LoginError::Failed(Some(0)),
        ), // success without a session
    ] {
        lab.login_script(&codex, &script);
        let f = flow(&e, Cmd::Add(Provider::Codex));
        assert_eq!(f, Flow::Failed(FlowKind::Add, FlowError::Login(want)));
        no_leftovers(&lab, "codex-acc3");
    }
    // Cancel.
    lab.login_script(&codex, &json!({ "ms": 60_000 }));
    e.send(Cmd::DismissFlow);
    e.send(Cmd::Add(Provider::Codex));
    wait_for("login running", 5, || {
        matches!(e.snapshot().flow, Flow::Running(..))
    });
    assert_eq!(
        e.snapshot().next_refresh,
        None,
        "scheduling pauses during login"
    );
    e.send(Cmd::CancelFlow);
    wait_for("cancelled", 5, || {
        e.snapshot().flow == Flow::Failed(FlowKind::Add, FlowError::Login(LoginError::Cancelled))
    });
    no_leftovers(&lab, "codex-acc3");
    assert_eq!(
        e.snapshot()
            .model
            .units
            .iter()
            .filter(|u| u.account.is_some())
            .count(),
        3
    );
}

/// T44: clean install without default logins, then with both.
#[test]
fn t44_discover_default_logins() {
    let lab = Lab::new();
    {
        let e = start(&lab);
        wait_for("start", 30, || settled(&e));
        let s = e.snapshot();
        for p in [Provider::Codex, Provider::Antigravity] {
            assert!(cards(&lab, &s, p).is_empty());
        }
    }
    let desk = Cx::new(14, (40.0, 2), (50.0, 80));
    lab.write(&lab.cfg.codex_home, "fake-codex.json", &desk.scenario());
    lab.write(
        &lab.cfg.user_home,
        "fake-agy.json",
        &agy_fixture()[0].scenario(),
    );
    let before = (hashes(&lab.cfg.codex_home), hashes(&lab.cfg.user_home));
    let e = start(&lab);
    wait_for("both cards", 30, || {
        settled(&e)
            && [Provider::Codex, Provider::Antigravity]
                .iter()
                .all(|p| cards(&lab, &e.snapshot(), *p).len() == 1)
    });
    for p in [Provider::Codex, Provider::Antigravity] {
        let c = &cards(&lab, &e.snapshot(), p)[0];
        assert_eq!(
            (c.kind, c.label.as_str()),
            (ProfileKind::Desktop, "Desktop")
        );
        assert!(c.focused().view.fresh);
    }
    assert_eq!(
        before,
        (hashes(&lab.cfg.codex_home), hashes(&lab.cfg.user_home))
    );
}

/// T44: register 3 Codex homes and 2 `agy` folders; every refusal; nothing written to them.
#[test]
fn t44_register_existing_profiles() {
    let lab = Lab::new();
    let desk = Cx::new(1, (40.0, 2), (50.0, 80));
    lab.write(&lab.cfg.codex_home, "fake-codex.json", &desk.scenario());
    let homes: Vec<_> = (1..=3)
        .map(|n| {
            lab.codex_folder(
                &format!("acc{n}"),
                &Cx::new(n, (20.0, 3), (40.0, 90)).scenario(),
            )
        })
        .collect();
    let agy: Vec<_> = agy_fixture()[1..3]
        .iter()
        .map(|a| lab.agy_folder(&format!("ag{}", a.n), &a.scenario()))
        .collect();
    let all: Vec<&Path> = homes
        .iter()
        .chain(&agy)
        .map(|p| p.as_path())
        .chain([lab.cfg.codex_home.as_path(), lab.cfg.user_home.as_path()])
        .collect();
    let before: Vec<_> = all.iter().map(|p| hashes(p)).collect();

    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    assert!(e.snapshot().agy_isolated(&lab.cfg));
    for (i, h) in homes.iter().enumerate() {
        let f = flow(&e, Cmd::Register(Provider::Codex, h.clone()));
        assert_eq!(
            f,
            Flow::Done {
                kind: FlowKind::Register,
                label: format!("Ext {}", i + 1)
            }
        );
    }
    for (i, h) in agy.iter().enumerate() {
        let f = flow(&e, Cmd::Register(Provider::Antigravity, h.clone()));
        assert_eq!(
            f,
            Flow::Done {
                kind: FlowKind::Register,
                label: format!("Ext {}", i + 1)
            }
        );
    }
    wait_for("all read", 40, || {
        settled(&e)
            && e.snapshot()
                .model
                .units
                .iter()
                .filter(|u| u.account.is_some())
                .all(|u| u.attempt_status() == Some(AttemptStatus::Ok))
    });
    let s = e.snapshot();
    let c = cards(&lab, &s, Provider::Codex);
    assert_eq!(c.len(), 3, "the default login is the first registered card");
    assert_eq!(c.iter().filter(|c| c.primary == Primary::App).count(), 1);
    assert_eq!(c[0].primary, Primary::App);
    assert!(c.iter().all(|c| c.kind == ProfileKind::External));
    assert_eq!(cards(&lab, &s, Provider::Antigravity).len(), 2);

    let fail = |p, dir: &Path| match flow(&e, Cmd::Register(p, dir.to_path_buf())) {
        Flow::Failed(FlowKind::Register, err) => err,
        other => panic!("{other:?}"),
    };
    let file = lab.dir.join("file.txt");
    std::fs::write(&file, "x").unwrap();
    assert_eq!(fail(Provider::Codex, &file), FlowError::NotAFolder);
    let empty = lab.dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert_eq!(fail(Provider::Codex, &empty), FlowError::NoLogin);
    assert_eq!(fail(Provider::Antigravity, &empty), FlowError::NoLogin);
    let out = lab.codex_folder("signed-out", &signed_out_codex());
    assert_eq!(fail(Provider::Codex, &out), FlowError::NoLogin);
    let mut odd = Cx::new(9, (20.0, 3), (40.0, 90));
    odd.missing_account_id = true;
    let odd = lab.codex_folder("odd", &odd.scenario());
    assert_eq!(fail(Provider::Codex, &odd), FlowError::IdentityUnverified);
    // Q40: a registered folder is refused by its path, before any read.
    assert_eq!(
        fail(Provider::Codex, &homes[0]),
        FlowError::FolderInUse {
            label: "Ext 1".into()
        }
    );
    assert_eq!(
        fail(Provider::Antigravity, &agy[0]),
        FlowError::FolderInUse {
            label: "Ext 1".into()
        }
    );
    // The same login in another folder is still a duplicate while its card's folder holds it.
    let copy = lab.codex_folder("acc1-copy", &Cx::new(1, (20.0, 3), (40.0, 90)).scenario());
    assert!(matches!(
        fail(Provider::Codex, &copy),
        FlowError::AlreadyKnown { external: true, .. }
    ));

    let after: Vec<_> = all.iter().map(|p| hashes(p)).collect();
    assert_eq!(
        before, after,
        "registered and default folders are unchanged"
    );
    drop(e);

    // On another agy version Register is not offered, and refused if asked anyway.
    lab.agy_version(AGY_SHARED);
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    assert!(!e.snapshot().agy_isolated(&lab.cfg));
    let extra = lab.agy_folder("extra", &agy_fixture()[4].scenario());
    match flow(&e, Cmd::Register(Provider::Antigravity, extra)) {
        Flow::Failed(_, FlowError::CliUnsupported { version, .. }) => {
            assert_eq!(version, AGY_SHARED)
        }
        other => panic!("{other:?}"),
    }
}

fn runs(dir: &Path) -> Vec<Value> {
    log_lines(dir, "fake-agy.log")
        .into_iter()
        .filter(|l| l["event"] == "start")
        .collect()
}

/// T54: one shared default login that switches from A to B between two refreshes.
#[test]
fn t54_shared_default_login_switch_is_never_combined() {
    let lab = Lab::new();
    lab.agy_version(AGY_SHARED);
    let (a, b) = (agy_fixture()[2].clone(), agy_fixture()[4].clone());
    lab.write(&lab.cfg.user_home, "fake-agy.json", &a.scenario());
    let e = start(&lab);
    wait_for("card A", 30, || {
        settled(&e) && cards(&lab, &e.snapshot(), Provider::Antigravity).len() == 1
    });
    let one = cards(&lab, &e.snapshot(), Provider::Antigravity);
    assert_eq!(one[0].email.as_deref(), Some(a.email.as_str()));
    assert!(
        !e.snapshot().agy_isolated(&lab.cfg),
        "the tab offers Refresh only"
    );

    lab.write(&lab.cfg.user_home, "fake-agy.json", &b.scenario());
    e.send(Cmd::Refresh(Some(Provider::Antigravity)));
    wait_for("card B", 30, || {
        let c = cards(&lab, &e.snapshot(), Provider::Antigravity);
        c.len() == 1 && c[0].email.as_deref() == Some(b.email.as_str())
    });
    let s = e.snapshot();
    let c = cards(&lab, &s, Provider::Antigravity);
    assert_eq!(c[0].id, agy_key(&b.email));
    assert!(!c[0].focused().idle, "no idle verdict across two logins");
    drop(e);
    // A's rows and samples are kept under A's own key; B has only its own.
    let (_w, store) = lab.writer();
    let rows = store.unit_rows().unwrap();
    for x in [&a, &b] {
        assert_eq!(
            rows.iter().filter(|r| r.unit == agy_key(&x.email)).count(),
            2
        );
        assert_eq!(
            store.samples(&agy_key(&x.email), GEMINI, 0).unwrap().len(),
            1
        );
    }
    let r = runs(&lab.cfg.user_home);
    assert!(!r.is_empty());
    assert!(
        r.iter()
            .all(|l| l["isolated"].is_null() && l["args"] != json!(["login"]))
    );
    assert!(!lab.cfg.user_home.join("fake-agy.login").exists());
}

fn two_profiles(lab: &Lab) -> Vec<(String, std::path::PathBuf)> {
    let (_w, store) = lab.writer();
    agy_fixture()[1..3]
        .iter()
        .map(|a| {
            let home = lab.agy_folder(&format!("p{}", a.n), &a.scenario());
            let id = format!("agy-ext{}", a.n);
            store
                .add_account(
                    &account(
                        "antigravity",
                        &id,
                        "Ext",
                        &agy_key(&a.email),
                        Some(&home),
                        &[GEMINI, CLAUDE],
                    ),
                    1,
                )
                .unwrap();
            (id, home)
        })
        .collect()
}

/// T55: 1.6.3 reads both kinds; a downgrade to 1.6.2 stops profile reads and keeps everything.
#[test]
fn t55_version_change_stops_profile_reads() {
    let lab = Lab::new();
    lab.write(
        &lab.cfg.user_home,
        "fake-agy.json",
        &agy_fixture()[0].scenario(),
    );
    let shared = hashes(&lab.cfg.user_home);
    let profiles = two_profiles(&lab);
    let e = start(&lab);
    wait_for("1.6.3 reads", 40, || {
        settled(&e)
            && profiles
                .iter()
                .all(|(id, _)| attempt(&e.snapshot(), id) == Some(AttemptStatus::Ok))
    });
    for (_, home) in &profiles {
        let r = runs(home);
        assert!(
            r.len() >= 3 && r.iter().all(|l| l["isolated"] == "true"),
            "{r:?}"
        );
    }
    assert!(
        runs(&lab.cfg.user_home)
            .iter()
            .all(|l| l["isolated"].is_null())
    );

    for version in [AGY_SHARED, "2.0.0"] {
        lab.agy_version(version);
        let counts: Vec<usize> = profiles.iter().map(|(_, h)| runs(h).len()).collect();
        let default_before = runs(&lab.cfg.user_home).len();
        e.send(Cmd::Refresh(Some(Provider::Antigravity)));
        wait_for("refused", 30, || {
            settled(&e)
                && runs(&lab.cfg.user_home).len() > default_before
                && profiles.iter().all(|(id, _)| {
                    attempt(&e.snapshot(), id) == Some(AttemptStatus::IsolationUnverified)
                })
        });
        let after: Vec<usize> = profiles.iter().map(|(_, h)| runs(h).len()).collect();
        assert_eq!(counts, after, "{version}: no profile run");
        let s = e.snapshot();
        let c = cards(&lab, &s, Provider::Antigravity);
        assert_eq!(c.len(), 3, "nothing deleted");
        for x in c.iter().filter(|c| c.kind == ProfileKind::External) {
            for sec in &x.sections {
                assert!(
                    !sec.view.fresh && sec.view.weekly.is_valid(),
                    "stale, values kept"
                );
                assert!(
                    aq_core::eligibility::routing(
                        &sec.view,
                        &rules(&s.settings),
                        aq_core::eligibility::RoutingAction::Wake
                    )
                    .is_err()
                );
            }
        }
        let d = c.iter().find(|c| c.kind == ProfileKind::Desktop).unwrap();
        assert!(d.focused().view.fresh, "the default login is still read");
    }
    assert_eq!(
        shared,
        hashes(&lab.cfg.user_home),
        "shared store never modified"
    );
}

/// T55: the login of a profile changes inside or between reads → `identity_changed`.
#[test]
fn t55_identity_change_discards_the_read() {
    let lab = Lab::new();
    let profiles = two_profiles(&lab);
    let e = start(&lab);
    wait_for("first reads", 40, || {
        settled(&e)
            && profiles
                .iter()
                .all(|(id, _)| attempt(&e.snapshot(), id) == Some(AttemptStatus::Ok))
    });
    // Inside the bracket: the second status of the read reports someone else.
    let mut mid = agy_fixture()[1].scenario();
    mid["email"] = json!({ "sequence": ["agy2@example.invalid", "agy2@example.invalid", "agy2@example.invalid", "other@example.invalid"] });
    lab.write(&profiles[0].1, "fake-agy.json", &mid);
    // Between reads: the folder now belongs to another account from the start.
    lab.write(
        &profiles[1].1,
        "fake-agy.json",
        &agy_fixture()[6].scenario(),
    );
    e.send(Cmd::Refresh(Some(Provider::Antigravity)));
    wait_for("identity_changed", 30, || {
        settled(&e)
            && profiles
                .iter()
                .all(|(id, _)| attempt(&e.snapshot(), id) == Some(AttemptStatus::IdentityChanged))
    });
    let s = e.snapshot();
    for c in cards(&lab, &s, Provider::Antigravity) {
        assert!(
            c.sections
                .iter()
                .all(|x| !x.view.fresh && x.view.weekly.is_valid())
        );
        assert_eq!(
            c.focused().status,
            "Not used: its login folder holds another account"
        );
    }
}

/// Q40 and Q41: a folder is registered once; a card whose folder now holds another login moves
/// to the folder that holds its own login, and keeps its id and name.
#[test]
fn t44_register_moves_a_card_whose_folder_changed_login() {
    let lab = Lab::new();
    let a = lab.agy_folder("a", &agy_fixture()[1].scenario());
    let b = lab.agy_folder("b", &agy_fixture()[2].scenario());
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    for (dir, label) in [(&a, "Ext 1"), (&b, "Ext 2")] {
        assert_eq!(
            flow(&e, Cmd::Register(Provider::Antigravity, dir.clone())),
            Flow::Done {
                kind: FlowKind::Register,
                label: label.into()
            }
        );
    }
    wait_for("both read", 40, || {
        settled(&e)
            && ["Ext 1", "Ext 2"].iter().all(|l| {
                attempt(&e.snapshot(), &id_of(&e.snapshot().model, l)) == Some(AttemptStatus::Ok)
            })
    });
    let ext1 = id_of(&e.snapshot().model, "Ext 1");

    // Folder a now holds another account (the user signed in there again), and Ext 1's login
    // is in folder c.
    lab.write(&a, "fake-agy.json", &agy_fixture()[6].scenario());
    let c = lab.agy_folder("c", &agy_fixture()[1].scenario());
    e.send(Cmd::Refresh(Some(Provider::Antigravity)));
    wait_for("identity_changed", 30, || {
        settled(&e) && attempt(&e.snapshot(), &ext1) == Some(AttemptStatus::IdentityChanged)
    });

    // Ext 2's login copied elsewhere is still a duplicate: its card's folder holds it.
    let b2 = lab.agy_folder("b2", &agy_fixture()[2].scenario());
    assert!(matches!(
        flow(&e, Cmd::Register(Provider::Antigravity, b2)),
        Flow::Failed(FlowKind::Register, FlowError::AlreadyKnown { .. })
    ));

    // Register c: Ext 1 moves there, keeps its id and name, and reads again.
    assert_eq!(
        flow(&e, Cmd::Register(Provider::Antigravity, c.clone())),
        Flow::Done {
            kind: FlowKind::Register,
            label: "Ext 1".into()
        }
    );
    wait_for("Ext 1 reads from c", 40, || {
        settled(&e) && attempt(&e.snapshot(), &ext1) == Some(AttemptStatus::Ok)
    });
    // Folder a is free again, and its new login becomes a card of its own.
    assert_eq!(
        flow(&e, Cmd::Register(Provider::Antigravity, a.clone())),
        Flow::Done {
            kind: FlowKind::Register,
            label: "Ext 3".into()
        }
    );
    // c is now in use by Ext 1.
    assert_eq!(
        flow(&e, Cmd::Register(Provider::Antigravity, c)),
        Flow::Failed(
            FlowKind::Register,
            FlowError::FolderInUse {
                label: "Ext 1".into()
            }
        )
    );
    wait_for("all read", 40, || {
        settled(&e)
            && ["Ext 1", "Ext 2", "Ext 3"].iter().all(|l| {
                attempt(&e.snapshot(), &id_of(&e.snapshot().model, l)) == Some(AttemptStatus::Ok)
            })
    });
    assert_eq!(cards(&lab, &e.snapshot(), Provider::Antigravity).len(), 3);
}

/// Google refuses the quota call until the account is verified in a browser: the card says so, for
/// a registered folder and for the default login, and the published status stays `error`. After the
/// verification the next read is a normal one.
#[test]
fn a_card_says_that_google_wants_the_account_verified() {
    let lab = Lab::new();
    let refused = |mut s: Value| {
        let verify = "PERMISSION_DENIED (code 403): Verify your account to continue.";
        s["usage"] = json!({ "status": "ERROR", "error": verify });
        s["usageExit"] = json!(1);
        s
    };
    let good = [agy_fixture()[0].scenario(), agy_fixture()[1].scenario()];
    lab.write(&lab.cfg.user_home, "fake-agy.json", &good[0]);
    let dir = lab.agy_folder("a", &good[1]);
    let e = start(&lab);
    wait_for("start", 30, || settled(&e));
    flow(&e, Cmd::Register(Provider::Antigravity, dir.clone()));
    let text = || {
        cards(&lab, &e.snapshot(), Provider::Antigravity)
            .iter()
            .flat_map(|c| c.sections.iter().map(|s| s.status.clone()))
            .collect::<Vec<_>>()
    };
    const ASKS: &str = "Not read: Google asks you to verify this account";
    let healthy = |t: &[String]| t.len() >= 2 && t.iter().all(|s| !s.starts_with("Not read"));
    wait_for("both read", 40, || settled(&e) && healthy(&text()));

    lab.write(
        &lab.cfg.user_home,
        "fake-agy.json",
        &refused(good[0].clone()),
    );
    lab.write(&dir, "fake-agy.json", &refused(good[1].clone()));
    e.send(Cmd::Refresh(Some(Provider::Antigravity)));
    wait_for("both refused", 40, || {
        settled(&e) && text().iter().all(|s| s == ASKS)
    });
    let ext = id_of(&e.snapshot().model, "Ext 1");
    assert_eq!(attempt(&e.snapshot(), &ext), Some(AttemptStatus::Error));

    // Another failure is not said to be this one.
    lab.write(
        &dir,
        "fake-agy.json",
        &json!({ "email": good[1]["email"], "usageRaw": "", "usageExit": 1 }),
    );
    e.send(Cmd::Refresh(Some(Provider::Antigravity)));
    wait_for("a plain error", 40, || {
        settled(&e) && text().iter().any(|s| s == "Read failed: CLI error")
    });

    lab.write(&lab.cfg.user_home, "fake-agy.json", &good[0]);
    lab.write(&dir, "fake-agy.json", &good[1]);
    e.send(Cmd::Refresh(Some(Provider::Antigravity)));
    wait_for("both read again", 40, || {
        settled(&e) && attempt(&e.snapshot(), &ext) == Some(AttemptStatus::Ok) && healthy(&text())
    });
}
