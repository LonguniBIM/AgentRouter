//! §6.5 golden files (PLAN 5.1 M1 step 3): byte-level fixtures for every JSON command and
//! every exit code, frozen under `tests/golden/`. Regenerate only on a deliberate contract
//! change with `AQ_BLESS=1 cargo test -p aq-core --test m1_golden_contract`.

mod common;
use aq_core::contract::*;
use aq_core::freshness::AttemptStatus;
use aq_core::learning::Estimate;
use aq_core::model::{FieldState, ProfileKind, Provider, Settings, UnitView, Window};
use aq_core::runway::{RunwayInput, runway};
use common::*;
use std::path::PathBuf;

fn check(name: &str, bytes: &[u8]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    if std::env::var_os("AQ_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
    }
    let golden = std::fs::read(&path)
        .unwrap_or_else(|_| panic!("missing golden {name}; run with AQ_BLESS=1 once"));
    assert_eq!(
        String::from_utf8_lossy(bytes),
        String::from_utf8_lossy(&golden),
        "{name} differs"
    );
    assert_eq!(bytes, golden.as_slice());
    // One UTF-8 JSON document plus one newline.
    assert!(bytes.ends_with(b"\n") && !bytes[..bytes.len() - 1].contains(&b'\n'));
    serde_json::from_slice::<serde_json::Value>(bytes).unwrap();
}

fn unit_doc(fresh: bool) -> UnitDoc {
    UnitDoc {
        account_ref: "codex-acc1".into(),
        provider: Provider::Codex,
        group: None,
        label: "acc1".into(),
        profile: ProfileKind::Managed,
        hidden: false,
        generation: 2,
        fresh,
        stale_reason: (!fresh).then(|| "attempt_failed".into()),
        attempt_status: Some(if fresh {
            AttemptStatus::Ok
        } else {
            AttemptStatus::Timeout
        }),
        observed_at: Some(rfc3339(T0)),
        attempt_at: Some(rfc3339(T0 + if fresh { 0 } else { 300 })),
        ttl_seconds: Some(615),
        producer_epoch: Some(rfc3339(T0 - H)),
        cli_version: Some("0.179.0".into()),
        cli_supported: true,
        five_hour: WindowDoc::from(&Window::valid(75.0, Some(T0 + 2 * H))),
        weekly: WindowDoc::from(&Window::valid(54.0, Some(T0 + 100 * H))),
    }
}

#[test]
fn golden_rfc3339() {
    assert_eq!(rfc3339(T0), "2026-12-23T00:00:00Z");
    assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(rfc3339(T0 + 8 * 86_400 + 3661), "2026-12-31T01:01:01Z");
}

#[test]
fn golden_read() {
    let agy = UnitDoc {
        account_ref:
            "Antigravity:agy-0000000000000000000000000000000000000000000000000000000000000000"
                .into(),
        provider: Provider::Antigravity,
        group: Some("Gemini Models".into()),
        label: "AG 1".into(),
        profile: ProfileKind::External,
        five_hour: WindowDoc {
            state: FieldState::Absent,
            remaining: None,
            resets_at: None,
        },
        weekly: WindowDoc::from(&Window::valid(3.0, Some(T0 + 5 * 86_400))),
        cli_version: Some("1.6.2".into()),
        ..unit_doc(false)
    };
    let doc = ReadDoc {
        schema_version: SCHEMA_VERSION,
        generated_at: rfc3339(T0 + 310),
        recovery_state: "ok".into(),
        units: vec![unit_doc(true), agy],
    };
    check("read.ok.json", &stdout_bytes(&doc));
    let recovery = ReadDoc {
        recovery_state: "recovery_required".into(),
        units: vec![UnitDoc {
            fresh: false,
            stale_reason: Some("recovery_pending".into()),
            ..unit_doc(true)
        }],
        ..doc
    };
    check("read.recovery.json", &stdout_bytes(&recovery));
}

/// Amendment A2: the two attempt statuses of the identity bracket. Existing files are unchanged.
#[test]
fn golden_read_attempt_statuses() {
    let agy = |status: AttemptStatus, reason: &str| UnitDoc {
        account_ref: "agy-ext1".into(),
        provider: Provider::Antigravity,
        group: Some("Gemini Models".into()),
        label: "Ext 1".into(),
        profile: ProfileKind::External,
        stale_reason: Some(reason.into()),
        attempt_status: Some(status),
        cli_version: Some("1.6.3".into()),
        ..unit_doc(false)
    };
    let doc = ReadDoc {
        schema_version: SCHEMA_VERSION,
        generated_at: rfc3339(T0 + 310),
        recovery_state: "ok".into(),
        units: vec![
            agy(AttemptStatus::IsolationUnverified, "attempt_failed"),
            agy(AttemptStatus::IdentityChanged, "attempt_failed"),
        ],
    };
    check("read.attempt-statuses.json", &stdout_bytes(&doc));
}

#[test]
fn golden_pick() {
    let doc = PickDoc {
        schema_version: SCHEMA_VERSION,
        generated_at: rfc3339(T0 + 3),
        account_ref: "codex-acc1".into(),
        stable_identity: "user-0000/acct-0000".into(),
        codex_home: r"C:\Users\example\AppData\Local\AI-Quota\profiles\codex\codex-acc1\g2".into(),
        generation: 2,
        catalog_revision: 41,
        reason: "recommended".into(),
        five_hour_remaining: Some(75.0),
        weekly_remaining: Some(54.0),
        urgency: Some(0.54),
        observed_at: rfc3339(T0),
        fresh_until: rfc3339(T0 + 615),
    };
    check("pick.ok.json", &stdout_bytes(&doc));
}

