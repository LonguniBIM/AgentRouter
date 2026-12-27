//! M2 adapter behaviour on fakes with fault injection (PLAN 5.1 §4 fakes; SPEC §3.1–§3.4, §6.2):
//! malformed and truncated JSON, hangs, exits, provider errors, unknown enums and notifications,
//! windows in either order, version strings, latency distributions, and the read-only guard.

mod common;
use aq_core::freshness::AttemptStatus;
use aq_core::model::FieldState;
use aq_providers::agy::AgyTarget;
use aq_providers::capabilities::{Cli, Matrix};
use aq_providers::codex::{READ_ONLY_METHODS, Session};
use aq_providers::job::Job;
use aq_providers::{Cancel, ReadError};
use common::*;
use serde_json::json;
use std::time::{Duration, Instant};

fn codex_status(
    scenario: serde_json::Value,
    timeout: Duration,
) -> Result<aq_providers::codex::CodexRead, ReadError> {
    let rt = rt();
    let (_job, ad) = adapters(timeout, timeout);
    // A `version` key selects a copy of the fake that reports it (another binary).
    let bin = scenario["version"]
        .as_str()
        .map_or_else(|| fakes().codex.clone(), |v| fake_copy(&fakes().codex, v));
    let home = codex_profile("faults-codex", &scenario);
    rt.block_on(ad.codex.read(&bin, &home, &Cancel::new()))
}

fn agy_status(
    scenario: serde_json::Value,
    timeout: Duration,
) -> Result<aq_providers::agy::AgyRead, ReadError> {
    let rt = rt();
    let (_job, ad) = adapters(timeout, timeout);
    let bin = scenario["version"]
        .as_str()
        .map_or_else(|| fakes().agy.clone(), |v| fake_copy(&fakes().agy, v));
    let prof = agy_profile("faults-agy", &scenario);
    rt.block_on(
        ad.agy
            .read(&AgyTarget::default_login(&bin, &prof), &Cancel::new()),
    )
}

#[test]
fn m2_codex_faults_map_to_attempt_statuses() {
    let t = Duration::from_secs(3);
    let st = |s| {
        codex_status(s, t)
            .map(|_| AttemptStatus::Ok)
            .unwrap_or_else(|e| e.attempt_status())
    };
    assert_eq!(
        st(json!({ "faults": { "account/rateLimits/read": { "kind": "truncate" } } })),
        AttemptStatus::Malformed
    );
    assert_eq!(
        st(json!({ "faults": { "account/read": { "kind": "malformed" } } })),
        AttemptStatus::Malformed
    );
    assert_eq!(
        st(json!({ "faults": { "initialize": { "kind": "hang" } } })),
        AttemptStatus::Timeout
    );
    assert_eq!(
        st(json!({ "faults": { "account/read": { "kind": "exit", "code": 3 } } })),
        AttemptStatus::Error
    );
    assert_eq!(
        st(
            json!({ "faults": { "account/rateLimits/read": { "kind": "error", "message": "backend unavailable" } } })
        ),
        AttemptStatus::Error
    );
    assert_eq!(
        st(
            json!({ "faults": { "account/read": { "kind": "error", "message": "Not logged in" } } })
        ),
        AttemptStatus::AuthFailure
    );
    assert_eq!(
        st(
            json!({ "faults": { "account/rateLimits/read": { "kind": "result", "value": "oops" } } })
        ),
        AttemptStatus::Malformed
    );
    assert_eq!(
        st(
            json!({ "faults": { "account/rateLimits/read": { "kind": "result", "value": { "rateLimits": null } } } })
        ),
        AttemptStatus::Malformed
    );
    // A sequence: the first invocation fails, the second succeeds.
    let home = codex_profile(
        "faults-seq",
        &json!({ "faults": { "account/read": { "sequence": [{ "kind": "exit" }, null] } } }),
    );
    let rt = rt();
    let (_job, ad) = adapters(t, t);
    assert!(
        rt.block_on(ad.codex.read(&fakes().codex, &home, &Cancel::new()))
            .is_err()
    );
    assert!(
        rt.block_on(ad.codex.read(&fakes().codex, &home, &Cancel::new()))
            .is_ok()
    );
}

