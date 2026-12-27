//! The catalog and the published unit states as every process sees them (SPEC §3.5): loaded from
//! `state.db`, turned into the [`UnitView`]s the pure rules of `aq-core` take. The GUI, `aq read`,
//! `aq pick` and `aq plan` all start from here, so they cannot disagree.

use crate::config::Config;
use aq_core::freshness::{self, AttemptStatus, FreshnessContext, PublishedUnitState, StaleReason};
use aq_core::learning::{self, Estimate, SamplePair};
use aq_core::model::{Epoch, ProfileKind, Provider, ResetCredits, Restrictions, UnitView, Window};
use aq_providers::capabilities::Cli;
use aq_store::actions::GateRow;
use aq_store::delete::LoginFolder;
use aq_store::store::{AccountRow, Gates};
use aq_store::unit_state::UnitRow;
use aq_store::{Result, Store};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Unit names used until a default login has been identified for the first time.
pub const CODEX_DESKTOP: &str = "codex-desktop";
pub const AGY_DESKTOP: &str = "agy-desktop";

/// What a successful read observed besides the two windows. Stored with them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Info {
    pub email: Option<String>,
    pub plan: Option<String>,
    pub workspace: Option<String>,
    /// The stable identity (Codex) or key (Antigravity) of this read; `None` = unverified.
    pub identity: Option<String>,
    pub restrictions: Option<Restrictions>,
    pub credits: Option<ResetCredits>,
    /// Two consecutive reads confirmed the 5h window idle (§3.1, §3.2).
    pub idle: bool,
    /// The provider marks the 5h bucket `disabled` (D7): the value is shown with a note.
    pub five_hour_disabled: bool,
}

pub fn provider_name(p: Provider) -> &'static str {
    match p {
        Provider::Codex => "codex",
        Provider::Antigravity => "antigravity",
    }
}

pub fn parse_provider(s: &str) -> Option<Provider> {
    match s {
        "codex" => Some(Provider::Codex),
        "antigravity" => Some(Provider::Antigravity),
        _ => None,
    }
}

/// One rotation unit: an account (or the default login) and, for Antigravity, a model group.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub unit: String,
    pub grp: String,
    pub provider: Provider,
    pub kind: ProfileKind,
    /// `None` for a default login, which is not in the catalog.
    pub account: Option<AccountRow>,
    pub label: String,
    pub generation: u32,
    pub row: Option<PublishedUnitState>,
    pub info: Info,
    /// Two of a profile's reads disagree, or an id is missing: never used for decisions.
    pub identity_verified: bool,
    /// The identity to compare with the default login's.
    pub identity: Option<String>,
    pub burn: Estimate,
    pub k: Estimate,
    pub opted_in_auto_switch: bool,
    pub opted_in_wake: bool,
    /// The wake gate of a unit that can be woken (§5.6 W3).
    pub wake_gate: Option<GateRow>,
    /// The login folder of a managed account: what a deletion would do with it, and whether an
    /// interrupted one left it unusable (§5.10).
    pub login_folder: LoginFolder,
    /// The latest read failed because the provider wants the account verified in a browser. Known
    /// to the process that read it only: the published status is `error` (§3.5).
    pub asks_verification: bool,
}

impl Unit {
    /// The id used in rankings and in `nextCandidates`: `<unit>` or `<unit>/<group>`.
    pub fn id(&self) -> String {
        if self.grp.is_empty() {
            self.unit.clone()
        } else {
            format!("{}/{}", self.unit, self.grp)
        }
    }

    pub fn hidden(&self) -> bool {
        self.account.as_ref().is_some_and(|a| a.hidden)
    }

    pub fn attempt_status(&self) -> Option<AttemptStatus> {
        self.row.as_ref().and_then(|r| r.attempt_status)
    }

    pub fn windows(&self) -> (Window, Window) {
        self.row
            .as_ref()
            .and_then(|r| r.values.as_ref())
            .map_or((Window::na(), Window::na()), |v| (v.five_hour, v.weekly))
    }
}

