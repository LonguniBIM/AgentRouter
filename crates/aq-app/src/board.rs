//! The dashboard as data (SPEC §2): cards, search, filter, sort, pins, header statistics, badge,
//! rotation line, footer and banners. Pure; the GUI only draws the result.

use crate::config::Config;
use crate::docs::{group_selected, rotation};
use crate::model::{Model, Unit};
use aq_core::eligibility::{self, AdvisoryFlag, Exclusion, RecoveryGate};
use aq_core::freshness::{AttemptStatus, StaleReason};
use aq_core::model::{Epoch, FieldState, ProfileKind, Provider, Settings, UnitView, Window};
use aq_core::ranking::{self, Recommendation};
use aq_core::runway::Runway;
use aq_core::wake::{SuspendReason, suspend_text};
use aq_store::delete::LoginFolder;
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    PinnedPrimary,
    ErrorNa,
    Low,
    ResetAvailable,
    Healthy,
}

impl Filter {
    pub const ALL: [Filter; 6] = [
        Filter::All,
        Filter::PinnedPrimary,
        Filter::ErrorNa,
        Filter::Low,
        Filter::ResetAvailable,
        Filter::Healthy,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All accounts",
            Filter::PinnedPrimary => "Pinned / Primary",
            Filter::ErrorNa => "Error / N/A",
            Filter::Low => "≤ 15%",
            Filter::ResetAvailable => "Reset available",
            Filter::Healthy => "Healthy",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Default,
    FiveHourDesc,
    WeeklyDesc,
    WeeklyAsc,
    NextReset,
    Name,
}

impl Sort {
    pub const ALL: [Sort; 6] = [
        Sort::Default,
        Sort::FiveHourDesc,
        Sort::WeeklyDesc,
        Sort::WeeklyAsc,
        Sort::NextReset,
        Sort::Name,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Sort::Default => "Default order",
            Sort::FiveHourDesc => "5h, high to low",
            Sort::WeeklyDesc => "Weekly, high to low",
            Sort::WeeklyAsc => "Weekly, low to high",
            Sort::NextReset => "Next reset",
            Sort::Name => "Name A–Z",
        }
    }
    /// The value stored in `settings.json`.
    pub fn key(self) -> &'static str {
        match self {
            Sort::Default => "default",
            Sort::FiveHourDesc => "fiveHourDesc",
            Sort::WeeklyDesc => "weeklyDesc",
            Sort::WeeklyAsc => "weeklyAsc",
            Sort::NextReset => "nextReset",
            Sort::Name => "name",
        }
    }
    pub fn from_key(k: &str) -> Sort {
        Sort::ALL
            .into_iter()
            .find(|s| s.key() == k)
            .unwrap_or_default()
    }
}

/// How a card relates to the default login (§2 F03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Primary {
    App,
    EmailOnly,
    No,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Good,
    Warn,
    Bad,
}

/// Wake as a card shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeState {
    pub opted_in: bool,
    /// Why it is paused (W8), until the user turns it on again.
    pub paused: Option<SuspendReason>,
}

impl Section {
    /// "Wake paused: <reason>" (W8), for a unit the user wants woken.
    pub fn wake_note(&self) -> Option<String> {
        let w = self.wake.filter(|w| w.opted_in)?;
        w.paused
            .map(|r| format!("Wake paused: {}", suspend_text(r)))
    }
}

/// One rotation unit of a card.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// Empty for Codex.
    pub group: String,
    pub view: UnitView,
    pub stale: Option<StaleReason>,
    pub attempt: Option<AttemptStatus>,
    pub observed_at: Option<Epoch>,
    pub idle: bool,
    /// The provider marks the 5h bucket `disabled` (D7): shown as a note, never idle.
    pub five_hour_disabled: bool,
    /// The wake opt-in and gate of a unit that can be woken (§5.6).
    pub wake: Option<WakeState>,
    pub status: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// Catalog id, or the unit name of a default login.
    pub id: String,
    pub provider: Provider,
    pub kind: ProfileKind,
    pub label: String,
    pub title: String,
    pub nickname: Option<String>,
    pub email: Option<String>,
    pub plan: Option<String>,
    pub workspace: Option<String>,
    pub pinned: bool,
    pub primary: Primary,
    pub recommended: bool,
    /// A first read is running and nothing was published yet.
    pub loading: bool,
    pub refreshing: bool,
    pub sections: Vec<Section>,
    /// The section the tab ranks and sorts by.
    pub focus: usize,
    /// The auto-switch opt-in; offered for managed Codex accounts only (§4.1).
    pub auto_switch: bool,
    /// The account the shim would launch `codex` with now (§2: its own accent).
    pub shim_target: bool,
}

