//! M6b · Wake through the runtime (SPEC §5.6): T34 (all 19 cases), T35, the wake part of T52, the
//! `disabled` part of T27 (D7), and V3 on fakes. Every CLI is a fake in a temporary data root.
//! Wall clock, tick and the provider's clock are fake: hours pass at once.
//!
//! The matrix of these tests has a recorded completion signal for the fakes; `t34_19_*` also uses
//! the shipped one.

use aq_app::model::Unit;
use aq_app::runtime::{Event, Runtime};
use aq_app::testkit::*;
use aq_app::wake::{WakeEvent, group};
use aq_core::model::Provider;
use aq_core::validity::agy_key;
use aq_core::wake::{SuspendReason, reenable_dialog_text};
use aq_providers::capabilities::{Cli, Matrix};
use aq_store::Error;
use aq_store::actions::{Claim, GateRow};
use aq_store::journal::Journal;
use aq_store::lock::WriterLock;
use aq_store::settings::Settings;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const CX: &str = "codex-acc1";
const AG: &str = "agy-acc1";
const EMAIL: &str = "wake1@example.invalid";
const HOUR: i64 = 3600;
const MIN: i64 = 60;

fn tokio_rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// At most this many rigs at once. The standard library creates one process at a time, and Windows
/// can take 0.3 s for each: with every test starting together, the reads spend their real time
/// limit in that queue and fail as timeouts.
const RIGS: usize = 4;
static RUNNING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

struct Turn;

impl Turn {
    fn take() -> Turn {
        let n = RUNNING.0.lock().unwrap();
        *RUNNING.1.wait_while(n, |n| *n >= RIGS).unwrap() += 1;
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *RUNNING.0.lock().unwrap() -= 1;
        RUNNING.1.notify_one();
    }
}

struct Rig {
    lab: Lab,
    clock: TestClock,
    tk: tokio::runtime::Runtime,
    _turn: Turn,
}

/// One start of the application: the writer lock, the restart rules, the runtime.
struct App {
    rt: Runtime,
    _w: WriterLock,
}

impl Rig {
    fn new() -> Rig {
        Self::with_signal(true)
    }

    fn with_signal(signal: bool) -> Rig {
        let turn = Turn::take();
        let mut lab = Lab::new();
        lab.wake_matrix(signal);
        let clock = lab.fake_clock();
        Rig {
            lab,
            clock,
            tk: tokio_rt(),
            _turn: turn,
        }
    }

    /// A managed, opted-in Codex account.
    fn codex(&self, id: &str, n: u32, scenario: &Value) -> PathBuf {
        let (_w, s) = self.lab.writer();
        let home = self
            .lab
            .managed_codex(&s, id, &format!("acc{n}"), &ident(n), scenario);
        s.set_wake(id, "", true, 0).unwrap();
        home
    }

    /// A managed, opted-in Antigravity account.
    fn agy(&self, scenario: &Value) -> PathBuf {
        let (_w, s) = self.lab.writer();
        let home = self.lab.managed_agy(&s, AG, "agy1", EMAIL);
        std::fs::remove_file(home.join("fake-agy.login")).unwrap();
        self.lab.write(&home, "fake-agy.json", scenario);
        s.set_wake(AG, GEMINI, true, 0).unwrap();
        home
    }

    /// Opens the state as a start does, without starting the reads.
    fn open(&self) -> App {
        let (w, store) = self.lab.writer();
        store.apply_restart_rules(self.clock.now()).unwrap();
        let settings = Settings::load(&self.lab.cfg.root).unwrap().settings();
        let rt = Runtime::new(Arc::new(self.lab.cfg.clone()), store, settings).unwrap();
        App { rt, _w: w }
    }

    fn begin(&self) -> App {
        let mut a = self.open();
        let _g = self.tk.enter();
        a.rt.wake_begin().unwrap();
        a.rt.refresh_all(None);
        drop(_g);
        a
    }

    /// Handles events until nothing runs.
    fn settle(&self, a: &mut App) {
        self.run_until(a, |_| false);
    }

    /// Handles events until `stop` holds for the next one, which is returned unhandled.
    fn run_until(&self, a: &mut App, stop: impl Fn(&Event) -> bool) -> Option<Event> {
        self.tk.block_on(async {
            while !(a.rt.idle() && a.rt.wake_idle()) {
                let e = tokio::time::timeout(Duration::from_secs(60), a.rt.next_event())
                    .await
                    .expect("an event");
                if stop(&e) {
                    return Some(e);
                }
                a.rt.handle(e).unwrap();
            }
            None
        })
    }

    /// The step in which the request is about to be sent: the row is `claimed`.
    fn until_prepared(&self, a: &mut App) -> Event {
        self.run_until(a, |e| matches!(e, Event::Wake(WakeEvent::Prepared(..))))
            .expect("a claimed wake")
    }

    fn handle(&self, a: &mut App, e: Event) {
        let _g = self.tk.enter();
        a.rt.handle(e).unwrap();
    }

    /// A whole session: start, everything that follows, quit.
    fn session(&self) {
        let mut a = self.begin();
        self.settle(&mut a);
    }

    fn gate(&self, id: &str, grp: &str) -> GateRow {
        self.lab.writer().1.wake_gate(id, grp).unwrap()
    }

    fn cx_gate(&self) -> GateRow {
        self.gate(CX, "")
    }

    fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.lab.cfg.root.state_db()).unwrap()
    }

    /// States of the wake rows, oldest first.
    fn rows(&self) -> Vec<String> {
        let db = self.db();
        let mut s = db
            .prepare("SELECT state FROM action WHERE kind = 'wake' ORDER BY rowid")
            .unwrap();
        s.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// The outcomes logged for `event`.
    fn logged(&self, event: &str) -> Vec<String> {
        let db = self.db();
        let mut s = db
            .prepare("SELECT outcome FROM log WHERE event = ?1 ORDER BY rowid")
            .unwrap();
        s.query_map([event], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
}

fn ident(n: u32) -> String {
    Cx::new(n, (0.0, 5), (0.0, 1)).identity()
}

/// `responses` of a Codex login with the given 5h window.
fn codex_doc(n: u32, used: i64, resets_at: Value, week_used: f64) -> Value {
    let mut v = Cx::new(n, (0.0, 5), (week_used, 90)).scenario();
    v["responses"]["account/rateLimits/read"]["rateLimits"]["primary"] =
        json!({ "usedPercent": used, "windowDurationMins": 300, "resetsAt": resets_at });
    v
}

/// An unstarted window (it slides), and a request that starts one.
fn codex_idle(n: u32) -> Value {
    let mut v = codex_doc(n, 0, json!("$now+18000"), 40.0);
    v["wake"] = json!({ "after": {
        "responses": codex_doc(n, 1, json!("$wake+18000"), 40.0)["responses"]
    }});
    v
}

fn with(mut v: Value, path: &str, x: Value) -> Value {
    *v.pointer_mut(path)
        .unwrap_or_else(|| panic!("{path} missing")) = x;
    v
}

fn usage(five: Value) -> Value {
    json!({ "conversation_id": "", "status": "SUCCESS", "response": "",
    "command": { "name": "usage", "data": { "groups": [
        { "name": GEMINI, "buckets": [
            { "id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.6,
              "reset_time": "$nowIso+400000" }, five ] },
        { "name": CLAUDE, "buckets": [
            { "id": "3p-weekly", "window": "weekly", "remaining_fraction": 0.7,
              "reset_time": "$nowIso+400000" },
            { "id": "3p-5h", "window": "5h", "remaining_fraction": 1 } ] },
    ]}}})
}

fn agy_idle() -> Value {
    json!({ "email": EMAIL,
        "usage": usage(json!({ "id": "gemini-5h", "window": "5h", "remaining_fraction": 1 })),
        "wake": { "after": { "usage": usage(json!({ "id": "gemini-5h", "window": "5h",
            "remaining_fraction": 1, "reset_time": "$wakeIso+18000" })) } } })
}

fn sends(home: &Path) -> Vec<Value> {
    ["fake-codex.log", "fake-agy.log"]
        .iter()
        .flat_map(|f| log_lines(home, f))
        .filter(|l| l["event"] == "wake")
        .collect()
}

fn state(g: &GateRow) -> (&str, Option<&str>) {
    (g.state.as_str(), g.suspend_reason.as_deref())
}

const UNRESOLVED: (&str, Option<&str>) = ("suspended", Some("unresolved_outcome"));

// ---------------------------------------------------------------- T34

#[test]
fn t34_01_08_a_completed_wake_blocks_until_the_window_ended_then_wakes_once() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    r.session();
    let g = r.cx_gate();
    assert_eq!(g.state, "blocked");
    let end = g.window_end.unwrap();
    assert!((end - r.clock.now() - 5 * HOUR).abs() < 3 * MIN, "{end}");
    assert_eq!(r.rows(), ["done"]);
    let s = sends(&home);
    assert_eq!(s.len(), 1);
    // The request of W6 step 4.
    let args: Vec<&str> = s[0]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert_eq!((args[0], *args.last().unwrap()), ("exec", "Reply OK"));
    for pair in [
        ["--sandbox", "read-only"],
        ["--model", "fake-mini"],
        ["--config", "model_reasoning_effort=\"low\""],
    ] {
        assert!(args.windows(2).any(|w| w == pair), "{pair:?} in {args:?}");
    }
    assert_eq!(s[0]["cwdEmpty"], true);
    // The temp folder is gone, and the log says what happened without the reply's text.
    let cwd = args[args.iter().position(|a| *a == "--cd").unwrap() + 1];
    assert!(!Path::new(cwd).parent().unwrap().exists());
    let l = r.logged("wake.finished");
    assert!(l[0].starts_with("done: exit 0"), "{l:?}");

    // (8) 1 h and 4 h 49 min later: the provider reports it active, nothing is sent.
    r.clock.advance(HOUR);
    r.session();
    r.clock.advance(3 * HOUR + 49 * MIN);
    r.session();
    assert_eq!(
        (sends(&home).len(), r.cx_gate().state),
        (1, "blocked".into())
    );
    // 5 h 1 min: the window ended and the provider reports idle: one wake.
    r.lab.write(&home, "fake-codex.json", &codex_idle(1));
    r.clock.advance(12 * MIN);
    r.session();
    assert_eq!(sends(&home).len(), 2);
    assert_eq!(r.rows(), ["done", "done"]);
    assert_eq!(r.logged("wake.gate"), ["open: window ended"]);
}

#[test]
fn t34_02_an_ineffective_wake_turns_the_version_off_for_every_account() {
    let r = Rig::new();
    r.clock.set_real_wait(Duration::from_millis(1500)); // two accounts share this clock
    let mut silent = codex_idle(1);
    silent["wake"] = json!({}); // completes, but no window starts
    let a = r.codex(CX, 1, &silent);
    let b = r.codex("codex-acc2", 2, &with(codex_idle(2), "/wake", json!({})));
    r.session();
    // One request in all: the second account does not pay for the same finding.
    assert_eq!(sends(&a).len() + sends(&b).len(), 1);
    assert_eq!(r.rows(), ["ineffective"]);
    let gates = [r.cx_gate(), r.gate("codex-acc2", "")];
    assert_eq!(
        gates
            .iter()
            .filter(|g| state(g) == ("suspended", Some("ineffective")))
            .count(),
        1
    );
    assert_eq!(gates.iter().filter(|g| g.state == "open").count(), 1);
    assert_eq!(r.logged("wake.version_off"), ["codex 0.179.0 wake off"]);
    // It holds at the next start, and only wake is off.
    r.clock.advance(HOUR);
    r.session();
    assert_eq!(sends(&a).len() + sends(&b).len(), 1);
    let file = r.lab.cfg.root.capability_overrides();
    let of = |build: &str| {
        let (m, err) = r.lab.cfg.matrix.with_override_file(&file, build);
        assert_eq!(err, None);
        m.lookup(Cli::Codex, "0.179.0")
    };
    let mine = of(env!("CARGO_PKG_VERSION"));
    assert!(!mine.wake && mine.idle && mine.shim_wraps);
    // "Until the next build's matrix."
    assert!(of("9.9.9").wake);
    // A file that cannot be read closes wake and idle for every version.
    std::fs::write(&file, "{").unwrap();
    let (m, err) = r.lab.cfg.matrix.with_override_file(&file, "9.9.9");
    assert!(err.is_some());
    assert!(m.entries.iter().all(|e| !e.wake && !e.idle));
}

/// A wake whose request hangs and is killed at the hard timeout.
fn killed(after: bool) -> (Rig, PathBuf) {
    let mut r = Rig::new();
    r.lab.cfg.wake_timeout = Duration::from_millis(1500);
    let mut s = codex_idle(1);
    s["wake"]["hang"] = json!(true);
    if !after {
        s["wake"].as_object_mut().unwrap().remove("after");
    }
    let home = r.codex(CX, 1, &s);
    r.session();
    assert_eq!(r.rows(), ["unknown"]);
    assert_eq!(state(&r.cx_gate()), UNRESOLVED);
    assert_eq!(sends(&home).len(), 1);
    (r, home)
}

#[test]
fn t34_03_11_a_killed_wake_never_reopens_by_time() {
    assert_eq!(aq_providers::wake::TIMEOUT, Duration::from_secs(120));
    let (r, home) = killed(false);
    assert!(r.logged("wake.finished")[0].contains("killed true"));
    // (11) idle at 1 h, 6 h and 7 days: nothing is ever sent.
    for wait in [HOUR, 5 * HOUR, 7 * 24 * HOUR - 6 * HOUR] {
        r.clock.advance(wait);
        r.session();
        assert_eq!(state(&r.cx_gate()), UNRESOLVED);
    }
    assert_eq!(sends(&home).len(), 1);
}

#[test]
fn t34_04_05_no_completion_signal_is_unknown_even_when_a_window_started() {
    for (what, wake) in [
        ("non-zero exit", json!({ "exit": 1 })),
        ("no final message", json!({ "message": "" })),
        ("another format", json!({ "message": "Sorry" })),
    ] {
        let r = Rig::new();
        let mut s = codex_idle(1);
        s["wake"]
            .as_object_mut()
            .unwrap()
            .extend(wake.as_object().unwrap().clone());
        let home = r.codex(CX, 1, &s);
        r.session();
        assert_eq!(r.rows(), ["unknown"], "{what}");
        assert_eq!(state(&r.cx_gate()), UNRESOLVED, "{what}");
        assert_eq!(sends(&home).len(), 1, "{what}");
    }
}

#[test]
fn t34_06_a_crash_after_dispatch_is_unknown_after_the_restart() {
    let r = Rig::new();
    let mut s = codex_idle(1);
    s["wake"]["hang"] = json!(true);
    let home = r.codex(CX, 1, &s);
    let mut a = r.begin();
    let e = r.until_prepared(&mut a);
    r.handle(&mut a, e);
    wait_for("the request", 20, || sends(&home).len() == 1);
    assert_eq!(r.rows(), ["dispatched"]);
    drop(a); // the process dies; its job ends the child
    r.session();
    assert_eq!(r.rows(), ["unknown"]);
    assert_eq!(state(&r.cx_gate()), UNRESOLVED);
    assert_eq!(sends(&home).len(), 1);
}

#[test]
fn t34_07_a_crash_while_claimed_aborts_and_nothing_was_sent() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    let mut a = r.begin();
    let _never_handled = r.until_prepared(&mut a);
    assert_eq!(r.rows(), ["claimed"]);
    drop(a);
    drop(r.open());
    assert_eq!(r.rows(), ["aborted"]);
    assert_eq!(state(&r.cx_gate()), ("open", None));
    assert_eq!(sends(&home).len(), 0);
}

