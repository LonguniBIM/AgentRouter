//! D40 in the window: "Auto-switch" in the card menu, the "Route `codex` through AI Quota"
//! switch in Settings, and the note that auto-switch needs auto-refresh (D56).

mod common;

use aq_app::engine::{Cmd, ShimView, Snapshot};
use aq_app::testkit::wait_for;
use aq_shim::path_entry::{Memory, PathStore};
use aq_shim::setup::Status;
use common::*;
use eframe::egui::{accesskit::Toggled, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::PathBuf;
use std::sync::Arc;

const ID: &str = "codex-acc2";
const SWITCH: &str = "Route `codex` through AI Quota";
const NEEDS_REFRESH: &str = "Auto-switch needs auto-refresh";

fn menu(h: &mut H, label: &str) {
    h.get_by_label(&format!("Menu for {label}")).click();
    h.run();
}

fn opted_in(s: &mut Snapshot) {
    let m = Arc::make_mut(&mut s.model);
    m.units
        .iter_mut()
        .find(|u| u.unit == ID)
        .unwrap()
        .opted_in_auto_switch = true;
}

fn view(present: bool, first: bool, shim_present: bool) -> ShimView {
    ShimView {
        status: Status {
            entry: PathBuf::from(r"C:\Data\AI-Quota\bin"),
            first,
            present,
            shim_present,
            real: None,
        },
        busy: false,
        last: None,
    }
}

fn checked(h: &H, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True)
}