impl Card {
    pub fn focused(&self) -> &Section {
        &self.sections[self.focus]
    }

    /// The unit of this card that can be woken: the account, or its Gemini group (OD-2).
    pub fn wake(&self) -> Option<WakeState> {
        self.sections.iter().find_map(|s| s.wake)
    }

    fn windows(&self) -> impl Iterator<Item = &Window> {
        self.sections
            .iter()
            .flat_map(|s| [&s.view.five_hour, &s.view.weekly])
    }

    pub fn is_low(&self) -> bool {
        self.windows()
            .any(|w| w.valid_remaining().is_some_and(|r| r <= 15.0))
    }

    /// Any declared window `invalid` or `na`, or the last attempt failed.
    pub fn is_error(&self) -> bool {
        !self.loading
            && (self
                .windows()
                .any(|w| matches!(w.state, FieldState::Invalid | FieldState::Na))
                || self.failed())
    }

    pub fn failed(&self) -> bool {
        self.sections
            .iter()
            .any(|s| s.attempt.is_some_and(|a| a != AttemptStatus::Ok))
    }

    fn is_healthy(&self) -> bool {
        self.sections.iter().all(|s| {
            let v = &s.view;
            let declared: Vec<&Window> = [&v.five_hour, &v.weekly]
                .into_iter()
                .filter(|w| w.is_declared())
                .collect();
            v.fresh
                && !declared.is_empty()
                && declared
                    .iter()
                    .all(|w| w.valid_remaining().is_some_and(|r| r > 15.0))
                && (v.provider != Provider::Codex
                    || (v.restrictions.ordinary_usage_allowed != Some(false)
                        && v.restrictions.rate_limit_reached_type.is_none()
                        && v.restrictions.spend_control_reached != Some(true)))
        })
    }

    fn next_reset(&self, now: Epoch) -> Option<Epoch> {
        let v = &self.focused().view;
        [&v.five_hour, &v.weekly]
            .into_iter()
            .filter(|w| w.is_valid())
            .filter_map(|w| w.resets_at)
            .filter(|t| *t > now)
            .min()
    }
}

/// Why a tab shows no card. Each looks different (§2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Empty {
    NoResults,
    NotSignedIn,
    Loading,
    /// Why the default login could not be read.
    ReadFailed(&'static str),
    CliMissing,
}

#[derive(Debug, Clone)]
pub struct Query<'a> {
    pub tab: Provider,
    pub group: &'a str,
    pub search: &'a str,
    pub filter: Filter,
    pub sort: Sort,
    pub pins: &'a [String],
}

#[derive(Debug, Clone)]
pub struct Board {
    pub cards: Vec<Card>,
    /// Cards per tab before search and filter: Codex, Antigravity.
    pub counts: (usize, usize),
    pub low: usize,
    pub errors: usize,
    /// Over the cards shown, after search and filter.
    pub recommendation: Recommendation,
    /// Over the whole tab, as `aq plan` reports it.
    pub next: Vec<String>,
    pub runway: Runway,
    pub empty: Option<Empty>,
    pub oldest: Option<Epoch>,
    pub newest: Option<Epoch>,
    pub failed_units: usize,
}

fn text(e: Exclusion) -> String {
    let mut s = e.text().to_string();
    if let Some(c) = s.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    s
}

pub fn attempt_text(a: AttemptStatus) -> &'static str {
    match a {
        AttemptStatus::Ok => "ok",
        AttemptStatus::Timeout => "Read failed: timeout",
        AttemptStatus::Error => "Read failed: CLI error",
        AttemptStatus::Malformed => "Read failed: malformed response",
        AttemptStatus::AuthFailure => "Not signed in",
        AttemptStatus::IsolationUnverified => "Not read: agy version not isolation-verified",
        AttemptStatus::IdentityChanged => "Read discarded: the login changed",
    }
}

