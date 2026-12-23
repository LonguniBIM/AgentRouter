//! T13b and T14 adapter part (PLAN 5.1 §5, M2), on fakes.
//!
//! T13b: the T13a scenario (A ok early, B timeout, C malformed, D auth error) through the adapters,
//! with Antigravity hanging → the same states as T13a, and Codex unaffected by Antigravity.
//! T14 (adapter part): rapid refresh clicks → one in-flight read per unit; close during a read →
//! no orphan children. (Stuck buttons and "timer during Manage" are GUI behaviour, M4.)

mod common;
use aq_core::coordinator::{Applied, Coordinator};
use aq_core::freshness::{AttemptStatus, StaleReason};
use aq_core::model::{FieldState, Provider};
use aq_providers::Cancel;
use aq_providers::agy::AgyTarget;
use aq_providers::codex::CodexTarget;
use aq_providers::job::process_alive;
use aq_providers::refresh::{self, Target};
use aq_providers::time::now_epoch;
use common::*;
use serde_json::json;
use std::collections::HashMap;
use std::time::{Duration, Instant};

fn published_ok(at: i64, ttl: i64) -> aq_core::freshness::PublishedUnitState {
    use aq_core::freshness::{BinaryId, PublishedUnitState, UnitValues};
    use aq_core::model::Window;
    PublishedUnitState {
        observed_at: Some(at),
        attempt_at: Some(at),
        attempt_status: Some(AttemptStatus::Ok),
        ttl_seconds: Some(ttl),
        generation: Some(1),
        catalog_revision: Some(7),
        cli_version: Some("0.179.0".into()),
        binary_id: Some(BinaryId {
            path: "fake".into(),
            size: 1,
            mtime: 1,
        }),
        producer_epoch: Some(at - 3600),
        values: Some(UnitValues {
            five_hour: Window::valid(50.0, None),
            weekly: Window::valid(60.0, None),
        }),
    }
}

fn codex_target(home: &std::path::Path) -> Target {
    Target::Codex(CodexTarget {
        binary: fakes().codex.clone(),
        codex_home: home.to_path_buf(),
    })
}

