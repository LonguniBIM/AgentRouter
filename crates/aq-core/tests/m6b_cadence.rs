//! M6b · D46: the read cadence of SPEC §6.2 with a fake clock, on the pure coordinator. The
//! runtime part, with the routing target, is `aq-app/tests/m6b_cadence.rs`.

use aq_core::coordinator::{Coordinator, ReadOutcome, cadence_secs};
use aq_core::freshness::AttemptStatus;
use aq_core::model::Provider;

const T0: i64 = 1_800_000_000;

/// Reads whatever is due every `step` seconds for `secs`; returns (unit, time) of each read.
fn run(c: &mut Coordinator, from: i64, secs: i64, step: i64) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    let mut t = from;
    while t <= from + secs {
        let mut reqs = c.refresh_due(t);
        while let Some(r) = reqs.pop() {
            out.push((r.unit.clone(), t - from));
            let (_, more) = c.on_result(r.token, ReadOutcome::Failed(AttemptStatus::Error), t);
            reqs.extend(more);
        }
        t += step;
    }
    out
}

fn times(v: &[(String, i64)], unit: &str) -> Vec<i64> {
    v.iter()
        .filter(|(u, _)| u == unit)
        .map(|(_, t)| *t)
        .collect()
}

fn two() -> Coordinator {
    let mut c = Coordinator::new(1, 1);
    c.load_unit("target", Provider::Codex, 1, 300, None);
    c.load_unit("other", Provider::Codex, 1, 300, None);
    c
}

#[test]
fn m6b_interval_u_follows_the_table_of_6_2() {
    for user in [60, 300, 600] {
        // Without an opt-in: the user's interval, for every unit.
        for (target, five) in [(false, None), (true, Some(5.0)), (true, Some(90.0))] {
            assert_eq!(cadence_secs(user, false, target, five), user);
        }
        // With one, whatever the user's interval is.
        assert_eq!(cadence_secs(user, true, true, Some(24.9)), 60);
        assert_eq!(cadence_secs(user, true, true, Some(25.0)), 300);
        assert_eq!(cadence_secs(user, true, true, None), 300);
        assert_eq!(cadence_secs(user, true, false, Some(5.0)), 900);
    }
}

#[test]
fn m6b_each_unit_is_read_at_its_own_cadence() {
    let mut c = two();
    c.set_interval("target", 60);
    c.set_interval("other", 900);
    let v = run(&mut c, T0, 1800, 20);
    assert_eq!(times(&v, "target").len(), 31);
    assert_eq!(times(&v, "other"), [0, 900, 1800]);
    assert_eq!(c.next_due(T0 + 1800), Some(T0 + 1860));
}

#[test]
fn m6b_a_slower_cadence_still_reads_before_the_published_row_expires() {
    let mut c = two();
    c.set_interval("target", 60);
    run(&mut c, T0, 0, 1);
    // It is no longer the target: 15 min from now on, but its row was published for 2 × 60 s.
    c.set_interval("target", 900);
    let v = run(&mut c, T0 + 1, 2000, 1);
    assert_eq!(times(&v, "target"), [119, 1019, 1919]);
}

#[test]
fn m6b_a_unit_is_read_right_after_its_own_reset() {
    let mut c = two();
    for u in ["target", "other"] {
        c.set_interval(u, 900);
    }
    run(&mut c, T0, 0, 1);
    c.set_reset_at("other", Some(T0 + 400));
    let v = run(&mut c, T0 + 1, 1500, 1);
    assert_eq!(times(&v, "other"), [400, 1300], "once, then its cadence");
    assert_eq!(times(&v, "target")[0], 899);
}

#[test]
fn m6b_hidden_units_and_a_clock_set_back() {
    let mut c = two();
    run(&mut c, T0, 0, 1);
    c.hide("other");
    let v = run(&mut c, T0 + 1, 900, 1);
    assert!(times(&v, "other").is_empty());
    c.hide("target");
    assert_eq!(c.next_due(T0 + 900), None);
    c.unhide("target");
    // The last read is in the future now: read again at once rather than after an hour.
    assert_eq!(c.next_due(T0 - 3600), Some(T0 - 3600));
}
