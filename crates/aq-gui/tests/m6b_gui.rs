//! M6b in the window: "Wake paused: <reason>" on the card, the dialog that turns a paused wake on
//! again and defaults to No (SPEC §5.6 W8), the opt-in only where the version starts windows, and
//! the `disabled` note of an Antigravity 5h bucket (D7).

mod common;

use aq_app::engine::Snapshot;
use aq_app::testkit::GEMINI;
use aq_core::wake::{SuspendReason, reenable_dialog_text};
use aq_providers::capabilities::{Cli, Matrix};
use common::*;
use eframe::egui::Key;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::sync::Arc;

const ID: &str = "codex-acc2";

fn menu(h: &mut H, label: &str) {
    h.get_by_label(&format!("Menu for {label}")).click();
    h.run();
}

/// Wake on for codex 0.179.0, whatever the shipped matrix says.
fn wake_on(s: &mut Snapshot) {
    let mut m = Matrix::builtin();
    for e in &mut m.entries {
        if e.cli == Cli::Codex && e.version == "0.179.0" {
            (e.idle, e.wake) = (true, true);
            e.wake_model = Some("m".into());
            e.wake_completion_signal = Some(json!({ "exitCode": 0, "finalMessagePrefix": "" }));
        }
    }
    s.matrix = Arc::new(m);
}

fn paused(s: &mut Snapshot, reason: &str) {
    wake_on(s);
    let m = Arc::make_mut(&mut s.model);
    let u = m.units.iter_mut().find(|u| u.unit == ID).unwrap();
    u.opted_in_wake = true;
    let g = u.wake_gate.as_mut().expect("a managed account has a gate");
    g.state = "suspended".into();
    g.suspend_reason = Some(reason.into());
}

#[test]
fn m6b_the_wake_item_follows_the_matrix() {
    // The shipped matrix: codex 0.179.0 passed V3 and V4 (D62).
    let (mut h, _b) = fixture(normal(), 1.0);
    menu(&mut h, "acc2");
    assert!(h.query_by_label("Turn wake on").is_some());
    // The same version without wake.
    let (mut h, _b) = fixture_with(normal(), 1.0, |s| {
        let mut m = Matrix::builtin();
        m.entries.iter_mut().for_each(|e| e.wake = false);
        s.matrix = Arc::new(m);
    });
    menu(&mut h, "acc2");
    assert!(h.query_by_label("Hide…").is_some());
    assert!(h.query_by_label_contains("wake").is_none());
}

#[test]
fn m6b_the_opt_in_is_one_command_and_only_for_managed_accounts() {
    let (mut h, b) = fixture_with(normal(), 1.0, wake_on);
    menu(&mut h, "Ext 2");
    assert!(h.query_by_label_contains("wake").is_none());
    let (mut h2, b2) = fixture_with(normal(), 1.0, wake_on);
    drop((h, b));
    menu(&mut h2, "acc2");
    h2.get_by_label("Turn wake on").click();
    h2.run();
    h2.step();
    assert_eq!(b2.sent(), ["SetWake(\"codex-acc2\", true)"]);
}

#[test]
fn t34_12_the_dialog_defaults_to_no() {
    let text = reenable_dialog_text(SuspendReason::UnresolvedOutcome);
    let open = || {
        let (mut h, b) = fixture_with(normal(), 1.0, |s| paused(s, "unresolved_outcome"));
        // The card says it.
        assert!(
            h.query_by_label_contains("Wake paused: outcome unknown")
                .is_some()
        );
        menu(&mut h, "acc2");
        h.get_by_label("Resume wake…").click();
        h.run();
        h.step();
        assert_eq!(b.sent(), ["Pause(true)"]);
        h.get_by_label("Turn wake on again for acc2?");
        h.get_by_label(text);
        (h, b)
    };
    let answer = |h: &mut H, b: &Fixed| {
        h.run();
        h.step();
        b.sent()
    };
    let no = ["ReenableWake(\"codex-acc2\", false)", "Pause(false)"];
    // Enter answers No, so does Escape.
    for key in [Key::Enter, Key::Escape] {
        let (mut h, b) = open();
        h.key_press(key);
        assert_eq!(answer(&mut h, &b), no, "{key:?}");
    }
    let (mut h, b) = open();
    shot(&mut h, "m6b-dialog-wake");
    h.get_by_label("Yes, turn wake on").click();
    assert_eq!(
        answer(&mut h, &b),
        ["ReenableWake(\"codex-acc2\", true)", "Pause(false)"]
    );
}

#[test]
fn m6b_the_longest_pause_text_fits_the_card() {
    for scale in [1.0, 1.5] {
        let (mut h, _b) = fixture_with(normal(), scale, |s| paused(s, "provider_contradiction"));
        let p = &h.state().probe;
        let of = |what: &str| {
            p.iter()
                .find(|(o, w, _)| o == ID && w == what)
                .map(|(_, _, r)| *r)
                .unwrap_or_else(|| panic!("{what} not drawn"))
        };
        let (wake, status, week) = (of(" wake"), of(" status"), of(" weekly time"));
        assert!(!wake.intersects(status) && !wake.intersects(week));
        assert!(card_rect(&h, ID).unwrap().contains_rect(wake));
        shot(&mut h, &format!("m6b-card-paused-{scale}"));
    }
}

#[test]
fn t27_the_disabled_bucket_keeps_its_value_and_gets_a_note() {
    let (mut h, _b) = fixture_with(normal(), 1.0, |s| {
        s.settings.tab = "antigravity".into();
        let m = Arc::make_mut(&mut s.model);
        let u = m
            .units
            .iter_mut()
            .find(|u| u.unit == "agy-ext1" && u.grp == GEMINI)
            .unwrap();
        u.info.five_hour_disabled = true;
    });
    assert!(
        h.query_by_label_contains("5h 75%")
            .is_some_and(|n| format!("{n:?}").contains("marked disabled"))
    );
    shot(&mut h, "m6b-agy-disabled");
}
