//! M5b in the window (SPEC 5.12 §5.10, D68, D73): *Delete…* and *Remove from list…* are last in the
//! card menu and in Manage; the dialog says what goes and what stays, with Cancel as the default.

mod common;

use aq_app::engine::{Flow, FlowKind};
use aq_app::inventory::FlowError;
use aq_core::model::Provider;
use aq_gui::mask_email;
use aq_store::delete::{CleanupPending, LoginFolder, Refusal};
use common::*;
use eframe::egui::{Key, Pos2, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};

const ID: &str = "codex-acc2";

fn menu(h: &mut H, label: &str) {
    h.get_by_label(&format!("Menu for {label}")).click();
    h.run();
}

fn open(h: &mut H, card: &str, item: &str) {
    menu(h, card);
    h.get_by_label(item).click();
    h.run();
    h.step();
}

/// The fixture with the login folder of `ID` in the given state.
fn with_folder(folder: LoginFolder) -> (H, Fixed) {
    fixture_with(normal(), 1.0, move |s| {
        let m = std::sync::Arc::make_mut(&mut s.model);
        for u in m.units.iter_mut().filter(|u| u.unit == ID) {
            u.login_folder = folder.clone();
        }
    })
}

fn click_at(h: &mut H, p: Pos2) {
    h.hover_at(p);
    h.run();
    h.drag_at(p);
    h.run();
    h.drop_at(p);
    h.run();
}

fn is_open(h: &H) -> bool {
    h.query_by_label("This cannot be undone.").is_some()
}

#[test]
fn t58_the_item_is_last_in_the_menu() {
    for (tab, card, item, not) in [
        ("codex", "acc2", Some("Delete…"), "Remove from list…"),
        ("codex", "Ext 2", Some("Remove from list…"), "Delete…"),
        ("antigravity", "Ext 5", Some("Remove from list…"), "Delete…"),
        ("codex", "Desktop", None, "Delete…"),
    ] {
        let (mut h, _) = fixture_with(vec2(958.0, 1400.0), 1.0, |s| s.settings.tab = tab.into());
        menu(&mut h, card);
        assert!(h.query_by_label(not).is_none(), "{card}");
        match item {
            Some(i) => {
                let last = h.get_by_label(i).rect().top();
                let above = h.get_by_label("Manage all…").rect().top();
                assert!(last > above, "{card}: last in the menu");
            }
            None => {
                h.get_by_label("Manage all…");
                assert!(h.query_by_label("Remove from list…").is_none());
            }
        }
    }
}

/// What the dialog says about each kind of folder, and what its confirmation carries.
#[test]
fn t58_the_dialog_says_what_goes_and_what_stays() {
    for (folder, says, not) in [
        (
            LoginFolder::Proven,
            "deletes the login folder of this account",
            "login folder stays",
        ),
        (
            LoginFolder::Unproven,
            "The login folder stays",
            "deletes the login folder",
        ),
        (
            LoginFolder::Missing,
            "not on this PC any more",
            "deletes the login folder",
        ),
    ] {
        let goes = folder.deletable();
        let (mut h, b) = with_folder(folder);
        open(&mut h, "acc2", "Delete…");
        h.get_by_label("Delete Studio North?");
        assert!(is_open(&h));
        assert!(h.query_by_label_contains(says).is_some(), "{says}");
        assert!(h.query_by_label_contains(not).is_none(), "{not}");
        assert!(h.query_by_label_contains("close every codex").is_some());
        if goes {
            assert!(h.query_by_label_contains("does not sign you out").is_some());
            shot(&mut h, "m5b-dialog-delete");
        }
        // The address is masked: first character and domain.
        let s = b.0.snap.lock().unwrap().clone();
        let mail = s
            .model
            .units
            .iter()
            .find(|u| u.unit == ID)
            .and_then(|u| u.info.email.clone())
            .unwrap();
        assert!(h.query_by_label_contains(&mask_email(&mail)).is_some());
        assert!(h.query_by_label(&format!("acc2 · {mail}")).is_none());
        b.sent();
        h.get_by_label("Delete account").click();
        h.run();
        h.step();
        let sent = b.sent();
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(
            sent[0].starts_with("Delete(Confirmation { account: AccountRow { id: \"codex-acc2\"")
        );
        assert!(sent[0].contains(&format!("delete_folder: {goes}")));
        assert_eq!(sent[1], "Pause(false)");
        assert!(!is_open(&h));
    }

    // A registered account: its folder stays, and the button does not say "delete".
    let (mut h, b) = fixture(normal(), 1.0);
    open(&mut h, "Ext 2", "Remove from list…");
    h.get_by_label("Remove Ext 2 from the list?");
    assert!(
        h.query_by_label_contains("and the login in it stay as they are")
            .is_some()
    );
    assert!(h.query_by_label("Delete account").is_none());
    shot(&mut h, "m5b-dialog-remove");
    b.sent();
    h.get_by_label("Remove from list").click();
    h.run();
    assert!(b.sent()[0].contains("delete_folder: false"));
}

