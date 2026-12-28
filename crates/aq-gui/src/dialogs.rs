//! Dialogs and the recovery screens (SPEC §2, §5.2, §5.3, §5.8, §6.7).

use crate::app::{App, tab_name};
use crate::local;
use crate::theme;
use aq_app::engine::{Cmd, Flow, FlowKind, Mode};
use aq_app::inventory::FlowError;
use aq_app::model::Model;
use aq_core::model::{ProfileKind, Provider};
use aq_core::wake::{SuspendReason, reenable_dialog_text, suspend_text};
use aq_store::delete::{Confirmation, LoginFolder};
use aq_store::journal::{Branch, Choice, Classification, Gone, RStep};
use aq_store::recovery::{Leave, OldLive};
use eframe::egui::{self, Id, Key, Modal, RichText, ScrollArea, Ui};
use std::path::PathBuf;

/// Longest nickname, in characters (§2).
pub const NAME_MAX: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    None,
    Rename {
        id: String,
        label: String,
        text: String,
        first: bool,
    },
    Manage {
        search: String,
        hidden_only: bool,
    },
    Register {
        provider: Provider,
        path: String,
    },
    Add {
        provider: Provider,
    },
    /// The "Route `codex` through AI Quota" switch (D40).
    Settings,
    /// §5.4.
    Relogin {
        id: String,
        label: String,
    },
    /// §5.5: the confirmation says it only hides.
    Hide {
        id: String,
        label: String,
    },
    /// §5.10 (D73): deleting an account, or removing a registered folder from the list. Cancel is
    /// the default.
    Delete {
        shown: Box<Confirmation>,
        folder: LoginFolder,
        /// The name on the card, except one made from the address, which would show it.
        name: String,
        email: Option<String>,
        first: bool,
    },
    Acknowledge {
        id: String,
        label: String,
    },
    /// §5.6 W8: turning a paused wake on again. No is the default.
    ResumeWake {
        id: String,
        label: String,
        reason: SuspendReason,
        first: bool,
    },
}

impl Dialog {
    /// The question for the account `id` as the window shows it now. The answer carries exactly
    /// this, and the engine compares it with the account before it does anything.
    pub fn delete(m: &Model, id: &str) -> Option<Dialog> {
        let units = || m.units.iter().filter(|u| u.unit == id);
        let u = units().find(|u| u.account.is_some())?;
        let a = u.account.as_ref()?;
        Some(Dialog::Delete {
            shown: Box::new(Confirmation {
                account: a.clone(),
                delete_folder: u.login_folder.deletable(),
            }),
            folder: u.login_folder.clone(),
            name: a
                .nickname
                .clone()
                .or_else(|| units().find_map(|u| u.info.workspace.clone()))
                .unwrap_or_else(|| a.label.clone()),
            email: units().find_map(|u| u.info.email.as_deref().map(mask_email)),
            first: true,
        })
    }

    /// §6.2: scheduling pauses during confirmation, Manage and Acknowledge. (A login pauses it
    /// in the engine.)
    pub fn pauses(&self) -> bool {
        !matches!(
            self,
            Dialog::None | Dialog::Rename { .. } | Dialog::Settings
        )
    }
}

/// The first character, `…` and the domain.
pub fn mask_email(e: &str) -> String {
    let e = e.trim();
    let first: String = e.chars().take(1).collect();
    match e.rsplit_once('@') {
        Some((name, domain)) if !name.is_empty() => format!("{first}…@{domain}"),
        _ => format!("{first}…"),
    }
}

enum Then {
    Stay,
    Close,
    Send(Cmd),
    /// Sends it and leaves the dialog open.
    Keep(Cmd),
    /// Shows a folder in Explorer and leaves the dialog open.
    OpenFolder(PathBuf),
    /// Another dialog replaces this one.
    Open(Dialog),
}

fn modal(id: &'static str) -> Modal {
    Modal::new(Id::unique(id)).frame(
        egui::Frame::new()
            .fill(theme::PANEL)
            .stroke(egui::Stroke::new(1.0, theme::LINE))
            .corner_radius(10)
            .inner_margin(18),
    )
}

