//! CLI contract `schemaVersion: 1` (SPEC 5.1 §6.5): document types, exit codes, `aq pick`
//! precedence and the byte format. The golden fixtures under `tests/golden/` freeze it.

use crate::eligibility;
use crate::model::{Epoch, FieldState, ProfileKind, Provider, Settings, UnitView, Window};
use crate::ranking;
use serde::Serialize;

pub const SCHEMA_VERSION: u32 = 1;

/// Exit codes of `aq read`, `aq pick`, `aq plan` (§6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExitCode {
    Success = 0,
    Internal = 1,
    Usage = 2,
    NoCandidate = 3,
    OnlyStale = 4,
    CliUnavailable = 5,
    WriterBusy = 6,
    StateUnavailable = 7,
}

impl ExitCode {
    pub const ALL_ERRORS: [ExitCode; 7] = [
        ExitCode::Internal,
        ExitCode::Usage,
        ExitCode::NoCandidate,
        ExitCode::OnlyStale,
        ExitCode::CliUnavailable,
        ExitCode::WriterBusy,
        ExitCode::StateUnavailable,
    ];

    pub fn code(self) -> i32 {
        self as i32
    }

    /// Stable `error.code` string.
    pub fn error_code(self) -> &'static str {
        match self {
            ExitCode::Success => "ok",
            ExitCode::Internal => "internal",
            ExitCode::Usage => "usage",
            ExitCode::NoCandidate => "no_candidate",
            ExitCode::OnlyStale => "only_stale",
            ExitCode::CliUnavailable => "cli_unavailable",
            ExitCode::WriterBusy => "writer_busy",
            ExitCode::StateUnavailable => "state_unavailable",
        }
    }
}

/// `aq activate` exit codes (plain text, outside the JSON contract).
pub const ACTIVATE_DONE: i32 = 0;
pub const ACTIVATE_BLOCKED: i32 = 8;
pub const ACTIVATE_ALREADY_RUNNING: i32 = 9;
/// `aq run codex` when the real `codex` cannot be found or started.
pub const RUN_CODEX_NOT_FOUND: i32 = 127;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDoc {
    pub schema_version: u32,
    pub error: ErrorBody,
}

