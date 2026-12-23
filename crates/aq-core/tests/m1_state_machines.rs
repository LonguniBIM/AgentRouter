//! Wake gate (§5.6) and reset ledger (§5.8) machines with a fake clock (M1 work item "wake and
//! reset state machines"). No M1 T-id covers them; these are the pure parts that T34 (M6b) and
//! T20/T21 (M7) will exercise end to end. Both capabilities stay disabled until their gates.

mod common;
use aq_core::clock::FakeClock;
use aq_core::model::Credit;
use aq_core::reset::{
    self, CallResult, ClaimRequest, OperatorAssertion, ProviderOutcome, Refusal, ResetRow,
    ResetState, Snapshot,
};
use aq_core::wake::*;
use common::*;

fn action() -> WakeAction {
    WakeAction {
        id: "w1".into(),
        unit: "codex-acc1".into(),
        state: WakeRowState::Claimed,
        generation: 1,
        identity: "u/a".into(),
        binary_id: "bin".into(),
        cli_version: "0.179.0".into(),
    }
}

fn signal() -> CompletionSignal {
    CompletionSignal {
        exit_code: 0,
        final_message_prefix: String::new(),
    }
}

fn completed() -> ChildResult {
    ChildResult {
        exit_code: Some(0),
        killed: false,
        final_message: Some("OK".into()),
    }
}

/// Claim, dispatch at `clock`, complete with `outcome`.
fn run_wake(gate: &mut WakeGate, clock: &FakeClock, outcome: WakeOutcome) -> (WakeAction, Effect) {
    let mut a = claim(gate, action()).unwrap();
    mark_dispatched(gate, &mut a, &clock.instant()).unwrap();
    let e = complete(gate, &mut a, outcome).unwrap();
    (a, e)
}

#[test]
fn m1_wake_w5_outcome_classification() {
    let sig = signal();
    let end = T0 + 300 * MIN;
    assert_eq!(
        classify(
            Some(&sig),
            &completed(),
            &[PostRead::Active { window_end: end }]
        ),
        WakeOutcome::Done { window_end: end }
    );
    assert_eq!(
        classify(
            Some(&sig),
            &completed(),
            &[PostRead::StillIdle, PostRead::Active { window_end: end }]
        ),
        WakeOutcome::Done { window_end: end }
    );
    assert_eq!(
        classify(
            Some(&sig),
            &completed(),
            &[PostRead::StillIdle, PostRead::StillIdle]
        ),
        WakeOutcome::Ineffective
    );
    // Killed at 120 s, non-zero exit, exit 0 without the recorded message, no signal recorded.
    let killed = ChildResult {
        exit_code: None,
        killed: true,
        final_message: None,
    };
    let nonzero = ChildResult {
        exit_code: Some(1),
        ..completed()
    };
    let empty = ChildResult {
        final_message: Some("  ".into()),
        ..completed()
    };
    for child in [killed, nonzero, empty] {
        assert_eq!(
            classify(Some(&sig), &child, &[PostRead::Active { window_end: end }]),
            WakeOutcome::Unknown
        );
    }
    let prefixed = CompletionSignal {
        exit_code: 0,
        final_message_prefix: "OK".into(),
    };
    let other = ChildResult {
        final_message: Some("Sure".into()),
        ..completed()
    };
    assert_eq!(
        classify(
            Some(&prefixed),
            &other,
            &[PostRead::Active { window_end: end }]
        ),
        WakeOutcome::Unknown
    );
    assert_eq!(
        classify(None, &completed(), &[PostRead::Active { window_end: end }]),
        WakeOutcome::Unknown
    );
    assert_eq!(
        classify(Some(&sig), &completed(), &[PostRead::Unreadable]),
        WakeOutcome::Unknown
    );
}