/// Everything loaded from the store at one instant.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub units: Vec<Unit>,
    pub gates: Option<Gates>,
    /// `false` when the database cannot authorize anything: recovery pending or another major.
    pub recovery_ok: bool,
    pub pooled_codex: Option<Estimate>,
    pub pooled_agy: Option<Estimate>,
    pub quarantined: Vec<(String, String)>,
    /// The routing target row (§4.3), possibly lapsed.
    pub shim_target: Option<aq_core::routing::ShimTarget>,
}

/// Learned values are recomputed only when a unit gets a new sample.
#[derive(Debug, Default)]
pub struct LearnCache {
    pairs: HashMap<(String, String), Vec<SamplePair>>,
}

impl LearnCache {
    pub fn invalidate(&mut self, unit: &str, grp: &str) {
        self.pairs.remove(&(unit.to_string(), grp.to_string()));
    }

    pub fn forget(&mut self, unit: &str) {
        self.pairs.retain(|k, _| k.0 != unit);
    }

    fn pairs(&mut self, store: &Store, unit: &str, grp: &str, now: Epoch) -> Vec<SamplePair> {
        self.pairs
            .entry((unit.to_string(), grp.to_string()))
            .or_insert_with(|| {
                store
                    .samples(unit, grp, now - learning::K_WINDOW_SECS)
                    .map(|r| learning::pairs(&r))
                    .unwrap_or_default()
            })
            .clone()
    }
}

/// The rows of the default login currently signed in: those of the unit with the latest attempt.
/// Rows of an identity that was signed in before are kept in the database and ignored (§3.2 A2).
fn current_default<'a>(
    rows: &'a [UnitRow],
    accounts: &[AccountRow],
    provider: Provider,
) -> Option<&'a str> {
    rows.iter()
        .filter(|r| r.provider == provider_name(provider))
        .filter(|r| !accounts.iter().any(|a| a.id == r.unit))
        // `max_by_key` keeps the last maximum: on a tie, the unit first published later.
        .max_by_key(|r| r.state.attempt_at)
        .map(|r| r.unit.as_str())
}

impl Model {
    /// `current` overrides the default-login unit when the caller has just read it.
    pub fn load(
        store: &Store,
        now: Epoch,
        cache: &mut LearnCache,
        current: &HashMap<Provider, String>,
    ) -> Result<Model> {
        let gates = store.gates()?;
        let accounts = store.accounts()?;
        let rows = store.unit_rows()?;
        let mut units = Vec::new();
        let mut pooled: HashMap<Provider, Vec<SamplePair>> = HashMap::new();
        let mut push = |unit: &str,
                        grp: &str,
                        provider: Provider,
                        account: Option<&AccountRow>,
                        row: Option<&UnitRow>|
         -> Result<()> {
            let info: Info = row
                .and_then(|r| r.info.clone())
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            let p = cache.pairs(store, unit, grp, now);
            let opt = |k: &str| account.is_some() && store.optin(unit, grp, k).unwrap_or(false);
            let identity = account
                .map(|a| a.stable_identity.clone())
                .or_else(|| info.identity.clone());
            units.push(Unit {
                unit: unit.to_string(),
                grp: grp.to_string(),
                provider,
                kind: match account.map(|a| a.kind.as_str()) {
                    Some("managed") => ProfileKind::Managed,
                    Some(_) => ProfileKind::External,
                    None => ProfileKind::Desktop,
                },
                label: account.map_or_else(|| "Desktop".into(), |a| a.label.clone()),
                generation: account.and_then(|a| a.active_generation).unwrap_or(0),
                identity_verified: info.identity.is_some() && info.identity == identity,
                identity,
                account: account.cloned(),
                row: row.map(|r| r.state.clone()),
                burn: learning::learn_burn(&p, now),
                k: learning::learn_k(&p, now),
                opted_in_auto_switch: opt("auto_switch"),
                opted_in_wake: opt("wake"),
                wake_gate: account
                    .filter(|a| a.kind == "managed" && grp == crate::wake::group(provider))
                    .and_then(|_| store.wake_gate(unit, grp).ok()),
                login_folder: account.map_or(LoginFolder::NotManaged, |a| store.login_folder(a)),
                asks_verification: false,
                info,
            });
            pooled.entry(provider).or_default().extend(p);
            Ok(())
        };
        let mut add = |unit: &str, provider: Provider, account: Option<&AccountRow>| {
            let mut mine: Vec<&UnitRow> = rows.iter().filter(|r| r.unit == unit).collect();
            // The placeholder row of an Antigravity profile whose groups were not known yet.
            if mine.iter().any(|r| !r.grp.is_empty()) {
                mine.retain(|r| !r.grp.is_empty());
            }
            if mine.is_empty() {
                return push(unit, "", provider, account, None);
            }
            for r in mine {
                push(unit, &r.grp, provider, account, Some(r))?;
            }
            Ok(())
        };
        for a in &accounts {
            if let Some(p) = parse_provider(&a.provider) {
                add(&a.id, p, Some(a))?;
            }
        }
        for p in [Provider::Codex, Provider::Antigravity] {
            let unit = current
                .get(&p)
                .map(String::as_str)
                .or_else(|| current_default(&rows, &accounts, p));
            if let Some(u) = unit {
                add(u, p, None)?;
            }
        }
        let pool = |p: Provider| pooled.get(&p).map(|v| learning::learn_burn(v, now));
        Ok(Model {
            pooled_codex: pool(Provider::Codex),
            pooled_agy: pool(Provider::Antigravity),
            units,
            recovery_ok: gates.recovery_ok,
            gates: Some(gates),
            quarantined: store.quarantined_resets().unwrap_or_default(),
            shim_target: store.shim_target().unwrap_or_default(),
        })
    }