fn title(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).font(theme::strong(16.0)));
    ui.add_space(4.0);
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    flow(app, ctx);
    if app.dialog == Dialog::None {
        return;
    }
    if let Some(rx) = &app.picked {
        match rx.try_recv() {
            Ok(p) => {
                if let Dialog::Register { path, .. } = &mut app.dialog {
                    *path = p.to_string_lossy().into_owned();
                }
                app.picked = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => app.picked = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    let mut d = std::mem::replace(&mut app.dialog, Dialog::None);
    let r = modal("dialog").show(ctx, |ui| {
        ui.set_width(if matches!(d, Dialog::Manage { .. }) {
            520.0
        } else {
            400.0
        });
        match &mut d {
            Dialog::None => Then::Close,
            Dialog::Rename {
                id,
                label,
                text,
                first,
            } => rename(ui, id, label, text, first),
            Dialog::Manage {
                search,
                hidden_only,
            } => manage(app, ui, search, hidden_only),
            Dialog::Register { provider, path } => register(app, ui, *provider, path),
            Dialog::Add { provider } => add(ui, *provider),
            Dialog::Settings => settings(app, ui),
            Dialog::Relogin { id, label } => relogin(ui, id, label),
            Dialog::Hide { id, label } => hide(ui, id, label),
            Dialog::Delete {
                shown,
                folder,
                name,
                email,
                first,
            } => delete(ui, shown, folder, name, email.as_deref(), first),
            Dialog::Acknowledge { id, label } => acknowledge(ui, id, label),
            Dialog::ResumeWake {
                id,
                label,
                reason,
                first,
            } => resume_wake(ui, id, label, *reason, first),
        }
    });
    let outside = r.should_close();
    match r.inner {
        Then::Send(c) => app.backend.send(c),
        // Escape or a click outside in the same frame does not undo what was asked.
        Then::Keep(c) => {
            app.backend.send(c);
            app.dialog = d;
        }
        Then::OpenFolder(p) => {
            app.open_folder(&p);
            app.dialog = d;
        }
        Then::Open(next) => app.dialog = next,
        Then::Close => {}
        Then::Stay if outside => {
            // Closing the question is the default answer, and it is logged like it (W8).
            if let Dialog::ResumeWake { id, .. } = d {
                app.backend.send(Cmd::ReenableWake(id, false));
            }
        }
        Then::Stay => app.dialog = d,
    }
}

fn settings(app: &App, ui: &mut Ui) -> Then {
    title(ui, "Settings");
    let mut then = Then::Stay;
    let view = app.snap.shim.as_ref();
    let mut on = view.is_some_and(|v| v.status.present);
    // Without the shim in this build there is nothing to turn on; turning off always works.
    let usable = app.snap.writable()
        && view.is_some_and(|v| !v.busy && (v.status.shim_present || v.status.present));
    let toggle = ui.add_enabled(
        usable,
        egui::Checkbox::new(&mut on, "Route `codex` through AI Quota"),
    );
    if toggle.changed() {
        then = Then::Keep(Cmd::ShimRoute(on));
    }
    ui.label(
        RichText::new(
            "Puts AI Quota first in your User PATH, so that `codex` in a new terminal uses the \
             best account that has Auto-switch on. With none, it uses your own login.",
        )
        .small()
        .color(theme::MUTED),
    );
    ui.add_space(8.0);
    if let Some(v) = view {
        let s = &v.status;
        let yes = |b: bool| if b { "yes" } else { "no" };
        let real = s
            .real
            .as_ref()
            .map_or_else(|| "not set".into(), |p| p.display().to_string());
        for line in [
            format!("Version: {}", env!("CARGO_PKG_VERSION")),
            format!("Entry: {}", s.entry.display()),
            format!("First in PATH: {}", yes(s.first)),
            format!("Shim present: {}", yes(s.shim_present)),
            format!("Real codex: {real}"),
        ] {
            ui.label(RichText::new(line).small());
        }
        let amber = |ui: &mut Ui, t: &str| ui.label(RichText::new(t).color(theme::AMBER));
        if s.present && !s.first {
            amber(
                ui,
                "Another PATH entry comes first. Turn the switch off and on to move AI Quota to \
                 the front.",
            );
        }
        if !s.shim_present && !s.present {
            amber(ui, "This installation does not include the shim yet.");
        }
        if v.busy {
            ui.label("Working…");
        }
        match &v.last {
            Some(Ok(t)) => {
                ui.label(RichText::new(t).color(theme::GREEN));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(format!("Not changed: {e}")).color(theme::RED));
            }
            None => {}
        }
    }
    ui.add_space(8.0);
    if ui.button("Close").clicked() {
        then = Then::Close;
    }
    then
}

fn rename(ui: &mut Ui, id: &str, label: &str, text: &mut String, first: &mut bool) -> Then {
    title(ui, &format!("Rename {label}"));
    let edit = ui.add(
        egui::TextEdit::singleline(text)
            .char_limit(NAME_MAX)
            .hint_text("Default name")
            .desired_width(f32::INFINITY),
    );
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Name"));
    if std::mem::take(first) {
        edit.request_focus();
    }
    ui.label(
        RichText::new("Up to 60 characters. Leave it empty to restore the default name.")
            .small()
            .color(theme::MUTED),
    );
    ui.add_space(8.0);
    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let mut then = Then::Stay;
    ui.horizontal(|ui| {
        if ui.button("Save").clicked() || enter {
            // The bytes from the input method, untouched (§2 DR-011).
            let name = (!text.trim().is_empty()).then(|| text.clone());
            then = Then::Send(Cmd::Rename(id.to_string(), name));
        }
        if ui.button("Cancel").clicked() {
            then = Then::Close;
        }
    });
    then
}

fn manage(app: &App, ui: &mut Ui, search: &mut String, hidden_only: &mut bool) -> Then {
    title(ui, "Manage accounts");
    ui.horizontal(|ui| {
        let e = ui.add(
            egui::TextEdit::singleline(search)
                .hint_text("Search")
                .desired_width(240.0),
        );
        e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search accounts"));
        ui.checkbox(hidden_only, "Hidden only");
    });
    ui.add_space(6.0);
    let needle = search.trim().to_lowercase();
    let mut send = None;
    let mut open = None;
    let mut folder = None;
    let mut seen: Vec<&str> = Vec::new();
    ScrollArea::vertical()
        .max_height(320.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for u in &app.snap.model.units {
                let Some(a) = &u.account else { continue };
                if seen.contains(&u.unit.as_str()) || (*hidden_only && !a.hidden) {
                    continue;
                }
                seen.push(&u.unit);
                let name = a.nickname.clone().unwrap_or_else(|| a.label.clone());
                let email = u.info.email.clone().unwrap_or_default();
                if !format!("{name} {email} {}", a.label)
                    .to_lowercase()
                    .contains(&needle)
                {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    let kind = match u.kind {
                        ProfileKind::External => "registered",
                        _ => "managed",
                    };
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(RichText::new(&name).strong()).truncate());
                        let state = if a.hidden {
                            "hidden".to_string()
                        } else {
                            aq_app::board::folder_text(u).map_or_else(
                                || {
                                    u.attempt_status().map_or("not read".into(), |s| {
                                        aq_app::board::unit_attempt_text(u, s).to_string()
                                    })
                                },
                                Into::into,
                            )
                        };
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {kind} · {state}",
                                tab_name(u.provider),
                                a.label
                            ))
                            .small()
                            .color(theme::MUTED),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let writable = app.snap.writable();
                        // Drawn from the right: the last action first.
                        if let Some(t) = crate::card::delete_label(u.kind) {
                            let ok = writable && app.snap.flow == Flow::Idle;
                            if ui.add_enabled(ok, egui::Button::new(t)).clicked() {
                                open = Dialog::delete(&app.snap.model, &u.unit);
                            }
                        }
                        if a.hidden {
                            let b = egui::Button::new("Restore");
                            if ui.add_enabled(writable, b).clicked() {
                                send = Some(Cmd::SetHidden(u.unit.clone(), false));
                            }
                        } else if ui
                            .add_enabled(writable, egui::Button::new("Hide…"))
                            .clicked()
                        {
                            open = Some(Dialog::Hide {
                                id: u.unit.clone(),
                                label: name.clone(),
                            });
                        }
                        if u.kind == ProfileKind::Managed {
                            let ok = writable
                                && app.snap.flow == Flow::Idle
                                && (u.provider == Provider::Codex
                                    || app.snap.agy_isolated(&app.cfg));
                            if ui.add_enabled(ok, egui::Button::new("Re-login…")).clicked() {
                                open = Some(Dialog::Relogin {
                                    id: u.unit.clone(),
                                    label: name.clone(),
                                });
                            }
                        }
                    });
                });
                // §5.9: old logins are kept; shown for information only, with no delete action.
                if let Some(o) = app.snap.old_generations.get(&u.unit)
                    && o.count > 0
                {
                    ui.label(
                        RichText::new(format!(
                            "{} older login folder{} kept, {}",
                            o.count,
                            if o.count == 1 { "" } else { "s" },
                            size_text(o.bytes)
                        ))
                        .small()
                        .color(theme::MUTED),
                    );
                }
                ui.separator();
            }
            if seen.is_empty() {
                ui.label(RichText::new("No account").color(theme::MUTED));
            }
            // §5.10: deleted accounts whose folder is not gone yet.
            if !app.snap.cleanup_pending.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("Cleanup pending").strong());
                ui.label(
                    RichText::new(
                        "The account is deleted, but its login folder is not gone yet. AI Quota \
                         tries again at every start. In the way:",
                    )
                    .small()
                    .color(theme::MUTED),
                );
                for p in &app.snap.cleanup_pending {
                    let t = format!("{} ({})", p.path.display(), p.why);
                    ui.add(egui::Label::new(RichText::new(t).small()).wrap());
                }
            }
            // §5.4 (D75): kept, never deleted by the app.
            if !app.snap.kept_folders.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("Login folders without an account").strong());
                ui.label(
                    RichText::new(
                        "No card uses these folders, for example after a recovery. They can hold \
                         a login, so AI Quota keeps them.",
                    )
                    .small()
                    .color(theme::MUTED),
                );
                for p in &app.snap.kept_folders {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Open folder").clicked() {
                                folder = Some(p.clone());
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let t = RichText::new(p.display().to_string()).small();
                                    ui.add(egui::Label::new(t).wrap());
                                },
                            );
                        });
                    });
                }
            }
        });
    ui.add_space(6.0);
    if let Some(c) = send {
        app.backend.send(c);
    }
    if let Some(p) = folder {
        Then::OpenFolder(p)
    } else if let Some(d) = open {
        Then::Open(d)
    } else if ui.button("Close").clicked() {
        Then::Close
    } else {
        Then::Stay
    }
}

