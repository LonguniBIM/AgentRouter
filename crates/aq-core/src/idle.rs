//! Idle 5h detection (SPEC 5.1 §3.1, §3.2): one read gives at most `possibly idle`; two
//! consecutive reads in the same generation can confirm `idle`.

use crate::model::Epoch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleVerdict {
    PossiblyIdle,
    Idle,
    Active,
    /// The reads cannot be compared (generation changed): decide nothing.
    NoDecision,
}

/// One Codex 5h read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodexIdleRead {
    pub at: Epoch,
    pub generation: u32,
    /// Integer `usedPercent` of the 5h window.
    pub used_percent: i64,
    pub resets_at: Epoch,
}

pub const MIN_GAP_SECS: i64 = 10;
const SLIDE_TOLERANCE_SECS: i64 = 2;
const WINDOW_SECS: i64 = 300 * 60;
const WINDOW_TOLERANCE_SECS: i64 = 2 * 60;

fn looks_unstarted(r: &CodexIdleRead) -> bool {
    r.used_percent == 0 && ((r.resets_at - r.at) - WINDOW_SECS).abs() <= WINDOW_TOLERANCE_SECS
}

/// Codex rule: both reads `usedPercent == 0`, ≥ 10 s apart, same generation, `resetsAt`
/// advanced by ≥ elapsed − 2 s, and `resetsAt − now` within 2 min of 300 min.
pub fn codex_idle(previous: Option<&CodexIdleRead>, current: &CodexIdleRead) -> IdleVerdict {
    if !looks_unstarted(current) {
        return IdleVerdict::Active;
    }
    let Some(prev) = previous else {
        return IdleVerdict::PossiblyIdle;
    };
    if prev.generation != current.generation {
        return IdleVerdict::NoDecision;
    }
    let elapsed = current.at - prev.at;
    if elapsed < MIN_GAP_SECS {
        return IdleVerdict::PossiblyIdle;
    }
    if !looks_unstarted(prev) {
        return IdleVerdict::PossiblyIdle;
    }
    if current.resets_at - prev.resets_at >= elapsed - SLIDE_TOLERANCE_SECS {
        IdleVerdict::Idle
    } else {
        // `resetsAt` stood still: the window is running.
        IdleVerdict::Active
    }
}

/// One Antigravity 5h bucket read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgyIdleRead {
    pub generation: u32,
    /// Fraction remaining as reported (1 = full).
    pub remaining_fraction: f64,
    pub has_reset_time: bool,
    /// The bucket carries `"disabled": true` (§3.2 A1, D7).
    pub disabled: bool,
}

fn agy_unstarted(r: &AgyIdleRead) -> bool {
    !r.disabled && r.remaining_fraction == 1.0 && !r.has_reset_time
}

/// Antigravity rule: `remaining_fraction == 1` and no `reset_time` on two consecutive reads in
/// the same generation. A `disabled` bucket is never idle (D7).
pub fn agy_idle(previous: Option<&AgyIdleRead>, current: &AgyIdleRead) -> IdleVerdict {
    if !agy_unstarted(current) {
        return IdleVerdict::Active;
    }
    match previous {
        None => IdleVerdict::PossiblyIdle,
        Some(p) if p.generation != current.generation => IdleVerdict::NoDecision,
        Some(p) if agy_unstarted(p) => IdleVerdict::Idle,
        Some(_) => IdleVerdict::PossiblyIdle,
    }
}