#[test]
fn t34_09_idle_too_early_in_the_same_boot_contradicts_the_provider() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    r.session();
    r.lab.write(&home, "fake-codex.json", &codex_idle(1));
    r.clock.advance(3 * HOUR);
    r.session();
    assert_eq!(
        state(&r.cx_gate()),
        ("suspended", Some("provider_contradiction"))
    );
    assert_eq!(sends(&home).len(), 1);
}

#[test]
fn t34_10_after_a_reboot_the_window_end_and_the_idle_report_decide() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    r.session();
    r.lab.write(&home, "fake-codex.json", &codex_idle(1));
    r.clock.reboot();
    r.clock.advance(3 * HOUR);
    r.session();
    // The tick check does not apply, but the window has not ended.
    assert_eq!(state(&r.cx_gate()), ("blocked", None));
    r.clock.advance(2 * HOUR + MIN);
    r.clock.reboot();
    r.session();
    assert_eq!(sends(&home).len(), 2);
    assert_eq!(r.rows(), ["done", "done"]);
}

#[test]
fn t34_12_only_the_user_reopens_a_suspended_unit() {
    let (r, home) = killed(false);
    r.lab.write(&home, "fake-codex.json", &codex_idle(1));
    let mut a = r.open();
    a.rt.reenable_wake(CX, false).unwrap();
    // Turning the opt-in off and on is not the dialog.
    a.rt.set_wake(CX, false).unwrap();
    a.rt.set_wake(CX, true).unwrap();
    drop(a);
    r.session();
    assert_eq!(state(&r.cx_gate()), UNRESOLVED);
    assert_eq!(sends(&home).len(), 1);

    let mut a = r.open();
    a.rt.reenable_wake(CX, true).unwrap();
    drop(a);
    assert_eq!(state(&r.cx_gate()), ("open", None));
    assert_eq!(sends(&home).len(), 1, "Yes alone sends nothing");
    r.session();
    assert_eq!(sends(&home).len(), 2);
    assert_eq!(r.rows(), ["unknown", "done"]);
    let text = reenable_dialog_text(SuspendReason::UnresolvedOutcome);
    assert_eq!(
        r.logged("wake.reenable"),
        [format!("no | {text}"), format!("yes | {text}")]
    );
}

