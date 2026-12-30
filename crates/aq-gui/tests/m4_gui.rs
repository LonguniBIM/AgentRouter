//! M4 GUI exit tests on the PLAN §4 fixture: T07–T10, T13c, T14, T19, and the screens of §6.7.

mod common;

use aq_app::board::Empty;
use aq_app::engine::{Flow, FlowKind, Mode};
use aq_app::inventory::FlowError;
use aq_app::testkit::*;
use aq_core::freshness::AttemptStatus;
use aq_core::model::Provider;
use aq_store::journal::{Classification, RStep};
use aq_store::recovery::Blocked;
use common::*;
use eframe::egui::{Key, Modifiers, Popup, vec2};
use egui_kittest::kittest::Queryable;
use std::time::Duration;

/// Ctrl as Windows reports it.
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

fn type_search(h: &mut H, text: &str) {
    h.key_press_modifiers(CTRL, Key::F);
    h.run();
    h.get_by_label("Search").type_text(text);
    h.run();
}

/// T07: mixed-case and email search, Esc, a tab switch, Ctrl+F, and F5 that only reads.
#[test]
fn t07_search_tabs_and_shortcuts() {
    let (mut h, b) = fixture(normal(), 1.0);
    let all = ids(&h);
    assert_eq!(all.len(), 13);

    type_search(&mut h, "sTUDIO CHÍNH");
    assert!(h.get_by_label("Search").is_focused(), "Ctrl+F focuses");
    assert_eq!(ids(&h), ["codex-acc1"]);
    // Counts stay those before the search.
    h.get_by_label("Codex 13");

    h.key_press(Key::Escape);
    h.run();
    assert_eq!(ids(&h), all, "Esc clears the search");
    assert!(!h.get_by_label("Search").is_focused());

    type_search(&mut h, "MEMBER5@example");
    assert_eq!(ids(&h), ["codex-acc5"]);
    h.key_press(Key::Escape);
    h.run();
    type_search(&mut h, "zzz");
    assert_eq!(h.state().board().unwrap().empty, Some(Empty::NoResults));

    // A tab switch clears search and filter; the tab persists in the settings.
    assert!(b.sent().is_empty(), "typing sends nothing");
    h.key_press_modifiers(CTRL, Key::Tab);
    h.run();
    assert_eq!(ids(&h).len(), 8);
    let sent = b.sent();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("tab: \"antigravity\""), "{sent:?}");
    h.key_press_modifiers(CTRL, Key::Tab);
    h.run();
    assert_eq!(ids(&h), all);
    b.sent();

    // F5 reads, once, and does nothing else.
    h.key_press(Key::F5);
    h.run();
    assert_eq!(b.sent(), ["Refresh(None)"]);
}

/// T07 (cont.): every filter shows exactly its accounts.
#[test]
fn t07_filters() {
    let (mut h, _) = fixture(normal(), 1.0);
    for (label, want) in [
        ("Error / N/A", vec!["codex-acc11"]),
        ("≤ 15%", vec!["codex-acc3", "codex-acc4", "codex-acc7"]),
        ("Reset available", vec![]),
    ] {
        h.get_by_label("Filter").click();
        h.run();
        h.get_by_label(label).click();
        h.run();
        let got = ids(&h);
        for w in &want {
            assert!(got.iter().any(|g| g == w), "{label}: {got:?} lacks {w}");
        }
        assert!(got.len() < 13, "{label}");
    }
}

/// Four cards, each with its weekly value.
fn loaded(h: &H) -> bool {
    h.state().board().is_some_and(|b| {
        b.cards.len() == 4 && b.cards.iter().all(|c| c.focused().view.weekly.is_valid())
    })
}