#[test]
fn m2_codex_notifications_unknown_enums_and_window_order() {
    let t = Duration::from_secs(5);
    let r = codex_status(
        json!({
            "notifications": [{ "method": "configWarning", "params": {} }, { "method": "some/futureThing", "params": { "x": 1 } }],
            "responses": { "account/rateLimits/read": {
                "ordinaryUsageAllowed": null,
                "rateLimits": {
                    // Reversed order: weekly first.
                    "primary": { "usedPercent": 46, "windowDurationMins": 10080, "resetsAt": "$now+500000" },
                    "secondary": { "usedPercent": 25, "windowDurationMins": 300, "resetsAt": "$now+6000" },
                    "rateLimitReachedType": "some_future_reason", "spendControlReached": true
                },
                "rateLimitResetCredits": { "availableCount": 2, "credits": [{ "id": "c1", "status": "available" }, { "id": "c2", "status": "future_status" }] }
            } }
        }),
        t,
    )
    .expect("unknown notifications and enums never fail a read");
    let o = &r.observation;
    assert_eq!(
        r.raw.notifications.len(),
        2,
        "notifications are kept raw and ignored"
    );
    assert_eq!(o.limits.five_hour.remaining, Some(75.0));
    assert_eq!(o.limits.weekly.remaining, Some(54.0));
    assert_eq!(o.limits.five_hour_used_percent, Some(25));
    assert_eq!(
        o.limits.restrictions.rate_limit_reached_type.as_deref(),
        Some("some_future_reason")
    );
    assert_eq!(o.limits.restrictions.ordinary_usage_allowed, None);
    assert_eq!(o.limits.credits.valid_count(), Some(2));

    // Same duration twice → both invalid (D2/Q1); 5h null → na; usedPercent out of range → invalid.
    let both = |p: serde_json::Value, s: serde_json::Value| {
        codex_status(json!({ "responses": { "account/rateLimits/read": { "rateLimits": { "primary": p, "secondary": s } } } }), t)
            .unwrap()
            .observation
            .limits
    };
    let l = both(
        json!({ "usedPercent": 1, "windowDurationMins": 300 }),
        json!({ "usedPercent": 2, "windowDurationMins": 300 }),
    );
    assert_eq!(
        (l.five_hour.state, l.weekly.state),
        (FieldState::Invalid, FieldState::Invalid)
    );
    let l = both(
        json!(null),
        json!({ "usedPercent": 2, "windowDurationMins": 10080 }),
    );
    assert_eq!(
        (l.five_hour.state, l.weekly.state),
        (FieldState::Na, FieldState::Valid)
    );
    let l = both(
        json!({ "usedPercent": 101, "windowDurationMins": 300 }),
        json!({ "usedPercent": -1, "windowDurationMins": 10080 }),
    );
    assert_eq!(
        (l.five_hour.state, l.weekly.state),
        (FieldState::Invalid, FieldState::Invalid)
    );
    let l = both(
        json!({ "usedPercent": "x", "windowDurationMins": 300 }),
        json!({}),
    );
    assert_eq!(
        (l.five_hour.state, l.weekly.state),
        (FieldState::Invalid, FieldState::Na)
    );
}

#[test]
fn m2_codex_version_strings_are_captured_and_keyed_in_the_matrix() {
    let m = Matrix::builtin();
    for (line, version, supported) in [
        ("codex-cli 0.179.0", "0.179.0", true),
        ("codex-cli 0.170.0", "0.170.0", false),
        ("codex-cli 0.200.1", "0.200.1", false),
    ] {
        let r = codex_status(json!({ "version": line }), Duration::from_secs(5)).unwrap();
        assert_eq!(r.observation.cli_version, version);
        assert_eq!(m.lookup(Cli::Codex, version).supported, supported, "{line}");
    }
}

#[test]
fn m2_codex_client_refuses_every_non_read_method_before_sending() {
    let rt = rt();
    let job = Job::new().unwrap();
    let home = codex_profile("faults-refuse", &json!({}));
    rt.block_on(async {
        let mut s = Session::start(&fakes().codex, &home, &job).unwrap();
        for m in [
            "account/rateLimitResetCredit/consume",
            "account/login/start",
            "account/logout",
            "thread/start",
            "turn/start",
        ] {
            assert!(
                matches!(s.call(m, json!({})).await, Err(ReadError::Refused(_))),
                "{m}"
            );
        }
        s.call(
            "initialize",
            json!({ "clientInfo": { "name": "t", "version": "0" } }),
        )
        .await
        .unwrap();
        s.close().await;
    });
    let lines = log_lines(&home, "fake-codex.log");
    let calls: Vec<_> = events(&lines, "call")
        .iter()
        .map(|c| c["method"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        calls,
        vec!["initialize"],
        "nothing refused ever reached the CLI"
    );
    assert!(READ_ONLY_METHODS.iter().all(|m| !m.contains("consume")));
}

#[test]
fn m2_fake_latency_lognormal_is_seeded_and_near_its_median() {
    let home = codex_profile(
        "faults-latency",
        &json!({ "latency": { "dist": "lognormal", "p50Ms": 150, "p95Ms": 300, "seed": 20261222 } }),
    );
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(10), Duration::from_secs(10));
    let mut d = Vec::new();
    for _ in 0..7 {
        let t0 = Instant::now();
        rt.block_on(ad.codex.read(&fakes().codex, &home, &Cancel::new()))
            .unwrap();
        d.push(t0.elapsed());
    }
    d.sort();
    // Three calls per read at ~150 ms each: the median read lies well inside [0.2 s, 2 s].
    let med = d[3];
    assert!(
        med > Duration::from_millis(200) && med < Duration::from_secs(2),
        "{d:?}"
    );
}