#[test]
fn t34_13_a_forward_jump_of_the_wall_clock_opens_nothing() {
    // The Antigravity idle rule does not look at the clock, so the gate alone is tested here.
    let r = Rig::new();
    let home = r.agy(&agy_idle());
    let gate = || r.gate(AG, GEMINI);
    r.session();
    assert_eq!(gate().state, "blocked");
    r.clock.jump_wall(6 * HOUR);
    r.clock.advance(10 * MIN);
    r.session();
    assert_eq!((gate().state.as_str(), sends(&home).len()), ("blocked", 1));
    let drift = r.logged("wake.clock_drift");
    assert!(drift[0].starts_with("21"), "{drift:?}"); // ≈ 21600 s
    // Idle for the wall clock and the tick: opened, one wake.
    r.lab.write(&home, "fake-agy.json", &agy_idle());
    r.clock.advance(4 * HOUR + 51 * MIN);
    r.session();
    assert_eq!(sends(&home).len(), 2);

    // Again, but idle is reported 10 minutes after the wake: the wall clock says the window
    // ended, the tick does not.
    r.clock.jump_wall(6 * HOUR);
    r.lab.write(&home, "fake-agy.json", &agy_idle());
    r.clock.advance(10 * MIN);
    r.session();
    assert_eq!(
        state(&gate()),
        ("suspended", Some("provider_contradiction"))
    );
    assert_eq!(sends(&home).len(), 2);
}

#[test]
fn t34_14_a_wall_clock_set_back_changes_nothing() {
    let r = Rig::new();
    let home = r.agy(&agy_idle());
    r.session();
    r.clock.jump_wall(-HOUR);
    r.session();
    assert_eq!(r.gate(AG, GEMINI).state, "blocked");
    // The window ended, but not yet by this wall clock: it waits.
    r.lab.write(&home, "fake-agy.json", &agy_idle());
    r.clock.advance(5 * HOUR + MIN);
    r.session();
    assert_eq!(r.gate(AG, GEMINI).state, "blocked");
    assert_eq!(sends(&home).len(), 1);
    r.clock.advance(HOUR);
    r.session();
    assert_eq!(sends(&home).len(), 2);
}

#[test]
fn t34_15_a_killed_request_accepted_later_is_never_followed_by_a_second_one() {
    let (r, home) = killed(false);
    // 30 minutes after the kill the provider counts it.
    r.clock.advance(30 * MIN);
    let active = codex_doc(1, 1, json!(r.clock.now() + 5 * HOUR), 40.0);
    r.lab.write(&home, "fake-codex.json", &active);
    r.session();
    // That window ends too, and the account is idle again.
    r.clock.advance(5 * HOUR + 10 * MIN);
    r.lab.write(&home, "fake-codex.json", &codex_idle(1));
    r.session();
    assert_eq!(state(&r.cx_gate()), UNRESOLVED);
    assert_eq!(sends(&home).len(), 1);
}

#[test]
fn t34_16_a_journal_between_claim_and_dispatch_aborts() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    let mut a = r.begin();
    let e = r.until_prepared(&mut a);
    Journal::new_activation(1, "0.1.0", "0.2.0")
        .publish(&r.lab.cfg.root, Duration::from_secs(2))
        .unwrap();
    r.handle(&mut a, e);
    assert_eq!(r.rows(), ["aborted"]);
    assert!(r.logged("wake.aborted")[0].contains("JournalNotDone"));
    assert_eq!(a.rt.store.wake_gate(CX, "").unwrap().state, "open");
    r.settle(&mut a);
    assert_eq!(sends(&home).len(), 0);
}

/// `change` happens between the claim and the send: nothing is sent.
fn aborted_by(what: &str, change: impl Fn(&Rig, &mut App, &Path)) {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    let mut a = r.begin();
    let e = r.until_prepared(&mut a);
    change(&r, &mut a, &home);
    r.handle(&mut a, e);
    assert_eq!(r.rows(), ["aborted"], "{what}");
    assert_eq!(
        a.rt.store.wake_gate(CX, "").unwrap().state,
        "open",
        "{what}"
    );
    r.settle(&mut a);
    assert_eq!(sends(&home).len(), 0, "{what}");
}