/// `1.2 MB`, `14 KB`, `512 B`.
fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn relogin(ui: &mut Ui, id: &str, label: &str) -> Then {
    title(ui, &format!("Re-login {label}"));
    ui.label(
        "Sign in again to the same account. The new login is kept in a new folder and is used \
         only if it is the same account. The current login is kept either way.",
    );
    // D36: the CLI may open the browser itself, where another account can be signed in.
    ui.label(
        "The sign-in may open your browser by itself, where another account can already be \
         signed in: choose this account, or close that tab and open the link shown here in a \
         private window.",
    );
    ui.add_space(8.0);
    let mut then = Then::Stay;
    ui.horizontal(|ui| {
        if ui.button("Sign in").clicked() {
            then = Then::Send(Cmd::Relogin(id.to_string()));
        }
        if ui.button("Cancel").clicked() {
            then = Then::Close;
        }
    });
    then
}

fn resume_wake(
    ui: &mut Ui,
    id: &str,
    label: &str,
    reason: SuspendReason,
    first: &mut bool,
) -> Then {
    title(ui, &format!("Turn wake on again for {label}?"));
    ui.label(format!("Wake paused: {}.", suspend_text(reason)));
    ui.label(reenable_dialog_text(reason));
    ui.add_space(8.0);
    let mut then = Then::Stay;
    ui.horizontal(|ui| {
        let no = ui.button("No");
        if std::mem::take(first) {
            no.request_focus();
        }
        if no.clicked() {
            then = Then::Send(Cmd::ReenableWake(id.to_string(), false));
        }
        if ui.button("Yes, turn wake on").clicked() {
            then = Then::Send(Cmd::ReenableWake(id.to_string(), true));
        }
    });
    then
}

