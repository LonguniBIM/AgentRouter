//! T26 (PLAN 5.1 §5): rotation regression on the V8 harness.
//!
//! This is a port of `tools/rotation-sim/sim.py` that drives the **real** `aq-core` ranking
//! (§4.2) and routing decision table (§4.3). It reproduces the Python workload with the same
//! per-seed weekly reset offsets (`tests/data/v8-offsets.json`, from `sim.py --offsets`).
//!
//! Two tests:
//! - `t26_harness_reproduces_v8_sim`: the Rust harness and `sim.py` give the same numbers
//!   (`tests/data/v8-expected.json`). This regression check keeps `aq-core` and the gate
//!   simulation in step.
//! - `t26_rotation_not_worse_than_accepted_v8`: regression lock. V8 was FAIL under the no-margin
//!   criterion on 2026-12-23 (`docs/review/evidence/V8-result.md`); the Owner kept ADR 0003 and
//!   accepted that result (decision D1, `docs/review/evidence/M1-owner-decisions.md`). The
//!   candidate must not do worse than the accepted numbers.

use aq_core::model::{Epoch, Settings, UnitView, Window};
use aq_core::routing::{Candidate, Current, ShimTarget, decide_with, rank_spec};
use serde_json::Value;
use std::sync::OnceLock;

const STEP_MIN: i64 = 5;
const WEEK_MIN: i64 = 7 * 24 * 60;
const WIN_MIN: i64 = 300;
const SEEDS: usize = 20;
const WEEKS: i64 = 9; // 8 measured + 1 warm-up
const WORK: (i64, i64) = (8, 23);

struct Acc {
    f: f64,
    f_start: Option<i64>,
    w: f64,
    w_next: i64,
}

impl Acc {
    fn tick(&mut self, t: i64) -> f64 {
        let mut wasted = 0.0;
        if let Some(s) = self.f_start
            && t >= s + WIN_MIN
        {
            self.f = 100.0;
            self.f_start = None;
        }
        if t >= self.w_next {
            wasted = self.w;
            self.w = 100.0;
            self.w_next += WEEK_MIN;
        }
        wasted
    }
}

fn id(i: usize) -> String {
    format!("acc{i:02}")
}

fn view(i: usize, a: &Acc) -> UnitView {
    let mut v = UnitView::codex(
        &id(i),
        Window::valid(a.f, None),
        Window::valid(a.w, Some(a.w_next * 60)),
    );
    v.opted_in_auto_switch = true;
    v
}

/// Baseline of the spike: round(5h) (half to even) desc, weekly desc, id asc.
fn rank_baseline<'c>(cands: &[&'c Candidate], _now: Epoch, _s: &Settings) -> Option<&'c Candidate> {
    cands.iter().copied().min_by(|a, b| {
        let fa = a.view.five_hour.remaining.unwrap().round_ties_even();
        let fb = b.view.five_hour.remaining.unwrap().round_ties_even();
        fb.total_cmp(&fa)
            .then_with(|| {
                b.view
                    .weekly
                    .remaining
                    .unwrap()
                    .total_cmp(&a.view.weekly.remaining.unwrap())
            })
            .then_with(|| a.view.id.cmp(&b.view.id))
    })
}

#[derive(Debug, Clone, Copy, Default)]
struct Metrics {
    blocked: f64,
    waste: f64,
    switches: f64,
}

fn run(candidate: bool, offsets: &[i64], k: f64, demand: f64, s: &Settings) -> Metrics {
    let n = offsets.len();
    let mut accs: Vec<Acc> = offsets
        .iter()
        .map(|&o| Acc {
            f: 100.0,
            f_start: None,
            w: 100.0,
            w_next: o,
        })
        .collect();
    let mut target: Option<ShimTarget> = None;
    let (mut blocked, mut wasted, mut switches) = (0.0, 0.0, 0u32);
    let mut t = 0;
    while t < WEEKS * WEEK_MIN {
        let measured = t >= WEEK_MIN;
        let mut w = 0.0;
        for a in accs.iter_mut() {
            w += a.tick(t);
        }
        if measured {
            wasted += w;
        }
        let hour = (t / 60) % 24;
        if !(WORK.0..WORK.1).contains(&hour) {
            t += STEP_MIN;
            continue;
        }
        let views: Vec<UnitView> = accs.iter().enumerate().map(|(i, a)| view(i, a)).collect();
        let cands: Vec<Candidate> = views
            .iter()
            .map(|v| Candidate {
                view: v.clone(),
                stable_identity: v.id.clone(),
                generation: 1,
            })
            .collect();
        let active = target
            .as_ref()
            .map(|tg| views.iter().position(|v| v.id == tg.account_ref).unwrap());
        let current = target.as_ref().map(|tg| Current {
            target: tg,
            revoked: None,
            view: &views[active.unwrap()],
        });
        let now = t * 60;
        let d = if candidate {
            decide_with(current, &cands, 1, now, s, rank_spec)
        } else {
            decide_with(current, &cands, 1, now, s, rank_baseline)
        };
        let next = d
            .target
            .as_ref()
            .map(|tg| views.iter().position(|v| v.id == tg.account_ref).unwrap());
        if measured
            && let (Some(a), Some(b)) = (active, next)
            && a != b
        {
            switches += 1;
        }
        target = d.target;
        match next {
            None => {
                if measured {
                    blocked += STEP_MIN as f64 / 60.0;
                }
            }
            Some(i) => {
                let a = &mut accs[i];
                if a.f_start.is_none() {
                    a.f_start = Some(t);
                }
                let used = (demand * STEP_MIN as f64 / 60.0).min(a.f);
                a.f -= used;
                a.w = (a.w - used * k / 100.0).max(0.0);
            }
        }
        t += STEP_MIN;
    }
    let mw = (WEEKS - 1) as f64;
    Metrics {
        blocked: blocked / mw,
        waste: wasted / mw / n as f64,
        switches: switches as f64 / mw / 7.0,
    }
}