#[test]
fn t34_17_t52_a_changed_binding_before_the_send_aborts() {
    aborted_by("T52: the CLI was replaced, same version", |r, _, _| {
        r.lab.codex_version(CODEX_OK)
    });
    aborted_by("the opt-in was withdrawn", |_, a, _| {
        a.rt.set_wake(CX, false).unwrap()
    });
    aborted_by("the account was hidden", |r, a, _| {
        let _g = r.tk.enter();
        a.rt.set_hidden(CX, true).unwrap()
    });
    aborted_by("working hours ended", |r, _, _| r.clock.set_hour(Some(23)));
    aborted_by("the read is no longer fresh", |r, _, _| {
        r.clock.advance(HOUR)
    });
    aborted_by("a dialog opened", |_, a, _| a.rt.set_paused(true));
}

#[test]
fn t34_17_another_login_before_the_send_aborts() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    // The third `account/read` is the check between the claim and the send: another user by then.
    let me = codex_idle(1)["responses"]["account/read"].clone();
    let other = codex_idle(7)["responses"]["account/read"].clone();
    let doc = with(
        codex_idle(1),
        "/responses/account~1read",
        json!({ "sequence": [me, me, other] }),
    );
    r.lab.write(&home, "fake-codex.json", &doc);
    r.session();
    assert_eq!(r.rows(), ["aborted"]);
    assert!(r.logged("wake.aborted")[0].contains("the login changed"));
    assert_eq!(state(&r.cx_gate()), ("open", None));
    assert_eq!(sends(&home).len(), 0);
}

#[test]
fn t34_17_a_new_generation_before_the_send_aborts() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    let mut a = r.begin();
    let e = r.until_prepared(&mut a);
    // A re-login finished in between (§5.4): g2 is the active one now.
    let g2 = r
        .lab
        .cfg
        .root
        .managed_generation_dir("codex", CX, 2)
        .unwrap();
    assert_eq!(a.rt.store.begin_generation(CX, 1).unwrap(), 2);
    r.lab.write(&g2, "fake-codex.json", &codex_idle(1));
    r.lab.write(&g2, "auth.json", &json!({}));
    a.rt.store.promote_generation(CX, 2, 1).unwrap();
    {
        let _g = r.tk.enter();
        a.rt.generation_promoted(CX, 2).unwrap();
    }
    r.handle(&mut a, e);
    assert_eq!(r.rows(), ["aborted"]);
    r.settle(&mut a);
    assert_eq!(sends(&home).len() + sends(&g2).len(), 0);
}

#[test]
fn t34_18_the_loser_of_a_contended_claim_sends_nothing() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    let mut a = r.begin();
    let due = r
        .run_until(&mut a, |e| {
            matches!(e, Event::Wake(WakeEvent::ConfirmDue(_)))
        })
        .unwrap();
    // A second process cannot even open the state for writing …
    assert!(matches!(
        WriterLock::try_acquire(&r.lab.cfg.root, 1),
        Err(Error::WriterBusy)
    ));
    // … and whoever holds the gate first wins: G1 changes no row for the other.
    a.rt.store
        .claim_wake(
            &Claim {
                id: "wake-first".into(),
                unit: CX.into(),
                grp: String::new(),
                identity: ident(1),
                generation: 1,
                binary_id: None,
                cli_version: None,
                observed: None,
                correlation_id: None,
            },
            r.clock.now(),
        )
        .unwrap();
    r.handle(&mut a, due);
    r.settle(&mut a);
    assert_eq!(r.rows(), ["claimed"]);
    assert_eq!(sends(&home).len(), 0);
}

#[test]
fn t34_19_no_wake_without_a_signal() {
    let r = Rig::with_signal(false);
    let c = r.codex(CX, 1, &codex_idle(1));
    let g = r.agy(&agy_idle());
    r.session();
    assert!(r.rows().is_empty());
    assert_eq!(sends(&c).len() + sends(&g).len(), 0);
}

/// The versions whose own gate passed on the real CLI: V4 (codex 0.179.0,
/// 0.180.0-alpha.5.1 and 0.180.0) and V5 (agy 1.6.4, 1.6.5 and 1.6.6), D62.
#[test]
fn t34_19_the_shipped_matrix_wakes_only_versions_that_passed_their_gate() {
    let m = Matrix::builtin();
    let on: Vec<_> = m
        .entries
        .iter()
        .filter(|e| m.lookup(e.cli, &e.version).wake)
        .map(|e| (e.cli, e.version.as_str(), e.wake_model.as_deref()))
        .collect();
    assert_eq!(
        on,
        [
            (Cli::Codex, "0.179.0", Some("gpt-6.2-sol")),
            (Cli::Codex, "0.180.0-alpha.5.1", Some("gpt-6.2-sol")),
            (Cli::Codex, "0.180.0", Some("gpt-6.2-sol")),
            (Cli::Agy, "1.6.4", Some("gemini-4-neon-low")),
            (Cli::Agy, "1.6.5", Some("gemini-4-neon-low")),
            (Cli::Agy, "1.6.6", Some("gemini-4-neon-low")),
        ]
    );
    for e in &m.entries {
        let wakes = m.lookup(e.cli, &e.version).wake;
        assert_eq!((e.wake, e.signal().is_some()), (wakes, wakes));
    }

    let mut r = Rig::new();
    r.lab.cfg.matrix = Arc::new(m);
    let mut idle = codex_idle(1);
    idle["responses"]["model/list"] = json!({ "data": [
        { "model": "gpt-6.2-sol", "supportedReasoningEfforts": [{ "reasoningEffort": "low" }] }
    ]});
    let c = r.codex(CX, 1, &idle);
    let g = r.agy(&agy_idle());
    r.session();
    assert_eq!(r.rows(), ["done"]);
    let s = sends(&c);
    assert_eq!((s.len(), sends(&g).len()), (1, 0));
    let args = s[0]["args"].as_array().unwrap();
    assert!(args.windows(2).any(|w| w == ["--model", "gpt-6.2-sol"]));
}