fn hide(ui: &mut Ui, id: &str, label: &str) -> Then {
    title(ui, &format!("Hide {label}?"));
    ui.label(
        "This only hides the card. The login, its folder and its settings are kept, and it is \
         not used while hidden. Restore it any time in Manage.",
    );
    ui.add_space(8.0);
    let mut then = Then::Stay;
    ui.horizontal(|ui| {
        if ui.button("Hide").clicked() {
            then = Then::Send(Cmd::SetHidden(id.to_string(), true));
        }
        if ui.button("Cancel").clicked() {
            then = Then::Close;
        }
    });
    then
}

fn delete(
    ui: &mut Ui,
    shown: &Confirmation,
    folder: &LoginFolder,
    name: &str,
    email: Option<&str>,
    first: &mut bool,
) -> Then {
    let a = &shown.account;
    let managed = a.kind == "managed";
    title(
        ui,
        &if managed {
            format!("Delete {name}?")
        } else {
            format!("Remove {name} from the list?")
        },
    );
    let who: Vec<&str> = [Some(a.label.as_str()), email]
        .into_iter()
        .flatten()
        .collect();
    ui.label(RichText::new(who.join(" · ")).color(theme::MUTED));
    ui.add_space(4.0);
    let rows = "its name, its settings and its history in AI Quota";
    if shown.delete_folder {
        ui.label(format!(
            "This deletes the login folder of this account with every login in it, and {rows}."
        ));
        ui.label(
            "It does not sign you out at the provider. The login you use outside AI Quota is not \
             touched.",
        );
    } else if managed {
        ui.label(format!("This deletes the card, {rows}."));
        ui.label(
            RichText::new(match folder {
                LoginFolder::Unproven | LoginFolder::Link => {
                    "The login folder stays: AI Quota cannot prove that it belongs to this \
                     account. It is listed in Manage afterwards. The account stays signed in at \
                     the provider."
                }
                LoginFolder::PartlyDeleted => {
                    "What is left of its partly deleted login folder stays, and is listed in \
                     Manage."
                }
                _ => "Its login folder is not on this PC any more.",
            })
            .color(theme::AMBER),
        );
    } else {
        ui.label(format!("This removes the card, {rows}."));
        ui.label(format!(
            "The folder {} and the login in it stay as they are.",
            a.external_path.as_deref().unwrap_or_default()
        ));
    }
    if managed {
        ui.label(
            "First close every codex and agy session of this account. A program that only \
             remembers the folder loses its login.",
        );
    }
    ui.label(RichText::new("This cannot be undone.").strong());
    ui.add_space(8.0);
    let mut then = Then::Stay;
    ui.horizontal(|ui| {
        let cancel = ui.button("Cancel");
        if std::mem::take(first) {
            cancel.request_focus();
        }
        if cancel.clicked() {
            then = Then::Close;
        }
        let yes = if managed {
            "Delete account"
        } else {
            "Remove from list"
        };
        if ui.button(yes).clicked() {
            then = Then::Send(Cmd::Delete(Box::new(shown.clone())));
        }
    });
    then
}

