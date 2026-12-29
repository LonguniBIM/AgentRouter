//! The window: header, rotation line, tabs, filters, banners, card grid, footer (SPEC §2).

use crate::card::{self, Action};
use crate::dialogs::{self, Dialog};
use crate::local;
use crate::theme;
use crate::widgets::{Ink, Probe, percent};
use aq_app::board::{self, Board, Empty, Filter, Query, Sort};
use aq_app::docs::{self, rules};
use aq_app::engine::{Cmd, Engine, Flow, Mode, Snapshot};
use aq_app::model::{Model, Unit};
use aq_app::{Config, board::Card};
use aq_core::display::{GRID_MARGIN, grid_columns};
use aq_core::model::{Epoch, Provider};
use aq_core::runway::Assumption;
use aq_providers::capabilities::Cli;
use aq_store::settings::Settings;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Panel,
    Popup, RichText, ScrollArea, Sense, Stroke, Ui, ViewportCommand, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

/// The engine as the window sees it. Tests replace it.
pub trait Backend {
    fn snapshot(&self) -> Arc<Snapshot>;
    fn send(&self, c: Cmd);
    /// Ends the engine and frees the writer lock.
    fn stop(&mut self) {}
}

impl Backend for Engine {
    fn snapshot(&self) -> Arc<Snapshot> {
        Engine::snapshot(self)
    }
    fn send(&self, c: Cmd) {
        Engine::send(self, c);
    }
    fn stop(&mut self) {
        Engine::stop(self);
    }
}

/// What reaches the window from outside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outside {
    Focus,
    Refresh,
    ToggleToasts,
    Quit,
}

/// Windows services. Tests use [`NoShell`].
pub trait Shell {
    fn events(&mut self) -> Vec<Outside> {
        vec![]
    }
    fn tooltip(&mut self, _text: &str) {}
    fn toasts_checked(&mut self, _on: bool) {}
    fn toast(&mut self, _title: &str, _text: &str) {}
    /// Shows an existing folder in Explorer.
    fn open_folder(&mut self, _path: &std::path::Path) {}
    /// Opens the folder picker; the path arrives later.
    fn pick_folder(&mut self, _ctx: &egui::Context) -> Option<Receiver<PathBuf>> {
        None
    }
}

pub struct NoShell;
impl Shell for NoShell {}

/// Room the tab row needs for Manage, Register existing and Add side by side.
const ACCOUNT_BUTTONS_WIDTH: f32 = 290.0;

pub struct App {
    pub backend: Box<dyn Backend>,
    shell: Box<dyn Shell>,
    pub(crate) cfg: Arc<Config>,
    clock: fn() -> Epoch,
    pub(crate) snap: Arc<Snapshot>,
    /// The window's own copy: what the user just changed shows at once.
    pub(crate) settings: Settings,
    settings_loaded: bool,
    pub(crate) search: String,
    pub(crate) filter: Filter,
    focus_search: bool,
    pub(crate) selected: Option<String>,
    pub(crate) dialog: Dialog,
    paused: bool,
    pub(crate) board: Option<Board>,
    pub(crate) picked: Option<Receiver<PathBuf>>,
    last_badge: Option<Option<String>>,
    last_tip: String,
    pub probe: Vec<Probe>,
    /// Called once, when the first frame with cards has been built (start-up timing).
    pub on_first_cards: Option<Box<dyn FnOnce()>>,
    /// Scroll offset and the largest possible one, after the last frame.
    pub scroll: (f32, f32),
}

pub(crate) fn tab_of(s: &Settings) -> Provider {
    aq_app::model::parse_provider(&s.tab).unwrap_or(Provider::Codex)
}

pub(crate) fn tab_name(p: Provider) -> &'static str {
    match p {
        Provider::Codex => "Codex",
        Provider::Antigravity => "Antigravity",
    }
}

