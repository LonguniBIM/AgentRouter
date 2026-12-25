//! Colours and fonts.

use aq_core::display::{CardBackground, MetricColour, card_background, metric_colour};
use aq_core::model::Window;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(14, 17, 22);
pub const PANEL: Color32 = Color32::from_rgb(20, 24, 31);
pub const NEUTRAL: Color32 = Color32::from_rgb(33, 38, 47);
pub const LINE: Color32 = Color32::from_rgb(47, 54, 66);
pub const TEXT: Color32 = Color32::from_rgb(232, 236, 242);
pub const MUTED: Color32 = Color32::from_rgb(166, 176, 190);
pub const TRACK: Color32 = Color32::from_rgb(9, 11, 15);
pub const CYAN: Color32 = Color32::from_rgb(54, 211, 240);
/// The shim target: the account `codex` is routed to.
pub const TARGET: Color32 = Color32::from_rgb(214, 140, 255);
pub const ACCENT: Color32 = Color32::from_rgb(142, 160, 255);
pub const RED: Color32 = Color32::from_rgb(255, 113, 108);
pub const AMBER: Color32 = Color32::from_rgb(255, 196, 82);
pub const GREEN: Color32 = Color32::from_rgb(97, 217, 145);
pub const GREY: Color32 = Color32::from_rgb(148, 157, 170);

pub fn metric(w: &Window) -> Color32 {
    match metric_colour(w) {
        MetricColour::Red => RED,
        MetricColour::Amber => AMBER,
        MetricColour::Green => GREEN,
        MetricColour::Grey => GREY,
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Red → amber → green by weekly remaining; neutral when stale or not `valid`.
pub fn background(weekly: &Window, fresh: bool) -> Color32 {
    let (red, amber, green) = (
        Color32::from_rgb(68, 30, 34),
        Color32::from_rgb(66, 54, 26),
        Color32::from_rgb(24, 56, 42),
    );
    match card_background(weekly, fresh) {
        CardBackground::Neutral => NEUTRAL,
        CardBackground::ByWeekly(r) => {
            let r = (r as f32).clamp(0.0, 100.0);
            if r < 50.0 {
                mix(red, amber, r / 50.0)
            } else {
                mix(amber, green, (r - 50.0) / 50.0)
            }
        }
    }
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

/// Segoe UI from Windows (SPEC §2): egui's bundled font lacks Vietnamese glyphs.
pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let base = f.families[&FontFamily::Proportional].clone();
    let mut family = |name: &str, file: &str| {
        let mut list = base.clone();
        if let Ok(bytes) = std::fs::read(format!(r"C:\Windows\Fonts\{file}")) {
            f.font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            list.insert(0, name.into());
        }
        list
    };
    let regular = family("segoe", "segoeui.ttf");
    let strong = family("segoe-semibold", "seguisb.ttf");
    f.families.insert(FontFamily::Proportional, regular);
    f.families.insert(FontFamily::Name("strong".into()), strong);
    f
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.extreme_bg_color = TRACK;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = Color32::from_rgb(52, 74, 130);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = ACCENT;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = CornerRadius::same(6);
        }
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(35, 41, 52);
        v.widgets.inactive.bg_fill = Color32::from_rgb(35, 41, 52);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(48, 56, 71);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.button_padding = egui::vec2(9.0, 4.0);
        s.spacing.interact_size.y = 26.0;
        use egui::TextStyle::{Body, Button, Heading, Small};
        s.text_styles.insert(Body, regular(13.0));
        s.text_styles.insert(Button, regular(13.0));
        s.text_styles.insert(Small, regular(11.0));
        s.text_styles.insert(Heading, strong(18.0));
        // Counters and countdowns change every second; nothing here needs to fade.
        s.animation_time = 0.0;
    });
}