#[test]
fn golden_plan() {
    let s = Settings::default();
    let u1 = codex("codex-acc1", 60.0, 80.0, 72.0, T0);
    let u2 = codex("codex-acc2", 90.0, 80.0, 72.0, T0);
    let ok = |v| Estimate {
        value: Some(v),
        confident: true,
        samples: 12,
    };
    let confident = runway(
        &[
            RunwayInput {
                view: &u1,
                burn: ok(10.0),
                k: ok(15.0),
            },
            RunwayInput {
                view: &u2,
                burn: ok(40.0),
                k: ok(15.0),
            },
        ],
        ok(25.0),
        T0,
        &s,
    );
    let next = vec!["codex-acc2".to_string(), "codex-acc1".to_string()];
    check(
        "plan.confident.json",
        &stdout_bytes(&PlanDoc::from_runway(
            Provider::Codex,
            T0,
            &confident,
            next.clone(),
        )),
    );
    let learning = Estimate {
        value: Some(20.0),
        confident: false,
        samples: 4,
    };
    let unknown = runway(
        &[RunwayInput {
            view: &u1,
            burn: learning,
            k: Estimate::NONE,
        }],
        learning,
        T0,
        &s,
    );
    check(
        "plan.unconfident.json",
        &stdout_bytes(&PlanDoc::from_runway(Provider::Codex, T0, &unknown, next)),
    );
    let wo = UnitView::antigravity(
        "Antigravity:agy-x/Gemini Models",
        Window::absent(),
        Window::valid(50.0, Some(T0 + 50 * H)),
    );
    let weekly_only = runway(
        &[RunwayInput {
            view: &wo,
            burn: Estimate::NONE,
            k: Estimate::NONE,
        }],
        Estimate::NONE,
        T0,
        &s,
    );
    let doc = PlanDoc::from_runway(Provider::Antigravity, T0, &weekly_only, vec![wo.id.clone()]);
    check("plan.weekly-only.json", &stdout_bytes(&doc));
}

#[test]
fn golden_error_for_every_exit_code() {
    let messages = [
        (ExitCode::Internal, "internal error"),
        (ExitCode::Usage, "unknown argument: --allow-stale"),
        (ExitCode::NoCandidate, "no candidate"),
        (
            ExitCode::OnlyStale,
            "no fresh candidate; run `aq read --refresh` or open the GUI",
        ),
        (
            ExitCode::CliUnavailable,
            "no fresh candidate has a supported CLI version",
        ),
        (
            ExitCode::WriterBusy,
            "another process holds the writer lock",
        ),
        (
            ExitCode::StateUnavailable,
            "state not available: recovery required",
        ),
    ];
    assert_eq!(messages.len(), ExitCode::ALL_ERRORS.len());
    for (code, msg) in messages {
        check(
            &format!("error.exit-{}.json", code.code()),
            &stderr_bytes(code, msg),
        );
    }
}

#[test]
fn contract_pick_precedence() {
    let s = Settings::default();
    let good = |id: &str, fresh: bool| UnitView {
        fresh,
        ..codex(id, 80.0, 60.0, 72.0, T0)
    };
    let a = good("a", true);
    let b = UnitView {
        five_hour: Window::valid(50.0, Some(T0 + H)),
        ..good("b", true)
    };
    let stale = good("s", false);
    let desktop = UnitView {
        profile: ProfileKind::Desktop,
        ..good("d", true)
    };
    let hidden = UnitView {
        hidden: true,
        ..good("h", true)
    };
    let p = |v, cli_supported| PickInput {
        view: v,
        cli_supported,
    };
    // Fresh supported → exit 0 with the best.
    assert_eq!(
        pick(true, &[p(&a, true), p(&b, true)], T0, &s).unwrap().id,
        "a"
    );
    // Best fresh unsupported, worse fresh supported → the supported one.
    assert_eq!(
        pick(true, &[p(&a, false), p(&b, true)], T0, &s).unwrap().id,
        "b"
    );
    // All fresh unsupported → 5; stale supported plus fresh unsupported → 5.
    assert_eq!(
        pick(true, &[p(&a, false)], T0, &s),
        Err(ExitCode::CliUnavailable)
    );
    assert_eq!(
        pick(true, &[p(&stale, true), p(&a, false)], T0, &s),
        Err(ExitCode::CliUnavailable)
    );
    // Only stale → 4. None / only Desktop or hidden → 3. Gates → 7.
    assert_eq!(
        pick(true, &[p(&stale, true)], T0, &s),
        Err(ExitCode::OnlyStale)
    );
    assert_eq!(pick(true, &[], T0, &s), Err(ExitCode::NoCandidate));
    assert_eq!(
        pick(true, &[p(&desktop, true), p(&hidden, true)], T0, &s),
        Err(ExitCode::NoCandidate)
    );
    assert_eq!(
        pick(false, &[p(&a, true)], T0, &s),
        Err(ExitCode::StateUnavailable)
    );
}
