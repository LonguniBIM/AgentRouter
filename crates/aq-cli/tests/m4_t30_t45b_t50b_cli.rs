//! T30a, T30b, T30c, T45b (CLI side) and T50b: the real `aq.exe` as a separate process, on fakes
//! and a temporary data root.

use aq_app::testkit::*;
use aq_store::Store;
use aq_store::lock::WriterLock;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Out {
    fn json(&self) -> Value {
        assert_eq!(self.code, 0, "{}", self.stderr);
        assert!(
            self.stderr.lines().all(|l| l.starts_with("warning:")),
            "{}",
            self.stderr
        );
        assert!(self.stdout.ends_with('\n') && self.stdout.lines().count() == 1);
        serde_json::from_str(&self.stdout).unwrap()
    }
    /// Nothing on stdout, exactly one JSON error document on stderr.
    fn error(&self, code: i32) -> String {
        assert_eq!(self.code, code, "{} {}", self.stdout, self.stderr);
        assert_eq!(self.stdout, "");
        assert_eq!(self.stderr.lines().count(), 1, "{}", self.stderr);
        let v: Value = serde_json::from_str(&self.stderr).unwrap();
        assert_eq!(v["schemaVersion"], 1);
        assert!(v["error"]["code"].is_string());
        self.stderr.clone()
    }
}

fn aq(lab: &Lab, args: &[&str]) -> Out {
    let o = Command::new(env!("CARGO_BIN_EXE_aq"))
        .args(args)
        .envs(lab.env())
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8(o.stdout).unwrap(),
        stderr: String::from_utf8(o.stderr).unwrap(),
    }
}

fn core_golden(name: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../aq-core/tests/golden")
            .join(name),
    )
    .unwrap()
}

/// Same field names in the same order, whatever the values: the shape the golden files freeze.
fn shape(text: &str) -> Vec<String> {
    // Keys in order of appearance; strings that are values are followed by something else than ':'.
    let mut keys = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('"') {
        let tail = &rest[i + 1..];
        let end = tail.find('"').unwrap();
        if tail[end + 1..].starts_with(':') {
            keys.push(tail[..end].to_string());
        }
        rest = &tail[end + 1..];
    }
    keys
}

fn managed(lab: &Lab, store: &Store, n: u32) -> (String, String) {
    let c = Cx::new(n, (20.0, 3), (40.0, 90));
    lab.managed_codex(store, &c.id, &c.label, &c.identity(), &c.scenario());
    (c.id.clone(), c.identity())
}

#[test]
fn t30a_read_with_and_without_refresh() {
    let lab = Lab::new();
    // Clean install: an empty document, and nothing is created.
    let v = aq(&lab, &["read"]).json();
    assert_eq!(v["recoveryState"], "ok");
    assert_eq!(v["units"], json!([]));
    assert!(!lab.cfg.root.state_db().exists());

    lab.seed_dashboard();
    let before = aq(&lab, &["read"]).json();
    let units = before["units"].as_array().unwrap();
    assert!(units.iter().all(|u| u["fresh"] == false && u["staleReason"] == "never_read"
        || u["fresh"] == false));
    assert!(units.iter().all(|u| u["hidden"] == false));

    let out = aq(&lab, &["read", "--refresh", "--json"]);
    let after = out.json();
    let units = after["units"].as_array().unwrap();
    let find = |id: &str| units.iter().find(|u| u["accountRef"] == id).unwrap();
    assert_eq!(find("codex-acc1")["fresh"], true);
    assert_eq!(find("codex-acc1")["fiveHour"]["remaining"], 75.0);
    assert_eq!(find("codex-acc1")["cliSupported"], true);
    assert_eq!(find("codex-acc11")["attemptStatus"], "authFailure");
    assert!(
        units
            .iter()
            .any(|u| u["profile"] == "desktop" && u["provider"] == "codex")
    );
    assert!(
        !units.iter().any(|u| u["accountRef"] == "codex-acc8"),
        "hidden"
    );
    // The duplicate default Antigravity login is the preferred profile's card.
    assert!(
        !units
            .iter()
            .any(|u| u["profile"] == "desktop" && u["provider"] == "antigravity")
    );
    assert_eq!(
        units
            .iter()
            .filter(|u| u["provider"] == "antigravity")
            .count(),
        16
    );
    // Bytes: the unit fields and their order are the golden ones.
    let golden = shape(&core_golden("read.ok.json"));
    let real = shape(&out.stdout);
    let per_unit = golden
        .iter()
        .skip(4)
        .position(|k| k == "accountRef")
        .unwrap();
    assert_eq!(per_unit, 0);
    let unit_len = golden[5..].iter().position(|k| k == "accountRef").unwrap() + 1;
    assert_eq!(golden[..4 + unit_len], real[..4 + unit_len]);
    assert_eq!((real.len() - 4) % unit_len, 0);

    let all = aq(&lab, &["read", "--all", "--provider", "codex"]).json();
    let all = all["units"].as_array().unwrap();
    assert!(
        all.iter()
            .any(|u| u["accountRef"] == "codex-acc8" && u["hidden"] == true)
    );
    assert!(all.iter().all(|u| u["provider"] == "codex"));

    // Usage errors, byte for byte.
    assert_eq!(
        aq(&lab, &["read", "--allow-stale"]).error(2),
        core_golden("error.exit-2.json")
    );
    aq(&lab, &["read", "--provider", "other"]).error(2);
    aq(&lab, &[]).error(2);
}

