//! `aq read`, `aq pick codex` and `aq plan` (SPEC §6.5) as functions of the loaded [`Model`].

use crate::config::Config;
use crate::model::{Model, Unit};
use aq_core::contract::{
    ExitCode, PickDoc, PickInput, PlanDoc, ReadDoc, SCHEMA_VERSION, UnitDoc, WindowDoc, pick,
    rfc3339,
};
use aq_core::eligibility;
use aq_core::model::{Epoch, ProfileKind, Provider, Settings, UnitView};
use aq_core::ranking::{self, Recommendation};
use aq_core::runway::{Runway, RunwayInput, runway};
use aq_store::Store;

/// The rotation floors of `settings.json` as `aq-core` takes them.
pub fn rules(s: &aq_store::settings::Settings) -> Settings {
    Settings {
        switch_floor: s.switch_floor,
        weekly_floor: s.weekly_floor,
        dwell_secs: i64::from(s.dwell_minutes) * 60,
        ..Settings::default()
    }
}

/// Whether a model group belongs to the chosen side of the `Gemini` / `Claude & GPT` toggle.
pub fn group_selected(setting: &str, grp: &str) -> bool {
    (setting == "gemini") == grp.to_lowercase().contains("gemini")
}

fn cli_supported(cfg: &Config, u: &Unit) -> bool {
    cfg.supported(
        u.provider,
        u.row.as_ref().and_then(|r| r.cli_version.as_deref()),
    )
}

pub fn read_doc(
    model: &Model,
    cfg: &Config,
    provider: Option<Provider>,
    all: bool,
    recovery_state: &str,
    now: Epoch,
) -> ReadDoc {
    let mut units = Vec::new();
    for p in [Provider::Codex, Provider::Antigravity] {
        if provider.is_some_and(|want| want != p) {
            continue;
        }
        for u in model.listed(p).filter(|u| all || !u.hidden()) {
            let fresh = model.freshness(u, now);
            let (five_hour, weekly) = u.windows();
            let row = u.row.as_ref();
            units.push(UnitDoc {
                account_ref: u.unit.clone(),
                provider: p,
                group: (!u.grp.is_empty()).then(|| u.grp.clone()),
                label: u.label.clone(),
                profile: u.kind,
                hidden: u.hidden(),
                generation: u.generation,
                fresh: fresh.is_ok(),
                stale_reason: fresh.err().map(|r| r.code().to_string()),
                attempt_status: u.attempt_status(),
                observed_at: row.and_then(|r| r.observed_at).map(rfc3339),
                attempt_at: row.and_then(|r| r.attempt_at).map(rfc3339),
                ttl_seconds: row.and_then(|r| r.ttl_seconds),
                producer_epoch: row.and_then(|r| r.producer_epoch).map(rfc3339),
                cli_version: row.and_then(|r| r.cli_version.clone()),
                cli_supported: cli_supported(cfg, u),
                five_hour: WindowDoc::from(&five_hour),
                weekly: WindowDoc::from(&weekly),
            });
        }
    }
    ReadDoc {
        schema_version: SCHEMA_VERSION,
        generated_at: rfc3339(now),
        recovery_state: recovery_state.to_string(),
        units,
    }
}

/// `aq pick codex`. The caller has already checked the journal and recovery gates.
pub fn pick_doc(
    model: &Model,
    cfg: &Config,
    store: &Store,
    s: &Settings,
    now: Epoch,
) -> Result<PickDoc, ExitCode> {
    let candidates: Vec<(&Unit, UnitView, bool)> = model
        .units
        .iter()
        .filter(|u| u.provider == Provider::Codex && u.kind == ProfileKind::Managed)
        .map(|u| {
            let mut v = model.view(u, cfg, now);
            // A generation directory that is gone cannot be handed out.
            v.fresh &= store
                .generation_dir(&u.unit, u.generation)
                .is_ok_and(|d| d.is_dir());
            (u, v, cli_supported(cfg, u))
        })
        .collect();
    let pool: Vec<PickInput<'_>> = candidates
        .iter()
        .map(|(_, view, cli_supported)| PickInput {
            view,
            cli_supported: *cli_supported,
        })
        .collect();
    let best = pick(true, &pool, now, s)?;
    let u = candidates
        .iter()
        .find(|(_, v, _)| v.id == best.id)
        .map(|(u, _, _)| *u)
        .ok_or(ExitCode::Internal)?;
    let row = u.row.as_ref().ok_or(ExitCode::Internal)?;
    let home = store
        .generation_dir(&u.unit, u.generation)
        .map_err(|_| ExitCode::Internal)?;
    let observed_at = row.observed_at.ok_or(ExitCode::Internal)?;
    Ok(PickDoc {
        schema_version: SCHEMA_VERSION,
        generated_at: rfc3339(now),
        account_ref: u.unit.clone(),
        stable_identity: u.identity.clone().unwrap_or_default(),
        codex_home: home.to_string_lossy().into_owned(),
        generation: u.generation,
        catalog_revision: model.gates.map_or(0, |g| g.catalog_revision),
        reason: "recommended".into(),
        five_hour_remaining: best.five_hour.valid_remaining(),
        weekly_remaining: best.weekly.valid_remaining(),
        urgency: ranking::urgency(&best.weekly, now),
        observed_at: rfc3339(observed_at),
        fresh_until: rfc3339(observed_at + row.ttl_seconds.unwrap_or(0)),
    })
}

/// The rotation of one tab: its units (for Antigravity, those of the chosen group), the
/// recommendation and the runway.
pub fn rotation(
    model: &Model,
    cfg: &Config,
    provider: Provider,
    group: &str,
    s: &Settings,
    now: Epoch,
) -> (Vec<UnitView>, Recommendation, Runway) {
    let units: Vec<&Unit> = model
        .listed(provider)
        .filter(|u| provider == Provider::Codex || group_selected(group, &u.grp))
        .collect();
    let views: Vec<UnitView> = units.iter().map(|u| model.view(u, cfg, now)).collect();
    let rec = ranking::recommend(&views, now, s);
    let inputs: Vec<RunwayInput<'_>> = units
        .iter()
        .zip(&views)
        .filter(|(_, v)| eligibility::advisory(v, s).is_ok())
        .map(|(u, view)| RunwayInput {
            view,
            burn: u.burn,
            k: u.k,
        })
        .collect();
    let r = runway(&inputs, model.pooled(provider), now, s);
    (views, rec, r)
}

pub fn plan_doc(
    model: &Model,
    cfg: &Config,
    provider: Provider,
    group: &str,
    s: &Settings,
    now: Epoch,
) -> PlanDoc {
    let (_, rec, r) = rotation(model, cfg, provider, group, s, now);
    PlanDoc::from_runway(provider, now, &r, rec.next)
}
