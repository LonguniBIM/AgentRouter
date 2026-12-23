//! T06a, T13a, T38a, T45a, T50a (PLAN 5.1 §5) — layout arithmetic, refresh-coordinator
//! machine and the shared freshness rule, all with a fake clock.

mod common;
use aq_core::clock::FakeClock;
use aq_core::coordinator::{Applied, Coordinator, ReadOutcome};
use aq_core::display::grid_columns;
use aq_core::freshness::{self, AttemptStatus, FreshnessContext, StaleReason};
use aq_core::model::Provider;
use common::*;

#[test]
fn t06a_column_arithmetic() {
    for (width, cols) in [(650.0, 2), (958.0, 3), (1250.0, 4)] {
        for scrollbar in [None, Some(17.0)] {
            for cards in 1..=30 {
                assert_eq!(
                    grid_columns(width, scrollbar, cards),
                    cols.min(cards),
                    "{width} {scrollbar:?} {cards}"
                );
            }
        }
    }
    assert_eq!(grid_columns(5000.0, None, 30), 4, "clamped to 4");
    assert_eq!(grid_columns(100.0, None, 30), 1, "clamped to 1");
}

fn ok(now: i64) -> ReadOutcome {
    ReadOutcome::Ok {
        values: values(50.0, 60.0, now),
        cli_version: "0.179.0".into(),
        binary_id: binary(),
    }
}

#[test]
fn t13a_mixed_outcomes_stale_immediately_last_success_is_a() {
    let mut clock = FakeClock::new(T0);
    let mut c = Coordinator::new(T0 - H, 7);
    for u in ["a", "b", "c", "d"] {
        // Each starts with a published fresh row from one minute ago.
        c.load_unit(
            u,
            Provider::Codex,
            1,
            300,
            Some(published_ok(T0 - 60, 1, 7, 615)),
        );
    }
    let reqs = c.request_refresh_all(clock.now());
    assert_eq!(reqs.len(), 4, "Codex concurrency 4");
    let tok = |u: &str| reqs.iter().find(|r| r.unit == u).unwrap().token;

    clock.advance(2);
    let a_time = clock.now();
    assert_eq!(
        c.on_result(tok("a"), ok(a_time), a_time).0,
        Applied::Published
    );
    clock.advance(3);
    c.on_result(
        tok("c"),
        ReadOutcome::Failed(AttemptStatus::Malformed),
        clock.now(),
    );
    clock.advance(1);
    c.on_result(
        tok("d"),
        ReadOutcome::Failed(AttemptStatus::AuthFailure),
        clock.now(),
    );
    clock.advance(10); // B passes its 15 s deadline
    c.tick(clock.now());

    let now = clock.now();
    assert_eq!(c.freshness("a", now, true), Ok(()));
    assert_eq!(
        c.freshness("b", now, true),
        Err(StaleReason::LatestAttemptFailed(AttemptStatus::Timeout))
    );
    assert_eq!(
        c.freshness("c", now, true),
        Err(StaleReason::LatestAttemptFailed(AttemptStatus::Malformed))
    );
    assert_eq!(
        c.freshness("d", now, true),
        Err(StaleReason::LatestAttemptFailed(AttemptStatus::AuthFailure))
    );
    for u in ["b", "c", "d"] {
        let row = c.published(u).unwrap();
        assert_eq!(
            row.observed_at,
            Some(T0 - 60),
            "failed attempt keeps previous values"
        );
        assert!(row.attempt_at.unwrap() > T0);
    }
    assert_eq!(c.last_success(Provider::Codex), Some(a_time));
    assert_eq!(c.failed_count(Provider::Codex), 3);
}