/// T30a / T45b: a held writer lock (the running GUI) → exit 6; plain `read` still works.
#[test]
fn t30a_t45b_refresh_while_the_writer_runs_exits_6() {
    let lab = Lab::new();
    let (_w, store) = lab.writer();
    let (id, identity) = managed(&lab, &store, 1);
    publish_codex(&store, &id, &identity, 75.0, 54.0, 60);
    assert_eq!(
        aq(&lab, &["read", "--refresh"]).error(6),
        core_golden("error.exit-6.json")
    );
    assert_eq!(
        starts(&lab.cfg.codex_home, "fake-codex.log"),
        0,
        "nothing read"
    );
    let v = aq(&lab, &["read"]).json();
    assert_eq!(v["units"][0]["fresh"], true);
}

/// T45b: the OS frees the lock of a crashed holder, and the next headless read publishes.
#[test]
fn t45b_after_the_lock_holder_is_killed_refresh_succeeds() {
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        managed(&lab, &store, 1);
    }
    // The holder is another `aq` process stuck in a slow read.
    lab.write(
        &lab.cfg
            .root
            .managed_generation_dir("codex", "codex-acc1", 1)
            .unwrap(),
        "fake-codex.json",
        &json!({ "faults": { "account/read": { "kind": "hang" } } }),
    );
    let mut holder = Command::new(env!("CARGO_BIN_EXE_aq"))
        .args(["read", "--refresh"])
        .envs(lab.env())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the holder's lock", 10, || {
        matches!(
            WriterLock::try_acquire(&lab.cfg.root, 1),
            Err(aq_store::Error::WriterBusy)
        )
    });
    aq(&lab, &["read", "--refresh"]).error(6);
    holder.kill().unwrap();
    holder.wait().unwrap();
    // Its child ends with it, even when the kill fell between creating and adopting the child:
    // a running executable cannot be renamed over, so replacing the fake proves it is gone.
    let exe = lab.cfg.codex.clone().unwrap();
    wait_for("the holder's child to end", 5, || {
        let copy = exe.with_extension("copy");
        std::fs::copy(&exe, &copy).is_ok() && std::fs::rename(&copy, &exe).is_ok()
    });
    lab.codex_version(CODEX_OK);
    let c = Cx::new(1, (20.0, 3), (40.0, 90));
    lab.write(
        &lab.cfg
            .root
            .managed_generation_dir("codex", "codex-acc1", 1)
            .unwrap(),
        "fake-codex.json",
        &c.scenario(),
    );
    let v = aq(&lab, &["read", "--refresh"]).json();
    assert_eq!(v["units"][0]["accountRef"], "codex-acc1");
    assert_eq!(v["units"][0]["fresh"], true);
}