/// T08: pin two, rename one with typed Vietnamese, change the sort, restart. The real engine and
/// store run underneath; only the window is headless.
#[test]
fn t08_pins_nickname_and_options_survive_a_restart() {
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        for n in 1..=4 {
            let c = Cx::new(n, (20.0, 3), (10.0 * f64::from(n), 90));
            lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario());
        }
    }
    // The same text as an input method sends it: precomposed, and with combining marks.
    let nfc = "Tên có dấu";
    let nfd = "Te\u{302}n co\u{301} da\u{302}\u{301}u";
    assert_ne!(nfc.as_bytes(), nfd.as_bytes());
    for name in [nfc, nfd] {
        let mut h = window(lab.cfg.clone(), Box::new(engine(&lab)), normal(), 1.0);
        wait_app(&mut h, "cards", 20, |h| loaded(h));
        for id in ["acc4", "acc2"] {
            if h.state()
                .board()
                .unwrap()
                .cards
                .iter()
                .any(|c| c.label == id && c.pinned)
            {
                continue; // from the first round
            }
            h.get_by_label(&format!("Menu for {id}")).click();
            h.run_ok();
            h.get_by_label("Pin").click();
            h.run_ok();
        }
        // F2 on the selected card; the input method commits the text.
        h.get_by_label("Menu for acc3").click();
        h.run_ok();
        h.key_press(Key::Escape);
        h.run_ok();
        h.key_press(Key::F2);
        h.run_ok();
        h.key_press_modifiers(CTRL, Key::A);
        h.event(eframe::egui::Event::Ime(eframe::egui::ImeEvent::Commit(
            name.into(),
        )));
        h.run_ok();
        assert_eq!(h.get_by_label("Name").value().as_deref(), Some(name));
        h.get_by_label("Save").click();
        wait_app(&mut h, "the name", 10, |h| {
            let b = h.state().board().unwrap();
            b.cards.iter().any(|c| c.nickname.as_deref() == Some(name))
        });
        h.get_by_label("Sort").click();
        h.run_ok();
        h.get_by_label("Weekly, low to high").click();
        h.run_ok();
        type_search(&mut h, "acc1");
        h.state_mut().backend.stop();
        drop(h);

        let mut h = window(lab.cfg.clone(), Box::new(engine(&lab)), normal(), 1.0);
        wait_app(&mut h, "cards after the restart", 20, |h| loaded(h));
        // Pins first in pin order; the rest by the persisted sort; the search is gone.
        assert_eq!(
            ids(&h),
            ["codex-acc4", "codex-acc2", "codex-acc3", "codex-acc1"]
        );
        let b = h.state().board().unwrap();
        let c = b.cards.iter().find(|c| c.id == "codex-acc3").unwrap();
        assert_eq!(c.nickname.as_deref().unwrap().as_bytes(), name.as_bytes());
        assert_eq!(c.title, name);
        h.state_mut().backend.stop();
        // V2: byte for byte in the database too.
        let (_w, store) = lab.writer();
        let a = store.accounts().unwrap();
        let a = a.iter().find(|a| a.id == "codex-acc3").unwrap();
        assert_eq!(a.nickname.as_deref().unwrap().as_bytes(), name.as_bytes());
    }
}

/// T10: scroll, a refresh and a resize keep the offset, and the last card stays reachable.
#[test]
fn t10_scroll_survives_refresh_and_resize() {
    let (mut h, b) = fixture(normal(), 1.0);
    let wheel = |h: &mut H, by: f32| {
        h.hover_at(eframe::egui::pos2(300.0, 400.0));
        h.event(eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -by),
            phase: eframe::egui::TouchPhase::Move,
            source: eframe::egui::MouseWheelSource::Wheel,
            modifiers: Default::default(),
        });
        for _ in 0..6 {
            h.step();
        }
    };
    wheel(&mut h, 150.0);
    let at = h.state().scroll.0;
    assert!(at > 50.0, "scrolled: {at}");
    // A refresh starts, publishes new values and ends.
    b.edit(|s| {
        s.in_flight = s.model.units.iter().map(|u| u.unit.clone()).collect();
    });
    h.run();
    assert_eq!(h.state().scroll.0, at);
    b.edit(|s| s.in_flight.clear());
    h.run();
    assert_eq!(h.state().scroll.0, at);
    for w in [900.0, 958.0, 1000.0] {
        h.set_size(vec2(w, 824.0));
        h.run();
        assert_eq!(h.state().scroll.0, at, "{w}");
    }
    h.set_size(vec2(650.0, 520.0));
    h.run();
    for _ in 0..12 {
        wheel(&mut h, 600.0);
    }
    let last = ids(&h).last().unwrap().clone();
    let r = card_rect(&h, &last).expect("the last card is drawn");
    let foot = h.state().probe.iter().find(|p| p.0 == "footer").unwrap().2;
    assert!(r.max.y <= foot.min.y, "{r:?} above the footer {foot:?}");
}

