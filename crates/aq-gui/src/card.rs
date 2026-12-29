//! One account card (SPEC §2 Card).

use crate::local;
use crate::theme;
use crate::widgets::{Ink, Probe, percent};
use aq_app::board::{Card, Primary, Section, Tone};
use aq_core::model::{FieldState, Provider, Window};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Popup, Rect, Response, Role, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo, pos2, vec2,
};

pub const CODEX_HEIGHT: f32 = 168.0;
const PAD: f32 = 14.0;

/// Codex ≈ 168 px; Antigravity ≈ 91 + 102 × groups.
pub fn height(c: &Card) -> f32 {
    match c.provider {
        Provider::Codex => CODEX_HEIGHT,
        Provider::Antigravity => 91.0 + 102.0 * c.sections.len() as f32,
    }
}

/// What the user asked for on this card in this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Select,
    TogglePin,
    CopyEmail(String),
    Rename,
    ManageAll,
    /// §5.4, managed accounts only.
    Relogin,
    /// §5.5, after a confirmation.
    Hide,
    /// §5.10, after a confirmation: the last item of the menu.
    Delete,
    /// The auto-switch opt-in of a managed Codex account (§4.1; D40).
    AutoSwitch(bool),
    /// The wake opt-in (§5.6). Turning a paused one on asks first (W8).
    Wake(bool),
}

/// The menu item that deletes an account of this kind (D73).
pub fn delete_label(kind: aq_core::model::ProfileKind) -> Option<&'static str> {
    use aq_core::model::ProfileKind;
    match kind {
        ProfileKind::Managed => Some("Delete…"),
        ProfileKind::External => Some("Remove from list…"),
        ProfileKind::Desktop => None,
    }
}

/// What the card menu may offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Allow {
    /// The state database is writable (rename, hide).
    pub writable: bool,
    /// Re-login may start: writable, no sign-in running, and for Antigravity an
    /// isolation-verified `agy` (§3.2, A2).
    pub relogin: bool,
    /// Deleting may start: writable, and nothing else running (§5.10).
    pub delete: bool,
    /// The installed CLI version starts windows (§5.6 W6), and the database is writable.
    pub wake: bool,
}

/// The line under the 5h ring. A `disabled` bucket shows its value and says so (D7).
fn five_hour_line(s: &Section) -> String {
    if s.five_hour_disabled {
        "5h · disabled".into()
    } else {
        format!("5h · {}", when(&s.view.five_hour, s.idle))
    }
}

/// `dd/MM HH:mm`, `idle`, `not reported` or `—`.
fn when(w: &Window, idle: bool) -> String {
    match w.state {
        FieldState::Absent => "not reported".into(),
        _ if idle => "idle".into(),
        _ => w.resets_at.map_or_else(|| "—".into(), local::day_time),
    }
}

fn tone(t: Tone) -> Color32 {
    match t {
        Tone::Muted => theme::MUTED,
        Tone::Good => theme::GREEN,
        Tone::Warn => theme::AMBER,
        Tone::Bad => theme::RED,
    }
}

/// Text a screen reader gets, and tests look for.
fn describe(c: &Card) -> String {
    let mut s = format!("{} {}", c.label, c.title);
    if c.shim_target {
        s += ", auto-switch target";
    }
    for x in &c.sections {
        if !x.group.is_empty() {
            s += &format!(", {}", x.group);
        }
        s += &format!(
            ", 5h {}, weekly {}, {}",
            percent(x.view.five_hour.valid_remaining()),
            percent(x.view.weekly.valid_remaining()),
            x.status
        );
        if x.five_hour_disabled {
            s += ", 5h limit marked disabled";
        }
        if let Some(n) = x.wake_note() {
            s += &format!(", {n}");
        }
    }
    s
}