fn register(app: &mut App, ui: &mut Ui, provider: Provider, path: &mut String) -> Then {
    title(
        ui,
        &format!("Register an existing {} login", tab_name(provider)),
    );
    ui.label(match provider {
        Provider::Codex => {
            "Choose a Codex home: a folder that contains auth.json. AI Quota reads it and never \
             writes to it."
        }
        Provider::Antigravity => {
            "Choose the user folder of an agy login. AI Quota reads it and never writes to it."
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let e = ui.add(
            egui::TextEdit::singleline(path)
                .hint_text("Folder")
                .desired_width(290.0),
        );
        e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Folder"));
        if ui.button("Browse…").clicked() {
            app.start_pick(&ui.ctx().clone());
        }
    });
    ui.add_space(8.0);
    let mut then = Then::Stay;
    ui.horizontal(|ui| {
        let ok = !path.trim().is_empty();
        if ui.add_enabled(ok, egui::Button::new("Register")).clicked() {
            let p = PathBuf::from(path.trim().trim_matches('"'));
            then = Then::Send(Cmd::Register(provider, p));
        }
        if ui.button("Cancel").clicked() {
            then = Then::Close;
        }
    });
    then
}

fn add(ui: &mut Ui, provider: Provider) -> Then {
    title(
        ui,
        match provider {
            Provider::Codex => "Add a Codex account",
            Provider::Antigravity => "Add an Antigravity account",
        },
    );
    ui.label(match provider {
        Provider::Codex => {
            "The official sign-in opens in your browser. The new login is kept in its own folder; \
             the login you use now does not change."
        }
        Provider::Antigravity => {
            "The official agy sign-in runs in a new folder of its own. agy may open your \
             browser by itself, where another Google account can already be signed in: choose \
             the account to add, or close that tab and open the link shown here in a private \
             window. Do not switch accounts in the Antigravity app meanwhile."
        }
    });
    ui.add_space(8.0);
    let mut then = Then::Stay;
    ui.horizontal(|ui| {
        if ui.button("Sign in").clicked() {
            then = Then::Send(Cmd::Add(provider));
        }
        if ui.button("Cancel").clicked() {
            then = Then::Close;
        }
    });
    then
}

fn acknowledge(ui: &mut Ui, id: &str, label: &str) -> Then {
    title(ui, &format!("Reset of {label}: outcome unknown"));
    ui.label(
        "The request was sent but its result never arrived. Check the account in Codex, then say \
         what you believe. The provider's answer stays recorded as unknown.",
    );
    ui.add_space(8.0);
    let mut then = Then::Stay;
    ui.horizontal_wrapped(|ui| {
        for (text, belief) in [
            ("The reset was used", "believe used"),
            ("It was not used", "believe not used"),
            ("I don't know", "don't know"),
        ] {
            if ui.button(text).clicked() {
                then = Then::Send(Cmd::Acknowledge(id.to_string(), belief.to_string()));
            }
        }
        if ui.button("Cancel").clicked() {
            then = Then::Close;
        }
    });
    then
}

/// Register and Add while they run, and how they ended.
fn flow(app: &mut App, ctx: &egui::Context) {
    let flow = app.snap.flow.clone();
    if flow == Flow::Idle {
        return;
    }
    let mut send = None;
    let r = modal("flow").show(ctx, |ui| {
        ui.set_width(400.0);
        match &flow {
            Flow::Idle => {}
            Flow::Running(kind, p) => {
                title(
                    ui,
                    match kind {
                        FlowKind::Add | FlowKind::Relogin => "Waiting for the sign-in…",
                        FlowKind::Register => "Checking the login…",
                        FlowKind::Delete => "Deleting the account…",
                    },
                );
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(match kind {
                        FlowKind::Add | FlowKind::Relogin => {
                            "Finish signing in in your browser.".to_string()
                        }
                        FlowKind::Register => format!("Reading {} once.", tab_name(*p)),
                        FlowKind::Delete => "Waiting for its last read to end.".to_string(),
                    });
                });
                // §5.3: a link printed by the CLI is shown as text; AI Quota never opens it.
                if let Some(link) = &app.snap.flow_link {
                    ui.add_space(6.0);
                    ui.label("Open this link in your browser to sign in:");
                    let mut text = link.as_str();
                    let e =
                        ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY));
                    e.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Sign-in link")
                    });
                    if ui.button("Copy link").clicked() {
                        ui.ctx().copy_text(link.clone());
                    }
                }
                ui.add_space(8.0);
                if *kind != FlowKind::Delete && ui.button("Cancel").clicked() {
                    send = Some(Cmd::CancelFlow);
                }
            }
            Flow::Done {
                kind: FlowKind::Relogin,
                label,
            } => {
                title(ui, "Login renewed");
                ui.label(format!("{label} now uses its new login."));
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    send = Some(Cmd::DismissFlow);
                }
            }
            Flow::Done {
                kind: FlowKind::Delete,
                label,
            } => {
                title(ui, "Account deleted");
                ui.label(format!("{label} is no longer in the list."));
                if !app.snap.cleanup_pending.is_empty() {
                    ui.label(
                        RichText::new(
                            "Cleanup pending: a login folder is not gone yet. Manage shows what is \
                             in the way.",
                        )
                        .color(theme::AMBER),
                    );
                }
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    send = Some(Cmd::DismissFlow);
                }
            }
            Flow::Done { label, .. } => {
                title(ui, "Account added");
                ui.label(format!("It is in the list as {label}."));
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    send = Some(Cmd::DismissFlow);
                }
            }
            Flow::Failed(kind, e) => {
                title(
                    ui,
                    match kind {
                        FlowKind::Relogin => "The login was not renewed",
                        FlowKind::Delete => "The account was not deleted",
                        FlowKind::Register | FlowKind::Add => "Nothing was added",
                    },
                );
                ui.label(e.text());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if let FlowError::AlreadyKnown { id, hidden, .. } = e {
                        let t = if *hidden {
                            "Restore it"
                        } else {
                            "Show the card"
                        };
                        if ui.button(t).clicked() {
                            if *hidden {
                                app.backend.send(Cmd::SetHidden(id.clone(), false));
                            }
                            app.search.clear();
                            app.filter = Default::default();
                            app.selected = Some(id.clone());
                            send = Some(Cmd::DismissFlow);
                        }
                    }
                    if ui.button("Close").clicked() {
                        send = Some(Cmd::DismissFlow);
                    }
                });
            }
        }
    });
    if send.is_none() && r.should_close() && !matches!(flow, Flow::Running(..)) {
        send = Some(Cmd::DismissFlow);
    }
    if let Some(c) = send {
        app.backend.send(c);
    }
}