/// As [`attempt_text`], for the card of `u`: an account's folder that returned another identity
/// holds another account (§5.4, D75), and the user can do something about a refusal that asks to
/// verify the account.
pub fn unit_attempt_text(u: &Unit, a: AttemptStatus) -> &'static str {
    match a {
        AttemptStatus::IdentityChanged if u.account.is_some() => {
            "Not used: its login folder holds another account"
        }
        AttemptStatus::Error if u.asks_verification => {
            "Not read: Google asks you to verify this account"
        }
        a => attempt_text(a),
    }
}

fn stale_text(r: &StaleReason) -> String {
    match r {
        StaleReason::NoRow => "Not read yet".into(),
        StaleReason::LatestAttemptFailed(a) => attempt_text(*a).into(),
        StaleReason::Expired => "Stale: last read too old".into(),
        StaleReason::ObservedInFuture => "Stale: clock went backwards".into(),
        StaleReason::GenerationChanged => "Stale: login changed".into(),
        StaleReason::RevisionChanged => "Stale: account list changed".into(),
        StaleReason::ResetPassed => "Stale: reset time passed".into(),
        StaleReason::RecoveryPending => "Stale: recovery pending".into(),
        // A failed first read has no observation: say what failed.
        StaleReason::MissingField(_) => "Stale: incomplete record".into(),
    }
}

/// What an interrupted deletion left of the login folder of `u` (§5.10); nothing reads it then.
pub fn folder_text(u: &Unit) -> Option<&'static str> {
    match u.login_folder {
        LoginFolder::PartlyDeleted => Some("Not signed in: its login folder was partly deleted"),
        LoginFolder::Staged(_) => {
            Some("Its login folder could not be put back. The next start of AI Quota tries again")
        }
        _ => None,
    }
}

fn status(view: &UnitView, stale: Option<&StaleReason>, u: &Unit, s: &Settings) -> (String, Tone) {
    if let Some(t) = folder_text(u) {
        return (t.into(), Tone::Bad);
    }
    if let Some(r) = stale {
        return match (r, u.attempt_status()) {
            (StaleReason::MissingField(_), Some(a)) if a != AttemptStatus::Ok => {
                (unit_attempt_text(u, a).into(), Tone::Bad)
            }
            (StaleReason::LatestAttemptFailed(a), _) => {
                (unit_attempt_text(u, *a).into(), Tone::Bad)
            }
            _ => (stale_text(r), Tone::Muted),
        };
    }
    match eligibility::advisory(view, s) {
        Ok(flags) if flags.contains(&AdvisoryFlag::UsagePermissionUnknown) => {
            ("Usage permission unknown".into(), Tone::Warn)
        }
        Ok(flags) if flags.contains(&AdvisoryFlag::SpendCap) => {
            ("Spend cap reached".into(), Tone::Warn)
        }
        Ok(_) => ("Available".into(), Tone::Good),
        Err(e @ (Exclusion::FiveHourAtFloor | Exclusion::WeeklyAtFloor)) => (text(e), Tone::Warn),
        Err(e) => (text(e), Tone::Bad),
    }
}

fn is_placeholder(u: &Unit) -> bool {
    // A default login that was never identified and never returned values is not an account.
    u.kind == ProfileKind::Desktop && u.row.as_ref().is_none_or(|r| r.values.is_none())
}

fn same_email(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
            !a.is_empty() && a == b
        }
        _ => false,
    }
}

/// Splits `acc10` into (`acc`, 10) so that labels sort naturally.
fn natural(label: &str) -> (String, u64) {
    let head = label.trim_end_matches(|c: char| c.is_ascii_digit());
    (
        head.to_lowercase(),
        label[head.len()..].parse().unwrap_or(0),
    )
}