/// 5h ring on the left, weekly on the right, inside `r`.
fn windows(ink: &mut Ink<'_>, r: Rect, s: &Section, radius: f32, big: f32) {
    let (five, week) = (&s.view.five_hour, &s.view.weekly);
    let n = &s.group;
    let left = 2.0 * radius + 26.0;
    let c = pos2(r.min.x + left / 2.0, r.min.y + radius + 3.0);
    ink.ring(
        &format!("{n} ring"),
        c,
        radius,
        five.valid_remaining(),
        theme::metric(five),
    );
    ink.text(
        &format!("{n} 5h time"),
        pos2(c.x, c.y + radius + 6.0),
        Align2::CENTER_TOP,
        left + 14.0,
        &five_hour_line(s),
        theme::regular(10.5),
        theme::MUTED,
    );
    let x = r.min.x + left + 18.0;
    let w = r.max.x - x;
    let (v, _) = ink.text(
        &format!("{n} weekly"),
        pos2(x, r.min.y - 2.0),
        Align2::LEFT_TOP,
        w,
        &percent(week.valid_remaining()),
        theme::strong(big),
        theme::metric(week),
    );
    let bar = Rect::from_min_size(pos2(x, v.max.y + 3.0), vec2(w, 7.0));
    ink.bar(
        &format!("{n} bar"),
        bar,
        week.valid_remaining(),
        theme::metric(week),
    );
    ink.text(
        &format!("{n} weekly time"),
        pos2(x, bar.max.y + 5.0),
        Align2::LEFT_TOP,
        w,
        &format!("Weekly · {}", when(week, false)),
        theme::regular(10.5),
        theme::MUTED,
    );
    if let Some(n) = s.wake_note() {
        ink.text(
            &format!("{} wake", s.group),
            pos2(x, bar.max.y + 20.0),
            Align2::LEFT_TOP,
            w,
            &n,
            theme::regular(10.5),
            theme::AMBER,
        );
    }
}