/// agy 1.6.4 as V5 found it: a moving reset time, and a reply in free text (D60, D61).
#[test]
fn t34_19_the_shipped_matrix_wakes_agy_1_6_4_for_gemini_only() {
    let mut r = Rig::new();
    r.lab.cfg.matrix = Arc::new(Matrix::builtin());
    r.lab.agy_version("1.6.4");
    let mut idle = agy_moving("$wakeIso+18000");
    idle["wake"]["message"] = json!("Ready to plan. What task would you like me to research?");
    let home = r.agy(&idle);
    r.session();
    assert_eq!(r.rows(), ["done"]);
    assert_eq!(r.gate(AG, GEMINI).state, "blocked");
    assert_eq!(state(&r.gate(AG, CLAUDE)), ("open", None));
    let s = sends(&home);
    assert_eq!(s.len(), 1);
    let args = s[0]["args"].as_array().unwrap();
    assert!(
        args.windows(2)
            .any(|w| w == ["--model", "gemini-4-neon-low"])
    );
}

#[test]
fn m6b_the_trigger_needs_hours_weekly_opt_in_and_an_unstarted_window() {
    type Prepare = fn(&Rig, &Path);
    let cases: [(&str, Prepare); 5] = [
        ("before 07:00", |r, _| r.clock.set_hour(Some(6))),
        ("local time unknown", |r, _| r.clock.set_hour(None)),
        ("weekly 4 %", |r, h| {
            let mut v = codex_idle(1);
            v["responses"] = codex_doc(1, 0, json!("$now+18000"), 96.0)["responses"].clone();
            r.lab.write(h, "fake-codex.json", &v)
        }),
        ("no opt-in", |r, _| {
            r.lab.writer().1.set_wake(CX, "", false, 0).unwrap()
        }),
        ("a running window at 0 %", |r, h| {
            let v = codex_doc(1, 0, json!(r.clock.now() + 18_000), 40.0);
            r.lab.write(h, "fake-codex.json", &v)
        }),
    ];
    for (what, prepare) in cases {
        let r = Rig::new();
        let home = r.codex(CX, 1, &codex_idle(1));
        prepare(&r, &home);
        r.session();
        assert!(r.rows().is_empty(), "{what}");
        assert_eq!(sends(&home).len(), 0, "{what}");
    }
}

#[test]
fn m6b_wake_waits_for_an_open_dialog_and_goes_on_after_it() {
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    let mut a = r.begin();
    a.rt.set_paused(true);
    r.settle(&mut a);
    assert!(r.rows().is_empty());
    {
        let _g = r.tk.enter();
        a.rt.set_paused(false);
    }
    r.settle(&mut a);
    assert_eq!(r.rows(), ["done"]);
    assert_eq!(sends(&home).len(), 1);
}

/// The same through the engine thread, as the window runs it: the start wakes, the opt-in and the
/// dialog's answer are commands.
#[test]
fn m6b_the_engine_wakes_at_its_start_and_takes_the_commands() {
    use aq_app::engine::{Cmd, Engine, Mode};
    let r = Rig::new();
    let home = r.codex(CX, 1, &codex_idle(1));
    let start = || Engine::start(Arc::new(r.lab.cfg.clone()), None, Arc::new(|| {}));
    let gate = |e: &Engine| {
        let s = e.snapshot();
        let u = s.model.units.iter().find(|u| u.unit == CX)?;
        Some((u.wake_gate.clone()?.state, u.opted_in_wake))
    };
    let mut e = start();
    wait_for("the wake", 40, || {
        gate(&e) == Some(("blocked".into(), true))
    });
    assert!(e.snapshot().wake_offered(Provider::Codex));
    e.send(Cmd::SetWake(CX.into(), false));
    wait_for("the opt-out", 10, || {
        gate(&e) == Some(("blocked".into(), false))
    });
    e.stop();

    r.db()
        .execute(
            "UPDATE wake_gate SET state = 'suspended', suspend_reason = 'provider_contradiction'
             WHERE unit = ?1 AND grp = ''",
            [CX],
        )
        .unwrap();
    let mut e = start();
    wait_for("the window", 20, || e.snapshot().mode == Mode::Normal);
    e.send(Cmd::ReenableWake(CX.into(), false));
    e.send(Cmd::ReenableWake(CX.into(), true));
    wait_for("the answer", 10, || gate(&e) == Some(("open".into(), true)));
    assert_eq!(e.snapshot().notice, None);
    e.stop();
    assert_eq!(r.logged("wake.reenable").len(), 2);
    assert_eq!(sends(&home).len(), 1);
}

// ---------------------------------------------------------------- T35

