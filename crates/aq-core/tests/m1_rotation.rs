//! T27, T28, T33, T42, T49 (PLAN 5.1 §5) — idle rule, learning, routing decision table,
//! ranking and runway, with a fake clock.

mod common;
use aq_core::clock::FakeClock;
use aq_core::eligibility::Exclusion;
use aq_core::idle::*;
use aq_core::learning::*;
use aq_core::model::{Settings, UnitView, Window};
use aq_core::ranking::{rank, recommend};
use aq_core::routing::{Candidate, Current, Revocation, Row, ShimTarget, decide};
use aq_core::runway::{Assumption, RunwayInput, runway};
use common::*;

// ---------------------------------------------------------------- T27

fn cr(at: i64, generation: u32, used: i64, resets_at: i64) -> CodexIdleRead {
    CodexIdleRead {
        at,
        generation,
        used_percent: used,
        resets_at,
    }
}

#[test]
fn t27_idle_two_read_rule() {
    let w = 300 * MIN;
    // One read: possibly idle.
    let first = cr(T0, 1, 0, T0 + w);
    assert_eq!(codex_idle(None, &first), IdleVerdict::PossiblyIdle);
    // Two reads 10 s apart, `resetsAt` sliding: idle.
    assert_eq!(
        codex_idle(Some(&first), &cr(T0 + 10, 1, 0, T0 + 10 + w)),
        IdleVerdict::Idle
    );
    // Fixed `resetsAt` with usage: active.
    assert_eq!(
        codex_idle(Some(&cr(T0, 1, 3, T0 + w)), &cr(T0 + 10, 1, 3, T0 + w)),
        IdleVerdict::Active
    );
    // `used 0` with a fixed `resetsAt`: active (started, under 1%).
    assert_eq!(
        codex_idle(Some(&first), &cr(T0 + 10, 1, 0, T0 + w)),
        IdleVerdict::Active
    );
    // Generation change between reads: no decision.
    assert_eq!(
        codex_idle(Some(&first), &cr(T0 + 10, 2, 0, T0 + 10 + w)),
        IdleVerdict::NoDecision
    );
    // Too close together: still only possibly idle.
    assert_eq!(
        codex_idle(Some(&first), &cr(T0 + 5, 1, 0, T0 + 5 + w)),
        IdleVerdict::PossiblyIdle
    );
    // A window far from 300 min: active.
    assert_eq!(
        codex_idle(None, &cr(T0, 1, 0, T0 + 200 * MIN)),
        IdleVerdict::Active
    );

    // Antigravity: 5h 1.0 without `reset_time` once, then twice.
    let a = AgyIdleRead {
        at: T0,
        generation: 1,
        remaining_fraction: 1.0,
        has_reset_time: false,
        resets_at: None,
        disabled: false,
    };
    assert_eq!(agy_idle(None, &a), IdleVerdict::PossiblyIdle);
    assert_eq!(agy_idle(Some(&a), &a), IdleVerdict::Idle);
    assert_eq!(
        agy_idle(
            Some(&a),
            &AgyIdleRead {
                has_reset_time: true,
                ..a
            }
        ),
        IdleVerdict::Active
    );
    assert_eq!(
        agy_idle(Some(&a), &AgyIdleRead { generation: 2, ..a }),
        IdleVerdict::NoDecision
    );
    // A1 (D7): a `disabled` bucket at 1.0 without `reset_time`, twice, is never idle, and it does
    // not count as the first of two idle reads either.
    let off = AgyIdleRead {
        disabled: true,
        ..a
    };
    assert_eq!(agy_idle(Some(&off), &off), IdleVerdict::Active);
    assert_eq!(agy_idle(Some(&off), &a), IdleVerdict::PossiblyIdle);

    // A9 (D60): 1.0 with a reset time about 5 h ahead, as agy 1.6.4 reports an unused bucket.
    let at = |at: i64, resets_at: i64| AgyIdleRead {
        at,
        has_reset_time: true,
        resets_at: Some(resets_at),
        ..a
    };
    let first = at(T0, T0 + 300 * MIN);
    let moved = at(T0 + 12, T0 + 300 * MIN + 12);
    let still = at(T0 + 12, T0 + 300 * MIN);
    assert_eq!(agy_idle(None, &first), IdleVerdict::PossiblyIdle);
    assert_eq!(agy_idle(Some(&first), &moved), IdleVerdict::Idle);
    assert_eq!(agy_idle(Some(&first), &still), IdleVerdict::Active);
    // Too close together to tell.
    assert_eq!(
        agy_idle(Some(&first), &at(T0 + 9, T0 + 300 * MIN + 9)),
        IdleVerdict::PossiblyIdle
    );
    // Moving, but with quota used, in another generation, or `disabled`.
    let used = AgyIdleRead {
        remaining_fraction: 0.99,
        ..moved
    };
    assert_eq!(agy_idle(Some(&first), &used), IdleVerdict::Active);
    let other = AgyIdleRead {
        generation: 2,
        ..moved
    };
    assert_eq!(agy_idle(Some(&first), &other), IdleVerdict::NoDecision);
    let off = AgyIdleRead {
        disabled: true,
        ..moved
    };
    assert_eq!(agy_idle(Some(&first), &off), IdleVerdict::Active);
    // Full with a reset time far from 5 h: running.
    assert_eq!(agy_idle(None, &at(T0, T0 + 200 * MIN)), IdleVerdict::Active);
    // A reset time that appears between the reads may be a window that has just started.
    assert_eq!(agy_idle(Some(&a), &first), IdleVerdict::PossiblyIdle);
    assert_eq!(agy_idle(Some(&moved), &a), IdleVerdict::PossiblyIdle);
}

