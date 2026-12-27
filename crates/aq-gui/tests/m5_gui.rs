//! M5 in the window: Re-login and Hide in the card menu, the hide confirmation, the full Manage
//! window from the tab row (T18), and a sign-in link shown as text, never opened (T56).

mod common;

use aq_app::accounts::OldGenerations;
use aq_app::engine::{Flow, FlowKind};
use aq_app::inventory::FlowError;
use aq_core::model::Provider;
use common::*;
use egui_kittest::kittest::Queryable;

fn menu(h: &mut H, label: &str) {
    h.get_by_label(&format!("Menu for {label}")).click();
    h.run();
}

/// The card menu of a managed account offers Re-login and Hide; Hide asks first and says it only
/// hides; a registered card has Hide but no Re-login.
#[test]
fn t18_card_menu_hide_asks_and_only_hides() {
    let (mut h, b) = fixture(normal(), 1.0);
    menu(&mut h, "acc2");
    assert!(h.query_by_label("Re-login…").is_some());
    h.get_by_label("Hide…").click();
    h.run();
    h.step();
    assert_eq!(
        b.sent(),
        ["Pause(true)"],
        "a confirmation pauses scheduling"
    );
    h.get_by_label("Hide acc2?");
    assert!(h.query_by_label_contains("only hides the card").is_some());
    shot(&mut h, "m5-dialog-hide");
    h.get_by_label("Hide").click();
    h.run();
    h.step();
    assert_eq!(
        b.sent(),
        ["SetHidden(\"codex-acc2\", true)", "Pause(false)"]
    );

    menu(&mut h, "Ext 2");
    assert!(h.query_by_label("Hide…").is_some());
    assert!(
        h.query_by_label("Re-login…").is_none(),
        "a registered folder is the user's"
    );
}

/// Re-login from the card menu: a dialog, then one command. While a sign-in runs no other may
/// start, and its link is shown as text with a Copy button.
#[test]
fn t56_relogin_dialog_and_link_as_text() {
    let (mut h, b) = fixture(normal(), 1.0);
    menu(&mut h, "acc3");
    h.get_by_label("Re-login…").click();
    h.run();
    h.get_by_label("Re-login acc3");
    // D36: the dialog warns about a browser the CLI opens by itself.
    h.get_by_label_contains("open your browser by itself");
    shot(&mut h, "m5-dialog-relogin");
    h.get_by_label("Sign in").click();
    h.run();
    h.step();
    let sent = b.sent();
    assert!(
        sent.contains(&"Relogin(\"codex-acc3\")".to_string()),
        "{sent:?}"
    );

    let link = "https://accounts.google.com/o/oauth2/auth?state=abc";
    b.edit(|s| {
        s.flow = Flow::Running(FlowKind::Relogin, Provider::Antigravity);
        s.flow_link = Some(link.into());
    });
    for _ in 0..3 {
        h.step();
    }
    assert!(h.query_by_label("Sign-in link").is_some());
    assert_eq!(
        h.get_by_label("Sign-in link").value().as_deref(),
        Some(link)
    );
    shot(&mut h, "m5-flow-link");
    h.get_by_label("Copy link").click();
    h.step();
    h.step();
    assert!(
        b.sent().is_empty(),
        "copying sends nothing and opens nothing"
    );

    b.edit(|s| {
        s.flow = Flow::Failed(
            FlowKind::Relogin,
            FlowError::WrongAccount {
                label: "acc3".into(),
            },
        );
        s.flow_link = None;
    });
    h.run();
    h.get_by_label("The login was not renewed");
    assert!(
        h.query_by_label_contains("another account than acc3")
            .is_some()
    );
    b.edit(|s| {
        s.flow = Flow::Done {
            kind: FlowKind::Relogin,
            label: "acc3".into(),
        }
    });
    h.run();
    h.get_by_label("Login renewed");
}

/// T18 (window): Manage opens from the tab row, lists every account with Hide or Restore and, for
/// managed ones, Re-login; old generations are shown for information only, with no delete of their
/// own (deleting an account is T58).
#[test]
fn t18_manage_window_from_the_tab_row() {
    let (mut h, b) = fixture_with(normal(), 1.0, |s| {
        s.old_generations.insert(
            "codex-acc1".into(),
            OldGenerations {
                count: 2,
                bytes: 3 * 1024,
            },
        );
        s.kept_folders = vec![r"C:\data\profiles\codex\codex-acc9".into()];
    });
    h.get_by_label("Manage…").click();
    h.run();
    h.step();
    assert_eq!(b.sent(), ["Pause(true)"]);
    h.get_by_label("Manage accounts");
    assert!(
        h.query_by_label_contains("2 older login folders kept, 3 KB")
            .is_some()
    );
    assert!(h.query_by_label_contains("Delete older").is_none());
    // D75: a login folder without an account is listed by path, with Open folder only.
    assert!(h.query_by_label_contains(r"codex\codex-acc9").is_some());
    assert!(h.query_by_label("Open folder").is_some());
    assert!(h.query_all_by_label("Re-login…").count() >= 10);
    assert!(h.query_all_by_label("Hide…").count() >= 12);
    shot(&mut h, "m5-dialog-manage");
    h.get_by_label("Hidden only").click();
    h.run();
    h.get_by_label("Restore").click();
    h.run();
    assert_eq!(b.sent(), ["SetHidden(\"codex-acc8\", false)"]);
    h.get_by_label("Close").click();
    h.run();

    // Search, then Hide from Manage asks first, like the card menu.
    h.get_by_label("Manage…").click();
    h.run();
    h.get_by_label("Search accounts").focus();
    h.run();
    h.get_by_label("Search accounts").type_text("member4@");
    h.run();
    assert_eq!(
        h.query_all_by_label("Hide…").count(),
        1,
        "the search applies"
    );
    h.get_by_label("Hide…").click();
    h.run();
    h.get_by_label("Hide acc4?");
    assert!(h.query_by_label_contains("only hides the card").is_some());
}

/// At the minimum width the Antigravity tab row has no room for three buttons next to the model
/// toggle: Add, Register existing and Manage are in one Accounts menu (T06b stays overlap-free).
#[test]
fn t56_narrow_tab_row_keeps_add_in_a_menu() {
    let (mut h, _) = fixture_with(eframe::egui::vec2(650.0, 520.0), 1.0, |s| {
        s.settings.tab = "antigravity".into();
    });
    assert!(h.query_by_label("Add…").is_none());
    h.get_by_label("Accounts…").click();
    h.run();
    for l in ["Add…", "Register existing…", "Manage…"] {
        assert!(h.query_by_label(l).is_some(), "{l}");
    }
    h.get_by_label("Add…").click();
    h.run();
    h.get_by_label("Add an Antigravity account");
}
