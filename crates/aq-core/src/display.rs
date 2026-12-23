//! Pure display rules: metric colours, card background (SPEC §2 Card) and grid columns
//! (SPEC §2 Sizes). The GUI draws; these decide.

use crate::model::Window;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricColour {
    Red,
    Amber,
    Green,
    Grey,
}

/// Red ≤ 15%, amber > 15% to 40%, green > 40%, grey when not `valid`.
pub fn metric_colour(w: &Window) -> MetricColour {
    match w.valid_remaining() {
        None => MetricColour::Grey,
        Some(r) if r <= 15.0 => MetricColour::Red,
        Some(r) if r <= 40.0 => MetricColour::Amber,
        Some(_) => MetricColour::Green,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CardBackground {
    /// Red → amber → green by weekly remaining percent.
    ByWeekly(f64),
    Neutral,
}

/// Neutral when the unit is stale or its weekly window is not `valid`.
pub fn card_background(weekly: &Window, fresh: bool) -> CardBackground {
    match weekly.valid_remaining() {
        Some(r) if fresh => CardBackground::ByWeekly(r),
        _ => CardBackground::Neutral,
    }
}

pub const GRID_MARGIN: f64 = 17.0;
pub const GRID_COLUMN_GAP: f64 = 10.0;
pub const GRID_CELL: f64 = 282.0;

/// Columns = floor((card area width + 10) / 282), clamped to 1–4 and to the card count. The
/// card area is the window's client width minus both margins and the scrollbar, when shown.
pub fn grid_columns(window_width: f64, scrollbar_width: Option<f64>, cards: usize) -> usize {
    let area = window_width - 2.0 * GRID_MARGIN - scrollbar_width.unwrap_or(0.0);
    let raw = ((area + GRID_COLUMN_GAP) / GRID_CELL).floor();
    let cols = if raw.is_finite() && raw >= 1.0 {
        (raw as usize).min(4)
    } else {
        1
    };
    cols.min(cards.max(1))
}
