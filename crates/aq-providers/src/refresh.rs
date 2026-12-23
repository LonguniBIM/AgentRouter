//! Drives the pure `aq-core` refresh coordinator (§6.2) with the real adapters.
//!
//! The coordinator decides which reads start (coalescing, concurrency 4/2, revision guard); this
//! driver runs them, each in its own task, and hands every result back as soon as it arrives, so a
//! slow or hanging provider never delays the other one. Antigravity units are (profile, group):
//! concurrent requests for groups of one profile share one `agy` read. A cancelled read is never
//! published; on cancellation every running child is killed.

use crate::agy::{AgyObservation, AgyReader, AgyTarget};
use crate::codex::{CodexObservation, CodexReader, CodexTarget};
use crate::{Cancel, ReadError};
use aq_core::coordinator::{Applied, Coordinator, ReadOutcome, ReadRequest};
use aq_core::freshness::{AttemptStatus, BinaryId};
use aq_core::model::Epoch;
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::task::JoinSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Codex(CodexTarget),
    Agy { target: AgyTarget, group: String },
}

// Few observations exist at a time (one per read), so the size gap between variants is not worth
// a box.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Observation {
    Codex(CodexObservation),
    Agy(AgyObservation),
}

#[derive(Clone)]
pub struct Adapters {
    pub codex: CodexReader,
    pub agy: AgyReader,
}

/// One result handed to the coordinator.
#[derive(Debug, Clone, PartialEq)]
pub struct AppliedResult {
    pub unit: String,
    pub applied: Applied,
    pub status: AttemptStatus,
    pub at: Epoch,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct RefreshReport {
    pub results: Vec<AppliedResult>,
    pub observations: HashMap<String, Observation>,
    pub cancelled: bool,
}

type TaskOut = (TaskKey, Result<(Observation, BinaryId), ReadError>);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum TaskKey {
    Codex(u64),
    AgyProfile(PathBuf),
}

/// Runs `initial` and every follow-up read the coordinator starts, until none is in flight.
pub async fn drive(
    coord: &mut Coordinator,
    initial: Vec<ReadRequest>,
    targets: &HashMap<String, Target>,
    adapters: &Adapters,
    cancel: &Cancel,
    clock: &(dyn Fn() -> Epoch + Sync),
) -> RefreshReport {
    let mut report = RefreshReport::default();
    let mut tasks: JoinSet<TaskOut> = JoinSet::new();
    // Requests waiting for a shared `agy` read of one profile: (token, unit, group).
    let mut agy_waiters: HashMap<PathBuf, Vec<(u64, String, String)>> = HashMap::new();
    let mut codex_units: HashMap<u64, String> = HashMap::new();
    let mut pending = initial;

    loop {
        let mut later = Vec::new();
        for req in pending.drain(..) {
            match targets.get(&req.unit) {
                None => {
                    // No target: publish an error so the unit is stale, never silently skipped.
                    let at = clock();
                    let (applied, next) =
                        coord.on_result(req.token, ReadOutcome::Failed(AttemptStatus::Error), at);
                    report.results.push(AppliedResult {
                        unit: req.unit.clone(),
                        applied,
                        status: AttemptStatus::Error,
                        at,
                        error: Some("no target".into()),
                    });
                    later.extend(next);
                }
                Some(Target::Codex(t)) => {
                    codex_units.insert(req.token, req.unit.clone());
                    let (reader, t, c, token) =
                        (adapters.codex.clone(), t.clone(), cancel.clone(), req.token);
                    tasks.spawn(async move {
                        let r = reader.read(&t.binary, &t.codex_home, &c).await;
                        (
                            TaskKey::Codex(token),
                            r.map(|r| (Observation::Codex(r.observation), r.binary_id)),
                        )
                    });
                }
                Some(Target::Agy { target, group }) => {
                    let waiters = agy_waiters.entry(target.profile.clone()).or_default();
                    let start = waiters.is_empty();
                    waiters.push((req.token, req.unit.clone(), group.clone()));
                    if start {
                        let (reader, t, c) = (adapters.agy.clone(), target.clone(), cancel.clone());
                        tasks.spawn(async move {
                            let r = reader.read(&t.binary, &t.profile, &c).await;
                            (
                                TaskKey::AgyProfile(t.profile.clone()),
                                r.map(|r| (Observation::Agy(r.observation), r.binary_id)),
                            )
                        });
                    }
                }
            }
        }
        pending.extend(later);
        if !pending.is_empty() {
            continue;
        }
        let Some(joined) = tasks.join_next().await else {
            break;
        };
        let (key, result) = match joined {
            Ok(v) => v,
            Err(_) => continue, // a panicked task: its unit times out at the next tick
        };
        if matches!(result, Err(ReadError::Cancelled)) || cancel.is_cancelled() {
            report.cancelled = true;
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
            break;
        }
        let at = clock();
        #[allow(clippy::type_complexity)]
        let deliveries: Vec<(
            u64,
            String,
            Result<(Observation, BinaryId), ReadError>,
            Option<String>,
        )> = match key {
            TaskKey::Codex(token) => {
                let unit = codex_units.remove(&token).unwrap_or_default();
                vec![(token, unit, result, None)]
            }
            TaskKey::AgyProfile(p) => agy_waiters
                .remove(&p)
                .unwrap_or_default()
                .into_iter()
                .map(|(token, unit, group)| (token, unit, result.clone(), Some(group)))
                .collect(),
        };
        for (token, unit, result, group) in deliveries {
            let (outcome, status, error) = match &result {
                Ok((obs, binary_id)) => {
                    let (values, cli_version) = match (obs, &group) {
                        (Observation::Codex(o), _) => (o.values(), o.cli_version.clone()),
                        (Observation::Agy(o), Some(g)) => {
                            (o.group_values(g), o.cli_version.clone())
                        }
                        (Observation::Agy(o), None) => (o.group_values(""), o.cli_version.clone()),
                    };
                    (
                        ReadOutcome::Ok {
                            values,
                            cli_version,
                            binary_id: binary_id.clone(),
                        },
                        AttemptStatus::Ok,
                        None,
                    )
                }
                Err(e) => (
                    ReadOutcome::Failed(e.attempt_status()),
                    e.attempt_status(),
                    Some(e.to_string()),
                ),
            };
            let (applied, next) = coord.on_result(token, outcome, at);
            if let (Ok((obs, _)), Applied::Published) = (&result, applied) {
                report.observations.insert(unit.clone(), obs.clone());
            }
            report.results.push(AppliedResult {
                unit,
                applied,
                status,
                at,
                error,
            });
            pending.extend(next);
        }
    }
    report
}
