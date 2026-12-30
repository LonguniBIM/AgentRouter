//! Capability matrix data file (SPEC 5.1 §6.3) and the two-read idle reads through the adapters
//! (T27 adapter part, SPEC §3.1/§3.2), on fakes.

mod common;
use aq_core::idle::IdleVerdict;
use aq_providers::Cancel;
use aq_providers::agy::AgyTarget;
use aq_providers::capabilities::{Capabilities, Cli, Matrix, Override};
use aq_providers::codex::CodexTarget;
use aq_providers::idle::{CODEX_MIN_GAP, agy_two_read, codex_two_read};
use common::*;
use serde_json::json;
use std::time::Duration;

#[test]
fn m2_capability_matrix_matches_spec_6_3_and_overrides_only_turn_off() {
    let m = Matrix::builtin();
    let c = m.lookup(Cli::Codex, "0.179.0");
    assert!(c.supported && c.read);
    // Idle and wake: V3 and V4 passed (D62). Reset stays off until V7 passes. The shim wraps
    // 0.179.0: V6a and V6b passed (D45, SPEC 5.8 §6.3).
    assert!(c.idle && c.wake && !c.reset && !c.reset_replay_supported);
    assert!(c.shim_wraps, "codex 0.179.0 is wrapped (D45)");
    let npm = m.lookup(Cli::Codex, "0.170.0");
    assert!(
        !npm.supported && npm.read && !npm.shim_wraps,
        "npm 0.170.0: read-only, unverified"
    );
    let a = m.lookup(Cli::Agy, "1.6.2");
    assert!(a.supported && !a.idle && !a.wake, "agy 1.6.2");
    let a = m.lookup(Cli::Agy, "1.6.3");
    assert!(a.supported && !a.idle && !a.wake, "agy 1.6.3");
    // V5 passed (D62).
    let a = m.lookup(Cli::Agy, "1.6.4");
    assert!(a.supported && a.idle && a.wake && !a.reset, "agy 1.6.4");
    let a = m.lookup(Cli::Agy, "1.6.5");
    assert!(a.supported && a.idle && a.wake && !a.reset, "agy 1.6.5");
    let a = m.lookup(Cli::Agy, "1.6.6");
    assert!(a.supported && a.idle && a.wake && !a.reset, "agy 1.6.6");
    let c = m.lookup(Cli::Codex, "0.180.0");
    assert!(
        c.supported && c.read && c.idle && c.wake && c.shim_wraps && !c.reset,
        "codex 0.180.0"
    );
    // agy 1.6.1 was dropped from the matrix (V1 FAIL path, Owner decision 2026-12-23): it is an
    // unknown version now, read-only with the banner.
    assert_eq!(m.lookup(Cli::Agy, "1.6.1"), Capabilities::UNKNOWN);
    assert_eq!(m.lookup(Cli::Agy, "9.9.9"), Capabilities::UNKNOWN);
    // A Codex version without its own row is never wrapped (D45).
    assert!(!m.lookup(Cli::Codex, "0.181.0").shim_wraps);
    assert_eq!(
        m.lookup(Cli::Codex, "1.6.2"),
        Capabilities::UNKNOWN,
        "keyed by CLI and version"
    );

    // The file cannot turn on replay, or wake without a completion signal.
    let mut tampered: serde_json::Value =
        serde_json::from_str(aq_providers::capabilities::BUILTIN_MATRIX).unwrap();
    for e in tampered["entries"].as_array_mut().unwrap() {
        e["resetReplaySupported"] = json!(true);
        e["wake"] = json!(true);
        e["idle"] = json!(true);
        e["wakeCompletionSignal"] = json!(null);
    }
    let mut t = Matrix::parse(&tampered.to_string()).unwrap();
    let c = t.lookup(Cli::Codex, "0.179.0");
    assert!(!c.reset_replay_supported && !c.wake && c.idle);
    assert!(
        !t.lookup(Cli::Codex, "0.170.0").idle,
        "an unverified read supports nothing else"
    );

    // A local override turns capabilities off and never on.
    let o: Override = serde_json::from_value(json!({ "entries": [
        { "cli": "codex", "version": "0.179.0", "idle": false, "reset": true }
    ]}))
    .unwrap();
    t.apply_override(&o);
    let c = t.lookup(Cli::Codex, "0.179.0");
    assert!(!c.idle && !c.reset);
}