/// T13c in the window: stale and failure texts on the cards, the count in the footer.
#[test]
fn t13c_stale_labels_and_footer_count() {
    let (mut h, _) = fixture_with(normal(), 1.0, |s| {
        let mut m = (*s.model).clone();
        for (id, a) in [
            ("codex-acc1", AttemptStatus::Timeout),
            ("codex-acc2", AttemptStatus::Malformed),
            ("codex-acc3", AttemptStatus::AuthFailure),
        ] {
            let u = m.units.iter_mut().find(|u| u.unit == id).unwrap();
            u.row.as_mut().unwrap().attempt_status = Some(a);
        }
        s.model = std::sync::Arc::new(m);
    });
    // Three here and the fixture's own signed-out account.
    h.get_by_label_contains("4 reads failed");
    h.get_by_label_contains("acc1 Studio chính, 5h 75%, weekly 54%, Read failed: timeout");
    h.get_by_label_contains("Read failed: malformed response");
    let b = h.state().board().unwrap();
    for c in &b.cards {
        if ["codex-acc1", "codex-acc2", "codex-acc3"].contains(&c.id.as_str()) {
            assert!(!c.recommended && !c.focused().view.fresh, "{}", c.id);
        }
    }
    shot(&mut h, "state-failed-reads");
}

/// T14 in the window: impatient clicks on Refresh; the engine reads each account once at a time
/// (counted by the fakes), and the button works again afterwards.
#[test]
fn t14_rapid_refresh_clicks() {
    let lab = Lab::new();
    let mut homes = vec![];
    {
        let (_w, store) = lab.writer();
        for n in 1..=3 {
            let c = Cx::new(n, (20.0, 3), (30.0, 90));
            let mut s = c.scenario();
            s["latency"] = serde_json::json!({ "dist": "fixed", "ms": 300 });
            s["latencyOn"] = serde_json::json!("account/rateLimits/read");
            homes.push(lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &s));
        }
    }
    let mut h = window(lab.cfg.clone(), Box::new(engine(&lab)), normal(), 1.0);
    wait_app(&mut h, "the window", 20, |h| h.state().board().is_some());
    for _ in 0..15 {
        h.get_by_label("Refresh").click();
        h.run_ok();
    }
    wait_app(&mut h, "all reads", 30, |h| {
        let s = h.state().backend.snapshot();
        // The drawn frame too: no card may stay on "Reading…".
        let drawn = &h.state().board().unwrap().cards;
        s.in_flight.is_empty()
            && s.model.units.iter().filter(|u| u.row.is_some()).count() >= 3
            && drawn.iter().all(|c| !c.refreshing)
    });
    // The clicks collapsed: at most the first read and one that followed it.
    for x in &homes {
        let n = starts(x, "fake-codex.log");
        assert!((1..=3).contains(&n), "{n} reads for {x:?}");
    }
    let before = starts(&homes[0], "fake-codex.log");
    h.get_by_label("Refresh").click();
    wait_app(&mut h, "one more read", 20, |_| {
        starts(&homes[0], "fake-codex.log") > before
    });
}