// ---------------------------------------------------------------- T28

const TRUE_BURN: f64 = 20.0; // 5h points per hour
const TRUE_K: f64 = 15.0; // weekly % per 100 points of 5h

/// Deterministic ±3% noise.
fn noise(i: usize) -> f64 {
    1.0 + 0.03 * (((i * 7919) % 13) as f64 / 6.0 - 1.0)
}

/// `pairs_wanted` usable pairs, 10 min apart, inside 5h windows, ending at `end`.
/// Each window holds 5 reads (4 pairs); the pair across windows is cross-reset and discarded.
fn synthetic_reads(pairs_wanted: usize, end: i64) -> Vec<LearnRead> {
    let mut reads = Vec::new();
    let windows = pairs_wanted.div_ceil(4);
    let mut i = 0;
    let mut made = 0;
    for wdx in 0..windows {
        let start = end - ((windows - wdx) as i64) * 6 * H;
        let resets = start + 5 * H;
        let mut five = 100.0;
        let mut weekly = 80.0;
        let in_window = (pairs_wanted - made).min(4) + 1;
        for r in 0..in_window {
            if r > 0 {
                let d5 = TRUE_BURN / 6.0 * noise(i);
                five -= d5;
                weekly -= d5 * TRUE_K / 100.0 * noise(i + 3);
                i += 1;
                made += 1;
            }
            reads.push(LearnRead {
                at: start + r as i64 * 10 * MIN,
                generation: 1,
                fresh: true,
                idle: false,
                five_hour_remaining: five,
                five_hour_resets_at: Some(resets),
                weekly_remaining: Some(weekly),
            });
        }
    }
    reads
}