#[test]
fn m1_wake_g1_to_g5_and_restart() {
    let clock = FakeClock::new(T0);
    // (1) done → blocked with windowEnd.
    let mut g = WakeGate::new();
    let (a, _) = run_wake(
        &mut g,
        &clock,
        WakeOutcome::Done {
            window_end: T0 + 300 * MIN,
        },
    );
    assert_eq!(
        (a.state, g.state, g.window_end),
        (WakeRowState::Done, GateState::Blocked, Some(T0 + 300 * MIN))
    );
    // (2) ineffective → suspended, wake off for that version.
    let mut g = WakeGate::new();
    let (a, e) = run_wake(&mut g, &clock, WakeOutcome::Ineffective);
    assert_eq!(
        (a.state, g.state, g.suspend_reason, e),
        (
            WakeRowState::Ineffective,
            GateState::Suspended,
            Some(SuspendReason::Ineffective),
            Effect::DisableWakeForVersion
        )
    );
    // (3)-(5) unknown → suspended (unresolved_outcome).
    let mut g = WakeGate::new();
    let (a, _) = run_wake(&mut g, &clock, WakeOutcome::Unknown);
    assert_eq!(
        (a.state, g.suspend_reason),
        (
            WakeRowState::Unknown,
            Some(SuspendReason::UnresolvedOutcome)
        )
    );
    // G1 only from open: a second claim changes no row.
    assert!(claim(&mut g, action()).is_err());
    // (6) crash after dispatched → unknown, suspended.
    let mut g = WakeGate::new();
    let mut a = claim(&mut g, action()).unwrap();
    mark_dispatched(&mut g, &mut a, &clock.instant()).unwrap();
    restart(&mut g, &mut a).unwrap();
    assert_eq!(
        (a.state, g.state),
        (WakeRowState::Unknown, GateState::Suspended)
    );
    // (7) crash in claimed → aborted, gate open, nothing sent.
    let mut g = WakeGate::new();
    let mut a = claim(&mut g, action()).unwrap();
    restart(&mut g, &mut a).unwrap();
    assert_eq!((a.state, g.state), (WakeRowState::Aborted, GateState::Open));
    // (16)/(17) journal or binding change before dispatch → aborted + G2.
    let mut g = WakeGate::new();
    let mut a = claim(&mut g, action()).unwrap();
    let changed = Recheck {
        routing_eligible: true,
        opted_in: true,
        in_working_hours: true,
        fresh: true,
        generation: 1,
        identity: "u/a".into(),
        binary_id: "other-bin".into(),
        capability: true,
    };
    assert!(!recheck_passes(&a, &changed));
    abort_claimed(&mut g, &mut a).unwrap();
    assert_eq!((a.state, g.state), (WakeRowState::Aborted, GateState::Open));
    // (18) two contenders: only one G1 succeeds.
    let mut g = WakeGate::new();
    assert!(claim(&mut g, action()).is_ok());
    assert!(
        claim(
            &mut g,
            WakeAction {
                id: "w2".into(),
                ..action()
            }
        )
        .is_err()
    );
}

#[test]
fn m1_wake_g6_g7_w7_consistency_checks() {
    let mut clock = FakeClock::new(T0);
    let end = T0 + 300 * MIN;
    let blocked = |clock: &FakeClock| {
        let mut g = WakeGate::new();
        run_wake(&mut g, clock, WakeOutcome::Done { window_end: end });
        g
    };
    // (8) idle reported at 5 h 1 min in the same boot → G6.
    let mut g = blocked(&clock);
    clock.advance(301 * MIN);
    let now = clock.instant();
    assert_eq!(
        on_idle_confirmed(&mut g, [now.wall - 10, now.wall], &now).unwrap(),
        IdleEffect::Opened
    );
    assert_eq!(g.state, GateState::Open);

    // (9) idle reported at 3 h in the same boot → G7.
    let mut clock = FakeClock::new(T0);
    let mut g = blocked(&clock);
    clock.advance(3 * H);
    let now = clock.instant();
    assert_eq!(
        on_idle_confirmed(&mut g, [now.wall - 10, now.wall], &now).unwrap(),
        IdleEffect::Contradiction
    );
    assert_eq!(
        (g.state, g.suspend_reason),
        (
            GateState::Suspended,
            Some(SuspendReason::ProviderContradiction)
        )
    );

    // (10) reboot, then idle: the tick check is skipped; wall ≥ windowEnd − 120 s → G6.
    let mut clock = FakeClock::new(T0);
    let mut g = blocked(&clock);
    clock.advance(299 * MIN);
    clock.reboot();
    let now = clock.instant();
    assert_eq!(
        on_idle_confirmed(&mut g, [now.wall - 10, now.wall], &now).unwrap(),
        IdleEffect::Opened
    );

    // (13) same boot, wall clock moved forward 6 h: idle report alone, tick < 290 min → G7.
    let mut clock = FakeClock::new(T0);
    let mut g = blocked(&clock);
    let before = clock.instant();
    clock.advance(MIN);
    clock.jump_wall(6 * H);
    let now = clock.instant();
    assert!(
        clock_drift(&before, &now).unwrap() > DRIFT_LOG_SECS,
        "drift is logged"
    );
    assert_eq!(
        on_idle_confirmed(&mut g, [now.wall - 10, now.wall], &now).unwrap(),
        IdleEffect::Contradiction
    );

    // (14) wall clock back 1 h after a reboot: no transition.
    let mut clock = FakeClock::new(T0);
    let mut g = blocked(&clock);
    clock.reboot();
    clock.jump_wall(-H);
    let now = clock.instant();
    assert_eq!(
        on_idle_confirmed(&mut g, [now.wall - 10, now.wall], &now).unwrap(),
        IdleEffect::NoChange
    );
    assert_eq!(g.state, GateState::Blocked);
}