#[test]
fn t30a_under_recovery_read_succeeds_stale_and_refresh_exits_7() {
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        let (id, identity) = managed(&lab, &store, 1);
        publish_codex(&store, &id, &identity, 75.0, 54.0, 60);
        store
            .conn()
            .execute("UPDATE meta SET recovery_state = 'recovering'", [])
            .unwrap();
    }
    let out = aq(&lab, &["read"]);
    let v = out.json();
    assert_eq!(v["recoveryState"], "recovery_required");
    assert_eq!(v["units"][0]["fresh"], false);
    assert_eq!(v["units"][0]["staleReason"], "recovery_pending");
    assert_eq!(
        shape(&out.stdout),
        shape(&core_golden("read.recovery.json"))
    );
    for args in [&["read", "--refresh"][..], &["pick", "codex"], &["plan"]] {
        assert_eq!(aq(&lab, args).error(7), core_golden("error.exit-7.json"));
    }

    // Database lost: still a document, still 7 for the rest, and nothing is recreated.
    for f in ["state.db", "state.db-wal", "state.db-shm"] {
        let _ = std::fs::remove_file(lab.cfg.root.path().join(f));
    }
    let v = aq(&lab, &["read"]).json();
    assert_eq!(v["recoveryState"], "recovery_required");
    aq(&lab, &["read", "--refresh"]).error(7);
    aq(&lab, &["pick", "codex"]).error(7);
    assert!(!lab.cfg.root.state_db().exists());
}

#[test]
fn t30b_pick_precedence_and_exit_codes() {
    let lab = Lab::new();
    aq(&lab, &["pick"]).error(2);
    assert_eq!(
        aq(&lab, &["pick", "codex"]).error(3),
        core_golden("error.exit-3.json")
    );
    let (w, store) = lab.writer();
    let (a, ia) = managed(&lab, &store, 1);
    let (b, ib) = managed(&lab, &store, 2);

    // Only Desktop, hidden and external have quota → 3.
    let (h, ih) = managed(&lab, &store, 3);
    store.set_hidden(&h, true, 1).unwrap();
    let ext = lab.codex_folder("x", &json!({}));
    store
        .add_account(
            &account(
                "codex",
                "codex-ext1",
                "Ext 1",
                "codex:u9:a9",
                Some(&ext),
                &[""],
            ),
            1,
        )
        .unwrap();
    publish_codex(&store, &h, &ih, 90.0, 90.0, 10);
    publish(
        &store,
        "codex-ext1",
        "codex:u9:a9",
        90.0,
        90.0,
        10,
        "ok",
        "0.179.0",
        0,
    );
    publish(
        &store,
        "codex:u8:a8",
        "codex:u8:a8",
        90.0,
        90.0,
        10,
        "ok",
        "0.179.0",
        0,
    );
    aq(&lab, &["pick", "codex"]).error(3);

    // Fresh and supported → 0.
    publish_codex(&store, &a, &ia, 75.0, 54.0, 10);
    let out = aq(&lab, &["pick", "codex"]);
    let v = out.json();
    assert_eq!(v["accountRef"], a);
    assert_eq!(v["reason"], "recommended");
    assert_eq!(shape(&out.stdout), shape(&core_golden("pick.ok.json")));
    let home = PathBuf::from(v["codexHome"].as_str().unwrap());
    assert!(home.join("auth.json").is_file());

    // Best fresh one unsupported, a worse one supported → the supported one.
    publish(&store, &b, &ib, 95.0, 95.0, 10, "ok", "0.1.0", 1);
    assert_eq!(aq(&lab, &["pick", "codex"]).json()["accountRef"], a);

    // Stale supported + fresh unsupported → 5.
    publish_codex(&store, &a, &ia, 75.0, 54.0, 4000);
    aq(&lab, &["pick", "codex"]).error(5);
    // All fresh unsupported → 5.
    publish(&store, &a, &ia, 75.0, 54.0, 10, "ok", "0.1.0", 1);
    aq(&lab, &["pick", "codex"]).error(5);
    // Only stale → 4.
    publish_codex(&store, &a, &ia, 75.0, 54.0, 4000);
    publish_codex(&store, &b, &ib, 75.0, 54.0, 4000);
    assert_eq!(
        aq(&lab, &["pick", "codex"]).error(4),
        core_golden("error.exit-4.json")
    );

    // The generation changes after the pick: the old folder stays, the unit is stale until read.
    publish_codex(&store, &a, &ia, 75.0, 54.0, 10);
    assert_eq!(aq(&lab, &["pick", "codex"]).json()["generation"], 1);
    for g in [2u32, 3] {
        let d = lab.cfg.root.managed_generation_dir("codex", &a, g).unwrap();
        std::fs::create_dir_all(&d).unwrap();
        let tx = store.conn().unchecked_transaction().unwrap();
        tx.execute(
            "INSERT INTO generation (account_id, n, promoted_at, created_at, updated_at)
             VALUES (?1, ?2, 1, 1, 1)",
            rusqlite::params![a, g],
        )
        .unwrap();
        tx.execute(
            "UPDATE account SET active_generation = ?2 WHERE id = ?1",
            rusqlite::params![a, g],
        )
        .unwrap();
        tx.execute("UPDATE catalog SET revision = revision + 1", [])
            .unwrap();
        tx.commit().unwrap();
        aq(&lab, &["pick", "codex"]).error(4);
        assert!(
            home.join("auth.json").is_file(),
            "promoted folders are kept"
        );
    }

    // Activation not done → 7, before anything else.
    drop((store, w));
    aq_store::journal::Journal::new_activation(1, "a", "b")
        .publish(&lab.cfg.root, Duration::from_secs(2))
        .unwrap();
    aq(&lab, &["pick", "codex"]).error(7);
    aq(&lab, &["read", "--refresh"]).error(7);
}