/// `acc3` for `codex-acc3`, `AG 1` for a group unit of that account.
fn label_of(m: &Model, id: &str) -> String {
    m.units
        .iter()
        .find(|u| u.id() == id)
        .map_or_else(|| id.to_string(), |u| u.label.clone())
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

struct Banner {
    color: Color32,
    text: String,
    button: Option<(&'static str, Dialog)>,
    command: Option<(&'static str, Cmd)>,
}

impl App {
    pub fn new(
        cfg: Arc<Config>,
        backend: Box<dyn Backend>,
        shell: Box<dyn Shell>,
        clock: fn() -> Epoch,
    ) -> App {
        App {
            snap: backend.snapshot(),
            backend,
            shell,
            cfg,
            clock,
            settings: Settings::default(),
            settings_loaded: false,
            search: String::new(),
            filter: Filter::All,
            focus_search: false,
            selected: None,
            dialog: Dialog::None,
            paused: false,
            board: None,
            picked: None,
            last_badge: None,
            last_tip: String::new(),
            probe: Vec::new(),
            on_first_cards: None,
            scroll: (0.0, 0.0),
        }
    }

    pub fn board(&self) -> Option<&Board> {
        self.board.as_ref()
    }

    pub fn dialog_open(&self) -> bool {
        self.dialog != Dialog::None || self.snap.flow != Flow::Idle
    }

    pub(crate) fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        f(&mut self.settings);
        if self.settings != before {
            self.backend
                .send(Cmd::Settings(Box::new(self.settings.clone())));
        }
    }

    pub(crate) fn open_folder(&mut self, p: &std::path::Path) {
        self.shell.open_folder(p);
    }

    fn sync(&mut self) {
        self.snap = self.backend.snapshot();
        if !self.settings_loaded && self.snap.mode != Mode::Starting {
            self.settings = self.snap.settings.clone();
            self.settings_loaded = true;
        }
    }

    fn switch_tab(&mut self, ctx: &egui::Context, p: Provider) {
        if tab_of(&self.settings) == p {
            return;
        }
        Popup::close_all(ctx);
        self.search.clear();
        self.filter = Filter::All;
        self.selected = None;
        self.change(|s| s.tab = aq_app::model::provider_name(p).into());
    }

    fn refresh(&self) {
        if self.snap.writable() {
            self.backend.send(Cmd::Refresh(None));
        }
    }

    fn compute(&mut self) {
        let now = (self.clock)();
        let q = Query {
            tab: tab_of(&self.settings),
            group: &self.settings.antigravity_group,
            search: &self.search,
            filter: self.filter,
            sort: Sort::from_key(&self.settings.sort),
            pins: &self.settings.pins,
        };
        let busy = |u: &Unit| self.snap.in_flight.contains(&u.unit);
        let b = board::build(
            &self.snap.model,
            &self.cfg,
            &q,
            &busy,
            &rules(&self.settings),
            now,
        );
        // A card that is gone can no longer be the target of anything.
        if let Some(s) = &self.selected
            && !b.cards.iter().any(|c| c.id == *s)
        {
            self.selected = None;
        }
        self.board = Some(b);
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let popup = Popup::is_any_open(ctx);
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if self.dialog_open() {
            return; // the dialog has the keyboard
        }
        if hit(Modifiers::CTRL, Key::Tab) {
            let other = match tab_of(&self.settings) {
                Provider::Codex => Provider::Antigravity,
                Provider::Antigravity => Provider::Codex,
            };
            self.switch_tab(ctx, other);
        }
        if hit(Modifiers::CTRL, Key::F) {
            Popup::close_all(ctx);
            self.focus_search = true;
        }
        if hit(Modifiers::NONE, Key::F5) {
            self.refresh();
        }
        if hit(Modifiers::NONE, Key::F2)
            && let Some(id) = self.selected.clone()
        {
            Popup::close_all(ctx);
            self.rename(&id);
        }
        // Esc closes an open menu first (egui does that); otherwise it clears the search.
        if !popup && hit(Modifiers::NONE, Key::Escape) {
            self.search.clear();
            self.selected = None;
            ctx.memory_mut(|m| {
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
        }
    }

    fn rename(&mut self, id: &str) {
        let account = self
            .snap
            .model
            .units
            .iter()
            .find(|u| u.unit == id)
            .and_then(|u| u.account.as_ref());
        if let Some(a) = account
            && self.snap.writable()
        {
            self.dialog = Dialog::Rename {
                id: id.to_string(),
                label: a.label.clone(),
                text: a.nickname.clone().unwrap_or_default(),
                first: true,
            };
        }
    }

    /// What the menu of card `c` may offer.
    fn allow(&self, c: &Card) -> card::Allow {
        let writable = self.snap.writable();
        card::Allow {
            writable,
            relogin: writable
                && self.snap.flow == Flow::Idle
                && c.kind == aq_core::model::ProfileKind::Managed
                && (c.provider == Provider::Codex || self.snap.agy_isolated(&self.cfg)),
            delete: writable && self.snap.flow == Flow::Idle,
            wake: writable && self.snap.wake_offered(c.provider),
        }
    }

    fn account_label(&self, id: &str) -> Option<String> {
        self.snap
            .model
            .units
            .iter()
            .find(|u| u.unit == id)
            .and_then(|u| u.account.as_ref())
            .map(|a| a.nickname.clone().unwrap_or_else(|| a.label.clone()))
    }

    fn act(&mut self, ctx: &egui::Context, id: &str, a: Action) {
        match a {
            Action::Select => self.selected = Some(id.to_string()),
            Action::TogglePin => self.change(|s| {
                if s.pins.iter().any(|p| p == id) {
                    s.pins.retain(|p| p != id);
                } else {
                    s.pins.push(id.to_string());
                }
            }),
            Action::CopyEmail(e) => ctx.copy_text(e),
            Action::Rename => self.rename(id),
            Action::ManageAll => {
                self.dialog = Dialog::Manage {
                    search: String::new(),
                    hidden_only: false,
                }
            }
            Action::Relogin => {
                if let Some(label) = self.account_label(id) {
                    self.dialog = Dialog::Relogin {
                        id: id.to_string(),
                        label,
                    };
                }
            }
            Action::AutoSwitch(on) => self.backend.send(Cmd::SetAutoSwitch(id.to_string(), on)),
            Action::Wake(on) => {
                let paused = self.snap.model.units.iter().find_map(|u| {
                    let g = u.wake_gate.as_ref().filter(|_| u.unit == id)?;
                    aq_app::wake::paused_reason(g)
                });
                match (paused.filter(|_| on), self.account_label(id)) {
                    (Some(reason), Some(label)) => {
                        self.dialog = Dialog::ResumeWake {
                            id: id.to_string(),
                            label,
                            reason,
                            first: true,
                        };
                    }
                    _ => self.backend.send(Cmd::SetWake(id.to_string(), on)),
                }
            }
            Action::Delete => {
                if let Some(d) = Dialog::delete(&self.snap.model, id) {
                    self.dialog = d;
                }
            }
            Action::Hide => {
                if let Some(label) = self.account_label(id) {
                    self.dialog = Dialog::Hide {
                        id: id.to_string(),
                        label,
                    };
                }
            }
        }
    }

    // --- outside the window --------------------------------------------------------------

    fn outside(&mut self, ctx: &egui::Context) {
        for e in self.shell.events() {
            match e {
                Outside::Focus => {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Outside::Refresh => self.refresh(),
                Outside::ToggleToasts => {
                    self.change(|s| s.toasts = !s.toasts);
                }
                Outside::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
        if self.snap.quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.shell.toasts_checked(self.settings.toasts);
        if self.snap.mode == Mode::Starting {
            return;
        }
        // The tray speaks for the whole Codex rotation, whatever the window filters.
        let (now, s) = ((self.clock)(), rules(&self.settings));
        let m = &self.snap.model;
        let (_, rec, _) = docs::rotation(m, &self.cfg, Provider::Codex, "", &s, now);
        let describe = |id: &str| {
            let u = m.units.iter().find(|u| u.id() == id)?;
            let (five, week) = u.windows();
            let name = u.account.as_ref().and_then(|a| a.nickname.clone());
            Some(format!(
                "{} · 5h {} · weekly {}",
                name.unwrap_or_else(|| u.label.clone()),
                percent(five.valid_remaining()),
                percent(week.valid_remaining())
            ))
        };
        let best = rec.badge.as_deref().and_then(describe);
        let tip = match &best {
            Some(t) => format!("AI Quota v{}\nCodex: {t}", env!("CARGO_PKG_VERSION")),
            None => format!(
                "AI Quota v{}\nCodex: no eligible account",
                env!("CARGO_PKG_VERSION")
            ),
        };
        if tip != self.last_tip {
            self.shell.tooltip(&tip);
            self.last_tip = tip;
        }
        if self.last_badge.as_ref() != Some(&rec.badge) {
            // Not for the first one, and not when there is nothing to recommend.
            if self.last_badge.is_some()
                && self.settings.toasts
                && let Some(t) = best
            {
                self.shell.toast("New recommendation", &t);
            }
            self.last_badge = Some(rec.badge);
        }
    }

    // --- areas ---------------------------------------------------------------------------

    fn header(&mut self, ui: &mut Ui) {
        let Some(b) = &self.board else { return };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
        let mut ink = Ink {
            painter: ui.painter().clone(),
            owner: "header".into(),
            probe: &mut self.probe,
        };
        let logo = pos2(rect.min.x + 13.0, rect.min.y + 14.0);
        ink.painter
            .circle_stroke(logo, 9.0, Stroke::new(4.0, theme::LINE));
        let arc = (0..=20)
            .map(|k| {
                let a = -1.57 + 4.0 * k as f32 / 20.0;
                logo + vec2(a.cos(), a.sin()) * 9.0
            })
            .collect::<Vec<_>>();
        ink.painter.line(arc, Stroke::new(4.0, theme::CYAN));
        let (t, _) = ink.text(
            "title",
            pos2(rect.min.x + 32.0, rect.min.y + 1.0),
            Align2::LEFT_TOP,
            120.0,
            "AI Quota",
            theme::strong(19.0),
            theme::TEXT,
        );
        let (ver, _) = ink.text(
            "version",
            pos2(t.max.x + 8.0, rect.min.y + 6.5),
            Align2::LEFT_TOP,
            80.0,
            concat!("v", env!("CARGO_PKG_VERSION")),
            theme::regular(12.0),
            theme::MUTED,
        );
        // Right: the recommended account.
        let room = rect.max.x - ver.max.x - 24.0;
        let best: Option<&Card> = b.cards.iter().find(|c| c.recommended);
        let (text, color) = match best {
            Some(c) => {
                let v = &c.focused().view;
                (
                    format!(
                        "Use {} · 5h {} · weekly {}",
                        c.title,
                        percent(v.five_hour.valid_remaining()),
                        percent(v.weekly.valid_remaining())
                    ),
                    theme::GREEN,
                )
            }
            None => (
                match b.recommendation.no_eligible_reason {
                    Some(r) => format!("No eligible account · {}", r.text()),
                    None => "No eligible account".into(),
                },
                theme::MUTED,
            ),
        };
        ink.text(
            "recommendation",
            pos2(rect.max.x, rect.min.y + 3.0),
            Align2::RIGHT_TOP,
            room,
            &text,
            theme::strong(14.5),
            color,
        );
        let y = rect.min.y + 31.0;
        let mut x = rect.min.x;
        for (what, n, color) in [
            ("visible", format!("{} shown", b.cards.len()), theme::TEXT),
            ("low", format!("{} low", b.low), theme::AMBER),
            ("errors", format!("{} error / N/A", b.errors), theme::RED),
        ] {
            let (r, _) = ink.text(
                what,
                pos2(x, y),
                Align2::LEFT_TOP,
                160.0,
                &n,
                theme::regular(12.5),
                color,
            );
            x = r.max.x + 16.0;
        }
        let mut x = rect.max.x;
        for (text, color) in [
            ("N/A", theme::GREY),
            ("> 40%", theme::GREEN),
            ("≤ 40%", theme::AMBER),
            ("≤ 15%", theme::RED),
        ] {
            let (r, _) = ink.text(
                text,
                pos2(x, y + 1.0),
                Align2::RIGHT_TOP,
                60.0,
                text,
                theme::regular(11.0),
                theme::MUTED,
            );
            ink.painter
                .circle_filled(pos2(r.min.x - 8.0, r.center().y + 0.5), 4.0, color);
            x = r.min.x - 24.0;
        }
    }

    fn rotation(&mut self, ui: &mut Ui) {
        let Some(b) = &self.board else { return };
        let r = &b.runway;
        let m = &self.snap.model;
        let mut text = match r.minutes {
            Some(x) => format!("Runway ≈ {} at your recent pace", local::duration(x)),
            None => format!(
                "Runway unknown ({})",
                r.reason.as_deref().unwrap_or("no data")
            ),
        };
        if let Some((t, id)) = &r.next_five_hour_reset {
            text += &format!(" · next 5h reset {} ({})", local::time(*t), label_of(m, id));
        }
        if !b.next.is_empty() {
            let next: Vec<String> = b.next.iter().map(|i| label_of(m, i)).collect();
            text += &format!(" · next: {}", next.join(", "));
        }
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let mut ink = Ink {
            painter: ui.painter().clone(),
            owner: "rotation".into(),
            probe: &mut self.probe,
        };
        ink.text(
            "line",
            pos2(rect.min.x, rect.center().y),
            Align2::LEFT_CENTER,
            rect.width(),
            &text,
            theme::regular(13.0),
            if r.ends_before_next_reset {
                theme::AMBER
            } else {
                theme::TEXT
            },
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text.clone()));
        let pooled = m.pooled(tab_of(&self.settings));
        resp.on_hover_ui(|ui| {
            ui.set_max_width(460.0);
            ui.label(RichText::new("Runway = Σ usable points ÷ burn per hour").strong());
            for u in &r.units {
                let num = |v: Option<f64>| v.map_or("—".into(), |x| format!("{x:.1}"));
                let n = m
                    .units
                    .iter()
                    .find(|x| x.id() == u.id)
                    .map_or(0, |x| x.burn.samples);
                ui.label(format!(
                    "{}: usable {:.0} · burn {}/h{} · k {}{} · {n} samples",
                    label_of(m, &u.id),
                    u.usable,
                    num(u.burn),
                    if u.burn_confident {
                        ""
                    } else {
                        " (shared pace)"
                    },
                    num(u.k),
                    if u.k_confident { "" } else { " (not learned)" },
                ));
            }
            ui.label(format!("Shared pace: {} samples", pooled.samples));
            for a in &r.assumptions {
                ui.label(match a {
                    Assumption::PooledPace => "Some accounts use the shared pace.",
                    Assumption::WeeklyCapNotApplied => {
                        "The weekly limit is not applied everywhere."
                    }
                    Assumption::WeeklyUnknown => "Some weekly values are unknown.",
                });
            }
            ui.label(RichText::new("Estimate; heavier work ends sooner.").color(theme::AMBER));
        });
    }

    fn note(&mut self, owner: &str, what: &str, r: &egui::Response) {
        self.probe.push((owner.into(), what.into(), r.rect));
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let Some(counts) = self.board.as_ref().map(|b| b.counts) else {
            return;
        };
        let tab = tab_of(&self.settings);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (p, n) in [
                (Provider::Codex, counts.0),
                (Provider::Antigravity, counts.1),
            ] {
                let on = p == tab;
                let text = RichText::new(format!("{} {n}", tab_name(p)))
                    .font(theme::strong(13.5))
                    .color(if on { theme::TEXT } else { theme::MUTED });
                let r = ui.add(egui::Button::selectable(on, text));
                self.note("tabs", tab_name(p), &r);
                if r.clicked() {
                    self.switch_tab(ui.ctx(), p);
                }
            }
            if tab == Provider::Antigravity {
                ui.add_space(8.0);
                for (key, name) in [("gemini", "Gemini"), ("claude", "Claude & GPT")] {
                    let on = docs::group_selected(&self.settings.antigravity_group, name);
                    let r = ui.add(egui::Button::selectable(on, name));
                    self.note("tabs", name, &r);
                    if r.clicked() {
                        self.change(|s| s.antigravity_group = key.into());
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let writable = self.snap.writable();
                let r = ui
                    .add_enabled(writable, egui::Button::new("Refresh"))
                    .on_hover_text("Read every account again (F5)");
                self.note("tabs", "Refresh", &r);
                if r.clicked() {
                    self.refresh();
                }
                let r = ui.button("Settings…");
                self.note("tabs", "Settings", &r);
                if r.clicked() {
                    self.backend.send(Cmd::ShimStatus);
                    self.dialog = Dialog::Settings;
                }
                let isolated = self.snap.agy_isolated(&self.cfg);
                let free = writable && matches!(self.snap.flow, Flow::Idle);
                // Right to left: Refresh, then Manage, Register existing and Add (§2 tab row). On
                // an `agy` that is not isolation-verified only Refresh is offered (A2). When the
                // row is too narrow for them (650 px with the model-group toggle), the three are
                // in one menu.
                if tab == Provider::Codex || isolated {
                    let mut open = None;
                    let items = |ui: &mut Ui, out: &mut Vec<(&'static str, egui::Response)>| {
                        out.push(("Manage", ui.button("Manage…")));
                        out.push((
                            "Register",
                            ui.add_enabled(free, egui::Button::new("Register existing…")),
                        ));
                        out.push((
                            "Add",
                            ui.add_enabled(free, egui::Button::new("Add…"))
                                .on_hover_text("Sign in to another account in your browser"),
                        ));
                    };
                    let mut out = Vec::new();
                    if ui.available_width() >= ACCOUNT_BUTTONS_WIDTH {
                        items(ui, &mut out);
                        for (what, r) in &out {
                            self.note("tabs", what, r);
                        }
                    } else {
                        let r = ui.menu_button("Accounts…", |ui| {
                            ui.set_min_width(170.0);
                            items(ui, &mut out);
                            // As in the card menu: egui itself closes it only for the mouse.
                            if out.iter().any(|(_, r)| r.clicked()) {
                                ui.close();
                            }
                        });
                        self.note("tabs", "Accounts", &r.response);
                    }
                    for (what, r) in out {
                        if r.clicked() {
                            open = Some(what);
                        }
                    }
                    match open {
                        Some("Manage") => {
                            self.dialog = Dialog::Manage {
                                search: String::new(),
                                hidden_only: false,
                            }
                        }
                        Some("Register") => {
                            self.dialog = Dialog::Register {
                                provider: tab,
                                path: String::new(),
                            }
                        }
                        Some("Add") => self.dialog = Dialog::Add { provider: tab },
                        _ => {}
                    }
                }
            });
        });
    }

    fn filters(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let rest = 118.0 + 138.0 + 176.0 + 3.0 * 8.0;
            let w = (ui.available_width() - rest).clamp(120.0, 340.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search (Ctrl+F)")
                    .desired_width(w - 12.0),
            );
            search.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search"));
            self.note("filters", "search", &search);
            if std::mem::take(&mut self.focus_search) {
                search.request_focus();
            }
            let r = egui::ComboBox::from_id_salt("filter")
                .width(118.0)
                .selected_text(self.filter.label())
                .truncate()
                .show_ui(ui, |ui| {
                    for f in Filter::ALL {
                        ui.selectable_value(&mut self.filter, f, f.label());
                    }
                })
                .response;
            let r = r.accessible_name("Filter");
            self.note("filters", "filter", &r);
            let mut sort = Sort::from_key(&self.settings.sort);
            let r = egui::ComboBox::from_id_salt("sort")
                .width(138.0)
                .selected_text(sort.label())
                .truncate()
                .show_ui(ui, |ui| {
                    for s in Sort::ALL {
                        ui.selectable_value(&mut sort, s, s.label());
                    }
                })
                .response;
            let r = r.accessible_name("Sort");
            self.note("filters", "sort", &r);
            self.change(|s| s.sort = sort.key().into());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut minutes = self.settings.interval_minutes;
                let r = ui
                    .add_enabled_ui(self.settings.auto_refresh, |ui| {
                        egui::ComboBox::from_id_salt("interval")
                            .width(66.0)
                            .selected_text(format!("{minutes} min"))
                            .show_ui(ui, |ui| {
                                for m in [1, 5, 10] {
                                    ui.selectable_value(&mut minutes, m, format!("{m} min"));
                                }
                            })
                            .response
                    })
                    .inner;
                let r = r.accessible_name("Refresh interval");
                self.note("filters", "interval", &r);
                let mut auto = self.settings.auto_refresh;
                let r = ui.checkbox(&mut auto, "Auto-refresh");
                self.note("filters", "auto", &r);
                self.change(|s| {
                    s.interval_minutes = minutes;
                    s.auto_refresh = auto;
                });
            });
        });
    }

    fn banners(&self) -> Vec<Banner> {
        let s = &self.snap;
        let mut v = Vec::new();
        let mut add = |color, text: String| {
            v.push(Banner {
                color,
                text,
                button: None,
                command: None,
            });
        };
        let tab = tab_of(&self.settings);
        match &s.mode {
            Mode::Waiting { activation: true } => add(
                theme::AMBER,
                "An update is being activated. Values are shown read-only until it ends.".into(),
            ),
            Mode::Waiting { activation: false } => add(
                theme::AMBER,
                "Another AI Quota process is writing. Values are shown read-only until it ends."
                    .into(),
            ),
            Mode::ReadOnly(why) => add(
                theme::AMBER,
                format!("The state database is read-only: {why}."),
            ),
            Mode::Blocked { reason, to } => v.push(Banner {
                color: theme::RED,
                text: format!("Activation of {to} is blocked: {reason}."),
                button: None,
                command: Some(("Resume activation", Cmd::ResumeActivation)),
            }),
            _ => {}
        }
        if let Some((id, unit)) = s.model.quarantined.first() {
            let n = s.model.quarantined.len();
            v.push(Banner {
                color: theme::RED,
                text: format!(
                    "The outcome of {} is unknown. Resets for that account stay off until you \
                     acknowledge it.",
                    if n == 1 {
                        format!("one reset ({})", label_of(&s.model, unit))
                    } else {
                        format!("{n} resets")
                    }
                ),
                button: Some((
                    "Acknowledge…",
                    Dialog::Acknowledge {
                        id: id.clone(),
                        label: label_of(&s.model, unit),
                    },
                )),
                command: None,
            });
        }
        if let Some(g) = &s.model.gates
            && s.mode == Mode::Normal
        {
            if g.reset_withheld {
                v.push(Banner {
                    color: theme::AMBER,
                    text: "State was recovered. Earlier reset and wake outcomes may be unknown."
                        .into(),
                    button: None,
                    command: Some(("I understand", Cmd::AcknowledgeStateLoss)),
                });
            }
            if g.automation_suspended {
                v.push(Banner {
                    color: theme::MUTED,
                    text: "Automation is suspended. It stays off until you turn an account's \
                           option back on."
                        .into(),
                    button: None,
                    command: None,
                });
            }
        }
        // D56: nothing is read on schedule, so the routing target lapses.
        if tab == Provider::Codex
            && !self.settings.auto_refresh
            && s.model
                .units
                .iter()
                .any(|u| u.opted_in_auto_switch && !u.hidden())
        {
            v.push(Banner {
                color: theme::AMBER,
                text: "Auto-switch needs auto-refresh. While it is off, `codex` goes back to its \
                       own login."
                    .into(),
                button: None,
                command: None,
            });
        }
        if let Some(ver) = s.unsupported(&self.cfg, tab) {
            v.push(Banner {
                color: theme::AMBER,
                text: format!(
                    "{} {ver} has not been verified with this version of AI Quota. Values may be \
                     incomplete.",
                    if tab == Provider::Codex {
                        "codex"
                    } else {
                        "agy"
                    }
                ),
                button: None,
                command: None,
            });
        }
        if tab == Provider::Antigravity
            && !s.agy_isolated(&self.cfg)
            && let Some(ver) = s.versions.get(&tab)
        {
            // A version listed as `not_isolated` is known to share one login (C11); a version
            // missing from the matrix has simply not passed V10 yet (§3.2 `isolation_unverified`).
            let known = self.cfg.matrix.entry(Cli::Agy, ver).is_some();
            let why = if known {
                format!("agy {ver} keeps one login for the whole PC")
            } else {
                format!("agy {ver} is not yet verified to keep logins apart")
            };
            v.push(Banner {
                color: theme::MUTED,
                text: format!(
                    "{why}, so only the default account is read and no account can be added."
                ),
                button: None,
                command: None,
            });
        }
        if let Some(n) = &s.notice {
            v.push(Banner {
                color: theme::RED,
                text: n.clone(),
                button: None,
                command: Some(("Dismiss", Cmd::DismissNotice)),
            });
        }
        v
    }

    fn show_banners(&mut self, ui: &mut Ui) {
        for b in self.banners() {
            let action = match (&b.button, &b.command) {
                (Some((t, _)), _) | (None, Some((t, _))) => Some(*t),
                (None, None) => None,
            };
            let width = ui.available_width();
            let bw = if action.is_some() { 146.0 } else { 0.0 };
            let g = ui.painter().layout(
                b.text.clone(),
                theme::regular(13.0),
                theme::TEXT,
                width - 24.0 - bw,
            );
            let h = g.size().y.max(if action.is_some() { 26.0 } else { 0.0 }) + 12.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, b.text.clone()));
            ui.painter().rect(
                rect,
                CornerRadius::same(7),
                theme::PANEL,
                Stroke::new(1.0, b.color),
                egui::StrokeKind::Inside,
            );
            let at = pos2(rect.min.x + 12.0, rect.center().y - g.size().y / 2.0);
            self.probe.push((
                "banner".into(),
                "text".into(),
                egui::Rect::from_min_size(at, g.size()),
            ));
            ui.painter().galley(at, g, theme::TEXT);
            if let Some(t) = action {
                let r = egui::Rect::from_min_size(
                    pos2(rect.max.x - 6.0 - 138.0, rect.center().y - 13.0),
                    vec2(138.0, 26.0),
                );
                self.probe.push(("banner".into(), t.into(), r));
                if ui.put(r, egui::Button::new(t)).clicked() {
                    match (b.button, b.command) {
                        (Some((_, d)), _) => self.dialog = d,
                        (None, Some((_, c))) => self.backend.send(c),
                        (None, None) => {}
                    }
                }
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui) {
        let Some(b) = self.board.take() else { return };
        let bar = ui.spacing().scroll.allocated_width();
        let window = ui.available_width() + 2.0 * GRID_MARGIN as f32;
        let out = ScrollArea::vertical()
            .id_salt(("grid", self.settings.tab.clone()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(e) = &b.empty {
                    self.empty(ui, e);
                    return;
                }
                // The scrollbar's width is always taken off, so its appearance moves nothing.
                let cols =
                    grid_columns(f64::from(window), Some(f64::from(bar)), b.cards.len()).max(1);
                let area = window - 2.0 * GRID_MARGIN as f32 - bar;
                let w = ((area - 12.0 * (cols as f32 - 1.0)) / cols as f32).floor();
                ui.add_space(9.0); // room for the badges of the first row
                for row in b.cards.chunks(cols) {
                    let h = row.iter().map(card::height).fold(0.0, f32::max);
                    let (r, _) = ui.allocate_exact_size(vec2(area, h), Sense::hover());
                    if ui.is_rect_visible(r.expand(10.0)) {
                        for (i, c) in row.iter().enumerate() {
                            let min = pos2(r.min.x + i as f32 * (w + 12.0), r.min.y);
                            let rect = egui::Rect::from_min_size(min, vec2(w, h));
                            self.probe.push(("grid".into(), c.id.clone(), rect));
                            let selected = self.selected.as_deref() == Some(c.id.as_str());
                            let allow = self.allow(c);
                            let acts = card::show(ui, rect, c, selected, allow, &mut self.probe);
                            for a in acts {
                                self.act(&ui.ctx().clone(), &c.id, a);
                            }
                        }
                    }
                    ui.add_space(10.0 - ui.spacing().item_spacing.y);
                }
                ui.add_space(6.0);
            });
        self.scroll = (
            out.state.clamped_offset().y,
            (out.content_size.y - out.inner_rect.height()).max(0.0),
        );
        self.board = Some(b);
    }

    fn empty(&self, ui: &mut Ui, e: &Empty) {
        let tab = tab_of(&self.settings);
        let cli = if tab == Provider::Codex {
            "codex"
        } else {
            "agy"
        };
        let (title, text, color) = match e {
            Empty::NoResults => (
                "No results".to_string(),
                "No account matches the search and filter. Press Esc to clear the search.".into(),
                theme::MUTED,
            ),
            Empty::NotSignedIn => (
                "Not signed in".into(),
                if tab == Provider::Codex {
                    "No Codex login was found on this PC. Add an account, or register a folder \
                     that already holds a login."
                        .into()
                } else {
                    "No Antigravity login was found on this PC. Sign in with the agy command, then \
                     refresh."
                        .to_string()
                },
                theme::TEXT,
            ),
            Empty::Loading => (
                "Loading…".into(),
                format!("Reading the {} login of this PC.", tab_name(tab)),
                theme::ACCENT,
            ),
            Empty::ReadFailed(a) => (
                capital(a),
                format!("The default {} login could not be read.", tab_name(tab)),
                theme::RED,
            ),
            Empty::CliMissing => (
                format!("The {cli} command was not found"),
                format!("Install {cli}, then start AI Quota again."),
                theme::AMBER,
            ),
        };
        ui.add_space(70.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title).font(theme::strong(20.0)).color(color));
            ui.add_space(4.0);
            ui.label(RichText::new(text).color(theme::MUTED));
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        let Some(b) = &self.board else { return };
        let now = (self.clock)();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let mut ink = Ink {
            painter: ui.painter().clone(),
            owner: "footer".into(),
            probe: &mut self.probe,
        };
        let seen = match (b.oldest, b.newest) {
            (Some(o), Some(n)) => {
                format!("Oldest read {} · newest {}", local::time(o), local::time(n))
            }
            _ => "Nothing read yet".into(),
        };
        let next = match self.snap.next_refresh {
            Some(t) => {
                let s = (t - now).max(0);
                format!("Next refresh in {}:{:02}", s / 60, s % 60)
            }
            None if !self.settings.auto_refresh => "Auto-refresh off".into(),
            None => "Auto-refresh paused".into(),
        };
        let failed = match b.failed_units {
            0 => "All reads ok".to_string(),
            1 => "1 read failed".into(),
            n => format!("{n} reads failed"),
        };
        let bad = b.failed_units > 0;
        let y = rect.center().y;
        let third = rect.width() / 3.0;
        for (what, x, a, t, color) in [
            ("seen", rect.min.x, Align2::LEFT_CENTER, &seen, theme::MUTED),
            (
                "next",
                rect.center().x,
                Align2::CENTER_CENTER,
                &next,
                theme::MUTED,
            ),
            (
                "failed",
                rect.max.x,
                Align2::RIGHT_CENTER,
                &failed,
                if bad { theme::RED } else { theme::MUTED },
            ),
        ] {
            ink.text(
                what,
                pos2(x, y),
                a,
                third - 6.0,
                t,
                theme::regular(12.0),
                color,
            );
        }
        let all = format!("{seen}; {next}; {failed}");
        let r = ui.interact(rect, ui.scope_id().with("footer"), Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, all.clone()));
    }

    fn dashboard(&mut self, ui: &mut Ui) {
        let m = GRID_MARGIN as i8;
        let bar = |top, bottom| {
            Frame::new().fill(theme::BG).inner_margin(Margin {
                left: m,
                right: m,
                top,
                bottom,
            })
        };
        Panel::bottom("footer")
            .frame(bar(5, 6))
            .resizable(false)
            .show(ui, |ui| self.footer(ui));
        Panel::top("top")
            .frame(bar(12, 6))
            .resizable(false)
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                self.header(ui);
                self.rotation(ui);
                self.tabs(ui);
                self.filters(ui);
                self.show_banners(ui);
            });
        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin {
                left: m,
                right: m,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| self.grid(ui));
    }
}