#[test]
fn m2_agy_faults_and_shapes() {
    let t = Duration::from_secs(3);
    let st = |s| {
        agy_status(s, t)
            .map(|_| AttemptStatus::Ok)
            .unwrap_or_else(|e| e.attempt_status())
    };
    assert_eq!(
        st(json!({ "faults": { "usage": { "kind": "malformed" } } })),
        AttemptStatus::Malformed
    );
    assert_eq!(
        st(json!({ "faults": { "usage": { "kind": "truncate" } } })),
        AttemptStatus::Malformed
    );
    assert_eq!(
        st(json!({ "faults": { "usage": { "kind": "hang" } } })),
        AttemptStatus::Timeout
    );
    assert_eq!(
        st(json!({ "faults": { "login": { "kind": "hang" } } })),
        AttemptStatus::Timeout
    );
    assert_eq!(
        st(json!({ "faults": { "usage": { "kind": "exit", "code": 1 } } })),
        AttemptStatus::Error
    );
    assert_eq!(st(json!({ "email": null })), AttemptStatus::AuthFailure);
    // Google wants the account verified, on either stream, with or without a JSON document. The
    // published status stays `error`.
    let verify = "PERMISSION_DENIED (code 403): Verify your account to continue.";
    for s in [
        json!({ "usage": { "status": "ERROR", "error": verify }, "usageExit": 1 }),
        json!({ "usage": { "status": "ERROR", "error": verify } }),
        json!({ "usageRaw": verify, "usageExit": 1 }),
        json!({ "usageRaw": "", "usageStderr": verify, "usageExit": 1 }),
    ] {
        let e = agy_status(s.clone(), t).unwrap_err();
        assert_eq!(e, aq_providers::ReadError::VerificationRequired, "{s}");
        assert_eq!(e.kind(), "verification_required");
        assert_eq!(e.attempt_status(), AttemptStatus::Error);
    }
    // The words alone do not fail a good read, and another failure is not taken for this one.
    assert_eq!(st(json!({ "usageStderr": verify })), AttemptStatus::Ok);
    assert!(matches!(
        agy_status(
            json!({ "usageRaw": "", "usageStderr": "boom", "usageExit": 1 }),
            t
        ),
        Err(aq_providers::ReadError::Provider(_))
    ));
    assert_eq!(
        st(json!({ "usage": { "status": "FAILED", "command": {} } })),
        AttemptStatus::Error
    );
    assert_eq!(
        st(
            json!({ "usageRaw": "warning: something\n{\"status\":\"SUCCESS\",\"command\":{\"data\":{\"groups\":[]}}}\n" })
        ),
        AttemptStatus::Ok
    );

    // Unknown and duplicate windows; reset_time absent; 1.6.1 version string.
    let r = agy_status(
        json!({ "version": "1.6.1", "usage": usage(&[
            ("Gemini Models", &[("weekly", 0.25, Some("2026-12-28T00:00:00Z")), ("5h", 1.0, None), ("daily", 0.5, None)]),
            ("Dup", &[("weekly", 0.5, None), ("weekly", 0.6, None)]),
        ]) }),
        t,
    )
    .unwrap();
    let o = &r.observation;
    assert_eq!(o.cli_version, "1.6.1");
    let g = o.group("Gemini Models").unwrap();
    assert_eq!(g.windows.weekly.remaining, Some(25.0));
    assert_eq!(g.windows.five_hour.state, FieldState::Valid);
    assert_eq!(
        g.windows.five_hour.resets_at, None,
        "idle bucket: reset unknown"
    );
    let raw = g.five_hour_raw.unwrap();
    assert_eq!(
        (raw.remaining_fraction, raw.has_reset_time, raw.disabled),
        (1.0, false, false)
    );
    assert_eq!(g.windows.unrecognised.len(), 1);
    assert_eq!(g.windows.unrecognised[0].1.state, FieldState::Unrecognised);
    let d = o.group("Dup").unwrap();
    assert_eq!(
        (d.windows.weekly.state, d.windows.five_hour.state),
        (FieldState::Invalid, FieldState::Absent)
    );
}

#[test]
fn m2_agy_child_exit_completes_the_read_even_if_a_descendant_keeps_the_pipe() {
    // The fake leaves a sleeping grandchild holding stdout; the read still finishes promptly
    // because completion is the child's exit, and the job kills the grandchild afterwards.
    let t0 = Instant::now();
    let r = agy_status(json!({ "spawnChild": true }), Duration::from_secs(10)).unwrap();
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    assert_eq!(r.observation.groups.len(), 1);
}