#[test]
fn t28_learning_thresholds_filters_and_accuracy() {
    let now = T0;
    // Burn: 7 then 8 pairs.
    let p7 = pairs(&synthetic_reads(7, now));
    let p8 = pairs(&synthetic_reads(8, now));
    assert_eq!((p7.len(), p8.len()), (7, 8), "cross-reset pairs dropped");
    assert!(!learn_burn(&p7, now).confident, "7 burn pairs: unknown");
    let b8 = learn_burn(&p8, now);
    assert!(b8.confident, "8 burn pairs: confident");
    assert!(
        (b8.value.unwrap() - TRUE_BURN).abs() / TRUE_BURN <= 0.05,
        "burn {b8:?}"
    );

    // k: 11 then 12 pairs.
    let p11 = pairs(&synthetic_reads(11, now));
    let p12 = pairs(&synthetic_reads(12, now));
    assert!(!learn_k(&p11, now).confident, "11 k pairs: unknown");
    let k12 = learn_k(&p12, now);
    assert!(k12.confident, "12 k pairs: confident");
    assert!(
        (k12.value.unwrap() - TRUE_K).abs() / TRUE_K <= 0.05,
        "k {k12:?}"
    );

    // Cross-reset pair, increase, zero delta, idle and gap rules.
    let base = LearnRead {
        at: now,
        generation: 1,
        fresh: true,
        idle: false,
        five_hour_remaining: 50.0,
        five_hour_resets_at: Some(now + H),
        weekly_remaining: Some(50.0),
    };
    let later = |d5: f64, dt: i64| LearnRead {
        at: now + dt,
        five_hour_remaining: 50.0 - d5,
        ..base
    };
    assert!(sample_pair(&base, &later(5.0, 10 * MIN)).is_some());
    assert!(
        sample_pair(
            &base,
            &LearnRead {
                five_hour_resets_at: Some(now + 6 * H),
                ..later(5.0, 10 * MIN)
            }
        )
        .is_none(),
        "cross-reset"
    );
    assert!(
        sample_pair(&base, &later(-3.0, 10 * MIN)).is_none(),
        "remaining increased"
    );
    assert!(
        sample_pair(&base, &later(0.0, 10 * MIN)).is_none(),
        "zero delta"
    );
    assert!(
        sample_pair(&base, &later(0.5, 10 * MIN)).is_none(),
        "under 1 point"
    );
    assert!(sample_pair(&base, &later(5.0, 30)).is_none(), "under 1 min");
    assert!(
        sample_pair(&base, &later(5.0, 91 * MIN)).is_none(),
        "over 90 min"
    );
    assert!(
        sample_pair(
            &base,
            &LearnRead {
                generation: 2,
                ..later(5.0, 10 * MIN)
            }
        )
        .is_none(),
        "generation"
    );
    assert!(
        sample_pair(&LearnRead { idle: true, ..base }, &later(5.0, 10 * MIN)).is_none(),
        "idle"
    );
    assert!(
        sample_pair(
            &base,
            &LearnRead {
                fresh: false,
                ..later(5.0, 10 * MIN)
            }
        )
        .is_none(),
        "stale"
    );
    // Zero weekly deltas never count towards k.
    let flat: Vec<SamplePair> = (0..20)
        .map(|i| SamplePair {
            at: now - i,
            d_five: 3.0,
            d_weekly: Some(0.0),
            hours: 0.2,
        })
        .collect();
    assert_eq!(learn_k(&flat, now).samples, 0);
    // Pairs older than the windows are ignored.
    let old: Vec<SamplePair> = p8
        .iter()
        .map(|p| SamplePair {
            at: p.at - 15 * 86_400,
            ..*p
        })
        .collect();
    assert_eq!(learn_burn(&old, now).samples, 0);
}

// ---------------------------------------------------------------- T33

fn cur<'a>(target: &'a ShimTarget, view: &'a UnitView, revoked: Option<Revocation>) -> Current<'a> {
    Current {
        target,
        revoked,
        view,
    }
}

fn cand(id: &str, five: f64, weekly: f64, now: i64) -> Candidate {
    let mut v = codex(id, five, weekly, 72.0, now);
    v.opted_in_auto_switch = true;
    Candidate {
        view: v,
        stable_identity: format!("user-{id}/acct-{id}"),
        generation: 1,
    }
}