impl ErrorDoc {
    pub fn new(code: ExitCode, message: &str) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            error: ErrorBody {
                code: code.error_code().to_string(),
                message: message.to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowDoc {
    pub state: FieldState,
    pub remaining: Option<f64>,
    pub resets_at: Option<String>,
}

impl From<&Window> for WindowDoc {
    fn from(w: &Window) -> Self {
        Self {
            state: w.state,
            remaining: w.valid_remaining(),
            resets_at: w.resets_at.map(rfc3339),
        }
    }
}

/// One unit of `aq read`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitDoc {
    pub account_ref: String,
    pub provider: Provider,
    pub group: Option<String>,
    pub label: String,
    pub profile: ProfileKind,
    pub hidden: bool,
    pub generation: u32,
    pub fresh: bool,
    pub stale_reason: Option<String>,
    pub attempt_status: Option<crate::freshness::AttemptStatus>,
    pub observed_at: Option<String>,
    pub attempt_at: Option<String>,
    pub ttl_seconds: Option<i64>,
    pub producer_epoch: Option<String>,
    pub cli_version: Option<String>,
    pub cli_supported: bool,
    pub five_hour: WindowDoc,
    pub weekly: WindowDoc,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadDoc {
    pub schema_version: u32,
    pub generated_at: String,
    /// `ok` or the recovery state name.
    pub recovery_state: String,
    pub units: Vec<UnitDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickDoc {
    pub schema_version: u32,
    pub generated_at: String,
    pub account_ref: String,
    pub stable_identity: String,
    pub codex_home: String,
    pub generation: u32,
    pub catalog_revision: u64,
    pub reason: String,
    pub five_hour_remaining: Option<f64>,
    pub weekly_remaining: Option<f64>,
    pub urgency: Option<f64>,
    pub observed_at: String,
    pub fresh_until: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunwayDoc {
    pub estimate_minutes: Option<f64>,
    pub basis: String,
    pub assumptions: Vec<crate::runway::Assumption>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanUnitDoc {
    pub account_ref: String,
    pub usable: f64,
    pub burn: Option<f64>,
    pub burn_confident: bool,
    pub k: Option<f64>,
    pub k_confident: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanDoc {
    pub schema_version: u32,
    pub generated_at: String,
    pub provider: Provider,
    pub runway: RunwayDoc,
    pub next_candidates: Vec<String>,
    pub next_five_hour_reset: Option<String>,
    pub units: Vec<PlanUnitDoc>,
}

impl PlanDoc {
    pub fn from_runway(
        provider: Provider,
        generated_at: Epoch,
        r: &crate::runway::Runway,
        next: Vec<String>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            generated_at: rfc3339(generated_at),
            provider,
            runway: RunwayDoc {
                estimate_minutes: r.minutes.map(|m| m.floor()),
                basis: "learned pace".to_string(),
                assumptions: r.assumptions.clone(),
                reason: r.reason.clone(),
            },
            next_candidates: next,
            next_five_hour_reset: r.next_five_hour_reset.as_ref().map(|(t, _)| rfc3339(*t)),
            units: r
                .units
                .iter()
                .map(|u| PlanUnitDoc {
                    account_ref: u.id.clone(),
                    usable: u.usable,
                    burn: u.burn,
                    burn_confident: u.burn_confident,
                    k: u.k,
                    k_confident: u.k_confident,
                })
                .collect(),
        }
    }
}

/// Success: exactly one compact UTF-8 JSON document plus `\n`, for stdout.
pub fn stdout_bytes<T: Serialize>(doc: &T) -> Vec<u8> {
    let mut v = serde_json::to_vec(doc).expect("contract documents always serialize");
    v.push(b'\n');
    v
}

/// Failure: one error document plus `\n`, for stderr; stdout stays empty.
pub fn stderr_bytes(code: ExitCode, message: &str) -> Vec<u8> {
    stdout_bytes(&ErrorDoc::new(code, message))
}

/// RFC 3339 UTC with second precision, e.g. `2026-12-23T10:00:00Z`.
pub fn rfc3339(t: Epoch) -> String {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    // Civil-from-days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// One member of the `aq pick codex` pool.
#[derive(Debug, Clone, PartialEq)]
pub struct PickInput<'a> {
    pub view: &'a UnitView,
    pub cli_supported: bool,
}

/// `aq pick codex` precedence (§6.5). `gates_ok` = activation `done` and recovery `ok`.
/// Candidate set C = managed, not hidden, identity-verified, advisory-eligible Codex profiles,
/// ignoring freshness and version.
pub fn pick<'a>(
    gates_ok: bool,
    pool: &[PickInput<'a>],
    now: Epoch,
    s: &Settings,
) -> Result<&'a UnitView, ExitCode> {
    if !gates_ok {
        return Err(ExitCode::StateUnavailable);
    }
    let c: Vec<&PickInput<'a>> = pool
        .iter()
        .filter(|p| {
            let v = p.view;
            let as_fresh = UnitView {
                fresh: true,
                ..v.clone()
            };
            v.provider == Provider::Codex
                && v.profile == ProfileKind::Managed
                && !v.hidden
                && v.identity_verified
                && eligibility::advisory(&as_fresh, s).is_ok()
        })
        .collect();
    let fresh_supported: Vec<&UnitView> = c
        .iter()
        .filter(|p| p.view.fresh && p.cli_supported)
        .map(|p| p.view)
        .collect();
    if let Some(best) = ranking::rank(&fresh_supported, now, s).first() {
        return Ok(fresh_supported
            .into_iter()
            .find(|v| v.id == best.id)
            .expect("ranked from this set"));
    }
    if c.iter().any(|p| p.view.fresh) {
        return Err(ExitCode::CliUnavailable);
    }
    if !c.is_empty() {
        return Err(ExitCode::OnlyStale);
    }
    Err(ExitCode::NoCandidate)
}