fn cards(
    model: &Model,
    cfg: &Config,
    q: &Query<'_>,
    p: Provider,
    refreshing: &dyn Fn(&Unit) -> bool,
    s: &Settings,
    now: Epoch,
) -> Vec<Card> {
    let default = model.default_login(p);
    // F03: the default login's identity must come from a fresh read to mark a card (§2 filter).
    let default_id = default
        .filter(|d| d.identity_verified && model.freshness(d, now).is_ok())
        .and_then(|d| d.identity.clone());
    let default_email = default.and_then(|d| d.info.email.clone());
    let mut out: Vec<Card> = Vec::new();
    for u in model
        .listed(p)
        .filter(|u| !u.hidden() && !is_placeholder(u))
    {
        let view = model.view(u, cfg, now);
        let stale = model.freshness(u, now).err();
        let (status, tone) = status(&view, stale.as_ref(), u, s);
        let section = Section {
            group: u.grp.clone(),
            stale,
            attempt: u.attempt_status(),
            observed_at: u.row.as_ref().and_then(|r| r.observed_at),
            idle: u.info.idle,
            five_hour_disabled: u.info.five_hour_disabled,
            wake: u.wake_gate.as_ref().map(|g| WakeState {
                opted_in: u.opted_in_wake,
                paused: crate::wake::paused_reason(g),
            }),
            status,
            tone,
            view,
        };
        if let Some(c) = out.iter_mut().find(|c| c.id == u.unit) {
            c.sections.push(section);
            continue;
        }
        let nickname = u.account.as_ref().and_then(|a| a.nickname.clone());
        let email = u.info.email.clone();
        let title = nickname
            .clone()
            .or_else(|| u.info.workspace.clone())
            .or_else(|| {
                let local = email.as_deref()?.split('@').next()?.trim();
                (!local.is_empty()).then(|| local.to_string())
            })
            .unwrap_or_else(|| u.label.clone());
        let primary = if u.kind == ProfileKind::Desktop {
            Primary::No
        } else if default_id.is_some() && u.identity_verified && u.identity == default_id {
            Primary::App
        } else if same_email(default_email.as_deref(), email.as_deref()) {
            Primary::EmailOnly
        } else {
            Primary::No
        };
        let refreshing = refreshing(u);
        out.push(Card {
            id: u.unit.clone(),
            provider: p,
            kind: u.kind,
            label: u.label.clone(),
            title,
            nickname,
            email,
            plan: u.info.plan.clone(),
            workspace: u.info.workspace.clone(),
            pinned: q.pins.contains(&u.unit),
            primary,
            recommended: false,
            loading: u.row.is_none() && refreshing,
            refreshing,
            sections: vec![section],
            focus: 0,
            auto_switch: u.opted_in_auto_switch,
            shim_target: model
                .shim_target
                .as_ref()
                .is_some_and(|t| t.account_ref == u.unit && now < t.valid_until),
        });
    }
    for c in &mut out {
        c.sections
            .sort_by_key(|s| (!group_selected("gemini", &s.group), s.group.clone()));
        c.focus = c
            .sections
            .iter()
            .position(|s| p == Provider::Codex || group_selected(q.group, &s.group))
            .unwrap_or(0);
    }
    // Default order: managed, registered, Desktop; then the number of the label.
    out.sort_by_key(|c| {
        let kind = match c.kind {
            ProfileKind::Managed => 0,
            ProfileKind::External => 1,
            ProfileKind::Desktop => 2,
        };
        (kind, natural(&c.label), c.id.clone())
    });
    out
}

fn matches(c: &Card, search: &str) -> bool {
    let needle = search.trim().to_lowercase();
    needle.is_empty()
        || [
            Some(&c.title),
            c.email.as_ref(),
            Some(&c.label),
            c.workspace.as_ref(),
            c.plan.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|t| t.to_lowercase().contains(&needle))
}