#[test]
fn t38a_hide_or_relogin_during_in_flight_read() {
    let mut c = Coordinator::new(T0 - H, 1);
    c.load_unit("hide-me", Provider::Codex, 1, 300, None);
    c.load_unit("relogin", Provider::Codex, 3, 300, None);
    let reqs = c.request_refresh_all(T0);
    let tok = |u: &str| reqs.iter().find(|r| r.unit == u).unwrap().token;

    // Hide during the read (SPEC 5.4, A3 D8): the revision does not change; the late result
    // is discarded by the hidden flag and the unit is never re-read.
    let rev = c.revision();
    c.hide("hide-me");
    assert_eq!(c.revision(), rev, "hide is a display change");
    let (applied, next) = c.on_result(tok("hide-me"), ok(T0 + 2), T0 + 2);
    assert_eq!(applied, Applied::DiscardedHidden);
    assert!(next.iter().all(|r| r.unit != "hide-me"));
    assert!(c.published("hide-me").is_none());

    // Re-login during the read: discarded and re-queued with the new revision and generation.
    c.promote_generation("relogin", 4);
    let (applied, next) = c.on_result(tok("relogin"), ok(T0 + 3), T0 + 3);
    assert_eq!(applied, Applied::DiscardedRevision);
    let again = next
        .iter()
        .find(|r| r.unit == "relogin")
        .expect("re-queued");
    assert_eq!((again.generation, again.revision), (4, c.revision()));
    assert!(c.published("relogin").is_none());
    assert_eq!(
        c.on_result(again.token, ok(T0 + 5), T0 + 5).0,
        Applied::Published
    );
    assert_eq!(c.freshness("relogin", T0 + 6, true), Ok(()));
    assert_eq!(c.published("relogin").unwrap().generation, Some(4));
    assert!(
        c.tick(T0 + 10_000).iter().all(|r| r.unit != "hide-me"),
        "hidden unit never re-queued"
    );
    assert!(c.is_hidden("hide-me"));
}

/// SPEC 5.4 (A3 D8): hiding one unit does not discard the in-flight reads of the others,
/// and their published rows stay fresh.
#[test]
fn t38a_a3_hide_does_not_discard_other_units_reads() {
    let mut c = Coordinator::new(T0 - H, 1);
    c.load_unit("hide-me", Provider::Codex, 1, 300, None);
    c.load_unit("other", Provider::Codex, 1, 300, None);
    let reqs = c.request_refresh_all(T0);
    let tok = |u: &str| reqs.iter().find(|r| r.unit == u).unwrap().token;
    c.hide("hide-me");
    assert_eq!(
        c.on_result(tok("other"), ok(T0 + 2), T0 + 2).0,
        Applied::Published
    );
    assert_eq!(c.freshness("other", T0 + 3, true), Ok(()));
}

#[test]
fn t38a_coalescing_one_read_in_flight_per_unit() {
    let mut c = Coordinator::new(T0 - H, 1);
    c.load_unit("u", Provider::Antigravity, 1, 300, None);
    let first = c.request_refresh(&["u"], T0);
    assert_eq!(first.len(), 1);
    for _ in 0..5 {
        assert!(
            c.request_refresh(&["u"], T0 + 1).is_empty(),
            "no second read while in flight"
        );
    }
    let (_, next) = c.on_result(first[0].token, ok(T0 + 4), T0 + 4);
    assert_eq!(next.len(), 1, "exactly one read again on completion");
    let (_, next) = c.on_result(next[0].token, ok(T0 + 8), T0 + 8);
    assert!(next.is_empty());
}

