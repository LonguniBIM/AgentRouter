//! The routing writer (SPEC §4.3): the GUI coordinator, holding the writer lock, re-decides the
//! `shim_target` row after every published read and at least every 5 minutes, with the pure
//! decision table of `aq_core::routing`.
//!
//! - `lastSwitchedAt` changes only when `accountRef` changes; every renewal moves `renewedAt` and
//!   `validUntil = renewedAt + 30 min` (the table does this).
//! - While recovery is pending or automation is suspended, the target is cleared and none is set.
//! - Only Codex managed catalog units can be targets (the shim wraps `codex`).
//! - `aq read --refresh` never writes the target: only a runtime with `routing` on does.

use crate::config::Config;
use crate::model::Model;
use aq_core::model::{Epoch, ProfileKind, Provider, UnitView, Window};
use aq_core::routing::{self, Candidate, Current, Decision, Revocation, ShimTarget};
use aq_store::log::LogEntry;
use aq_store::{Result, Store};

/// The coordinator re-decides at least this often (§4.3).
pub const REDECIDE_SECS: u64 = 5 * 60;

/// What the writer did.
#[derive(Debug, Clone, PartialEq)]
pub struct Routed {
    pub decision: Option<Decision>,
    /// The row as written (`None` = no target).
    pub target: Option<ShimTarget>,
}

/// Re-decide and write the target. `s` are the rotation rules from the settings.
pub fn route(
    store: &Store,
    model: &Model,
    cfg: &Config,
    s: &aq_core::model::Settings,
    now: Epoch,
) -> Result<Routed> {
    let gates = store.gates()?;
    let current = store.shim_target()?;
    if !gates.recovery_ok || gates.automation_suspended {
        if current.is_some() {
            store.set_shim_target(None)?;
            log(
                store,
                now,
                "switch.revoked",
                current.as_ref(),
                None,
                "automation closed",
            );
        }
        return Ok(Routed {
            decision: None,
            target: None,
        });
    }
    let units: Vec<&crate::model::Unit> = model
        .units
        .iter()
        .filter(|u| {
            u.provider == Provider::Codex
                && u.kind == ProfileKind::Managed
                && u.grp.is_empty()
                && u.account.is_some()
        })
        .collect();
    let candidates: Vec<Candidate> = units
        .iter()
        .map(|u| Candidate {
            view: model.view(u, cfg, now),
            stable_identity: u
                .account
                .as_ref()
                .expect("filtered")
                .stable_identity
                .clone(),
            generation: u.generation,
        })
        .collect();
    let removed_view = |id: &str| UnitView {
        fresh: false,
        ..UnitView::codex(id, Window::na(), Window::na())
    };
    let (revoked, view) = match &current {
        None => (None, None),
        Some(t) => match units
            .iter()
            .zip(&candidates)
            .find(|(u, _)| u.unit == t.account_ref)
        {
            None => (
                Some(Revocation::Removed),
                Some(removed_view(&t.account_ref)),
            ),
            Some((u, c)) => {
                let a = u.account.as_ref().expect("filtered");
                let r = if !u.opted_in_auto_switch {
                    Some(Revocation::OptOut)
                } else if a.hidden {
                    Some(Revocation::Hidden)
                } else if u.generation != t.generation {
                    Some(Revocation::GenerationChanged)
                } else if !u.identity_verified || a.stable_identity != t.stable_identity {
                    Some(Revocation::IdentityUnverified)
                } else {
                    None
                };
                (r, Some(c.view.clone()))
            }
        },
    };
    let cur = match (&current, &view) {
        (Some(t), Some(v)) => Some(Current {
            target: t,
            revoked,
            view: v,
        }),
        _ => None,
    };
    let d = routing::decide(cur, &candidates, gates.catalog_revision, now, s);
    store.set_shim_target(d.target.as_ref())?;
    if let Some(event) = d.log {
        log(
            store,
            now,
            event,
            current.as_ref(),
            d.target.as_ref(),
            &format!("row {:?}", d.row),
        );
    }
    Ok(Routed {
        target: d.target.clone(),
        decision: Some(d),
    })
}

fn log(
    store: &Store,
    now: Epoch,
    event: &str,
    from: Option<&ShimTarget>,
    to: Option<&ShimTarget>,
    reason: &str,
) {
    let _ = store.log(&LogEntry {
        ts: now,
        app_version: env!("CARGO_PKG_VERSION").into(),
        component: "routing".into(),
        event: event.into(),
        unit: to.or(from).map(|t| t.account_ref.clone()),
        stage: Some("route".into()),
        reason: Some(reason.into()),
        outcome: Some(match (from, to) {
            (_, None) => "cleared".into(),
            (Some(f), Some(t)) if f.account_ref == t.account_ref => "kept".into(),
            (_, Some(t)) => format!("target {}", t.account_ref),
        }),
        ..LogEntry::default()
    });
}