struct Row {
    demand: &'static str,
    n: usize,
    baseline: Metrics,
    candidate: Metrics,
}

fn mean(xs: &[Metrics]) -> Metrics {
    let n = xs.len() as f64;
    Metrics {
        blocked: xs.iter().map(|m| m.blocked).sum::<f64>() / n,
        waste: xs.iter().map(|m| m.waste).sum::<f64>() / n,
        switches: xs.iter().map(|m| m.switches).sum::<f64>() / n,
    }
}

fn results() -> &'static Vec<Row> {
    static R: OnceLock<Vec<Row>> = OnceLock::new();
    R.get_or_init(|| {
        let offsets: Value = serde_json::from_str(include_str!("data/v8-offsets.json")).unwrap();
        let s = Settings::default();
        let mut rows = Vec::new();
        for (name, demand, k) in [("fixed", 45.0, 15.0), ("skewed", 60.0, 6.0)] {
            for n in [2usize, 4, 8] {
                let per_seed: Vec<Vec<i64>> = (0..SEEDS)
                    .map(|sd| {
                        offsets[n.to_string()][sd]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|v| v.as_i64().unwrap())
                            .collect()
                    })
                    .collect();
                let b: Vec<Metrics> = per_seed
                    .iter()
                    .map(|o| run(false, o, k, demand, &s))
                    .collect();
                let c: Vec<Metrics> = per_seed
                    .iter()
                    .map(|o| run(true, o, k, demand, &s))
                    .collect();
                rows.push(Row {
                    demand: name,
                    n,
                    baseline: mean(&b),
                    candidate: mean(&c),
                });
            }
        }
        rows
    })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

#[test]
fn t26_harness_reproduces_v8_sim() {
    let expected: Value = serde_json::from_str(include_str!("data/v8-expected.json")).unwrap();
    let exp_rows = expected["rows"].as_array().unwrap();
    for (row, exp) in results().iter().zip(exp_rows) {
        assert_eq!(
            (row.demand, row.n as u64),
            (exp["demand"].as_str().unwrap(), exp["n"].as_u64().unwrap())
        );
        for (m, key) in [(&row.baseline, "baseline"), (&row.candidate, "candidate")] {
            let e = &exp[key];
            assert!(
                close(m.waste, e["waste_pct_per_acc_week"].as_f64().unwrap()),
                "{} N={} {key} waste {}",
                row.demand,
                row.n,
                m.waste
            );
            assert!(
                close(m.blocked, e["blocked_h_per_week"].as_f64().unwrap()),
                "{} N={} {key} blocked {}",
                row.demand,
                row.n,
                m.blocked
            );
            assert!(
                close(m.switches, e["switches_per_day"].as_f64().unwrap()),
                "{} N={} {key} switches {}",
                row.demand,
                row.n,
                m.switches
            );
        }
    }
}

/// Regression lock on the accepted V8 result (Owner decision D1,
/// `docs/review/evidence/M1-owner-decisions.md`). In every configuration the candidate's waste
/// and blocked time must not exceed the accepted values; switches stay ≤ 12/day at N = 8.
#[test]
fn t26_rotation_not_worse_than_accepted_v8() {
    let expected: Value = serde_json::from_str(include_str!("data/v8-expected.json")).unwrap();
    let accepted = expected["rows"].as_array().unwrap();
    let tol = |x: f64| 1e-9 * x.abs().max(1.0);
    let mut failures = Vec::new();
    for (r, exp) in results().iter().zip(accepted) {
        let c = &r.candidate;
        let e = &exp["candidate"];
        let waste = e["waste_pct_per_acc_week"].as_f64().unwrap();
        let blocked = e["blocked_h_per_week"].as_f64().unwrap();
        if c.waste > waste + tol(waste) {
            failures.push(format!(
                "{} N={}: waste {:.6} > accepted {:.6}",
                r.demand, r.n, c.waste, waste
            ));
        }
        if c.blocked > blocked + tol(blocked) {
            failures.push(format!(
                "{} N={}: blocked {:.6} > accepted {:.6}",
                r.demand, r.n, c.blocked, blocked
            ));
        }
        if r.n == 8 && c.switches > 12.0 {
            failures.push(format!(
                "{} N=8: switches {:.2}/day > 12",
                r.demand, c.switches
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "rotation regressed against the accepted V8 result:\n{}",
        failures.join("\n")
    );
}