    pub fn pooled(&self, p: Provider) -> Estimate {
        match p {
            Provider::Codex => self.pooled_codex,
            Provider::Antigravity => self.pooled_agy,
        }
        .unwrap_or(Estimate::NONE)
    }

    /// §3.5 at `now`.
    pub fn freshness(&self, u: &Unit, now: Epoch) -> std::result::Result<(), StaleReason> {
        let ctx = FreshnessContext {
            active_generation: u.generation,
            catalog_revision: self.gates.map_or(0, |g| g.catalog_revision),
            recovery_ok: self.recovery_ok,
        };
        freshness::evaluate(u.row.as_ref(), &ctx, now)
    }

    pub fn view(&self, u: &Unit, cfg: &Config, now: Epoch) -> UnitView {
        let (five_hour, weekly) = u.windows();
        let version = u.row.as_ref().and_then(|r| r.cli_version.as_deref());
        UnitView {
            id: u.id(),
            provider: u.provider,
            profile: u.kind,
            identity_verified: u.identity_verified,
            hidden: u.hidden(),
            fresh: self.freshness(u, now).is_ok(),
            five_hour,
            weekly,
            restrictions: u.info.restrictions.clone().unwrap_or(match u.provider {
                Provider::Codex => Restrictions::default(),
                Provider::Antigravity => Restrictions::none(),
            }),
            credits: u.info.credits.clone().unwrap_or(ResetCredits::none()),
            opted_in_auto_switch: u.opted_in_auto_switch,
            opted_in_wake: u.opted_in_wake,
            cli_reset_supported: u.provider == Provider::Codex
                && version.is_some_and(|v| cfg.matrix.lookup(Cli::Codex, v).reset),
        }
    }

    /// The default login's identity, when its last read is known.
    pub fn default_login(&self, p: Provider) -> Option<&Unit> {
        self.units
            .iter()
            .find(|u| u.provider == p && u.kind == ProfileKind::Desktop)
    }

    /// The units every list starts from: a default login that is also a catalog profile is left
    /// out, because the profile wins (§3.2, §5.1).
    pub fn listed(&self, p: Provider) -> impl Iterator<Item = &Unit> {
        let taken = self.default_login(p).and_then(|d| d.identity.clone());
        let covered = taken.is_some_and(|id| {
            self.units.iter().any(|u| {
                u.provider == p && u.account.is_some() && u.identity.as_deref() == Some(&id)
            })
        });
        self.units
            .iter()
            .filter(move |u| u.provider == p && !(covered && u.kind == ProfileKind::Desktop))
    }
}