/// `state-100-20261223T101500Z.db` → the time it was made, for the R6 list.
fn backup_name(file: &str) -> String {
    let stamp = file
        .trim_end_matches(".db")
        .rsplit('-')
        .next()
        .unwrap_or_default();
    let d: Vec<u8> = stamp.bytes().filter(u8::is_ascii_digit).collect();
    let digits = String::from_utf8(d).unwrap_or_default();
    if digits.len() < 14 {
        return file.to_string();
    }
    let iso = format!(
        "{}-{}-{}T{}:{}:{}Z",
        &digits[..4],
        &digits[4..6],
        &digits[6..8],
        &digits[8..10],
        &digits[10..12],
        &digits[12..14]
    );
    aq_providers::time::parse_rfc3339(&iso).map_or_else(
        || file.to_string(),
        |t| format!("Backup of {}", local::day_time(t)),
    )
}

/// Full-window states without a board: starting, state loss, R6, blocked recovery, failure.
pub fn recovery(app: &mut App, ui: &mut Ui) {
    let mut send = None;
    let big = |ui: &mut Ui, t: &str| {
        ui.label(RichText::new(t).font(theme::strong(20.0)));
        ui.add_space(6.0);
    };
    match &app.snap.mode {
        Mode::Starting => {
            ui.label(RichText::new("Starting…").color(theme::MUTED));
        }
        Mode::RecoveryRequired(why) => {
            big(ui, "State recovery required");
            ui.label(why);
            ui.label(
                "Your account folders are not affected. Recovery first copies and checks what is \
                 left of the database, then asks how to continue. Until it is done, nothing is \
                 read and no recommendation is made.",
            );
            ui.add_space(12.0);
            if ui.button("Start recovery").clicked() {
                send = Some(Cmd::StartRecovery);
            }
        }
        Mode::Recovering => {
            big(ui, "Recovering…");
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    "Every step is recorded. Closing the window is safe; recovery continues \
                          at the next start.",
                );
            });
        }
        Mode::Choose {
            classification,
            backups,
        } => {
            big(ui, "How should the state be restored?");
            ui.label(match classification {
                Classification::ReadableComplete => "The damaged database can be read completely.",
                Classification::ReadablePartial => "The damaged database can be read in part.",
                Classification::Unreadable => "The damaged database cannot be read.",
            });
            ui.add_space(8.0);
            if backups.is_empty() {
                ui.label(RichText::new("There is no backup.").color(theme::AMBER));
            }
            ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                // Newest first.
                for b in backups.iter().rev() {
                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(backup_name(b)).strong());
                        ui.horizontal_wrapped(|ui| {
                            let mut offer = |ui: &mut Ui, text: &str, branch, on| {
                                if ui.add_enabled(on, egui::Button::new(text)).clicked() {
                                    send = Some(Cmd::Choose(Choice {
                                        branch,
                                        backup: Some(b.clone()),
                                        backup_sha256: None,
                                    }));
                                }
                            };
                            offer(
                                ui,
                                "Restore it and keep newer changes",
                                Branch::MergeForward,
                                classification.is_readable(),
                            );
                            offer(ui, "Restore only this backup", Branch::BackupOnly, true);
                        });
                    });
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "Starting empty forgets names, order and registered folders. Account folders \
                     stay on disk.",
                )
                .color(theme::MUTED),
            );
            if ui.button("Start empty").clicked() {
                send = Some(Cmd::Choose(Choice {
                    branch: Branch::Empty,
                    backup: None,
                    backup_sha256: None,
                }));
            }
        }
        Mode::RecoveryBlocked(b) => {
            big(ui, "Recovery is blocked");
            ui.label(&b.reason);
            ui.add_space(8.0);
            let folder = app.cfg.root.path().display();
            let files = b.files.join(", ");
            if let Some(lost) = &b.evidence {
                let lost: Vec<String> = lost
                    .iter()
                    .map(|f| {
                        let what = match f.reason {
                            Gone::Missing => "missing",
                            Gone::Changed => "changed",
                        };
                        format!("{} ({what})", f.name)
                    })
                    .collect();
                if lost.is_empty() {
                    ui.label("The saved copies are complete again. Try again to go on.");
                } else {
                    ui.label(format!(
                        "A saved copy of the old database is not what it was: {}. Put it back \
                         into the `lost` folder of this recovery and try again.",
                        lost.join(", ")
                    ));
                    ui.label(
                        "Or go on without the lost state. This gives up everything that only the \
                         lost state knew; a backup or an empty list remains. It cannot be undone \
                         for this recovery, even if the file comes back. Login folders stay on \
                         disk.",
                    );
                }
            } else if b.rebuild {
                ui.label(
                    "The finished database did not pass its checks. It can be set aside and built \
                     again from the saved copies.",
                );
            } else if b.step == RStep::R3 {
                ui.label(format!(
                    "Changed or missing in {folder}: {files}. Put it back and try again, or start \
                     over with the files as they are now."
                ));
            } else if !b.files.is_empty() {
                ui.label(format!(
                    "Another program wrote {files} in {folder}. Close that program, move the file \
                     to another folder, then try again. AI Quota does not delete it."
                ));
            } else if matches!(b.step, RStep::R6 | RStep::R7a | RStep::R7b) {
                ui.label("Try again to choose another backup, or to start empty.");
            }
            ui.label(format!(
                "Verified copies of the old database are kept in {}.",
                app.cfg.root.recovery_root().display()
            ));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Try again").clicked() {
                    send = Some(Cmd::LeaveBlockedRecovery(Leave::TryAgain));
                }
                if b.evidence.as_ref().is_some_and(|e| !e.is_empty())
                    && ui.button("Go on without the lost state").clicked()
                {
                    send = Some(Cmd::LeaveBlockedRecovery(Leave::WithoutLost));
                }
                if b.rebuild && ui.button("Rebuild from the saved copies").clicked() {
                    send = Some(Cmd::LeaveBlockedRecovery(Leave::Rebuild));
                }
                if b.start_over && ui.button("Start over").clicked() {
                    send = Some(Cmd::LeaveBlockedRecovery(Leave::StartOver));
                }
            });
        }
        Mode::OldRecovery(live) => {
            big(ui, "A recovery of an older version is not finished");
            ui.label(
                "This version does not go on with a database that the older version made. It \
                 builds the state again from the saved copies.",
            );
            ui.label(match live {
                OldLive::None => "There is no database of the older version to set aside.",
                OldLive::Untouched => "The older version had not deleted anything yet.",
                OldLive::Recognised => {
                    "The database that the older version made is recognised. It is set aside in \
                     the folder of this recovery and kept."
                }
                OldLive::NotRecognised => {
                    "The database files that are there now are not recognised: something has \
                     written to them. They are set aside in the folder of this recovery and kept, \
                     but not read."
                }
            });
            ui.label("Login folders are not changed. Nothing is written until you choose.");
            ui.add_space(12.0);
            if ui.button("Rebuild from the saved copies").clicked() {
                send = Some(Cmd::LeaveBlockedRecovery(Leave::Rebuild));
            }
        }
        Mode::Failed(why) => {
            big(ui, "AI Quota could not start");
            ui.label(why);
            ui.label("Close the window and start again.");
        }
        _ => {}
    }
    if let Some(c) = send {
        app.backend.send(c);
    }
}