#[test]
fn t45a_ttl_cadence_timeout_and_old_published_state() {
    // Antigravity: 15-min background cadence, 20 s timeout → TTL 1 820 s.
    assert_eq!(freshness::ttl_seconds(900, 20), 1820);
    let mut clock = FakeClock::new(T0);
    let mut c = Coordinator::new(T0 - H, 1);
    // Start with published state older than TTL.
    c.load_unit(
        "g",
        Provider::Antigravity,
        1,
        900,
        Some(published_ok(T0 - 1821, 1, 1, 1820)),
    );
    assert_eq!(
        c.freshness("g", clock.now(), true),
        Err(StaleReason::Expired),
        "old state stale until the next read"
    );

    // Healthy cycles for 4 h, checked every 10 s: never stale once the first read landed.
    let mut pending = c.tick(clock.now());
    clock.advance(4);
    for r in std::mem::take(&mut pending) {
        pending.extend(c.on_result(r.token, ok(clock.now()), clock.now()).1);
    }
    assert_eq!(c.published("g").unwrap().ttl_seconds, Some(1820));
    while clock.now() < T0 + 4 * H {
        clock.advance(10);
        pending.extend(c.tick(clock.now()));
        for r in std::mem::take(&mut pending) {
            // The provider answers 4 s after the start.
            clock.advance(4);
            pending.extend(c.on_result(r.token, ok(clock.now()), clock.now()).1);
        }
        assert_eq!(
            c.freshness("g", clock.now(), true),
            Ok(()),
            "stale at {}",
            clock.now() - T0
        );
    }

    // Timeout: stale immediately; next success: fresh.
    clock.advance(900);
    let reqs = c.tick(clock.now());
    assert_eq!(reqs.len(), 1);
    clock.advance(21);
    c.tick(clock.now());
    assert_eq!(
        c.freshness("g", clock.now(), true),
        Err(StaleReason::LatestAttemptFailed(AttemptStatus::Timeout))
    );
    let late = c.on_result(reqs[0].token, ok(clock.now()), clock.now()).0;
    assert_eq!(
        late,
        Applied::DiscardedUnknown,
        "a timed-out read cannot publish late"
    );
    let reqs = c.request_refresh(&["g"], clock.now());
    clock.advance(3);
    c.on_result(reqs[0].token, ok(clock.now()), clock.now());
    assert_eq!(c.freshness("g", clock.now(), true), Ok(()));
}

#[test]
fn t50a_second_reader_evaluates_published_row() {
    let ctx = FreshnessContext {
        active_generation: 2,
        catalog_revision: 9,
        recovery_ok: true,
    };
    let row = published_ok(T0, 2, 9, 1820);
    // Another process, 3 s later, with its own clock: fresh.
    assert_eq!(freshness::evaluate(Some(&row), &ctx, T0 + 3), Ok(()));
    // Missing field: stale.
    let mut missing = row.clone();
    missing.binary_id = None;
    assert!(matches!(
        freshness::evaluate(Some(&missing), &ctx, T0 + 3),
        Err(StaleReason::MissingField(_))
    ));
    // `observedAt` 2 min in the future: stale.
    assert_eq!(
        freshness::evaluate(Some(&published_ok(T0 + 120, 2, 9, 1820)), &ctx, T0),
        Err(StaleReason::ObservedInFuture)
    );
    // 60 s ahead is tolerated.
    assert_eq!(
        freshness::evaluate(Some(&published_ok(T0 + 60, 2, 9, 1820)), &ctx, T0),
        Ok(())
    );
    // Generation or revision changed since: stale.
    let g = FreshnessContext {
        active_generation: 3,
        ..ctx
    };
    assert_eq!(
        freshness::evaluate(Some(&row), &g, T0 + 3),
        Err(StaleReason::GenerationChanged)
    );
    let r = FreshnessContext {
        catalog_revision: 10,
        ..ctx
    };
    assert_eq!(
        freshness::evaluate(Some(&row), &r, T0 + 3),
        Err(StaleReason::RevisionChanged)
    );
    // No row, recovery pending, expiry.
    assert_eq!(freshness::evaluate(None, &ctx, T0), Err(StaleReason::NoRow));
    let rec = FreshnessContext {
        recovery_ok: false,
        ..ctx
    };
    assert_eq!(
        freshness::evaluate(Some(&row), &rec, T0 + 3),
        Err(StaleReason::RecoveryPending)
    );
    assert_eq!(freshness::evaluate(Some(&row), &ctx, T0 + 1820), Ok(()));
    assert_eq!(
        freshness::evaluate(Some(&row), &ctx, T0 + 1821),
        Err(StaleReason::Expired)
    );
}