/// `Some` before `None`, whatever the direction.
fn missing_last<T>(a: Option<T>, b: Option<T>, cmp: impl Fn(&T, &T) -> Ordering) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => cmp(&a, &b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn sort(cards: &mut [Card], by: Sort, now: Epoch) {
    let five = |c: &Card| c.focused().view.five_hour.valid_remaining();
    let week = |c: &Card| c.focused().view.weekly.valid_remaining();
    if by != Sort::Default {
        cards.sort_by(|a, b| {
            match by {
                Sort::Default => Ordering::Equal,
                Sort::FiveHourDesc => missing_last(five(a), five(b), |x, y| y.total_cmp(x)),
                Sort::WeeklyDesc => missing_last(week(a), week(b), |x, y| y.total_cmp(x)),
                Sort::WeeklyAsc => missing_last(week(a), week(b), |x, y| x.total_cmp(y)),
                Sort::NextReset => missing_last(a.next_reset(now), b.next_reset(now), Epoch::cmp),
                Sort::Name => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            }
            .then_with(|| a.id.cmp(&b.id))
        });
    }
    cards.sort_by_key(|c| !c.pinned); // stable: relative order kept
}

/// Builds one tab. `refreshing` says whether a unit's read is in flight; `cli_found` whether the
/// tab's CLI exists.
pub fn build(
    model: &Model,
    cfg: &Config,
    q: &Query<'_>,
    refreshing: &dyn Fn(&Unit) -> bool,
    s: &Settings,
    now: Epoch,
) -> Board {
    let other = match q.tab {
        Provider::Codex => Provider::Antigravity,
        Provider::Antigravity => Provider::Codex,
    };
    let mut all = cards(model, cfg, q, q.tab, refreshing, s, now);
    let n_other = cards(model, cfg, q, other, refreshing, s, now).len();
    let total = all.len();
    let observed: Vec<Epoch> = all
        .iter()
        .flat_map(|c| c.sections.iter().filter_map(|s| s.observed_at))
        .collect();
    let failed_units = all
        .iter()
        .flat_map(|c| &c.sections)
        .filter(|s| s.attempt.is_some_and(|a| a != AttemptStatus::Ok))
        .count();
    let gate = RecoveryGate {
        recovery_ok: model.recovery_ok,
        reset_withheld: model.gates.is_some_and(|g| g.reset_withheld),
    };
    all.retain(|c| {
        matches(c, q.search)
            && match q.filter {
                Filter::All => true,
                Filter::PinnedPrimary => {
                    c.pinned || (c.primary == Primary::App && c.focused().view.fresh)
                }
                Filter::ErrorNa => c.is_error(),
                Filter::Low => c.is_low(),
                Filter::ResetAvailable => eligibility::reset_base(&c.focused().view, gate).is_ok(),
                Filter::Healthy => c.is_healthy(),
            }
    });
    sort(&mut all, q.sort, now);

    let in_group =
        |c: &Card| q.tab == Provider::Codex || group_selected(q.group, &c.focused().group);
    let views: Vec<UnitView> = all
        .iter()
        .filter(|c| in_group(c))
        .map(|c| c.focused().view.clone())
        .collect();
    let recommendation = ranking::recommend(&views, now, s);
    for c in &mut all {
        c.recommended =
            in_group(c) && recommendation.badge.as_deref() == Some(c.focused().view.id.as_str());
    }
    let (_, tab_rec, runway) = rotation(model, cfg, q.tab, q.group, s, now);

    let empty = all.is_empty().then(|| {
        let default = model.default_login(q.tab);
        let binary = match q.tab {
            Provider::Codex => &cfg.codex,
            Provider::Antigravity => &cfg.agy,
        };
        if total > 0 {
            Empty::NoResults
        } else if binary.is_none() {
            Empty::CliMissing
        } else {
            match default.and_then(|u| u.attempt_status().map(|a| (u, a))) {
                None => Empty::Loading,
                Some((_, AttemptStatus::AuthFailure | AttemptStatus::Ok)) => Empty::NotSignedIn,
                Some((u, a)) => Empty::ReadFailed(unit_attempt_text(u, a)),
            }
        }
    });
    Board {
        counts: match q.tab {
            Provider::Codex => (total, n_other),
            Provider::Antigravity => (n_other, total),
        },
        low: all.iter().filter(|c| c.is_low()).count(),
        errors: all.iter().filter(|c| c.is_error()).count(),
        recommendation,
        next: tab_rec.next,
        runway,
        empty,
        oldest: observed.iter().min().copied(),
        newest: observed.iter().max().copied(),
        failed_units,
        cards: all,
    }
}
