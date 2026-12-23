//! Small painted pieces: one-line text that truncates, ring, bar, chip.

use crate::theme;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2,
};

/// Where something was drawn: owner (a card id, or an area name), what, rectangle. Tests use it
/// to prove that nothing overlaps (T06b).
pub type Probe = (String, String, Rect);

/// Paints for one owner and records what it painted.
pub struct Ink<'a> {
    pub painter: Painter,
    pub owner: String,
    pub probe: &'a mut Vec<Probe>,
}

impl Ink<'_> {
    pub fn note(&mut self, what: &str, r: Rect) {
        self.probe.push((self.owner.clone(), what.to_string(), r));
    }

    /// One line at `anchor` of `pos`, at most `width` wide. Returns the rectangle and whether the
    /// text was cut.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        what: &str,
        pos: Pos2,
        anchor: Align2,
        width: f32,
        text: &str,
        font: FontId,
        color: Color32,
    ) -> (Rect, bool) {
        let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
        job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
        let g = self.painter.layout_job(job);
        let r = anchor.anchor_size(pos, g.size());
        let cut = g.elided;
        self.painter.galley(r.min, g, color);
        self.note(what, r);
        (r, cut)
    }

    /// 5h ring with its percentage in the middle.
    pub fn ring(&mut self, what: &str, c: Pos2, radius: f32, value: Option<f64>, color: Color32) {
        let w = radius * 0.2;
        self.painter
            .circle_stroke(c, radius, Stroke::new(w, theme::TRACK));
        if let Some(v) = value.filter(|v| *v > 0.0) {
            let sweep = std::f32::consts::TAU * (v as f32 / 100.0).min(1.0);
            let n = 60;
            let pts: Vec<Pos2> = (0..=n)
                .map(|k| {
                    let a = -std::f32::consts::FRAC_PI_2 + sweep * k as f32 / n as f32;
                    c + Vec2::angled(a) * radius
                })
                .collect();
            self.painter.add(Shape::line(pts, Stroke::new(w, color)));
        }
        let size = if value.is_some() {
            radius * 0.5
        } else {
            radius * 0.44
        };
        let text = percent(value);
        self.painter
            .text(c, Align2::CENTER_CENTER, text, theme::strong(size), color);
        self.note(
            what,
            Rect::from_center_size(c, Vec2::splat(2.0 * radius + w)),
        );
    }

    pub fn bar(&mut self, what: &str, r: Rect, value: Option<f64>, color: Color32) {
        let round = CornerRadius::same((r.height() / 2.0) as u8);
        self.painter.rect_filled(r, round, theme::TRACK);
        if let Some(v) = value.filter(|v| *v > 0.0) {
            let w = (r.width() * (v as f32 / 100.0).min(1.0)).max(r.height());
            self.painter.rect_filled(
                Rect::from_min_size(r.min, vec2(w, r.height())),
                round,
                color,
            );
        }
        self.note(what, r);
    }

    /// A small label on the card's top edge, right-aligned at `right`. Returns its left edge.
    pub fn chip(&mut self, text: &str, right: Pos2, color: Color32) -> f32 {
        let g = self
            .painter
            .layout_no_wrap(text.to_string(), theme::strong(9.5), theme::BG);
        let size = g.size() + vec2(12.0, 3.0);
        let r = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
        self.painter
            .rect_filled(r, CornerRadius::same((size.y / 2.0) as u8), color);
        self.painter.galley(r.min + vec2(6.0, 1.5), g, theme::BG);
        self.note(text, r);
        r.min.x
    }
}

/// `54%`, `15.1%`, `N/A`. A fraction is shown where rounding would hide a threshold.
pub fn percent(v: Option<f64>) -> String {
    match v {
        None => "N/A".into(),
        Some(x) if (x - x.round()).abs() < 0.05 => format!("{x:.0}%"),
        Some(x) => format!("{x:.1}%"),
    }
}