/// Draws `c` in `rect`. `selected` shows the keyboard selection.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    c: &Card,
    selected: bool,
    allow: Allow,
    probe: &mut Vec<Probe>,
) -> Vec<Action> {
    let mut out = Vec::new();
    let id = ui.scope_id().with(("card", &c.id));
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Group, true, describe(c)));
    if resp.clicked() || resp.secondary_clicked() || resp.gained_focus() {
        out.push(Action::Select);
    }

    let f = c.focused();
    let clip = rect.expand2(vec2(0.0, 9.0)).intersect(ui.clip_rect());
    let mut ink = Ink {
        painter: ui.painter().with_clip_rect(clip),
        owner: c.id.clone(),
        probe,
    };
    let round = CornerRadius::same(10);
    ink.painter
        .rect_filled(rect, round, theme::background(&f.view.weekly, f.view.fresh));
    let border = match c.primary {
        Primary::App => Stroke::new(2.0, theme::CYAN),
        _ if c.shim_target => Stroke::new(2.0, theme::TARGET),
        _ if selected || resp.has_focus() => Stroke::new(1.5, theme::ACCENT),
        _ if resp.hovered() => Stroke::new(1.0, theme::MUTED),
        _ => Stroke::new(1.0, theme::LINE),
    };
    ink.painter
        .rect_stroke(rect, round, border, StrokeKind::Inside);

    // Badges sit on the top edge, so they take no room from the name.
    let mut right = pos2(rect.max.x - 12.0, rect.min.y);
    if c.recommended {
        right.x = ink.chip("RECOMMENDED", right, theme::GREEN) - 5.0;
    }
    match c.primary {
        Primary::App => right.x = ink.chip("PRIMARY APP", right, theme::CYAN) - 5.0,
        Primary::EmailOnly => right.x = ink.chip("EMAIL APP", right, theme::MUTED) - 5.0,
        Primary::No => {}
    }
    if c.shim_target {
        ink.chip("AUTO TARGET", right, theme::TARGET);
    }

    // Line 1: name, menu, label. Line 2: email and plan.
    let (x0, x1) = (rect.min.x + PAD, rect.max.x - PAD);
    let y = rect.min.y + 13.0;
    let (label, _) = ink.text(
        "label",
        pos2(x1, y + 2.5),
        Align2::RIGHT_TOP,
        70.0,
        &c.label,
        theme::regular(12.0),
        theme::MUTED,
    );
    let menu = Rect::from_min_size(pos2(label.min.x - 32.0, y - 2.0), vec2(26.0, 22.0));
    let mut name_x = x0;
    if c.pinned {
        // A pin drawn by hand: no font has to carry the glyph.
        let p = pos2(x0 + 5.0, y + 8.0);
        ink.painter.circle_filled(p, 3.6, theme::AMBER);
        ink.painter.line_segment(
            [p + vec2(0.0, 3.0), p + vec2(0.0, 9.0)],
            Stroke::new(1.5, theme::AMBER),
        );
        ink.note("pin", Rect::from_center_size(p, vec2(9.0, 18.0)));
        name_x += 15.0;
    }
    let (_, cut_name) = ink.text(
        "name",
        pos2(name_x, y - 1.5),
        Align2::LEFT_TOP,
        menu.min.x - 6.0 - name_x,
        &c.title,
        theme::strong(15.0),
        theme::TEXT,
    );
    let second = match (&c.email, &c.plan) {
        (Some(e), Some(p)) => format!("{e} · {p}"),
        (Some(e), None) => e.clone(),
        (None, Some(p)) => p.clone(),
        (None, None) => "No email reported".into(),
    };
    let (_, cut_second) = ink.text(
        "email",
        pos2(x0, y + 20.0),
        Align2::LEFT_TOP,
        x1 - x0,
        &second,
        theme::regular(12.0),
        theme::MUTED,
    );

    let status_line = |ink: &mut Ink<'_>, s: &Section, y: f32, width: f32| {
        let what = format!("{} status", s.group);
        ink.painter
            .circle_filled(pos2(x0 + 4.0, y + 7.5), 3.5, tone(s.tone));
        ink.text(
            &what,
            pos2(x0 + 13.0, y),
            Align2::LEFT_TOP,
            width - 13.0,
            &s.status,
            theme::regular(11.5),
            tone(s.tone),
        )
        .1
    };
    let age_width = 74.0;
    let foot = rect.max.y - 24.0;
    let mut cut_status = false;
    match c.provider {
        Provider::Codex => {
            let body = Rect::from_min_max(pos2(x0, rect.min.y + 56.0), pos2(x1, foot - 4.0));
            windows(&mut ink, body, f, 28.0, 25.0);
            cut_status |= status_line(&mut ink, f, foot, x1 - x0 - age_width);
        }
        Provider::Antigravity => {
            for (i, s) in c.sections.iter().enumerate() {
                let top = rect.min.y + 58.0 + 102.0 * i as f32;
                ink.painter
                    .hline(x0..=x1, top - 2.0, Stroke::new(1.0, theme::LINE));
                let half = (x1 - x0) * 0.52;
                ink.text(
                    &format!("{} name", s.group),
                    pos2(x0, top + 3.0),
                    Align2::LEFT_TOP,
                    half,
                    &s.group,
                    theme::strong(12.0),
                    theme::TEXT,
                );
                let what = format!("{} status", s.group);
                cut_status |= ink
                    .text(
                        &what,
                        pos2(x1, top + 3.5),
                        Align2::RIGHT_TOP,
                        x1 - x0 - half - 6.0,
                        &s.status,
                        theme::regular(11.5),
                        tone(s.tone),
                    )
                    .1;
                let body = Rect::from_min_max(pos2(x0, top + 24.0), pos2(x1, top + 98.0));
                windows(&mut ink, body, s, 22.0, 21.0);
            }
        }
    }
    let age = if c.loading {
        "Loading…".into()
    } else if c.refreshing {
        "Reading…".into()
    } else {
        f.observed_at
            .map_or_else(|| "—".into(), |t| format!("read {}", local::time(t)))
    };
    ink.text(
        "age",
        pos2(x1, foot + 0.5),
        Align2::RIGHT_TOP,
        age_width,
        &age,
        theme::regular(10.5),
        theme::MUTED,
    );

    let resp = if cut_name || cut_second || cut_status {
        let tip = format!("{}\n{second}\n{}", c.title, f.status);
        resp.on_hover_text(tip)
    } else {
        resp
    };
    menu_button(ui, menu, id, c, &resp, allow, &mut out, probe);
    out
}

