//! M6b · D46: the read cadence of SPEC §6.2 through the runtime and the routing writer, on fakes
//! with a fake clock: the published TTL follows each unit's cadence, the target never lapses, a
//! unit is read right after its own reset, and opting out restores the user's interval.

use aq_app::runtime::Runtime;
use aq_app::testkit::*;
use aq_store::settings::Settings;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

const A: &str = "codex-acc1";
const B: &str = "codex-acc2";
const G: &str = "agy-acc1";

fn settle(tk: &tokio::runtime::Runtime, rt: &mut Runtime) {
    tk.block_on(async {
        while !rt.idle() {
            let e = rt.next_event().await;
            rt.handle(e).unwrap();
        }
    });
}

struct Sim {
    lab: Lab,
    clock: TestClock,
    tk: tokio::runtime::Runtime,
    rt: Runtime,
    _w: aq_store::lock::WriterLock,
    homes: [PathBuf; 2],
}

/// Two Codex accounts and one Antigravity account, read once.
fn sim(a: Cx, b: Cx) -> Sim {
    let mut lab = Lab::new();
    let clock = lab.fake_clock();
    let (w, store) = lab.writer();
    let homes =
        [&a, &b].map(|c| lab.managed_codex(&store, &c.id, &c.label, &c.identity(), &c.scenario()));
    lab.managed_agy(&store, G, "agy1", "g1@example.invalid");
    let tk = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let settings = Settings {
        interval_minutes: 10,
        ..Settings::default()
    };
    let mut rt = Runtime::new(Arc::new(lab.cfg.clone()), store, settings).unwrap();
    rt.routing = true;
    {
        let _g = tk.enter();
        rt.refresh_all(None);
    }
    settle(&tk, &mut rt);
    Sim {
        lab,
        clock,
        tk,
        rt,
        _w: w,
        homes,
    }
}

impl Sim {
    /// The scheduler's loop: sleeps until the next due time, reads what is due. Every account in
    /// use must stay fresh throughout. Returns the seconds from now at which `unit` was read.
    fn run(&mut self, secs: i64, unit: &str) -> Vec<i64> {
        let from = self.clock.now();
        let mut out = Vec::new();
        while self.clock.now() < from + secs {
            let now = self.clock.now();
            let due = self.rt.next_due().unwrap().max(now);
            self.clock.advance((due - now).min(60));
            let before = self.observed(unit);
            {
                let _g = self.tk.enter();
                self.rt.refresh_due();
            }
            settle(&self.tk, &mut self.rt);
            let after = self.observed(unit);
            if after != before {
                out.push(after - from);
            }
            self.rt.route(self.clock.now()).unwrap();
            for id in [A, B] {
                let u = self.rt.model.units.iter().find(|u| u.unit == id).unwrap();
                self.rt.model.freshness(u, self.clock.now()).unwrap();
            }
        }
        out
    }

    fn row(&self, unit: &str) -> aq_core::freshness::PublishedUnitState {
        let u = self.rt.model.units.iter().find(|u| u.unit == unit);
        u.unwrap().row.clone().unwrap()
    }

    fn observed(&self, unit: &str) -> i64 {
        self.row(unit).observed_at.unwrap()
    }

    fn ttl(&self, unit: &str) -> i64 {
        self.row(unit).ttl_seconds.unwrap()
    }

    fn target(&self) -> Option<String> {
        let t = self.rt.store.shim_target().unwrap();
        t.map(|t| t.account_ref)
    }
}

/// Real reads take a moment, so times are compared with some slack.
fn near(got: &[i64], want: &[i64]) {
    let ok = got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 12);
    assert!(ok, "{got:?}, expected about {want:?}");
}

#[test]
fn m6b_cadence_target_background_and_opt_out() {
    let mut s = sim(
        Cx::new(1, (20.0, 4), (40.0, 90)),
        Cx::new(2, (50.0, 4), (60.0, 90)),
    );
    // No opt-in: the user's 10 minutes for every unit.
    assert!(!s.rt.cadenced());
    assert_eq!((s.ttl(A), s.ttl(B)), (1215, 1215));
    let g = s.ttl(G);
    assert_eq!(g, 1220);

    s.rt.set_auto_switch(A, true).unwrap();
    s.rt.set_auto_switch(B, true).unwrap();
    assert!(s.rt.cadenced());
    assert_eq!(s.target().as_deref(), Some(A));
    // The target every 5 min, the others every 15 min, and nothing goes stale in 40 minutes.
    let a = s.run(1860, A);
    near(&a, &[300, 600, 900, 1200, 1500, 1800]);
    assert_eq!(s.ttl(A), 615);
    let b = s.run(1800, B);
    near(&b, &[840, 1740]);
    assert_eq!((s.ttl(B), s.ttl(G)), (1815, 1820));
    assert_eq!(s.target().as_deref(), Some(A));

    // Opted out: the user's interval again.
    s.rt.set_auto_switch(A, false).unwrap();
    s.rt.set_auto_switch(B, false).unwrap();
    assert!(!s.rt.cadenced());
    assert_eq!(s.target(), None);
    let a = s.run(1300, A);
    assert!((1..=3).contains(&a.len()), "{a:?}");
    assert_eq!(s.ttl(A), 1215);
}

#[test]
fn m6b_cadence_a_low_target_every_minute_and_a_read_after_a_reset() {
    // Both below 25 %, so the target is read every minute. B's 5h resets in 7 minutes.
    let mut s = sim(
        Cx::new(1, (80.0, 4), (40.0, 90)),
        Cx::new(2, (85.0, 4), (60.0, 90)),
    );
    s.rt.set_auto_switch(A, true).unwrap();
    assert_eq!(s.target().as_deref(), Some(A));
    let reset = s.clock.now() + 420;
    let mut doc = Cx::new(2, (85.0, 4), (60.0, 90)).scenario();
    doc["responses"]["account/rateLimits/read"]["rateLimits"]["primary"]["resetsAt"] = json!(reset);
    s.lab.write(&s.homes[1], "fake-codex.json", &doc);
    {
        let _g = s.tk.enter();
        s.rt.refresh_all(None);
    }
    settle(&s.tk, &mut s.rt);
    assert_eq!(s.ttl(A), 135);
    // The provider rolls the window over at the reset.
    let next = Cx::new(2, (0.0, 5), (60.0, 90)).scenario();
    let left = reset - s.clock.now();
    let a = s.run(left - 90, A);
    assert!(a.len() as i64 >= left / 60 - 3, "{a:?}");
    s.lab.write(&s.homes[1], "fake-codex.json", &next);
    let from = s.clock.now();
    s.clock.advance(reset - from);
    let b_due = s.rt.next_due().unwrap();
    assert!(b_due <= reset + 1);
    s.clock.advance(1);
    {
        let _g = s.tk.enter();
        s.rt.refresh_due();
    }
    settle(&s.tk, &mut s.rt);
    assert!(s.observed(B) > reset, "read right after its own reset");
    assert_eq!(s.ttl(B), 1815);
}