#[test]
fn m1_wake_g8_reenable_and_g9_recovery() {
    let clock = FakeClock::new(T0);
    let mut g = WakeGate::new();
    run_wake(&mut g, &clock, WakeOutcome::Unknown);
    // (11) no time-based exit from suspended: only G8 opens it.
    let no = reenable(&mut g, false).unwrap();
    assert!(!no.choice_yes && no.text.contains("may still be counted"));
    assert_eq!(g.state, GateState::Suspended);
    let yes = reenable(&mut g, true).unwrap();
    assert!(yes.choice_yes);
    assert_eq!(g.state, GateState::Open);
    // G8 only from suspended.
    assert!(reenable(&mut g, true).is_err());
    // G9 from any state.
    for reason in [
        SuspendReason::RecoveryIncomplete,
        SuspendReason::RecoveryInFlight,
        SuspendReason::RecoveryReconfirm,
    ] {
        let mut g = WakeGate::new();
        recovery_suspend(&mut g, reason);
        assert_eq!(
            (g.state, g.suspend_reason),
            (GateState::Suspended, Some(reason))
        );
    }
    // W6 step 1 trigger.
    let t = TriggerInput {
        at_app_start: true,
        local_hour: 9,
        working_hours: (7, 23),
        opted_in: true,
        routing_eligible: true,
        weekly_remaining: Some(5.0),
        gate: GateState::Open,
        has_completion_signal: true,
        wake_enabled_for_version: true,
    };
    assert!(should_trigger(&t));
    assert!(
        !should_trigger(&TriggerInput {
            has_completion_signal: false,
            ..t
        }),
        "(19) no signal → not triggered"
    );
    assert!(!should_trigger(&TriggerInput {
        local_hour: 23,
        ..t
    }));
    assert!(!should_trigger(&TriggerInput {
        weekly_remaining: Some(4.9),
        ..t
    }));
    assert!(!should_trigger(&TriggerInput {
        gate: GateState::Blocked,
        ..t
    }));
}

// ---------------------------------------------------------------- reset

fn snapshot(observed_at: i64) -> Snapshot {
    Snapshot {
        available_count: 2,
        credits: vec![Credit {
            id: "c1".into(),
            status: "available".into(),
        }],
        five_hour_pct: Some(0),
        weekly_pct: Some(10),
        five_hour_resets_at: Some(T0 + H),
        weekly_resets_at: Some(T0 + 50 * H),
        identity: "u/a".into(),
        generation: 1,
        binary_id: "bin".into(),
        cli_version: "0.179.0".into(),
        capability: true,
        observed_at,
    }
}

fn req(id: &str, token: &str, observed_at: i64, extra: bool) -> ClaimRequest {
    ClaimRequest {
        id: id.into(),
        idempotency_key: format!("key-{id}"),
        confirmation_token: token.into(),
        creator_epoch: 100,
        snapshot: snapshot(observed_at),
        extra_checkbox: extra,
        now: observed_at + 5,
    }
}