#[test]
fn t33_decision_table_rows_with_fake_clock() {
    let s = Settings::default();
    let mut clock = FakeClock::new(T0);
    let t = cand("acc1", 80.0, 60.0, clock.now());
    let other = cand("acc2", 70.0, 60.0, clock.now());

    // Set.
    let d = decide(None, &[t.clone(), other.clone()], 5, clock.now(), &s);
    assert_eq!((d.row, d.log), (Row::Set, Some("switch.set")));
    let target = d.target.unwrap();
    assert_eq!(target.account_ref, "acc1");
    assert_eq!(
        (target.last_switched_at, target.valid_until),
        (T0, T0 + 1800)
    );

    let all = [t.clone(), other.clone()];

    // Row 1: revoked.
    let d = decide(
        Some(cur(&target, &t.view, Some(Revocation::OptOut))),
        std::slice::from_ref(&other),
        5,
        clock.now(),
        &s,
    );
    assert_eq!((d.row, d.log), (Row::Revoked, Some("switch.revoked")));
    assert_eq!(d.target.unwrap().account_ref, "acc2");

    // Usage null → row 3, ignoring dwell (we are inside it).
    clock.advance(MIN);
    let mut null_usage = t.view.clone();
    null_usage.restrictions.ordinary_usage_allowed = None;
    // The pool carries the same view of acc1 as the target (one published state).
    let pool = |v: &UnitView| {
        vec![
            Candidate {
                view: v.clone(),
                ..t.clone()
            },
            other.clone(),
        ]
    };
    let d = decide(
        Some(cur(&target, &null_usage, None)),
        &pool(&null_usage),
        5,
        clock.now(),
        &s,
    );
    assert_eq!((d.row, d.log), (Row::HardBlocked, Some("switch.blocked")));
    assert_eq!(d.target.as_ref().unwrap().account_ref, "acc2");

    // 5h = 0 inside dwell → immediate switch; with no other candidate → clear.
    let zero = UnitView {
        five_hour: Window::valid(0.0, Some(T0 + H)),
        ..t.view.clone()
    };
    let d = decide(
        Some(cur(&target, &zero, None)),
        &pool(&zero),
        5,
        clock.now(),
        &s,
    );
    assert_eq!(
        (d.row, d.target.unwrap().account_ref.as_str()),
        (Row::HardBlocked, "acc2")
    );
    let d = decide(
        Some(cur(&target, &zero, None)),
        &pool(&zero)[..1],
        5,
        clock.now(),
        &s,
    );
    assert_eq!((d.row, d.target), (Row::HardBlocked, None));

    // Latest attempt auth failure / timeout: T not fresh → row 2, replaced or cleared at once.
    let stale = UnitView {
        fresh: false,
        ..t.view.clone()
    };
    let d = decide(
        Some(cur(&target, &stale, None)),
        &pool(&stale),
        5,
        clock.now(),
        &s,
    );
    assert_eq!(
        (d.row, d.log, d.target.unwrap().account_ref.as_str()),
        (Row::Stale, Some("switch.stale"), "acc2")
    );
    let d = decide(
        Some(cur(&target, &stale, None)),
        &pool(&stale)[..1],
        5,
        clock.now(),
        &s,
    );
    assert_eq!((d.row, d.target), (Row::Stale, None));

    // Renewal at minute 5 (row 6) never touches lastSwitchedAt.
    clock.advance(4 * MIN);
    let d = decide(Some(cur(&target, &t.view, None)), &all, 5, clock.now(), &s);
    assert_eq!(d.row, Row::Healthy);
    let renewed = d.target.unwrap();
    assert_eq!(
        (
            renewed.last_switched_at,
            renewed.renewed_at,
            renewed.valid_until
        ),
        (T0, T0 + 5 * MIN, T0 + 35 * MIN)
    );

    // Low 5h at minute 14: row 5, keep and renew.
    let low = UnitView {
        five_hour: Window::valid(8.0, Some(T0 + H)),
        ..t.view.clone()
    };
    clock.advance(9 * MIN);
    let d = decide(
        Some(cur(&renewed, &low, None)),
        &pool(&low),
        5,
        clock.now(),
        &s,
    );
    assert_eq!(
        (d.row, d.target.unwrap().account_ref.as_str()),
        (Row::LowWithinDwell, "acc1")
    );
    // Low 5h at minute 16: dwell counts from lastSwitchedAt (16 min, elapsed) → switch.
    clock.advance(2 * MIN);
    let d = decide(
        Some(cur(&renewed, &low, None)),
        &pool(&low),
        5,
        clock.now(),
        &s,
    );
    assert_eq!((d.row, d.log), (Row::LowDwellElapsed, Some("switch.low")));
    let switched = d.target.unwrap();
    assert_eq!(
        (switched.account_ref.as_str(), switched.last_switched_at),
        ("acc2", T0 + 16 * MIN)
    );
    // Row 4 with no other unit: keep T and renew.
    let d = decide(
        Some(cur(&renewed, &low, None)),
        &pool(&low)[..1],
        5,
        clock.now(),
        &s,
    );
    assert_eq!(
        (d.row, d.target.unwrap().account_ref.as_str()),
        (Row::LowDwellElapsed, "acc1")
    );
}