/// T19: 120 rounds of opening a card menu, moving to another card, Esc, a click outside and
/// close. No panic, no command nobody asked for, and never one for the previous card.
#[test]
fn t19_menu_cycles_never_act_on_the_previous_card() {
    let (mut h, b) = fixture(vec2(1250.0, 824.0), 1.0);
    let labels = ["acc1", "acc2", "acc3", "acc4", "acc5", "acc6", "acc7"];
    for i in 0..120 {
        let (one, two) = (labels[i % 7], labels[(i + 3) % 7]);
        h.get_by_label(&format!("Menu for {one}")).click();
        h.run();
        assert!(Popup::is_any_open(&h.ctx), "round {i}: open");
        match i % 4 {
            0 => {
                // Straight to another card's menu, and use it. A user cannot click a button the
                // open menu covers (M5 made the menu taller): they close the menu first.
                let target = h.get_by_label(&format!("Menu for {two}")).rect().center();
                let covered = h
                    .query_by_label("Manage all…")
                    .map(|n| n.rect())
                    .into_iter()
                    .chain(
                        ["Pin", "Unpin", "Copy email", "Re-login…", "Hide…"]
                            .iter()
                            .filter_map(|l| h.query_by_label(l).map(|n| n.rect())),
                    )
                    .reduce(|a, b| a.union(b))
                    .is_some_and(|r| r.expand(12.0).contains(target));
                if covered {
                    h.key_press(Key::Escape);
                    h.run();
                }
                h.get_by_label(&format!("Menu for {two}")).click();
                h.run();
                if h.query_by_label("Manage all…").is_none() {
                    // The first click only closed the old menu.
                    h.get_by_label(&format!("Menu for {two}")).click();
                    h.run();
                }
                let id = format!("codex-{two}");
                let was = h
                    .state()
                    .board()
                    .unwrap()
                    .cards
                    .iter()
                    .any(|c| c.id == id && c.pinned);
                h.get_by_label(if was { "Unpin" } else { "Pin" }).click();
                h.run();
                let c = h.state().board().unwrap().cards.iter().find(|c| c.id == id);
                assert_eq!(c.unwrap().pinned, !was, "round {i}: {two}");
                let sent = b.sent();
                assert_eq!(sent.len(), 1, "round {i}: {sent:?}");
            }
            1 => {
                h.key_press(Key::Escape);
                h.run();
            }
            2 => {
                h.get_by_label("Search").click();
                h.run();
            }
            _ => {
                h.get_by_label("Rename F2").click();
                h.run();
                h.get_by_label(&format!("Rename {one}"));
                h.get_by_label("Cancel").click();
                h.run();
                assert!(!h.state().dialog_open(), "round {i}");
            }
        }
        assert!(!Popup::is_any_open(&h.ctx), "round {i}: closed");
        assert!(b.sent().is_empty(), "round {i}: no unasked command");
    }
}

/// A button pressed with the mouse, by a screen reader, or with the keyboard.
fn press(h: &mut H, label: &str, how: &str) {
    match how {
        "mouse" => h.get_by_label(label).click(),
        "screen reader" => h.get_by_label(label).click_accesskit(),
        _ => {
            h.get_by_label(label).focus();
            h.run();
            h.key_press(if how == "Enter" {
                Key::Enter
            } else {
                Key::Space
            });
        }
    }
    h.run();
}

const PRESSES: [&str; 4] = ["mouse", "screen reader", "Enter", "Space"];

/// A choice closes the card menu however it is pressed: egui itself closes it only for the mouse.
#[test]
fn a_choice_closes_the_card_menu_for_every_way_to_press() {
    for how in PRESSES {
        for item in [
            "Pin",
            "Copy email",
            "Rename F2",
            "Re-login…",
            "Auto-switch",
            "Turn wake on",
            "Hide…",
            "Manage all…",
            "Delete…",
        ] {
            let (mut h, _) = fixture(normal(), 1.0);
            press(&mut h, "Menu for acc2", how);
            assert!(Popup::is_any_open(&h.ctx), "{how}, {item}: open");
            press(&mut h, item, how);
            assert!(!Popup::is_any_open(&h.ctx), "{how}, {item}: closed");
        }
        // The dialog has the window to itself, and the next press opens the menu again.
        let (mut h, _) = fixture(normal(), 1.0);
        press(&mut h, "Menu for acc2", how);
        press(&mut h, "Delete…", how);
        h.get_by_label("Delete account");
        press(&mut h, "Cancel", how);
        press(&mut h, "Menu for acc2", how);
        h.get_by_label("Delete…");
    }
}

/// The menu opens again after a choice and a cancelled dialog, whatever mix of ways was used.
#[test]
fn the_card_menu_opens_again_after_a_cancelled_dialog() {
    for choose in PRESSES {
        for cancel in PRESSES {
            let (mut h, _) = fixture(normal(), 1.0);
            press(&mut h, "Menu for acc2", "mouse");
            press(&mut h, "Delete…", choose);
            press(&mut h, "Cancel", cancel);
            press(&mut h, "Menu for acc2", "mouse");
            assert!(Popup::is_any_open(&h.ctx), "{choose}, {cancel}: open again");
        }
    }
}