impl eframe::App for App {
    /// Also runs while the window is minimised: tray, focus and quit must keep working.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync();
        self.outside(ctx);
        let pause = self.dialog.pauses();
        if pause != self.paused {
            self.paused = pause;
            self.backend.send(Cmd::Pause(pause));
        }
        // Countdown, freshness and resets move with the clock.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.probe.clear();
        let ctx = ui.ctx().clone();
        let full_screen = matches!(
            self.snap.mode,
            Mode::RecoveryRequired(_)
                | Mode::Recovering
                | Mode::Choose { .. }
                | Mode::RecoveryBlocked(_)
                | Mode::OldRecovery(_)
                | Mode::Failed(_)
                | Mode::Starting
        );
        if full_screen {
            self.board = None;
            self.selected = None;
            self.dialog = Dialog::None;
            egui::CentralPanel::default()
                .frame(Frame::new().fill(theme::BG).inner_margin(Margin::same(28)))
                .show(ui, |ui| dialogs::recovery(self, ui));
            return;
        }
        self.keys(&ctx);
        self.compute();
        self.dashboard(ui);
        if self.board.as_ref().is_some_and(|b| !b.cards.is_empty())
            && let Some(f) = self.on_first_cards.take()
        {
            f();
        }
        dialogs::show(self, &ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.backend.stop();
    }
}

impl App {
    pub(crate) fn start_pick(&mut self, ctx: &egui::Context) {
        if self.picked.is_none() {
            self.picked = self.shell.pick_folder(ctx);
        }
    }
}