// ---------------------------------------------------------------- T42

fn permutations<T: Clone>(v: &[T]) -> Vec<Vec<T>> {
    if v.len() <= 1 {
        return vec![v.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..v.len() {
        let mut rest = v.to_vec();
        let x = rest.remove(i);
        for mut p in permutations(&rest) {
            p.insert(0, x.clone());
            out.push(p);
        }
    }
    out
}

#[test]
fn t42_ranking_order_independence_floor_and_weekly_absent() {
    let s = Settings::default();
    let now = T0;
    // E06.1: urgencies 100/96/92 (weekly reset in 1 h), 5h 20/40/80 → band {100, 96} → B.
    let set = [
        codex("A", 20.0, 100.0, 1.0, now),
        codex("B", 40.0, 96.0, 1.0, now),
        codex("C", 80.0, 92.0, 1.0, now),
    ];
    for p in permutations(&set) {
        assert_eq!(
            recommend(&p, now, &s).badge.as_deref(),
            Some("B"),
            "{:?}",
            p.iter().map(|u| &u.id).collect::<Vec<_>>()
        );
    }
    // Single unit at the floor is excluded.
    let at_floor = codex("F", 10.0, 50.0, 10.0, now);
    let r = recommend(&[at_floor], now, &s);
    assert_eq!(
        (r.badge, r.no_eligible_reason),
        (None, Some(Exclusion::FiveHourAtFloor))
    );
    // Weekly-absent units (urgency none) after the others.
    let weekly_absent = UnitView::antigravity(
        "0-first-by-id",
        Window::valid(100.0, None),
        Window::absent(),
    );
    let mixed = [weekly_absent, codex("z", 20.0, 10.0, 100.0, now)];
    let r = recommend(&mixed, now, &s);
    assert_eq!(r.next, vec!["z".to_string(), "0-first-by-id".to_string()]);
    assert_eq!(r.ranking[1].tier, 3);
}

// ---------------------------------------------------------------- T49

fn est(value: f64, samples: usize, confident: bool) -> Estimate {
    Estimate {
        value: Some(value),
        confident,
        samples,
    }
}

#[test]
fn t49_ranking_and_runway() {
    let s = Settings::default();
    let now = T0;
    // All urgencies none (weekly reset missing → urgency none): order by 5h then id.
    let no_reset = |id: &str, five: f64| {
        let mut u = codex(id, five, 50.0, 1.0, now);
        u.weekly.resets_at = None;
        u
    };
    let units = [
        no_reset("b", 60.0),
        no_reset("a", 60.0),
        no_reset("c", 90.0),
    ];
    let refs: Vec<&UnitView> = units.iter().collect();
    let ranked = rank(&refs, now, &s);
    assert!(ranked.iter().all(|r| r.tier == 3 && r.urgency.is_none()));
    assert_eq!(
        ranked.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["c", "a", "b"]
    );
    // Fewer than three candidates: "next" lists the available ranks only.
    let r = recommend(&units[..2], now, &s);
    assert_eq!(r.next, vec!["a".to_string(), "b".to_string()]);

    // Runway = Σ usable_u / burn_u with per-unit burns 10 and 40 points/h.
    let u1 = codex("u1", 60.0, 80.0, 72.0, now); // usable 50
    let u2 = codex("u2", 90.0, 80.0, 72.0, now); // usable 80
    let pooled = est(25.0, 30, true);
    let inputs = [
        RunwayInput {
            view: &u1,
            burn: est(10.0, 9, true),
            k: est(15.0, 12, true),
        },
        RunwayInput {
            view: &u2,
            burn: est(40.0, 9, true),
            k: est(15.0, 12, true),
        },
    ];
    let rw = runway(&inputs, pooled, now, &s);
    assert!((rw.minutes.unwrap() - (50.0 / 10.0 + 80.0 / 40.0) * 60.0).abs() < 1e-9);
    assert!(rw.assumptions.is_empty());
    // Weekly cap applied when k is confident: weekly 5 → (5 − 3) × 100 / 15 = 13.3 usable.
    let capped = codex("u3", 90.0, 5.0, 72.0, now);
    let rw = runway(
        &[RunwayInput {
            view: &capped,
            burn: est(10.0, 9, true),
            k: est(15.0, 12, true),
        }],
        pooled,
        now,
        &s,
    );
    assert!((rw.units[0].usable - 200.0 / 15.0).abs() < 1e-9);

    // One unit not learned: pooled pace if confident, else unknown with the reason.
    let partial = [
        RunwayInput {
            view: &u1,
            burn: est(10.0, 9, true),
            k: est(15.0, 3, false),
        },
        RunwayInput {
            view: &u2,
            burn: est(40.0, 2, false),
            k: Estimate::NONE,
        },
    ];
    let rw = runway(&partial, pooled, now, &s);
    assert!((rw.minutes.unwrap() - (50.0 / 10.0 + 80.0 / 25.0) * 60.0).abs() < 1e-9);
    assert_eq!(
        rw.assumptions,
        vec![Assumption::PooledPace, Assumption::WeeklyCapNotApplied]
    );
    let rw = runway(&partial, est(18.0, 4, false), now, &s);
    assert_eq!(
        (rw.minutes, rw.reason.as_deref()),
        (None, Some("learning 4/8"))
    );

    // Weekly-only provider: unknown (no 5h window).
    let wo = UnitView::antigravity(
        "g",
        Window::absent(),
        Window::valid(50.0, Some(now + 50 * H)),
    );
    let rw = runway(
        &[RunwayInput {
            view: &wo,
            burn: Estimate::NONE,
            k: Estimate::NONE,
        }],
        Estimate::NONE,
        now,
        &s,
    );
    assert_eq!(
        (rw.minutes, rw.reason.as_deref()),
        (None, Some("no 5h window"))
    );

    // Warn when the runway ends before the next 5h reset.
    let short = codex("s", 15.0, 80.0, 72.0, now); // usable 5 at 40/h → 7.5 min; reset in 2 h
    let rw = runway(
        &[RunwayInput {
            view: &short,
            burn: est(40.0, 9, true),
            k: est(15.0, 12, true),
        }],
        pooled,
        now,
        &s,
    );
    assert!(rw.ends_before_next_reset);
    assert_eq!(
        rw.next_five_hour_reset,
        Some((now + 2 * H, "s".to_string()))
    );
}