#[test]
fn t35_antigravity_wakes_only_the_gemini_group_on_an_isolated_version() {
    let r = Rig::new();
    let home = r.agy(&agy_idle());
    r.session();
    assert_eq!(r.gate(AG, GEMINI).state, "blocked");
    // The other group is as idle, and is never touched.
    assert_eq!(state(&r.gate(AG, CLAUDE)), ("open", None));
    let grp: String = r
        .db()
        .query_row("SELECT grp FROM action WHERE kind = 'wake'", [], |x| {
            x.get(0)
        })
        .unwrap();
    assert_eq!((grp.as_str(), r.rows().len()), (GEMINI, 1));
    let s = sends(&home);
    assert_eq!(s.len(), 1);
    assert_eq!(
        s[0]["args"],
        json!([
            "-p",
            "OK",
            "--sandbox",
            "--mode",
            "plan",
            "--model",
            "fake-light"
        ])
    );
    assert_eq!(s[0]["cwdEmpty"], true);
    // A profile run, bracketed by the identity.
    let starts: Vec<Value> = log_lines(&home, "fake-agy.log")
        .into_iter()
        .filter(|l| l["event"] == "start")
        .collect();
    let i = starts.iter().position(|l| l["args"][0] == "-p").unwrap();
    assert_eq!(starts[i]["isolated"], "true");
    for j in [i - 1, i + 1] {
        assert_eq!(starts[j]["args"], json!(["login", "--status"]));
    }
    // No option for another group exists.
    assert_eq!(group(Provider::Antigravity), GEMINI);
    drop(s);
    let mut a = r.open();
    a.rt.set_wake(AG, true).unwrap();
    assert!(!a.rt.store.optin(AG, CLAUDE, "wake").unwrap());
}

/// An unstarted bucket as agy 1.6.4 reports it: full, with a reset time that moves (D60).
fn agy_moving(after: &str) -> Value {
    let five = |t: &str| json!({ "id": "gemini-5h", "window": "5h", "remaining_fraction": 1, "reset_time": t });
    json!({ "email": EMAIL, "usage": usage(five("$nowIso+18000")),
        "wake": { "after": { "usage": usage(five(after)) } } })
}

#[test]
fn t35_d60_a_moving_reset_time_is_idle_and_a_fixed_one_is_the_window() {
    let r = Rig::new();
    let home = r.agy(&agy_moving("$wakeIso+18000"));
    r.session();
    let g = r.gate(AG, GEMINI);
    assert_eq!(
        (g.state.as_str(), r.rows()),
        ("blocked", vec!["done".into()])
    );
    let end = g.window_end.unwrap();
    assert!((end - r.clock.now() - 5 * HOUR).abs() < 3 * MIN, "{end}");
    // Still full, with the reset time standing still: not idle, so nothing more is sent.
    r.clock.advance(HOUR);
    r.session();
    assert_eq!(r.gate(AG, GEMINI).state, "blocked");
    assert_eq!(sends(&home).len(), 1);
}

#[test]
fn t35_d60_a_reset_time_that_still_moves_after_the_request_is_not_a_window() {
    let r = Rig::new();
    let home = r.agy(&agy_moving("$nowIso+18000"));
    r.session();
    assert_eq!(r.rows(), ["ineffective"]);
    assert_eq!(r.gate(AG, GEMINI).state, "suspended");
    r.session();
    assert_eq!(sends(&home).len(), 1);
}

#[test]
fn t35_no_wake_on_a_version_that_does_not_keep_logins_apart() {
    let mut r = Rig::new();
    let mut m = (*r.lab.cfg.matrix).clone();
    let on = m.entry(Cli::Agy, AGY_ISOLATED).unwrap().clone();
    for e in &mut m.entries {
        if e.cli == Cli::Agy && e.version == AGY_SHARED {
            (e.idle, e.wake) = (true, true);
            e.wake_completion_signal = on.wake_completion_signal.clone();
            e.wake_model = on.wake_model.clone();
        }
    }
    r.lab.cfg.matrix = Arc::new(m);
    let home = r.agy(&agy_idle());
    r.lab.agy_version(AGY_SHARED);
    r.session();
    assert!(r.rows().is_empty());
    assert_eq!(sends(&home).len(), 0);
}

#[test]
fn t35_another_login_after_the_request_is_unknown() {
    let r = Rig::new();
    let mut s = agy_idle();
    s["wake"]["after"]["email"] = json!("other@example.invalid");
    let home = r.agy(&s);
    r.session();
    assert_eq!(r.rows(), ["unknown"]);
    assert_eq!(state(&r.gate(AG, GEMINI)), UNRESOLVED);
    assert_eq!(sends(&home).len(), 1);
    assert_ne!(agy_key("other@example.invalid"), agy_key(EMAIL));
}

// ---------------------------------------------------------------- T27 (D7), V3 on fakes

fn unit(a: &App, id: &str, grp: &str) -> Unit {
    a.rt.model
        .units
        .iter()
        .find(|u| u.unit == id && u.grp == grp)
        .unwrap()
        .clone()
}

#[test]
fn t27_a_disabled_bucket_is_shown_with_its_note_and_is_never_idle() {
    let r = Rig::new();
    let mut s = agy_idle();
    s["usage"] = usage(
        json!({ "id": "gemini-5h", "window": "5h", "remaining_fraction": 1,
                               "disabled": true }),
    );
    let home = r.agy(&s);
    let mut a = r.begin();
    r.settle(&mut a);
    for _ in 0..2 {
        a.rt.refresh_all_in(&r.tk);
        r.settle(&mut a);
    }
    let u = unit(&a, AG, GEMINI);
    assert!(!u.info.idle && u.info.five_hour_disabled);
    assert_eq!(u.windows().0.valid_remaining(), Some(100.0));
    let other = unit(&a, AG, CLAUDE);
    assert!(other.info.idle && !other.info.five_hour_disabled);
    assert!(r.rows().is_empty());
    assert_eq!(sends(&home).len(), 0);
}

