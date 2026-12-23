//! Validity table (SPEC 5.1 §3.4) and the declared-window rules of §3.1 (Codex) and §3.2
//! (Antigravity). Adapters (M2) turn provider JSON into [`Raw`] values; these functions decide
//! the field state. Nothing here is inferred from earlier reads, caches or plans.

use crate::model::{Epoch, FieldState, Window};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// A provider field before validation. `Num` may hold NaN or infinities.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Raw {
    Missing,
    Null,
    Num(f64),
    Str(String),
    Bool(bool),
    /// Any object, including `{}`.
    Obj,
    Arr,
}

impl Raw {
    pub fn from_json(v: Option<&serde_json::Value>) -> Self {
        use serde_json::Value;
        match v {
            None => Raw::Missing,
            Some(Value::Null) => Raw::Null,
            Some(Value::Number(n)) => n.as_f64().map_or(Raw::Obj, Raw::Num),
            Some(Value::String(s)) => Raw::Str(s.clone()),
            Some(Value::Bool(b)) => Raw::Bool(*b),
            Some(Value::Object(_)) => Raw::Obj,
            Some(Value::Array(_)) => Raw::Arr,
        }
    }

    fn as_epoch(&self) -> Option<Epoch> {
        match self {
            Raw::Num(x) if x.is_finite() && x.fract() == 0.0 => Some(*x as Epoch),
            _ => None,
        }
    }
}

/// Classify a percent-remaining value (§3.4 first rows). Values are never clamped.
pub fn classify_percent(raw: &Raw) -> (FieldState, Option<f64>) {
    match raw {
        Raw::Missing | Raw::Null => (FieldState::Na, None),
        Raw::Num(x) if x.is_finite() && (0.0..=100.0).contains(x) => (FieldState::Valid, Some(*x)),
        _ => (FieldState::Invalid, None),
    }
}

/// Window built from a percent-remaining value and a reset time. A missing or malformed reset
/// on a valid window leaves the window valid with reset unknown (§3.4).
pub fn window_from(remaining: &Raw, resets_at: &Raw) -> Window {
    match classify_percent(remaining) {
        (FieldState::Valid, r) => Window {
            state: FieldState::Valid,
            remaining: r,
            resets_at: resets_at.as_epoch(),
        },
        (state, _) => Window::with_state(state),
    }
}

// ---------------------------------------------------------------------------------------------
// Codex (§3.1)

pub const CODEX_FIVE_HOUR_MINS: f64 = 300.0;
pub const CODEX_WEEKLY_MINS: f64 = 10080.0;

/// One of `primary` / `secondary` of `rateLimitsByLimitId.codex` (or `rateLimits`).
#[derive(Debug, Clone, PartialEq)]
pub struct CodexRawWindow {
    pub used_percent: Raw,
    pub window_duration_mins: Raw,
    pub resets_at: Raw,
}

/// The Codex 5h and weekly windows. Codex declares both for every account, so neither is ever
/// `absent`. `None` input = the declared slot is null or missing.
///
/// Each slot is classified by duration (300 → 5h, 10080 → weekly). A window no slot matches is
/// `na`. Two slots with the same duration make **both** windows `invalid` (Owner decision D2/Q1, docs/review/evidence/M1-owner-decisions.md:
/// the SPEC says "both invalid"; this build reads it as the card's 5h and weekly).
pub fn codex_windows(
    primary: Option<&CodexRawWindow>,
    secondary: Option<&CodexRawWindow>,
) -> (Window, Window) {
    let slots: Vec<&CodexRawWindow> = [primary, secondary].into_iter().flatten().collect();
    let dur = |w: &CodexRawWindow| match w.window_duration_mins {
        Raw::Num(d) => Some(d),
        _ => None,
    };
    let fives: Vec<_> = slots
        .iter()
        .filter(|w| dur(w) == Some(CODEX_FIVE_HOUR_MINS))
        .collect();
    let weeks: Vec<_> = slots
        .iter()
        .filter(|w| dur(w) == Some(CODEX_WEEKLY_MINS))
        .collect();
    if fives.len() > 1 || weeks.len() > 1 {
        return (Window::invalid(), Window::invalid());
    }
    let to_window = |w: &CodexRawWindow| {
        let remaining = match w.used_percent {
            Raw::Num(u) => Raw::Num(100.0 - u),
            ref other => other.clone(),
        };
        window_from(&remaining, &w.resets_at)
    };
    let five = fives.first().map_or_else(Window::na, |w| to_window(w));
    let week = weeks.first().map_or_else(Window::na, |w| to_window(w));
    (five, week)
}