#[test]
fn t13b_mixed_outcomes_through_adapters_and_antigravity_hang_does_not_delay_codex() {
    let rt = rt();
    // Codex timeout shortened so the test is quick; the rule is the same (§6.2).
    let (job, ad) = adapters(Duration::from_secs(3), Duration::from_secs(6));
    let a = codex_profile(
        "t13b-a",
        &json!({ "responses": { "account/rateLimits/read": limits(20, 40) } }),
    );
    let b = codex_profile(
        "t13b-b",
        &json!({ "faults": { "account/rateLimits/read": { "kind": "hang" } } }),
    );
    let c = codex_profile(
        "t13b-c",
        &json!({ "faults": { "account/rateLimits/read": { "kind": "malformed" } } }),
    );
    let d = codex_profile(
        "t13b-d",
        &json!({ "faults": { "account/read": { "kind": "error", "code": -32001, "message": "401 Unauthorized: token expired" } } }),
    );
    let g = agy_profile(
        "t13b-agy",
        &json!({ "email": "ag@example.invalid", "faults": { "usage": { "kind": "hang" } } }),
    );

    let mut targets = HashMap::new();
    for (u, home) in [("a", &a), ("b", &b), ("c", &c), ("d", &d)] {
        targets.insert(u.to_string(), codex_target(home));
    }
    targets.insert(
        "g#Gemini Models".to_string(),
        Target::Agy {
            target: AgyTarget {
                binary: fakes().agy.clone(),
                profile: g.clone(),
            },
            group: "Gemini Models".into(),
        },
    );

    let t0 = now_epoch();
    let mut coord = Coordinator::new(t0 - 3600, 7);
    // As in T13a, each unit starts with a fresh published row from one minute ago.
    for u in ["a", "b", "c", "d"] {
        coord.load_unit(u, Provider::Codex, 1, 300, Some(published_ok(t0 - 60, 615)));
    }
    coord.load_unit(
        "g#Gemini Models",
        Provider::Antigravity,
        1,
        300,
        Some(published_ok(t0 - 60, 620)),
    );
    for u in ["a", "b", "c", "d", "g#Gemini Models"] {
        assert_eq!(
            coord.freshness(u, t0, true),
            Ok(()),
            "{u} fresh before the refresh"
        );
    }
    let reqs = coord.request_refresh_all(t0);
    assert_eq!(reqs.len(), 5, "Codex 4 and Antigravity 1 start together");

    let started = Instant::now();
    let report = rt.block_on(refresh::drive(
        &mut coord,
        reqs,
        &targets,
        &ad,
        &Cancel::new(),
        &now_epoch,
    ));
    let total = started.elapsed();

    let res = |u: &str| {
        report
            .results
            .iter()
            .find(|r| r.unit == u)
            .expect(u)
            .clone()
    };
    assert_eq!(res("a").status, AttemptStatus::Ok);
    assert_eq!(res("b").status, AttemptStatus::Timeout);
    assert_eq!(res("c").status, AttemptStatus::Malformed);
    assert_eq!(res("d").status, AttemptStatus::AuthFailure);
    assert_eq!(res("g#Gemini Models").status, AttemptStatus::Timeout);
    assert!(
        report
            .results
            .iter()
            .all(|r| r.applied == Applied::Published)
    );

    // Same states as T13a: A fresh; B, C, D (and the hanging Antigravity unit) stale immediately
    // with their attemptStatus; last success = A's time.
    let now = now_epoch();
    assert_eq!(coord.freshness("a", now, true), Ok(()));
    for (u, s) in [
        ("b", AttemptStatus::Timeout),
        ("c", AttemptStatus::Malformed),
        ("d", AttemptStatus::AuthFailure),
        ("g#Gemini Models", AttemptStatus::Timeout),
    ] {
        assert_eq!(coord.published(u).unwrap().attempt_status, Some(s), "{u}");
        assert_eq!(
            coord.freshness(u, now, true),
            Err(StaleReason::LatestAttemptFailed(s)),
            "{u}"
        );
    }
    assert_eq!(coord.last_success(Provider::Codex), Some(res("a").at));
    assert_eq!(
        coord.last_success(Provider::Antigravity),
        Some(t0 - 60),
        "a failed attempt keeps the previous observation"
    );
    assert_eq!(coord.failed_count(Provider::Codex), 3);

    // Values from the adapter: 100 − usedPercent.
    let v = coord.published("a").unwrap().values.clone().unwrap();
    assert_eq!(
        (v.five_hour.state, v.five_hour.remaining),
        (FieldState::Valid, Some(80.0))
    );
    assert_eq!(v.weekly.remaining, Some(60.0));

    // Codex unaffected by Antigravity: every Codex result (incl. B's 3 s timeout) was applied
    // before the hanging agy read timed out at 6 s.
    let agy_at = res("g#Gemini Models").at;
    for u in ["a", "b", "c", "d"] {
        assert!(
            res(u).at < agy_at,
            "{u} applied before the Antigravity timeout"
        );
    }
    let order: Vec<&str> = report.results.iter().map(|r| r.unit.as_str()).collect();
    assert_eq!(order.last(), Some(&"g#Gemini Models"));
    assert!(
        total < Duration::from_secs(12),
        "bounded by the per-unit timeouts: {total:?}"
    );

    // Nothing left running.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        job.active_processes().unwrap(),
        0,
        "no child survives a timed-out read"
    );
}