#[test]
fn v3_on_fakes_idle_windows_are_recognized_and_active_ones_never_are() {
    let r = Rig::new();
    let now = r.clock.now();
    let sliding = json!("$now+18000");
    let cases = [
        (1, 0, sliding.clone(), true),
        (2, 0, sliding.clone(), true),
        (3, 0, sliding, true),
        (4, 0, json!(now + 18_000), false), // started, rounded down to 0 %
        (5, 1, json!(now + 17_900), false),
        (6, 40, json!(now + 9_000), false),
        (7, 0, json!(now + 600), false),
    ];
    for (n, used, resets, _) in &cases {
        let (_w, s) = r.lab.writer();
        let doc = codex_doc(*n, *used, resets.clone(), 20.0);
        r.lab
            .managed_codex(&s, &format!("codex-acc{n}"), "x", &ident(*n), &doc);
    }
    let mut a = r.open();
    a.rt.refresh_all_in(&r.tk);
    r.settle(&mut a);
    assert!(
        a.rt.model.units.iter().all(|u| !u.info.idle),
        "one read confirms nothing"
    );
    r.clock.advance(12);
    a.rt.refresh_all_in(&r.tk);
    r.settle(&mut a);
    for (n, _, _, idle) in cases {
        assert_eq!(
            unit(&a, &format!("codex-acc{n}"), "").info.idle,
            idle,
            "{n}"
        );
    }
}

trait RefreshIn {
    fn refresh_all_in(&mut self, tk: &tokio::runtime::Runtime);
}

impl RefreshIn for Runtime {
    fn refresh_all_in(&mut self, tk: &tokio::runtime::Runtime) {
        let _g = tk.enter();
        self.refresh_all(None);
    }
}

// ---------------------------------------------------------------- T63

/// The lab's `codex` as Codex Desktop from the Microsoft Store, package version `v`.
fn store_codex(r: &Rig, v: &str) -> PathBuf {
    let exe = r
        .lab
        .dir
        .join(format!(r"WindowsApps\OpenAI.Codex_{v}_x64__2p2nqsd0c76g0"))
        .join(r"app\resources\codex.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::copy(r.lab.dir.join(r"bin\codex.exe"), &exe).unwrap();
    std::fs::copy(
        r.lab.dir.join(r"bin\codex.version"),
        exe.with_extension("version"),
    )
    .unwrap();
    exe
}

fn on_store_codex(r: &mut Rig, v: &str) -> PathBuf {
    let exe = store_codex(r, v);
    r.clock.exe_moved(&r.lab.dir.join(r"bin\codex.exe"), &exe);
    r.lab.cfg.codex = Some(exe.clone());
    r.lab.cfg.desktop = aq_shim::resolve::Desktop {
        classic: None,
        packages: aq_shim::resolve::Packages::Folder(r.lab.dir.join("WindowsApps")),
    };
    exe
}

/// What a Store update does: the old folder goes, a new one is there.
fn store_update(r: &Rig, old: &Path, v: &str) -> PathBuf {
    // As the Store does, once the last process of the old one has ended.
    wait_for("the old codex to end", 10, || {
        std::fs::remove_dir_all(old.ancestors().nth(3).unwrap()).is_ok()
    });
    let new = store_codex(r, v);
    r.clock.exe_moved(old, &new);
    new
}

fn read_by(r: &Rig) -> (String, String) {
    r.db()
        .query_row(
            "SELECT attempt_status, binary_path FROM unit_state WHERE unit = ?1",
            [CX],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .unwrap()
}

/// D81: the window goes on reading, without a restart, and binds the reads to the new program.
#[test]
fn t63_a_running_window_follows_a_store_update() {
    let mut r = Rig::new();
    let old = on_store_codex(&mut r, "9.0.0.0");
    r.codex(CX, 1, &codex_doc(1, 20, json!("$now+9000"), 40.0));
    let mut a = r.begin();
    r.settle(&mut a);
    assert_eq!(read_by(&r), ("ok".into(), old.display().to_string()));

    let new = store_update(&r, &old, "26.0.0.0");
    r.clock.advance(MIN);
    {
        let _g = r.tk.enter();
        a.rt.refresh_all(None);
    }
    r.settle(&mut a);
    assert_eq!(read_by(&r), ("ok".into(), new.display().to_string()));
}

/// D81: an update during an idle check or a claimed wake sends nothing; the next refresh reads
/// with the new program.
#[test]
fn t63_an_update_during_an_idle_check_or_a_claimed_wake_sends_nothing() {
    for claimed in [false, true] {
        let mut r = Rig::new();
        let old = on_store_codex(&mut r, "9.0.0.0");
        let home = r.codex(CX, 1, &codex_idle(1));
        let mut a = r.begin();
        let e = if claimed {
            r.until_prepared(&mut a)
        } else {
            r.run_until(&mut a, |e| {
                matches!(e, Event::Wake(WakeEvent::ConfirmDue(..)))
            })
            .expect("a second read")
        };
        let new = store_update(&r, &old, "26.0.0.0");
        r.handle(&mut a, e);
        r.settle(&mut a);
        assert_eq!(sends(&home).len(), 0, "claimed: {claimed}");
        assert!(!r.rows().contains(&"done".to_string()));

        r.clock.advance(MIN);
        {
            let _g = r.tk.enter();
            a.rt.refresh_all(None);
        }
        r.settle(&mut a);
        assert_eq!(read_by(&r), ("ok".into(), new.display().to_string()));
        assert_eq!(sends(&home).len(), 0, "claimed: {claimed}");
    }
}