/// The same for the *Accounts…* menu of a narrow window; the choice opens its dialog.
#[test]
fn a_choice_closes_the_accounts_menu_for_every_way_to_press() {
    for how in PRESSES {
        for item in ["Manage…", "Register existing…", "Add…"] {
            let (mut h, _) = fixture_with(vec2(650.0, 520.0), 1.0, |s| {
                s.settings.tab = "antigravity".into();
            });
            press(&mut h, "Accounts…", how);
            assert!(Popup::is_any_open(&h.ctx), "{how}, {item}: open");
            press(&mut h, item, how);
            assert!(!Popup::is_any_open(&h.ctx), "{how}, {item}: closed");
            assert!(h.state().dialog_open(), "{how}, {item}: dialog");
        }
    }
}
/// Manage pauses scheduling while it is open, lists the hidden account and restores it.
#[test]
fn t14_manage_pauses_and_restores_hidden() {
    let (mut h, b) = fixture(normal(), 1.0);
    h.get_by_label("Menu for acc1").click();
    h.run();
    h.get_by_label("Manage all…").click();
    h.run();
    h.step();
    assert_eq!(b.sent(), ["Pause(true)"]);
    shot(&mut h, "dialog-manage");
    h.get_by_label("Hidden only").click();
    h.run();
    h.get_by_label("Restore").click();
    h.run();
    assert_eq!(b.sent(), ["SetHidden(\"codex-acc8\", false)"]);
    h.get_by_label("Close").click();
    h.run();
    h.step();
    assert_eq!(b.sent(), ["Pause(false)"]);
}

/// §6.7: the blocked activation, recovery, and the R6 choice, each with its own command.
#[test]
fn blocked_recovery_and_r6_screens() {
    let (mut h, b) = fixture_with(normal(), 1.0, |s| {
        s.mode = Mode::Blocked {
            reason: "verification failed".into(),
            to: "0.2.0".into(),
        };
    });
    h.get_by_label_contains("Activation of 0.2.0 is blocked");
    shot(&mut h, "state-activation-blocked");
    h.key_press(Key::F5);
    h.run();
    assert!(b.sent().is_empty(), "nothing is read while blocked");
    h.get_by_label("Resume activation").click();
    h.run();
    assert_eq!(b.sent(), ["ResumeActivation"]);

    b.edit(|s| s.mode = Mode::RecoveryRequired("state.db is damaged.".into()));
    h.run();
    assert!(h.state().board().is_none(), "no values and no badge");
    shot(&mut h, "state-recovery-required");
    h.get_by_label("Start recovery").click();
    h.run();
    assert_eq!(b.sent(), ["StartRecovery"]);

    let file = "state-100-20261222T101500Z.db".to_string();
    b.edit(|s| {
        s.mode = Mode::Choose {
            classification: Classification::Unreadable,
            backups: vec![file.clone()],
        };
    });
    h.run();
    shot(&mut h, "state-recovery-choice");
    // Merge-forward needs a readable database.
    h.get_by_label("Restore it and keep newer changes").click();
    h.run();
    assert!(b.sent().is_empty());
    h.get_by_label("Restore only this backup").click();
    h.run();
    let sent = b.sent();
    assert!(
        sent[0].contains("BackupOnly") && sent[0].contains(&file),
        "{sent:?}"
    );
    b.edit(|s| {
        s.mode = Mode::Choose {
            classification: Classification::Unreadable,
            backups: vec![],
        };
    });
    h.run();
    h.get_by_label("Start empty").click();
    h.run();
    assert!(b.sent()[0].contains("Empty"));
}

/// T57: the screen names the file, and Start over is there only while nothing was deleted.
#[test]
fn t57_blocked_recovery_offers_try_again_and_start_over() {
    let blocked = |step, files: &[&str], start_over| {
        Mode::RecoveryBlocked(Blocked {
            evidence: None,
            rebuild: false,
            reason: "state.db changed after the manifest".into(),
            step,
            files: files.iter().map(|f| f.to_string()).collect(),
            start_over,
        })
    };
    let (mut h, b) = fixture_with(normal(), 1.0, |s| {
        s.mode = blocked(RStep::R4, &["state.db"], true);
    });
    h.get_by_label_contains("Another program wrote state.db in");
    shot(&mut h, "state-recovery-blocked");
    h.key_press(Key::F5);
    h.run();
    assert!(b.sent().is_empty(), "nothing happens without a click");
    h.get_by_label("Try again").click();
    h.run();
    assert_eq!(b.sent(), ["LeaveBlockedRecovery(TryAgain)"]);
    h.get_by_label("Start over").click();
    h.run();
    assert_eq!(b.sent(), ["LeaveBlockedRecovery(StartOver)"]);

    b.edit(|s| s.mode = blocked(RStep::R3, &["state.db-wal"], true));
    h.run();
    h.get_by_label_contains("Changed or missing in");
    b.edit(|s| s.mode = blocked(RStep::R7a, &[], false));
    h.run();
    h.get_by_label_contains("choose another backup");
    assert!(h.query_by_label("Start over").is_none());
    h.get_by_label("Try again");
}

