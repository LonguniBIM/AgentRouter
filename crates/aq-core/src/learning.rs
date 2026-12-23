//! Learning of `k` and burn (SPEC 5.1 §4.5).

use crate::model::Epoch;

/// One fresh read of a unit, as kept for learning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LearnRead {
    pub at: Epoch,
    pub generation: u32,
    pub fresh: bool,
    pub idle: bool,
    pub five_hour_remaining: f64,
    pub five_hour_resets_at: Option<Epoch>,
    pub weekly_remaining: Option<f64>,
}

/// A sample pair: two consecutive reads of one unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SamplePair {
    /// Time of the later read.
    pub at: Epoch,
    /// 5h points used between the reads (≥ 1).
    pub d_five: f64,
    /// Weekly points used, when both reads had a weekly value.
    pub d_weekly: Option<f64>,
    pub hours: f64,
}

pub const PAIR_MIN_SECS: i64 = 60;
pub const PAIR_MAX_SECS: i64 = 90 * 60;

/// Builds the pair of two consecutive reads, or `None` when §4.5 discards it.
pub fn sample_pair(a: &LearnRead, b: &LearnRead) -> Option<SamplePair> {
    let dt = b.at - a.at;
    let same_window =
        a.five_hour_resets_at.is_some() && a.five_hour_resets_at == b.five_hour_resets_at;
    if !(a.fresh && b.fresh)
        || a.idle
        || b.idle
        || a.generation != b.generation
        || !same_window
        || !(PAIR_MIN_SECS..=PAIR_MAX_SECS).contains(&dt)
    {
        return None;
    }
    let d_five = a.five_hour_remaining - b.five_hour_remaining;
    if d_five.is_nan() || d_five < 1.0 {
        return None; // remaining increased, unchanged, or rose by < 1 point
    }
    let d_weekly = match (a.weekly_remaining, b.weekly_remaining) {
        (Some(x), Some(y)) => Some(x - y),
        _ => None,
    };
    Some(SamplePair {
        at: b.at,
        d_five,
        d_weekly,
        hours: dt as f64 / 3600.0,
    })
}

/// Pairs of consecutive reads (sorted by time).
pub fn pairs(reads: &[LearnRead]) -> Vec<SamplePair> {
    reads
        .windows(2)
        .filter_map(|w| sample_pair(&w[0], &w[1]))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    pub value: Option<f64>,
    pub confident: bool,
    /// Usable pairs counted.
    pub samples: usize,
}

impl Estimate {
    pub const NONE: Self = Self {
        value: None,
        confident: false,
        samples: 0,
    };
    pub fn confident_value(&self) -> Option<f64> {
        if self.confident { self.value } else { None }
    }
}

pub const K_WINDOW_SECS: i64 = 30 * 86_400;
pub const K_MIN_PAIRS: usize = 12;
pub const BURN_WINDOW_SECS: i64 = 14 * 86_400;
pub const BURN_HALF_LIFE_SECS: f64 = 3.0 * 86_400.0;
pub const BURN_MIN_PAIRS: usize = 8;

fn quantile(sorted: &[f64], q: f64) -> f64 {
    let pos = q * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

/// `k` = median of Δweekly/Δ5h × 100 over the last 30 days, pairs with Δ5h ≥ 2 and a positive
/// ratio. Confident at ≥ 12 pairs with IQR ≤ 50% of the median (quartiles by linear
/// interpolation).
pub fn learn_k(pairs: &[SamplePair], now: Epoch) -> Estimate {
    let mut v: Vec<f64> = pairs
        .iter()
        .filter(|p| now - p.at <= K_WINDOW_SECS && p.at <= now && p.d_five >= 2.0)
        .filter_map(|p| p.d_weekly.map(|w| w / p.d_five * 100.0))
        .filter(|r| r.is_finite() && *r > 0.0)
        .collect();
    if v.is_empty() {
        return Estimate::NONE;
    }
    v.sort_by(f64::total_cmp);
    let median = quantile(&v, 0.5);
    let iqr = quantile(&v, 0.75) - quantile(&v, 0.25);
    Estimate {
        value: Some(median),
        confident: v.len() >= K_MIN_PAIRS && iqr <= 0.5 * median,
        samples: v.len(),
    }
}

/// `burn` = exponentially weighted Δ5h per hour over the last 14 days, half-life 3 days.
/// Confident at ≥ 8 pairs.
pub fn learn_burn(pairs: &[SamplePair], now: Epoch) -> Estimate {
    let (mut num, mut den, mut n) = (0.0, 0.0, 0usize);
    for p in pairs
        .iter()
        .filter(|p| now - p.at <= BURN_WINDOW_SECS && p.at <= now)
    {
        let rate = p.d_five / p.hours;
        if !(rate.is_finite() && rate > 0.0) {
            continue;
        }
        let w = 0.5f64.powf((now - p.at) as f64 / BURN_HALF_LIFE_SECS);
        num += w * rate;
        den += w;
        n += 1;
    }
    if n == 0 {
        return Estimate::NONE;
    }
    Estimate {
        value: Some(num / den),
        confident: n >= BURN_MIN_PAIRS,
        samples: n,
    }
}