#[test]
fn t13b_antigravity_groups_of_one_profile_share_one_read_and_missing_group_is_absent() {
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(5), Duration::from_secs(5));
    let g = agy_profile(
        "t13b-groups",
        &json!({ "email": "ag@example.invalid", "latency": { "dist": "fixed", "ms": 300 }, "usage": usage(&[
            ("Gemini Models", &[("weekly", 0.4, Some("2026-12-28T00:00:00Z"))]),
        ]) }),
    );
    let mut targets = HashMap::new();
    for group in ["Gemini Models", "Claude and GPT models"] {
        targets.insert(
            format!("g#{group}"),
            Target::Agy {
                target: AgyTarget {
                    binary: fakes().agy.clone(),
                    profile: g.clone(),
                },
                group: group.into(),
            },
        );
    }
    let t0 = now_epoch();
    let mut coord = Coordinator::new(t0, 1);
    for u in targets.keys() {
        coord.load_unit(u, Provider::Antigravity, 1, 300, None);
    }
    let reqs = coord.request_refresh_all(t0);
    let report = rt.block_on(refresh::drive(
        &mut coord,
        reqs,
        &targets,
        &ad,
        &Cancel::new(),
        &now_epoch,
    ));
    assert!(report.results.iter().all(|r| r.status == AttemptStatus::Ok));
    let starts = events(&log_lines(&g, "fake-agy.log"), "start")
        .into_iter()
        .filter(|e| e["args"][0] == "usage")
        .count();
    assert_eq!(starts, 1, "one `agy usage` for both groups of the profile");
    let gem = coord
        .published("g#Gemini Models")
        .unwrap()
        .values
        .clone()
        .unwrap();
    assert_eq!(
        gem.five_hour.state,
        FieldState::Absent,
        "weekly-only group: 5h absent"
    );
    assert_eq!(gem.weekly.state, FieldState::Valid);
    let cg = coord
        .published("g#Claude and GPT models")
        .unwrap()
        .values
        .clone()
        .unwrap();
    assert_eq!(
        (cg.five_hour.state, cg.weekly.state),
        (FieldState::Absent, FieldState::Absent)
    );
}

#[test]
fn t14_rapid_refresh_clicks_keep_one_in_flight_read_per_unit() {
    let rt = rt();
    let (_job, ad) = adapters(Duration::from_secs(10), Duration::from_secs(10));
    let home = codex_profile(
        "t14-clicks",
        &json!({ "latency": { "dist": "fixed", "ms": 400 } }),
    );
    let mut targets = HashMap::new();
    targets.insert("acc1".to_string(), codex_target(&home));
    let t0 = now_epoch();
    let mut coord = Coordinator::new(t0, 1);
    coord.load_unit("acc1", Provider::Codex, 1, 300, None);

    // First click starts a read; 20 more clicks while it is in flight start nothing.
    let mut reqs = coord.request_refresh(&["acc1"], t0);
    assert_eq!(reqs.len(), 1);
    for _ in 0..20 {
        let more = coord.request_refresh(&["acc1"], t0);
        assert!(
            more.is_empty(),
            "a click during a read starts no second read"
        );
        reqs.extend(more);
    }
    let report = rt.block_on(refresh::drive(
        &mut coord,
        reqs,
        &targets,
        &ad,
        &Cancel::new(),
        &now_epoch,
    ));
    // Coalesced: the read plus one "again on completion".
    assert_eq!(report.results.len(), 2);
    assert!(coord.in_flight("acc1").is_none(), "nothing left in flight");

    // The fake saw two app-server processes, never overlapping: every call of the first one is
    // logged before the second one starts (the log is appended in order).
    let lines = log_lines(&home, "fake-codex.log");
    let starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l["event"] == "start")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(starts.len(), 2, "two reads in total");
    let first_pid = &lines[starts[0]]["pid"];
    let last_call_of_first = lines
        .iter()
        .rposition(|l| l["event"] == "call" && &l["pid"] == first_pid)
        .unwrap();
    assert!(
        last_call_of_first < starts[1],
        "the second read started while the first was in flight"
    );
    assert_eq!(
        events(&lines, "call")
            .iter()
            .filter(|c| c["method"] == "account/rateLimits/read")
            .count(),
        2
    ); // Read-only: no method outside the allowlist ever reached the fake.
    for call in events(&lines, "call") {
        let m = call["method"].as_str().unwrap();
        assert!(aq_providers::codex::READ_ONLY_METHODS.contains(&m), "{m}");
    }
}

fn pids(dir: &std::path::Path, log: &str) -> Vec<u32> {
    let lines = log_lines(dir, log);
    let mut v: Vec<u32> = events(&lines, "start")
        .iter()
        .filter_map(|e| e["pid"].as_u64())
        .map(|p| p as u32)
        .collect();
    v.extend(
        events(&lines, "grandchild")
            .iter()
            .filter_map(|e| e["child"].as_u64())
            .map(|p| p as u32),
    );
    v
}