/// T62: the screens of an old recovery and of lost evidence. Nothing happens without a click, and
/// *Go on without the lost state* says what is given up.
#[test]
fn t62_takeover_screens() {
    use aq_store::journal::{Gone, GoneFile};
    use aq_store::recovery::OldLive;
    let (mut h, b) = fixture_with(normal(), 1.0, |s| {
        s.mode = Mode::OldRecovery(OldLive::Recognised);
    });
    h.get_by_label_contains("is recognised");
    shot(&mut h, "state-recovery-old");
    h.key_press(Key::F5);
    h.run();
    assert!(b.sent().is_empty(), "nothing happens without a click");
    assert!(h.query_by_label("Try again").is_none());
    assert!(h.query_by_label("Start over").is_none());
    b.edit(|s| s.mode = Mode::OldRecovery(OldLive::NotRecognised));
    h.run();
    h.get_by_label_contains("not recognised");
    h.get_by_label("Rebuild from the saved copies").click();
    h.run();
    assert_eq!(b.sent(), ["LeaveBlockedRecovery(Rebuild)"]);

    let blocked = |evidence, rebuild, start_over| {
        Mode::RecoveryBlocked(Blocked {
            evidence,
            rebuild,
            reason: "evidence missing".into(),
            step: if rebuild { RStep::R10 } else { RStep::R5 },
            files: vec![],
            start_over,
        })
    };
    let gone = |name: &str, reason| GoneFile {
        name: name.into(),
        reason,
    };
    b.edit(|s| {
        s.mode = blocked(
            Some(vec![
                gone("state.db", Gone::Changed),
                gone("state.db-wal", Gone::Missing),
            ]),
            false,
            false,
        );
    });
    h.run();
    h.get_by_label_contains("state.db (changed), state.db-wal (missing)");
    h.get_by_label_contains("gives up everything that only the lost state knew");
    shot(&mut h, "state-recovery-evidence");
    assert!(h.query_by_label("Start over").is_none());
    h.get_by_label("Try again");
    h.get_by_label("Go on without the lost state").click();
    h.run();
    assert_eq!(b.sent(), ["LeaveBlockedRecovery(WithoutLost)"]);
    // The files are back: nothing needs to be given up.
    b.edit(|s| s.mode = blocked(Some(vec![]), false, true));
    h.run();
    assert!(h.query_by_label("Go on without the lost state").is_none());
    h.get_by_label("Start over");
    b.edit(|s| s.mode = blocked(None, true, false));
    h.run();
    h.get_by_label("Rebuild from the saved copies").click();
    h.run();
    assert_eq!(b.sent(), ["LeaveBlockedRecovery(Rebuild)"]);
}

