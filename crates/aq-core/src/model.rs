//! Shared domain types (SPEC 5.1 §3–§4).

use serde::{Deserialize, Serialize};

/// Unix seconds (UTC).
pub type Epoch = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Codex,
    Antigravity,
}

/// Field state of one quota window (SPEC §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldState {
    /// Percent in [0, 100].
    Valid,
    /// Out of range, NaN, wrong type, `{}`, or a duplicated window.
    Invalid,
    /// Declared but null or missing.
    Na,
    /// Not declared by the current response (§3.1/§3.2); not an error.
    Absent,
    /// An Antigravity `window` value this build does not know; shown, never ranked.
    Unrecognised,
}

/// One quota window as percent remaining.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub state: FieldState,
    /// Percent remaining; `Some` only when `state == Valid`.
    pub remaining: Option<f64>,
    /// Reset time; `None` = unknown (or idle Antigravity bucket).
    pub resets_at: Option<Epoch>,
}

impl Window {
    pub fn valid(remaining: f64, resets_at: Option<Epoch>) -> Self {
        Self {
            state: FieldState::Valid,
            remaining: Some(remaining),
            resets_at,
        }
    }
    pub fn with_state(state: FieldState) -> Self {
        Self {
            state,
            remaining: None,
            resets_at: None,
        }
    }
    pub fn invalid() -> Self {
        Self::with_state(FieldState::Invalid)
    }
    pub fn na() -> Self {
        Self::with_state(FieldState::Na)
    }
    pub fn absent() -> Self {
        Self::with_state(FieldState::Absent)
    }
    pub fn is_valid(&self) -> bool {
        self.state == FieldState::Valid
    }
    /// Declared by the provider in the current response (anything but `absent`).
    pub fn is_declared(&self) -> bool {
        !matches!(self.state, FieldState::Absent)
    }
    /// Remaining percent when valid.
    pub fn valid_remaining(&self) -> Option<f64> {
        if self.is_valid() {
            self.remaining
        } else {
            None
        }
    }
}

/// Who owns the profile directory (SPEC §6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileKind {
    Managed,
    External,
    /// The default login (`~/.codex` or the real `USERPROFILE`), read-only.
    Desktop,
}

/// Codex status fields that restrict use (SPEC §3.1, §3.4). Antigravity reports none.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Restrictions {
    pub ordinary_usage_allowed: Option<bool>,
    pub rate_limit_reached_type: Option<String>,
    pub spend_control_reached: Option<bool>,
}

impl Restrictions {
    /// No restriction at all (what an Antigravity unit carries).
    pub fn none() -> Self {
        Self {
            ordinary_usage_allowed: Some(true),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credit {
    pub id: String,
    pub status: String,
}

/// `credits[]` as observed (SPEC §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreditList {
    Absent,
    WellFormed(Vec<Credit>),
    Malformed,
}

/// Reset-credit fields as observed. `available_count` keeps its raw form so that a missing,
/// negative, fractional or non-numeric value can be told apart (SPEC §3.4 last row).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResetCredits {
    pub available_count: crate::validity::Raw,
    pub credits: CreditList,
}

impl ResetCredits {
    pub fn none() -> Self {
        Self {
            available_count: crate::validity::Raw::Missing,
            credits: CreditList::Absent,
        }
    }
    /// `availableCount` as a non-negative integer, else `None`.
    pub fn valid_count(&self) -> Option<u64> {
        match self.available_count {
            crate::validity::Raw::Num(x) if x.is_finite() && x >= 0.0 && x.fract() == 0.0 => {
                Some(x as u64)
            }
            _ => None,
        }
    }
}

/// Everything the pure rules need to know about one rotation unit at one instant. Callers
/// build it from published state (§3.5) and the catalog; `fresh` is the §3.5 verdict.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitView {
    /// Stable account id (catalog id), used for ties. Antigravity units append the group.
    pub id: String,
    pub provider: Provider,
    pub profile: ProfileKind,
    pub identity_verified: bool,
    pub hidden: bool,
    pub fresh: bool,
    pub five_hour: Window,
    pub weekly: Window,
    pub restrictions: Restrictions,
    pub credits: ResetCredits,
    pub opted_in_auto_switch: bool,
    pub opted_in_wake: bool,
    /// The capability matrix allows reset for the observed CLI version (§6.3).
    pub cli_reset_supported: bool,
}

impl UnitView {
    /// A fresh, verified, managed Codex unit with no restrictions; tests and callers adjust it.
    pub fn codex(id: &str, five_hour: Window, weekly: Window) -> Self {
        Self {
            id: id.to_string(),
            provider: Provider::Codex,
            profile: ProfileKind::Managed,
            identity_verified: true,
            hidden: false,
            fresh: true,
            five_hour,
            weekly,
            restrictions: Restrictions::none(),
            credits: ResetCredits::none(),
            opted_in_auto_switch: false,
            opted_in_wake: false,
            cli_reset_supported: false,
        }
    }

    pub fn antigravity(id: &str, five_hour: Window, weekly: Window) -> Self {
        Self {
            provider: Provider::Antigravity,
            ..Self::codex(id, five_hour, weekly)
        }
    }
}

/// Tunable rotation settings (SPEC §4.1–§4.3 defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub switch_floor: f64,
    pub weekly_floor: f64,
    pub dwell_secs: i64,
    pub band: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            switch_floor: 10.0,
            weekly_floor: 3.0,
            dwell_secs: 15 * 60,
            band: 0.95,
        }
    }
}