#[test]
fn m1_reset_claim_dispatch_once_and_outcomes() {
    let mut rows: Vec<ResetRow> = Vec::new();
    let mut r = reset::claim(true, req("r1", "tok", T0, false), &rows).unwrap();
    assert_eq!(
        (r.state, r.credit_id.as_deref()),
        (ResetState::Claimed, Some("c1"))
    );
    rows.push(r.clone());
    // Double-click / second confirmation while claimed → not claimable.
    assert_eq!(
        reset::claim(true, req("r2", "tok2", T0, false), &rows),
        Err(Refusal::NotClaimable)
    );
    // Another process (epoch) or a stale token cannot dispatch it.
    assert!(!reset::dispatchable(true, &r, &rows, 101, "tok"));
    assert!(!reset::dispatchable(true, &r, &rows, 100, "stale"));
    assert!(reset::dispatchable(true, &r, &rows, 100, "tok"));
    reset::revalidate(&mut r, true, &snapshot(T0 + 10), &rows, 100, "tok", T0 + 10).unwrap();
    reset::mark_dispatched(&mut r, true, 100, "tok", T0 + 11).unwrap();
    // A second dispatch changes no row.
    assert_eq!(
        reset::mark_dispatched(&mut r, true, 100, "tok", T0 + 12),
        Err(Refusal::NotDispatchable)
    );
    reset::on_response(&mut r, CallResult::Outcome(ProviderOutcome::Reset), T0 + 13).unwrap();
    assert_eq!(
        (r.state, r.provider_outcome),
        (ResetState::Done, Some(ProviderOutcome::Reset))
    );
    assert!(reset::row_is_consistent(&r));
    rows[0] = r.clone();
    // After done: without a fresh read → refused; with one → a new intent.
    assert_eq!(
        reset::claim(true, req("r3", "t3", T0 + 1, false), &rows),
        Err(Refusal::NeedsFreshRead)
    );
    assert!(reset::claim(true, req("r3", "t3", T0 + 60, false), &rows).is_ok());

    let mut nd = reset::claim(true, req("n", "t", T0, false), &[]).unwrap();
    reset::mark_dispatched(&mut nd, true, 100, "t", T0 + 1).unwrap();
    reset::on_response(
        &mut nd,
        CallResult::Outcome(ProviderOutcome::NothingToReset),
        T0 + 2,
    )
    .unwrap();
    assert_eq!(nd.state, ResetState::DoneNoDebit);
    assert!(reset::row_is_consistent(&nd));
}

#[test]
fn m1_reset_abort_quarantine_acknowledge() {
    // Displayed 5h changes between S and S′ → aborted, re-confirm.
    let mut r = reset::claim(true, req("r1", "tok", T0, false), &[]).unwrap();
    let mut s2 = snapshot(T0 + 10);
    s2.five_hour_pct = Some(1);
    let rows = vec![r.clone()];
    assert_eq!(
        reset::revalidate(&mut r, true, &s2, &rows, 100, "tok", T0 + 10),
        Err(Refusal::SnapshotChanged)
    );
    assert_eq!(r.state, ResetState::Aborted);
    // Admission journal check fails → aborted, nothing sent.
    let mut r = reset::claim(true, req("r2", "tok", T0, false), &[]).unwrap();
    assert_eq!(
        reset::mark_dispatched(&mut r, false, 100, "tok", T0 + 1),
        Err(Refusal::AdmissionFailed)
    );
    assert_eq!(r.state, ResetState::Aborted);
    // Restart: claimed → aborted; dispatched → quarantined.
    let mut c = reset::claim(true, req("c", "tok", T0, false), &[]).unwrap();
    reset::restart(&mut c, T0 + 1);
    assert_eq!(c.state, ResetState::Aborted);
    let mut d = reset::claim(true, req("d", "tok", T0, false), &[]).unwrap();
    reset::mark_dispatched(&mut d, true, 100, "tok", T0 + 1).unwrap();
    reset::restart(&mut d, T0 + 2);
    assert_eq!(
        (d.state, d.provider_outcome),
        (ResetState::Quarantined, Some(ProviderOutcome::Unknown))
    );
    assert!(reset::row_is_consistent(&d));
    // Ambiguous response → quarantined.
    let mut e = reset::claim(true, req("e", "tok", T0, false), &[]).unwrap();
    reset::mark_dispatched(&mut e, true, 100, "tok", T0 + 1).unwrap();
    reset::on_response(&mut e, CallResult::Ambiguous, T0 + 2).unwrap();
    assert_eq!(e.state, ResetState::Quarantined);
    // Quarantine blocks new intents until Acknowledge; outcome stays unknown.
    let rows = vec![e.clone()];
    assert_eq!(
        reset::claim(true, req("f", "t", T0 + 100, true), &rows),
        Err(Refusal::NotClaimable)
    );
    reset::acknowledge(&mut e, OperatorAssertion::DontKnow, T0 + 200).unwrap();
    assert_eq!(
        (e.state, e.provider_outcome),
        (ResetState::Acknowledged, Some(ProviderOutcome::Unknown))
    );
    assert!(reset::row_is_consistent(&e));
    // After an acknowledged unknown: the extra checkbox is required; a separate intent.
    let rows = vec![e];
    assert_eq!(
        reset::claim(true, req("g", "t", T0 + 300, false), &rows),
        Err(Refusal::ExtraConfirmationMissing)
    );
    let g = reset::claim(true, req("g", "t", T0 + 300, true), &rows).unwrap();
    assert!(g.after_acknowledged_unknown);
    // Base predicate B false → refused.
    assert_eq!(
        reset::claim(false, req("h", "t", T0 + 300, true), &[]),
        Err(Refusal::BaseFailed)
    );
}