/// Every empty state looks different, and so do the flows of Register and Add.
#[test]
fn empty_states_and_account_flows() {
    let (mut h, b) = fixture_with(normal(), 1.0, |s| {
        // The default login answered that nobody is signed in, and there is no other account.
        let mut m = (*s.model).clone();
        m.units
            .retain(|u| u.kind == aq_core::model::ProfileKind::Desktop);
        for u in &mut m.units {
            u.info.identity = None;
            u.identity = None;
            if let Some(r) = &mut u.row {
                r.attempt_status = Some(AttemptStatus::AuthFailure);
                r.values = None;
            }
        }
        s.model = std::sync::Arc::new(m);
    });
    h.get_by_label("Not signed in");
    shot(&mut h, "state-not-signed-in");
    h.get_by_label("Register existing…").click();
    h.run();
    h.get_by_label("Folder").click();
    h.run();
    h.get_by_label("Folder").type_text(r"D:\logins\second");
    h.run();
    shot(&mut h, "dialog-register");
    h.get_by_label("Register").click();
    h.run();
    let sent = b.sent();
    assert!(
        sent.iter().any(|s| s.starts_with("Register(Codex")),
        "{sent:?}"
    );
    b.edit(|s| s.flow = Flow::Running(FlowKind::Add, Provider::Codex));
    for _ in 0..3 {
        h.step(); // the spinner never settles
    }
    shot(&mut h, "dialog-add-waiting");
    h.get_by_label("Cancel").click();
    h.step();
    h.step();
    assert_eq!(b.sent().last().unwrap(), "CancelFlow");
    b.edit(|s| {
        s.flow = Flow::Failed(FlowKind::Add, FlowError::NoLogin);
    });
    h.run();
    h.get_by_label("Nothing was added");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(b.sent(), ["DismissFlow"]);
}

/// PLAN targets: searching 30 cards, 95% of redraws within 50 ms, and no CLI call while typing.
#[test]
fn v9_search_redraws_on_30_cards() {
    let (mut h, b) = fixture_with(normal(), 1.0, |s| {
        let mut m = (*s.model).clone();
        let base = m
            .units
            .iter()
            .find(|u| u.unit == "codex-acc1")
            .unwrap()
            .clone();
        for n in 20..37 {
            let mut u = base.clone();
            u.unit = format!("codex-acc{n}");
            u.label = format!("acc{n}");
            if let Some(a) = &mut u.account {
                a.id = u.unit.clone();
                a.label = u.label.clone();
                a.nickname = Some(format!("Thẻ số {n}"));
            }
            m.units.push(u);
        }
        s.model = std::sync::Arc::new(m);
    });
    assert_eq!(ids(&h).len(), 30);
    let mut times = vec![];
    for _ in 0..12 {
        for c in ["t", "h", "ẻ", " ", "s"] {
            h.key_press_modifiers(CTRL, Key::F);
            h.step();
            h.get_by_label("Search").type_text(c);
            let t = std::time::Instant::now();
            h.step();
            times.push(t.elapsed());
        }
        h.key_press(Key::Escape);
        h.run();
    }
    times.sort();
    let p95 = times[times.len() * 95 / 100];
    println!("search redraw p95 {p95:?} over {}", times.len());
    assert!(p95 <= Duration::from_millis(50), "{p95:?}");
    assert!(b.sent().is_empty());
}

/// T54 in the window: on an `agy` version without isolation the tab offers only Refresh and names
/// the version; on an isolated one Register is there, and from M5 (T56) Add and Manage too.
#[test]
fn t54_antigravity_tab_actions_follow_the_version() {
    for (version, register) in [(AGY_SHARED, false), (AGY_ISOLATED, true)] {
        let (mut h, _) = fixture_with(normal(), 1.0, |s| {
            s.settings.tab = "antigravity".into();
            s.versions.insert(Provider::Antigravity, version.into());
        });
        h.get_by_label("Refresh");
        assert_eq!(h.query_by_label("Register existing…").is_some(), register);
        assert_eq!(h.query_by_label("Add…").is_some(), register);
        assert_eq!(h.query_by_label("Manage…").is_some(), register);
        let text = format!("agy {version} keeps one login");
        assert_eq!(h.query_by_label_contains(&text).is_some(), !register);
        shot(&mut h, &format!("antigravity-tab-agy-{version}"));
    }
}

/// T54, A2: a version missing from the matrix has not passed V10. The tab still offers only
/// Refresh, but the banner says the version is unverified rather than that it shares one login.
#[test]
fn t54_unknown_agy_version_banner_says_unverified() {
    let version = "9.9.9";
    let (h, _) = fixture_with(normal(), 1.0, |s| {
        s.settings.tab = "antigravity".into();
        s.versions.insert(Provider::Antigravity, version.into());
    });
    assert!(h.query_by_label("Register existing…").is_none());
    assert!(h.query_by_label("Add…").is_none());
    let unverified = format!("agy {version} is not yet verified to keep logins apart");
    assert!(h.query_by_label_contains(&unverified).is_some());
    assert!(
        h.query_by_label_contains(&format!("agy {version} keeps one login"))
            .is_none()
    );
}