fn disabled(h: &H, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn m6a_d40_auto_switch_is_offered_for_managed_codex_only() {
    for (label, offered) in [("acc2", true), ("Ext 2", false)] {
        let (mut h, _b) = fixture(normal(), 1.0);
        menu(&mut h, label);
        assert_eq!(
            h.query_by_label("Auto-switch").is_some(),
            offered,
            "{label}"
        );
    }
    let (mut h, _b) = fixture_with(normal(), 1.0, |s| s.settings.tab = "antigravity".into());
    menu(&mut h, "Ext 1");
    assert!(h.query_by_label("Hide…").is_some());
    assert!(h.query_by_label("Auto-switch").is_none());
}

#[test]
fn m6a_d40_auto_switch_sends_one_command_each_way() {
    let (mut h, b) = fixture(normal(), 1.0);
    menu(&mut h, "acc2");
    assert!(!checked(&h, "Auto-switch"));
    shot(&mut h, "m6a-menu-auto-switch");
    h.get_by_label("Auto-switch").click();
    h.run();
    h.step();
    assert_eq!(b.sent(), ["SetAutoSwitch(\"codex-acc2\", true)"]);

    let (mut h, b) = fixture_with(normal(), 1.0, opted_in);
    menu(&mut h, "acc2");
    assert!(checked(&h, "Auto-switch"));
    h.get_by_label("Auto-switch").click();
    h.run();
    h.step();
    assert_eq!(b.sent(), ["SetAutoSwitch(\"codex-acc2\", false)"]);
}

#[test]
fn m6a_d56_the_window_says_auto_switch_needs_auto_refresh() {
    let off = |s: &mut Snapshot| s.settings.auto_refresh = false;
    // Auto-refresh off with nothing opted in: nothing to say.
    let (h, _b) = fixture_with(normal(), 1.0, off);
    assert!(h.query_by_label_contains(NEEDS_REFRESH).is_none());
    let (h, _b) = fixture_with(normal(), 1.0, opted_in);
    assert!(h.query_by_label_contains(NEEDS_REFRESH).is_none());
    let (mut h, _b) = fixture_with(normal(), 1.0, |s| {
        opted_in(s);
        off(s);
    });
    assert!(h.query_by_label_contains(NEEDS_REFRESH).is_some());
    shot(&mut h, "m6a-banner-auto-refresh");
}

#[test]
fn m6a_d40_settings_shows_status_and_sends_the_switch() {
    let (mut h, b) = fixture_with(normal(), 1.0, |s| s.shim = Some(view(false, false, true)));
    h.get_by_label("Settings…").click();
    h.run();
    h.step();
    assert_eq!(
        b.sent(),
        ["ShimStatus"],
        "Settings does not pause scheduling"
    );
    assert!(!checked(&h, SWITCH));
    h.get_by_label("First in PATH: no");
    h.get_by_label("Shim present: yes");
    h.get_by_label("Real codex: not set");
    shot(&mut h, "m6a-dialog-settings");
    h.get_by_label(SWITCH).click();
    h.run();
    h.step();
    assert_eq!(b.sent(), ["ShimRoute(true)"]);
    h.get_by_label("Settings");

    // While it runs, no second click; then what it said.
    b.edit(|s| s.shim.as_mut().unwrap().busy = true);
    h.step();
    assert!(disabled(&h, SWITCH));
    b.edit(|s| {
        let mut v = view(false, false, true);
        v.last = Some(Err("no codex.exe was found".into()));
        s.shim = Some(v);
    });
    h.run();
    h.get_by_label("Not changed: no codex.exe was found");
    h.get_by_label("Close").click();
    h.run();
    assert!(h.query_by_label(SWITCH).is_none());
}

#[test]
fn m6a_d40_settings_without_the_shim_or_behind_another_entry() {
    let open = |v: ShimView| {
        let (mut h, b) = fixture_with(normal(), 1.0, |s| s.shim = Some(v));
        h.get_by_label("Settings…").click();
        h.run();
        b.sent();
        (h, b)
    };
    let (h, _b) = open(view(false, false, false));
    assert!(disabled(&h, SWITCH));
    h.get_by_label_contains("does not include the shim");
    // Still in PATH behind another entry: on, says so, and can be turned off.
    let (mut h, b) = open(view(true, false, true));
    assert!(checked(&h, SWITCH));
    h.get_by_label_contains("Another PATH entry comes first");
    h.get_by_label(SWITCH).click();
    h.run();
    h.step();
    assert_eq!(b.sent(), ["ShimRoute(false)"]);
}

/// The window on the real engine and the fakes, clicked through: the account opts in in the
/// store, and the User PATH (in memory) gains and loses the entry.
#[test]
fn m6a_d40_both_switches_end_to_end_on_fakes() {
    use aq_app::testkit::Lab;
    let mut lab = Lab::new();
    let path = Arc::new(Memory::default());
    lab.cfg.user_path = path.clone();
    lab.seed_dashboard();
    let bin = lab.cfg.root.bin_dir();
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex.exe"), b"the shim").unwrap();
    let e = engine(&lab);
    wait_for("the first read", 60, || settled(&e.snapshot()));
    let mut h = window(lab.cfg.clone(), Box::new(e), vec2(958.0, 824.0), 1.0);
    let opted = |h: &H| {
        h.state()
            .backend
            .snapshot()
            .model
            .units
            .iter()
            .any(|u| u.unit == ID && u.opted_in_auto_switch)
    };

    wait_app(&mut h, "cards", 30, |h| {
        h.query_by_label("Menu for acc2").is_some()
    });
    menu(&mut h, "acc2");
    h.get_by_label("Auto-switch").click();
    wait_app(&mut h, "opted in", 30, |h| opted(h));

    h.get_by_label("Settings…").click();
    wait_app(&mut h, "settings", 30, |h| {
        h.query_by_label(SWITCH).is_some()
    });
    h.get_by_label(SWITCH).click();
    wait_app(&mut h, "on", 30, |h| {
        h.query_by_label("First in PATH: yes").is_some()
    });
    assert!(
        path.read()
            .unwrap()
            .is_some_and(|v| v.text.starts_with(&*bin.to_string_lossy()))
    );
    shot(&mut h, "m6a-dialog-settings-on");

    h.get_by_label(SWITCH).click();
    wait_app(&mut h, "off", 30, |h| {
        h.query_by_label("First in PATH: no").is_some()
    });
    assert_eq!(path.read().unwrap().unwrap().text, "");
    h.state_mut().backend.send(Cmd::Quit);
    h.state_mut().backend.stop();
}