#[test]
fn t14_close_during_a_read_leaves_no_orphan_children() {
    let rt = rt();
    let (job, ad) = adapters(Duration::from_secs(60), Duration::from_secs(60));
    // Both fakes start a grandchild and then hang mid-read.
    let home = codex_profile(
        "t14-close-codex",
        &json!({ "spawnChild": true, "faults": { "account/rateLimits/read": { "kind": "hang" } } }),
    );
    let prof = agy_profile(
        "t14-close-agy",
        &json!({ "email": "ag@example.invalid", "spawnChild": true, "faults": { "usage": { "kind": "hang" } } }),
    );
    let cancel = Cancel::new();
    let (c1, c2) = (cancel.clone(), cancel.clone());
    // Clone only the readers each task uses: an `async move` block captures just the fields it
    // names, and any other clone left behind would keep the job handle open.
    let (a1, a2) = (ad.codex.clone(), ad.agy.clone());
    let codex_bin = fakes().codex.clone();
    let agy_bin = fakes().agy.clone();
    let (h1, p1) = (home.clone(), prof.clone());
    let r1 = rt.spawn(async move { a1.read(&codex_bin, &h1, &c1).await });
    let r2 = rt.spawn(async move { a2.read(&agy_bin, &p1, &c2).await });

    // Wait until both hang with their grandchildren alive.
    let deadline = Instant::now() + Duration::from_secs(20);
    while pids(&home, "fake-codex.log").len() < 2 || pids(&prof, "fake-agy.log").len() < 3 {
        assert!(Instant::now() < deadline, "fakes did not start");
        std::thread::sleep(Duration::from_millis(100));
    }
    let all: Vec<u32> = pids(&home, "fake-codex.log")
        .into_iter()
        .chain(pids(&prof, "fake-agy.log"))
        .collect();
    assert!(job.active_processes().unwrap() >= 3);

    // Simulate the app closing during the read: the reads are cancelled and the runtime and the
    // job handle go away. KILL_ON_JOB_CLOSE ends every child and grandchild.
    cancel.cancel();
    let e1 = rt.block_on(r1).unwrap().unwrap_err();
    let e2 = rt.block_on(r2).unwrap().unwrap_err();

    assert_eq!(e1, aq_providers::ReadError::Cancelled);
    assert_eq!(e2, aq_providers::ReadError::Cancelled);
    // App close: the job handle goes first (KILL_ON_JOB_CLOSE), then the runtime. A blocking
    // pipe read held open by a grandchild would otherwise keep the runtime from shutting down.
    drop(ad);
    assert_eq!(
        std::sync::Arc::strong_count(&job),
        1,
        "the app holds the last job handle"
    );
    drop(job);
    rt.shutdown_background();
    let deadline = Instant::now() + Duration::from_secs(5);
    while all.iter().any(|p| process_alive(*p)) {
        assert!(
            Instant::now() < deadline,
            "orphan children: {:?}",
            all.iter()
                .filter(|p| process_alive(**p))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn t14_dropping_the_job_kills_children_even_without_cancellation() {
    // A crashed app never runs cancellation: only the job handle closing (process exit) is left.
    let job = aq_providers::job::Job::new().unwrap();
    let dir = temp_profile("t14-crash");
    let mut cmd = tokio::process::Command::new(&fakes().agy);
    cmd.args(["usage", "--json"])
        .env("USERPROFILE", &dir)
        .stdout(std::process::Stdio::null());
    std::fs::write(
        dir.join("fake-agy.json"),
        json!({ "spawnChild": true, "faults": { "usage": { "kind": "hang" } } }).to_string(),
    )
    .unwrap();
    let rt = rt();
    let child = rt.block_on(async { job.spawn(&mut cmd) }).unwrap();
    let pid = child.id().unwrap();
    std::mem::forget(child); // no kill_on_drop: only the job can end it
    let deadline = Instant::now() + Duration::from_secs(10);
    while pids(&dir, "fake-agy.log").len() < 2 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(50));
    }
    let all = pids(&dir, "fake-agy.log");
    assert!(all.contains(&pid));
    assert!(all.iter().all(|p| process_alive(*p)));
    drop(job);
    let deadline = Instant::now() + Duration::from_secs(5);
    while all.iter().any(|p| process_alive(*p)) {
        assert!(Instant::now() < deadline, "orphans after the job closed");
        std::thread::sleep(Duration::from_millis(50));
    }
}