#[test]
fn t30b_missing_cli_on_refresh_exits_5() {
    let lab = Lab::new();
    let o = Command::new(env!("CARGO_BIN_EXE_aq"))
        .args(["read", "--refresh", "--provider", "codex"])
        .envs(lab.env())
        .env("AQ_CODEX_BIN", lab.dir.join("missing.exe"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(5));
    assert!(o.stdout.is_empty());
}

fn learn(store: &Store, unit: &str, k: bool) {
    // Two hours of use at 10 points an hour: a pair every 15 minutes.
    let now = aq_store::now_epoch();
    for i in 0..13i64 {
        let used = i as f64 * 2.5;
        store
            .add_sample(
                unit,
                "",
                &aq_core::learning::LearnRead {
                    at: now - (13 - i) * 900,
                    generation: 1,
                    fresh: true,
                    idle: false,
                    five_hour_remaining: 95.0 - used,
                    five_hour_resets_at: Some(now + 7200),
                    weekly_remaining: k.then(|| 80.0 - used / 6.0),
                },
                None,
            )
            .unwrap();
    }
}

#[test]
fn t30c_plan_confident_unconfident_and_weekly_only() {
    let lab = Lab::new();
    let (_w, store) = lab.writer();
    let (a, ia) = managed(&lab, &store, 1);
    publish_codex(&store, &a, &ia, 62.5, 74.0, 10);

    let out = aq(&lab, &["plan"]);
    let v = out.json();
    assert_eq!(v["runway"]["estimateMinutes"], Value::Null);
    assert!(v["runway"]["reason"].is_string());
    assert_eq!(v["units"][0]["burnConfident"], false);
    assert_eq!(v["nextCandidates"], json!([a]));
    assert_eq!(
        shape(&out.stdout)[..8],
        shape(&core_golden("plan.unconfident.json"))[..8]
    );

    learn(&store, &a, true);
    let out = aq(&lab, &["plan", "--provider", "codex"]);
    let v = out.json();
    assert_eq!(v["units"][0]["burnConfident"], true, "{v}");
    assert!(v["runway"]["estimateMinutes"].as_f64().unwrap() > 0.0);
    assert_eq!(v["runway"]["basis"], "learned pace");
    assert_eq!(
        shape(&out.stdout)[..8],
        shape(&core_golden("plan.confident.json"))[..8]
    );

    // Weekly-only units take no part in the estimate (§4.4), as in the golden file.
    let g: Value = serde_json::from_str(&core_golden("plan.weekly-only.json")).unwrap();
    store
        .conn()
        .execute(
            "UPDATE unit_state SET observed_values =
               json_set(observed_values, '$.five_hour', json('{\"state\":\"absent\"}'))",
            [],
        )
        .unwrap();
    let raw: String = store
        .conn()
        .query_row("SELECT observed_values FROM unit_state", [], |r| r.get(0))
        .unwrap();
    let v = aq(&lab, &["plan"]).json();
    assert_eq!(v["runway"]["estimateMinutes"], Value::Null, "{raw}");
    assert_eq!(v["runway"]["reason"], g["runway"]["reason"], "{raw}");
}

/// T50b: freshness as another process sees it.
#[test]
fn t50b_pick_from_another_process() {
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        managed(&lab, &store, 1);
    }
    // After a headless refresh with no GUI → 0.
    aq(&lab, &["read", "--refresh"]).json();
    assert_eq!(
        aq(&lab, &["pick", "codex"]).json()["accountRef"],
        "codex-acc1"
    );

    let (_w, store) = lab.writer();
    let ident = Cx::new(1, (0.0, 0), (0.0, 0)).identity();
    // 3 s after the running writer published → 0.
    publish_codex(&store, "codex-acc1", &ident, 80.0, 60.0, 3);
    let v = aq(&lab, &["pick", "codex"]).json();
    assert_eq!(v["fiveHourRemaining"], 80.0);
    // The latest attempt failed → 4, values kept.
    publish(
        &store,
        "codex-acc1",
        &ident,
        0.0,
        0.0,
        1,
        "timeout",
        "0.179.0",
        1,
    );
    aq(&lab, &["pick", "codex"]).error(4);
    let v = aq(&lab, &["read"]).json();
    assert_eq!(v["units"][0]["fiveHour"]["remaining"], 80.0);
    // TTL expired → 4.
    publish_codex(&store, "codex-acc1", &ident, 80.0, 60.0, 616);
    aq(&lab, &["pick", "codex"]).error(4);
}