#[allow(clippy::too_many_arguments)]
fn menu_button(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    c: &Card,
    card: &Response,
    allow: Allow,
    out: &mut Vec<Action>,
    probe: &mut Vec<Probe>,
) {
    let b = ui.interact(rect, id.with("menu"), Sense::click());
    b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Menu for {}", c.label)));
    if b.hovered() || b.has_focus() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), Color32::from_white_alpha(28));
    }
    for i in [-1.0, 0.0, 1.0] {
        ui.painter()
            .circle_filled(rect.center() + vec2(i * 5.5, 0.0), 1.8, theme::TEXT);
    }
    probe.push((c.id.clone(), "menu".into(), rect));
    if b.clicked() {
        out.push(Action::Select);
    }
    let registered = c.kind != aq_core::model::ProfileKind::Desktop;
    let mut items = |ui: &mut Ui| {
        let before = out.len();
        ui.set_min_width(150.0);
        let pin = if c.pinned { "Unpin" } else { "Pin" };
        if ui.button(pin).clicked() {
            out.push(Action::TogglePin);
        }
        if ui
            .add_enabled(c.email.is_some(), egui::Button::new("Copy email"))
            .clicked()
        {
            out.push(Action::CopyEmail(c.email.clone().unwrap_or_default()));
        }
        // A default login is not in the catalog, so there is nothing to name.
        if ui
            .add_enabled(
                registered && allow.writable,
                egui::Button::new("Rename").shortcut_text("F2"),
            )
            .clicked()
        {
            out.push(Action::Rename);
        }
        // A registered folder is the user's: they sign in there themselves.
        if c.kind == aq_core::model::ProfileKind::Managed
            && ui
                .add_enabled(allow.relogin, egui::Button::new("Re-login…"))
                .clicked()
        {
            out.push(Action::Relogin);
        }
        if c.provider == Provider::Codex && c.kind == aq_core::model::ProfileKind::Managed {
            let mut on = c.auto_switch;
            if ui
                .add_enabled(allow.writable, egui::Checkbox::new(&mut on, "Auto-switch"))
                .on_hover_text("Let `codex` use this account when it is the best one")
                .changed()
            {
                out.push(Action::AutoSwitch(on));
            }
        }
        // Offered only where the version starts windows; turning it off is always possible.
        if let Some(w) = c.wake() {
            let unit = match c.provider {
                Provider::Codex => "",
                Provider::Antigravity => " (Gemini)",
            };
            if allow.wake && !w.opted_in && ui.button(format!("Turn wake on{unit}")).clicked() {
                out.push(Action::Wake(true));
            }
            if allow.wake
                && w.opted_in
                && w.paused.is_some()
                && ui.button(format!("Resume wake{unit}…")).clicked()
            {
                out.push(Action::Wake(true));
            }
            if allow.writable && w.opted_in && ui.button(format!("Turn wake off{unit}")).clicked() {
                out.push(Action::Wake(false));
            }
        }
        if ui
            .add_enabled(registered && allow.writable, egui::Button::new("Hide…"))
            .clicked()
        {
            out.push(Action::Hide);
        }
        ui.separator();
        if ui.button("Manage all…").clicked() {
            out.push(Action::ManageAll);
        }
        // The default login is not the app's, so it cannot be deleted.
        if let Some(t) = delete_label(c.kind)
            && ui.add_enabled(allow.delete, egui::Button::new(t)).clicked()
        {
            out.push(Action::Delete);
        }
        // egui closes a menu only for a mouse click, not for the keyboard or a screen reader.
        if out.len() > before {
            ui.close();
        }
    };
    Popup::menu(&b).show(&mut items);
    Popup::context_menu(card).show(&mut items);
}