// ---------------------------------------------------------------------------------------------
// Antigravity (§3.2)

/// One bucket of one group in `agy usage --json`, percent already converted by the adapter.
#[derive(Debug, Clone, PartialEq)]
pub struct AgyRawBucket {
    /// The `window` value, e.g. `"5h"` or `"weekly"`.
    pub window: Raw,
    pub remaining_percent: Raw,
    pub reset_time: Raw,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgyGroupWindows {
    pub five_hour: Window,
    pub weekly: Window,
    /// Unknown `window` values: shown, never ranked.
    pub unrecognised: Vec<(String, Window)>,
}

/// Declared windows of one group, from the current response only.
pub fn agy_group_windows(buckets: &[AgyRawBucket]) -> AgyGroupWindows {
    let mut by_name: BTreeMap<String, Vec<&AgyRawBucket>> = BTreeMap::new();
    let mut malformed_name = Vec::new();
    for b in buckets {
        match &b.window {
            Raw::Str(s) => by_name.entry(s.clone()).or_default().push(b),
            _ => malformed_name.push(b),
        }
    }
    let pick = |name: &str| -> Window {
        match by_name.get(name).map(Vec::as_slice) {
            None | Some([]) => Window::absent(),
            Some([b]) => window_from(&b.remaining_percent, &b.reset_time),
            Some(_) => Window::invalid(),
        }
    };
    let mut unrecognised: Vec<(String, Window)> = by_name
        .iter()
        .filter(|(k, _)| k.as_str() != "5h" && k.as_str() != "weekly")
        .map(|(k, v)| {
            let mut w = if v.len() == 1 {
                window_from(&v[0].remaining_percent, &v[0].reset_time)
            } else {
                Window::invalid()
            };
            if w.state == FieldState::Valid {
                w.state = FieldState::Unrecognised;
            }
            (k.clone(), w)
        })
        .collect();
    for _ in malformed_name {
        unrecognised.push((String::new(), Window::invalid()));
    }
    AgyGroupWindows {
        five_hour: pick("5h"),
        weekly: pick("weekly"),
        unrecognised,
    }
}

/// Windows that the previous read of the same unit declared and the current one does not. The
/// card shows `not reported` for them; eligibility ignores this (§3.2).
pub fn not_reported(previous: &AgyGroupWindows, current: &AgyGroupWindows) -> Vec<&'static str> {
    let mut out = Vec::new();
    if previous.five_hour.is_declared() && !current.five_hour.is_declared() {
        out.push("5h");
    }
    if previous.weekly.is_declared() && !current.weekly.is_declared() {
        out.push("weekly");
    }
    out
}

/// Normalized Antigravity email: trimmed, lower-cased.
pub fn agy_normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Account key `Antigravity:agy-<SHA-256 of normalized email>` (§3.2).
pub fn agy_key(email: &str) -> String {
    let digest = Sha256::digest(agy_normalize_email(email).as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("Antigravity:agy-{hex}")
}

/// One profile's read: its key and its groups.
#[derive(Debug, Clone, PartialEq)]
pub struct AgyProfileRead {
    pub profile_id: String,
    pub email: String,
    /// Last successful re-login of this profile; the most recent wins a duplicate.
    pub last_relogin_at: Option<Epoch>,
    pub groups: Vec<(String, AgyGroupWindows)>,
}

/// One Antigravity card: one per key, with the preferred profile's groups.
#[derive(Debug, Clone, PartialEq)]
pub struct AgyCard {
    pub key: String,
    pub profile_id: String,
    pub groups: Vec<(String, AgyGroupWindows)>,
}

/// Deduplicate by key before grouping (§3.2): one card per email, groups never added.
/// Preference: latest successful re-login, then the smaller profile id.
pub fn agy_cards(reads: &[AgyProfileRead]) -> Vec<AgyCard> {
    let mut best: BTreeMap<String, &AgyProfileRead> = BTreeMap::new();
    for r in reads {
        let key = agy_key(&r.email);
        let better = match best.get(&key) {
            None => true,
            Some(cur) => {
                (r.last_relogin_at, std::cmp::Reverse(&r.profile_id))
                    > (cur.last_relogin_at, std::cmp::Reverse(&cur.profile_id))
            }
        };
        if better {
            best.insert(key, r);
        }
    }
    best.into_iter()
        .map(|(key, r)| AgyCard {
            key,
            profile_id: r.profile_id.clone(),
            groups: r.groups.clone(),
        })
        .collect()
}