fn idle_codex(tag: &str, rate_limits: serde_json::Value) -> IdleVerdict {
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(10), Duration::from_secs(10));
    let home = codex_profile(
        tag,
        &json!({ "responses": { "account/rateLimits/read": rate_limits } }),
    );
    let t = CodexTarget {
        binary: fakes().codex.clone(),
        codex_home: home,
    };
    rt.block_on(codex_two_read(
        &ad.codex,
        &t,
        1,
        CODEX_MIN_GAP + Duration::from_millis(500),
        &Cancel::new(),
    ))
    .unwrap()
    .verdict
}

fn five_hour(used: i64, resets_at: serde_json::Value) -> serde_json::Value {
    json!({ "ordinaryUsageAllowed": true, "rateLimits": {
        "primary": { "usedPercent": used, "windowDurationMins": 300, "resetsAt": resets_at },
        "secondary": { "usedPercent": 10, "windowDurationMins": 10080, "resetsAt": "$now+500000" }
    }})
}

#[test]
fn t27_adapter_codex_two_reads_ten_seconds_apart_sliding_fixed_and_used() {
    let fixed = aq_providers::time::now_epoch() + 18_000;
    // Run the three ≥ 10 s probes in parallel.
    let h = [
        std::thread::spawn(|| idle_codex("t27-sliding", five_hour(0, json!("$now+18000")))),
        std::thread::spawn(move || idle_codex("t27-fixed", five_hour(0, json!(fixed)))),
        std::thread::spawn(|| idle_codex("t27-used", five_hour(3, json!("$now+12000")))),
    ];
    let v: Vec<IdleVerdict> = h.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(
        v,
        vec![IdleVerdict::Idle, IdleVerdict::Active, IdleVerdict::Active]
    );
}

#[test]
fn t27_adapter_codex_one_read_is_only_possibly_idle() {
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(10), Duration::from_secs(10));
    let home = codex_profile(
        "t27-one",
        &json!({ "responses": { "account/rateLimits/read": five_hour(0, json!("$now+18000")) } }),
    );
    let r = rt
        .block_on(ad.codex.read(&fakes().codex, &home, &Cancel::new()))
        .unwrap();
    let now = aq_providers::time::now_epoch();
    let read = r.observation.idle_read(now, 1).unwrap();
    assert_eq!(
        aq_core::idle::codex_idle(None, &read),
        IdleVerdict::PossiblyIdle
    );
}

#[test]
fn t27_adapter_antigravity_5h_full_without_reset_once_then_twice() {
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(10), Duration::from_secs(10));
    let idle = usage(&[(
        "Gemini Models",
        &[
            ("5h", 1.0, None),
            ("weekly", 0.5, Some("2026-12-28T00:00:00Z")),
        ],
    )]);
    let active = usage(&[(
        "Gemini Models",
        &[
            ("5h", 0.9, Some("2026-12-23T05:00:00Z")),
            ("weekly", 0.5, Some("2026-12-28T00:00:00Z")),
        ],
    )]);
    let probe = |tag: &str, seq: serde_json::Value| {
        let prof = agy_profile(
            tag,
            &json!({ "email": "ag@example.invalid", "usage": { "sequence": seq } }),
        );
        let t = AgyTarget::default_login(&fakes().agy, prof);
        rt.block_on(agy_two_read(
            &ad.agy,
            &t,
            "Gemini Models",
            1,
            Duration::from_millis(200),
            &Cancel::new(),
        ))
        .unwrap()
        .verdict
    };
    assert_eq!(
        probe("t27-agy-twice", json!([idle, idle])),
        IdleVerdict::Idle
    );
    assert_eq!(
        probe("t27-agy-once", json!([active, idle])),
        IdleVerdict::PossiblyIdle
    );
    assert_eq!(
        probe("t27-agy-active", json!([idle, active])),
        IdleVerdict::Active
    );
}