/// **A11** (§6.7): a schema 1.0 state, whose update was never activated, is not used: `read`
/// shows it, everything that decides or writes exits 7, and nothing changes.
#[test]
fn t62_a_1_0_state_is_not_used() {
    let lab = Lab::new();
    {
        let (_w, store) = lab.writer();
        managed(&lab, &store, 1);
        store
            .conn()
            .execute("UPDATE meta SET min_writer_minor = 0", [])
            .unwrap();
        store
            .conn()
            .pragma_update(None, "user_version", 100)
            .unwrap();
        store
            .conn()
            .pragma_update(None, "journal_mode", "DELETE")
            .unwrap();
    }
    let before = std::fs::read(lab.cfg.root.state_db()).unwrap();
    assert_eq!(
        aq(&lab, &["read"]).json()["recoveryState"],
        "activation_pending"
    );
    let v = aq(&lab, &["read", "--refresh"]).error(7);
    assert!(v.contains("aq activate"), "{v}");
    aq(&lab, &["pick", "codex"]).error(7);
    aq(&lab, &["plan"]).error(7);
    assert_eq!(std::fs::read(lab.cfg.root.state_db()).unwrap(), before);
}

#[test]
fn activate_exit_codes_0_8_9() {
    let lab = Lab::new();
    drop(lab.writer());
    let run = |v: &str| {
        Command::new(env!("CARGO_BIN_EXE_aq"))
            .args(["activate", v])
            .envs(lab.env())
            .output()
            .unwrap()
            .status
            .code()
    };
    assert_eq!(run("..\\evil"), Some(2));
    // The build is not installed → blocked.
    assert_eq!(run("0.9.0"), Some(8));
    std::fs::create_dir_all(lab.cfg.root.versions_dir().join("0.9.0")).unwrap();
    {
        let _owner = aq_store::lock::ActivationLock::try_acquire(&lab.cfg.root).unwrap();
        assert_eq!(run("0.9.0"), Some(9));
    }
    assert_eq!(run("0.9.0"), Some(0));
    aq(&lab, &["read"]).json();
}