/// Cancel has the focus: Enter, Esc, a click outside and Cancel itself delete nothing.
#[test]
fn t58_cancel_is_the_default() {
    for how in ["cancel", "enter", "esc", "outside"] {
        let (mut h, b) = with_folder(LoginFolder::Proven);
        open(&mut h, "acc2", "Delete…");
        assert!(is_open(&h));
        assert!(
            h.get_by_label("Cancel").accesskit_node().is_focused(),
            "{how}"
        );
        b.sent();
        match how {
            "cancel" => h.get_by_label("Cancel").click(),
            "enter" => h.key_press(Key::Enter),
            "esc" => h.key_press(Key::Escape),
            _ => click_at(&mut h, pos2(5.0, 400.0)),
        }
        h.run();
        h.step();
        assert!(!is_open(&h), "{how}");
        assert_eq!(b.sent(), ["Pause(false)"], "{how}");
    }
}

/// Manage offers the same for every account, hidden ones too, and lists what a purge left.
#[test]
fn t58_manage_deletes_hidden_accounts_and_lists_a_pending_cleanup() {
    let (mut h, b) = fixture_with(normal(), 1.0, |s| {
        s.cleanup_pending = vec![CleanupPending {
            path: r"C:\data\profiles\codex\codex-acc9.purging-0123456789abcdef".into(),
            why: "it holds something else".into(),
        }];
    });
    h.get_by_label("Manage…").click();
    h.run();
    h.step();
    assert!(h.query_all_by_label("Delete…").count() >= 8);
    assert!(h.query_all_by_label("Remove from list…").count() >= 5);
    h.get_by_label("Cleanup pending");
    assert!(
        h.query_by_label_contains("purging-0123456789abcdef (it holds something else)")
            .is_some()
    );
    shot(&mut h, "m5b-manage");
    h.get_by_label("Hidden only").click();
    h.run();
    h.get_by_label("Delete…").click();
    h.run();
    h.get_by_label("Delete acc8?");
    b.sent();
    h.get_by_label("Delete account").click();
    h.run();
    assert!(b.sent()[0].contains("codex-acc8"));
}

/// While another flow runs, or the window is read-only, nothing can be deleted; the results.
#[test]
fn t58_when_it_is_offered_and_how_it_ends() {
    let (mut h, b) = fixture(normal(), 1.0);
    b.edit(|s| s.flow = Flow::Running(FlowKind::Delete, Provider::Codex));
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Deleting the account…");
    assert!(h.query_by_label("Cancel").is_none(), "it cannot be stopped");
    b.edit(|s| {
        s.flow = Flow::Failed(
            FlowKind::Delete,
            FlowError::NotDeleted(Refusal::InUse.text()),
        );
    });
    h.run();
    h.get_by_label("The account was not deleted");
    assert!(
        h.query_by_label_contains("is using its login folder")
            .is_some()
    );
    b.edit(|s| {
        s.flow = Flow::Done {
            kind: FlowKind::Delete,
            label: "acc2".into(),
        };
        s.cleanup_pending = vec![CleanupPending {
            path: "x".into(),
            why: "y".into(),
        }];
    });
    h.run();
    h.get_by_label("Account deleted");
    assert!(h.query_by_label_contains("Cleanup pending").is_some());
    b.sent();
    h.get_by_label("Close").click();
    h.run();
    assert_eq!(b.sent(), ["DismissFlow"]);

    b.edit(|s| {
        s.flow = Flow::Idle;
        s.mode = aq_app::engine::Mode::ReadOnly("another window".into());
    });
    h.run();
    menu(&mut h, "acc2");
    assert!(h.get_by_label("Delete…").accesskit_node().is_disabled());
}

#[test]
fn t58_masked_addresses() {
    assert_eq!(mask_email("person@example.invalid"), "p…@example.invalid");
    assert_eq!(mask_email("ấn@example.invalid"), "ấ…@example.invalid");
    assert_eq!(mask_email("nothing"), "n…");
    assert_eq!(mask_email(""), "…");
}
