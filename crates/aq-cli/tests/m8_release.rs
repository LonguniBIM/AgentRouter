//! M8 · v0.1 and v0.2 releases, end to end on the **release package** (PLAN 5.5 §2 M8, §5, §7): T23, T24,
//! T25, and the parts of T48, T53 and T57 that need the shipped `aq.exe` and `aq-gui.exe`.
//!
//! Every test here is ignored by default: it needs the package that `scripts/package.ps1` builds
//! (`AQ_RELEASE_DIR`) and the test-only `aq-e2e-driver.exe` (`AQ_E2E_DRIVER`).
//! `scripts/m8-e2e.ps1` sets both and runs them. A test build of `aq.exe` is not the shipped one:
//! test features change it (M4 report, finding 2), so these tests never use `CARGO_BIN_EXE_aq`.
//!
//! Each test has its own temporary data root, CLI homes and fake CLIs (`Lab`); nothing touches
//! `%LOCALAPPDATA%\AI-Quota`, `~/.codex` or the real `USERPROFILE`. Every kill here is a real
//! `TerminateProcess` of a separate process.

use aq_app::testkit::*;
use aq_store::journal::{Journal, JournalState, Step};
use aq_store::lock::{AdmissionLock, WriterLock};
use aq_store::{DataRoot, Store};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const RELEASE: &str = "M8 end to end on the release package: scripts/m8-e2e.ps1";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn release_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("AQ_RELEASE_DIR").expect("AQ_RELEASE_DIR: the package folder"))
}

fn driver_exe() -> PathBuf {
    PathBuf::from(std::env::var_os("AQ_E2E_DRIVER").expect("AQ_E2E_DRIVER"))
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Out {
    fn json(&self) -> Value {
        assert_eq!(self.code, 0, "{} {}", self.stdout, self.stderr);
        serde_json::from_str(&self.stdout).unwrap()
    }
    /// Nothing on stdout, one JSON error document on stderr (§6.5).
    fn error(&self, code: i32) {
        assert_eq!(self.code, code, "{} {}", self.stdout, self.stderr);
        assert_eq!(self.stdout, "");
        let v: Value = serde_json::from_str(self.stderr.trim()).unwrap();
        assert_eq!(v["schemaVersion"], 1);
    }
}

fn run(exe: &Path, lab: &Lab, args: &[&str], cwd: Option<&Path>) -> Out {
    let mut c = Command::new(exe);
    c.args(args).envs(lab.env());
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let o = c.output().unwrap();
    Out {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8(o.stdout).unwrap(),
        stderr: String::from_utf8(o.stderr).unwrap(),
    }
}

/// The shipped `aq.exe` from the package.
fn aq(lab: &Lab, args: &[&str]) -> Out {
    run(&release_dir().join("aq.exe"), lab, args, None)
}

/// The shipped `aq.exe` as installed under `versions\<v>\`.
fn aq_of(lab: &Lab, v: &str, args: &[&str]) -> Out {
    run(
        &lab.cfg.root.versions_dir().join(v).join("aq.exe"),
        lab,
        args,
        None,
    )
}

/// Installs the package as `versions\<v>\` (a copy, as the release notes say).
fn install(lab: &Lab, v: &str) {
    let dir = lab.cfg.root.versions_dir().join(v);
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(release_dir()).unwrap() {
        let p = e.unwrap().path();
        std::fs::copy(&p, dir.join(p.file_name().unwrap())).unwrap();
    }
    std::fs::write(dir.join("VERSION"), v).unwrap();
}

fn bin_version(root: &DataRoot) -> Option<String> {
    std::fs::read_to_string(root.bin_dir().join("VERSION")).ok()
}

fn journal(root: &DataRoot) -> Option<Journal> {
    Journal::read(root).unwrap()
}

fn db(root: &DataRoot) -> Connection {
    Connection::open_with_flags(root.state_db(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
}

fn q1<T: rusqlite::types::FromSql>(c: &Connection, sql: &str) -> T {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Two managed Codex accounts with opt-ins on and a routing target; nothing published yet.
fn seeded() -> Lab {
    let lab = Lab::new();
    {
        let (_w, s) = lab.writer();
        for n in [1, 2] {
            let c = Cx::new(n, (20.0, 3), (40.0, 90));
            lab.managed_codex(&s, &c.id, &c.label, &c.identity(), &c.scenario());
        }
        opt_in(&s);
    }
    lab
}

fn opt_in(s: &Store) {
    let now = aq_store::now_epoch();
    s.set_optin("codex-acc1", "", "auto_switch", true, now)
        .unwrap();
    s.set_optin("codex-acc1", "", "wake", true, now).unwrap();
    s.conn()
        .execute(
            "INSERT OR REPLACE INTO shim_target (id, account_ref, stable_identity, generation,
               catalog_revision, last_switched_at, renewed_at, valid_until, reason)
             VALUES (1, 'codex-acc1', 'codex:user-0001:acct-0001', 1, 1, ?1, ?1, ?1 + 1800, 'test')",
            [now],
        )
        .unwrap();
}

/// OD-3 after every activation: automation suspended, opt-ins off, target cleared.
fn assert_suspended(root: &DataRoot) {
    let c = db(root);
    assert_eq!(q1::<i64>(&c, "SELECT automation_suspended FROM catalog"), 1);
    assert_eq!(
        q1::<i64>(&c, "SELECT count(*) FROM optin WHERE enabled <> 0"),
        0
    );
    assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM shim_target"), 0);
}

fn wait_until(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A child this test started; killed if the test fails first.
struct Proc(Child);
impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// --- the release-built driver, held at a point ----------------------------------------------

/// `aq-e2e-driver.exe` stopped at a numbered point, holding whatever it holds there.
struct Held {
    p: Proc,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
}

impl Held {
    /// Runs `request` and stops at the `n`th occurrence of `point` (answering R6 with `choice`).
    fn start(request: Value, point: &str, choice: Value) -> Held {
        let mut c = Command::new(driver_exe())
            .arg(request.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = c.stdin.take().unwrap();
        let out = BufReader::new(c.stdout.take().unwrap());
        let mut h = Held {
            p: Proc(c),
            stdin,
            out,
        };
        loop {
            let v = h.next();
            if v["at"] == point {
                return h;
            }
            if v.get("choose").is_some() {
                h.say(&choice);
            } else if v.get("result").is_some() {
                panic!("{point} not reached: {v}");
            } else {
                h.say(&json!("go"));
            }
        }
    }
    fn next(&mut self) -> Value {
        let mut l = String::new();
        assert!(self.out.read_line(&mut l).unwrap() > 0, "driver ended");
        serde_json::from_str(&l).unwrap()
    }
    fn say(&mut self, v: &Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }
    /// Lets it run to the end; returns its result.
    fn finish(mut self, choice: Value) -> Value {
        self.say(&json!("go"));
        loop {
            let v = self.next();
            if let Some(r) = v.get("result") {
                return r.clone();
            }
            if v.get("choose").is_some() {
                self.say(&choice);
            } else {
                self.say(&json!("go"));
            }
        }
    }
    /// A crash: `TerminateProcess`, now.
    fn kill(mut self) {
        self.p.0.kill().unwrap();
        self.p.0.wait().unwrap();
    }
}

fn activation_request(root: &DataRoot, to: &str) -> Value {
    json!({ "op": "activate", "root": root.path(), "owner": 7, "now": aq_store::now_epoch(),
            "from": VERSION, "to": to, "quiesceWaitMs": 2000 })
}

fn recovery_request(root: &DataRoot) -> Value {
    json!({ "op": "recover", "root": root.path(), "owner": 8, "now": aq_store::now_epoch(),
            "writerWaitMs": 2000 })
}

fn merge_forward(backup: &str) -> Value {
    json!({ "branch": "a", "backup": backup })
}

// --- T23 ------------------------------------------------------------------------------------

/// T23: run from another folder; `codex` or `agy` missing; an unsupported version (npm 0.170.0).
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t23_release_another_folder_missing_cli_unsupported_version() {
    let _ = RELEASE;
    let lab = Lab::new();
    lab.seed_dashboard();
    // Another working folder: nothing depends on it.
    let elsewhere = tempfile::tempdir().unwrap();
    let out = run(
        &release_dir().join("aq.exe"),
        &lab,
        &["read", "--refresh"],
        Some(elsewhere.path()),
    );
    let doc = out.json();
    let units = doc["units"].as_array().unwrap().clone();
    assert!(units.iter().any(|u| u["fresh"] == true));
    assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);

    // `codex` missing: exit 5 naming it; the accounts are still listed, none reported deleted.
    let gone = lab.dir.join("no-such-codex.exe");
    let mut env: Vec<(&str, PathBuf)> = lab.env();
    let run_env = |env: &Vec<(&str, PathBuf)>, args: &[&str]| {
        let o = Command::new(release_dir().join("aq.exe"))
            .args(args)
            .envs(env.clone())
            .output()
            .unwrap();
        Out {
            code: o.status.code().unwrap(),
            stdout: String::from_utf8(o.stdout).unwrap(),
            stderr: String::from_utf8(o.stderr).unwrap(),
        }
    };
    env.retain(|(k, _)| *k != "AQ_CODEX_BIN");
    env.push(("AQ_CODEX_BIN", gone.clone()));
    let o = run_env(&env, &["read", "--refresh", "--provider", "codex"]);
    o.error(5);
    assert!(o.stderr.contains("not found"), "{}", o.stderr);
    let after = run_env(&env, &["read"]).json();
    let count = |d: &Value, p: &str| {
        d["units"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|u| u["provider"] == p)
            .count()
    };
    assert_eq!(
        count(&after, "codex"),
        count(&doc, "codex"),
        "nothing deleted"
    );
    // `agy` missing as well: a refresh of both needs at least one.
    env.retain(|(k, _)| *k != "AQ_AGY_BIN");
    env.push(("AQ_AGY_BIN", lab.dir.join("no-such-agy.exe")));
    run_env(&env, &["read", "--refresh"]).error(5);
    assert_eq!(
        count(&run_env(&env, &["read"]).json(), "antigravity"),
        count(&doc, "antigravity")
    );

    // npm codex 0.170.0: read-only and unverified, never picked.
    lab.codex_version("codex-cli 0.170.0");
    let d = aq(&lab, &["read", "--refresh", "--provider", "codex"]).json();
    let codex: Vec<&Value> = d["units"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|u| u["provider"] == "codex" && u["fresh"] == true)
        .collect();
    assert!(!codex.is_empty());
    assert!(
        codex.iter().all(|u| u["cliSupported"] == false),
        "{codex:?}"
    );
    aq(&lab, &["pick", "codex"]).error(5);
}

// --- T24 ------------------------------------------------------------------------------------

/// Schema 1.2 of a later build: additive (a table) plus a constraint on a non-action table.
const MIGRATE_1_2: &str = "
CREATE TABLE note (id TEXT NOT NULL PRIMARY KEY, body TEXT);
CREATE TRIGGER nickname_length_1_2 BEFORE UPDATE OF nickname ON account
  WHEN NEW.nickname IS NOT NULL AND length(NEW.nickname) > 40
  BEGIN SELECT RAISE(ABORT, 'schema 1.2: nickname longer than 40'); END;";

/// Schema 1.3 of a later build: a new action invariant, so `min_writer_minor` rises to 3.
const MIGRATE_1_3: &str = "
CREATE TRIGGER action_generation_1_3 BEFORE INSERT ON action
  WHEN NEW.generation > 1000
  BEGIN SELECT RAISE(ABORT, 'schema 1.3: generation out of range'); END;
UPDATE meta SET min_writer_minor = 3;";

/// The later build activates itself: the driver runs the activation procedure with its
/// migrations (step 6), standing in for that build.
fn activate_later_build(lab: &Lab, v: &str, minor: u32, sql: &str) {
    install(lab, v);
    let mut req = activation_request(&lab.cfg.root, v);
    req["targetSchema"] = json!([1, minor]);
    req["migrations"] = json!([{ "from": [1, 1], "to": [1, minor], "sql": sql }]);
    let mut c = Command::new(driver_exe())
        .arg(req.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = c.stdin.take().unwrap();
    let out = BufReader::new(c.stdout.take().unwrap());
    let mut h = Held {
        p: Proc(c),
        stdin,
        out,
    };
    loop {
        let v = h.next();
        if let Some(r) = v.get("result") {
            assert_eq!(r["ok"], "done", "{r}");
            return;
        }
        h.say(&json!("go"));
    }
}

/// What a later build adds after its activation: a later action, a later generation, an
/// opt-out and a row of its own table.
fn later_build_writes(root: &DataRoot, with_note: bool) {
    let c = Connection::open(root.state_db()).unwrap();
    c.pragma_update(None, "foreign_keys", "ON").unwrap();
    let now = aq_store::now_epoch();
    // Rows are inserted as `claimed`; this one is then aborted (claimed → aborted).
    c.execute(
        "INSERT INTO action (id, kind, unit, grp, identity, generation, idempotency_key,
           creator_epoch, confirmation_token, state, created_at, updated_at)
         VALUES ('later-reset', 'reset', 'codex-acc2', '', 'codex:user-0002:acct-0002', 1,
           'key-later', 9, 'tok-later', 'claimed', ?1, ?1)",
        [now],
    )
    .unwrap();
    c.execute(
        "UPDATE action SET state = 'aborted', updated_at = ?1 WHERE id = 'later-reset'",
        [now],
    )
    .unwrap();
    c.execute(
        "INSERT INTO generation (account_id, n, promoted_at, created_at, updated_at)
         VALUES ('codex-acc1', 2, ?1, ?1, ?1)",
        [now],
    )
    .unwrap();
    c.execute(
        "INSERT OR REPLACE INTO optin (unit, grp, kind, enabled, updated_at)
         VALUES ('codex-acc2', '', 'wake', 0, ?1)",
        [now],
    )
    .unwrap();
    if with_note {
        c.execute("INSERT INTO note (id, body) VALUES ('n1', 'kept')", [])
            .unwrap();
    }
}

fn assert_later_rows_kept(root: &DataRoot, with_note: bool) {
    let c = db(root);
    assert_eq!(
        q1::<String>(&c, "SELECT state FROM action WHERE id = 'later-reset'"),
        "aborted"
    );
    assert_eq!(
        q1::<i64>(
            &c,
            "SELECT count(*) FROM generation WHERE account_id = 'codex-acc1' AND n = 2"
        ),
        1
    );
    assert_eq!(
        q1::<i64>(
            &c,
            "SELECT count(*) FROM optin WHERE unit = 'codex-acc2' AND kind = 'wake' AND enabled = 0"
        ),
        1
    );
    if with_note {
        assert_eq!(
            q1::<String>(&c, "SELECT body FROM note WHERE id = 'n1'"),
            "kept"
        );
    }
}

fn first_install(lab: &Lab) {
    install(lab, VERSION);
    let o = aq_of(lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert_eq!(bin_version(&lab.cfg.root).as_deref(), Some(VERSION));
    let (_w, s) = lab.writer();
    opt_in(&s);
}

/// T24, 1.1 → 1.2 (additive, no new action invariant) and back.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t24_release_upgrade_1_2_and_roll_back() {
    let lab = seeded();
    first_install(&lab);
    activate_later_build(&lab, "0.2.2", 2, MIGRATE_1_2);
    let root = &lab.cfg.root;
    assert_eq!(bin_version(root).as_deref(), Some("0.2.2"));
    assert_eq!(q1::<i64>(&db(root), "PRAGMA user_version"), 102);
    assert_suspended(root);
    later_build_writes(root, true);

    // The 1.1 build opens it read-write: its headless refresh publishes.
    let before: i64 = q1(&db(root), "SELECT count(*) FROM log");
    aq_of(&lab, VERSION, &["read", "--refresh", "--provider", "codex"]).json();
    assert!(q1::<i64>(&db(root), "SELECT count(*) FROM log") > before);
    // A write by the 1.1 code that breaks a 1.2 constraint is refused by the database itself.
    {
        let (_w, s) = lab.writer();
        assert!(s.is_writable());
        let e = s
            .set_nickname("codex-acc1", Some(&"x".repeat(41)), aq_store::now_epoch())
            .unwrap_err();
        assert!(e.to_string().contains("schema 1.2"), "{e}");
        opt_in(&s);
    }

    // Roll back: the activation procedure towards this build, with no restore.
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert_eq!(bin_version(root).as_deref(), Some(VERSION));
    assert_eq!(q1::<i64>(&db(root), "PRAGMA user_version"), 102);
    assert_suspended(root);
    assert_later_rows_kept(root, true);
    aq_of(&lab, VERSION, &["read", "--refresh", "--provider", "codex"]).json();
}

/// T24, 1.1 → 1.3 (a new action invariant raises `min_writer_minor`) and back.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t24_release_upgrade_1_3_and_roll_back() {
    let lab = seeded();
    first_install(&lab);
    activate_later_build(&lab, "0.2.3", 3, MIGRATE_1_3);
    let root = &lab.cfg.root;
    assert_eq!(q1::<i64>(&db(root), "PRAGMA user_version"), 103);
    assert_eq!(q1::<i64>(&db(root), "SELECT min_writer_minor FROM meta"), 3);
    assert_suspended(root);
    later_build_writes(root, false);

    // The 1.1 build opens it read-only: reads work, a refresh (a write) is refused with exit 7.
    let d = aq_of(&lab, VERSION, &["read"]).json();
    assert!(
        d["units"]
            .as_array()
            .unwrap()
            .iter()
            .all(|u| u["fresh"] == false)
    );
    aq_of(&lab, VERSION, &["read", "--refresh"]).error(7);
    {
        let w = WriterLock::try_acquire(root, 1).unwrap();
        match Store::open_writer(root, &w, aq_store::BUILD_SCHEMA, aq_store::now_epoch()).unwrap() {
            aq_store::OpenOutcome::Opened(s) => assert!(!s.is_writable()),
            other => panic!("{other:?}"),
        }
    }

    // D25: the 1.1 build's own `aq activate` cannot write step 3, so it refuses before step 1
    // with exit 7: no journal is published and nothing changes.
    let journal_before = format!("{:?}", journal(root));
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 7, "{} {}", o.stdout, o.stderr);
    assert!(
        o.stderr.contains("later build"),
        "{} {}",
        o.stdout,
        o.stderr
    );
    assert_eq!(format!("{:?}", journal(root)), journal_before);
    assert_eq!(
        aq_of(&lab, VERSION, &["read"]).json()["recoveryState"],
        "ok"
    );
    assert_eq!(bin_version(root).as_deref(), Some("0.2.3"));

    // The rollback by the installed 1.3 build (the driver stands in for it): the activation
    // procedure towards this build, with no restore.
    let mut req = activation_request(root, VERSION);
    req["from"] = json!("0.2.3");
    req["buildSchema"] = json!([1, 3]);
    let r = Held::start(req, "A1", json!(null)).finish(json!(null));
    assert_eq!(r["ok"], "done", "{r}");
    assert!(journal(root).unwrap().is_done());
    assert_eq!(bin_version(root).as_deref(), Some(VERSION));
    assert_eq!(q1::<i64>(&db(root), "PRAGMA user_version"), 103);
    assert_suspended(root);
    assert_later_rows_kept(root, false);
    // The 1.1 build opens it read-only: reads work, a write is refused.
    assert_eq!(
        aq_of(&lab, VERSION, &["read"]).json()["recoveryState"],
        "ok"
    );
    aq_of(&lab, VERSION, &["read", "--refresh"]).error(7);
}

// --- T25 ------------------------------------------------------------------------------------

/// Text that must never appear in a package, fixture, evidence file or log (SPEC §6.8).
fn secrets_in(text: &str) -> Vec<String> {
    // Every secret is ASCII: other bytes become spaces, so every index is a character boundary.
    let text: String = text
        .chars()
        .map(|c| if c.is_ascii() { c } else { ' ' })
        .collect();
    let text = text.as_str();
    let mut found = vec![];
    let lower = text.to_ascii_lowercase();
    // JWT-shaped tokens: three base64url parts starting with `eyJ`.
    for (i, _) in text.match_indices("eyJ") {
        let tail: String = text[i..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if tail.matches('.').count() >= 2 && tail.len() > 40 {
            found.push(format!("token {}", &tail[..12]));
        }
    }
    for key in [
        "access_token",
        "refresh_token",
        "id_token",
        "set-cookie",
        "cookie:",
    ] {
        for (i, _) in lower.match_indices(key) {
            // A key with a value: `"key": "<8+ chars>"` or `key=<8+ chars>`. The key must be
            // followed by `:` or `=`: in a binary, `CODEX_ACCESS_TOKEN` runs straight into the
            // next string literal, which is not a value (D47 evidence, T25 finding).
            let rest = &text[i + key.len()..text.len().min(i + key.len() + 60)];
            let value = rest.trim_start_matches(['"', ':', '=', ' ']);
            let separated = rest[..rest.len() - value.len()].contains([':', '=']);
            let v: String = value
                .chars()
                .take_while(|c| !matches!(c, '"' | ' ' | ',' | '}' | '\n' | '\r'))
                .collect();
            if separated && v.len() >= 8 && !v.starts_with('<') && !v.starts_with("REDACTED") {
                found.push(format!("{key} value"));
            }
        }
    }
    // OAuth codes in URLs.
    for (i, _) in lower.match_indices("code=") {
        let before = &lower[i.saturating_sub(1)..i];
        let v: String = text[i + 5..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        if (before == "?" || before == "&") && v.len() >= 6 {
            found.push("url with code".into());
        }
    }
    // E-mail addresses outside the placeholder domains.
    for (i, _) in text.match_indices('@') {
        let start = text[..i]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+')))
            .map_or(0, |p| p + 1);
        let domain: String = text[i + 1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
            .collect();
        let local = &text[start..i];
        if local.is_empty() || !domain.contains('.') || domain.ends_with('.') {
            continue;
        }
        let d = domain.to_ascii_lowercase();
        let placeholder = [
            "example.invalid",
            "example.com",
            "example.org",
            "example.net",
            "example",
        ]
        .iter()
        .any(|p| d == *p || d.ends_with(&format!(".{p}")));
        // Rust crate versions and similar (`name@1.2.3`) are not addresses.
        let version = d.chars().next().is_some_and(|c| c.is_ascii_digit());
        // A real top-level domain has two letters or more; `x@u.h` is machine code in a binary.
        let tld = d.rsplit('.').next().unwrap_or("");
        let plausible = tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic());
        if !placeholder && !version && plausible {
            found.push(format!("e-mail at {d}"));
        }
    }
    // A real profile folder.
    for (i, _) in lower.match_indices(r"\users\") {
        let name: String = lower[i + 7..]
            .chars()
            .take_while(|c| !matches!(c, '\\' | '"' | '/' | '\n'))
            .collect();
        if !matches!(
            name.as_str(),
            "" | "<user>" | "user" | "public" | "default" | "%username%"
        ) {
            found.push(format!("profile path {name}"));
        }
    }
    found
}

/// T25's own rules, on text (not ignored: runs in `check.ps1`).
#[test]
fn t25_rules_find_key_values_but_not_names_run_together() {
    for hit in [
        r#"{"access_token": "abcdefgh1234"}"#,
        "refresh_token=abcdefgh1234",
        r#""id_token":"abcdefgh1234""#,
    ] {
        assert_eq!(secrets_in(hit).len(), 1, "{hit}");
    }
    for miss in [
        "CODEX_API_KEYCODEX_ACCESS_TOKENGEMINI_API_KEYGOOGLE_API_KEY",
        r#"{"access_token": "<redacted>"}"#,
        "access_token=REDACTED_VALUE",
        "the access_token field",
        r"C:\Users\<user>\AppData",
    ] {
        assert!(secrets_in(miss).is_empty(), "{miss}");
    }
    assert_eq!(
        secrets_in(r"C:\Users\someone\AppData"),
        vec!["profile path someone".to_string()]
    );
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// T25: the package, the fixtures and the evidence carry no secret; the log of a run with
/// failures neither, and its rows carry correlation id, version, stage and outcome.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t25_release_package_fixtures_and_logs_hold_no_secrets() {
    let mut files = vec![];
    walk(&release_dir(), &mut files);
    walk(&workspace().join("tests/fixtures"), &mut files);
    walk(&workspace().join("crates/aq-core/tests/golden"), &mut files);
    walk(&workspace().join("docs/review/evidence"), &mut files);
    let mut bad = vec![];
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        // Binaries: their printable text. Text files: as they are.
        let text = String::from_utf8_lossy(&bytes).into_owned();
        for s in secrets_in(&text) {
            bad.push(format!("{}: {s}", f.display()));
        }
    }
    println!("T25 scanned {} files", files.len());
    assert!(bad.is_empty(), "{bad:#?}");

    // Simulated errors: an auth failure (acc11 of the fixture), a malformed answer, a timeout.
    let lab = Lab::new();
    lab.seed_dashboard();
    {
        let (_w, s) = lab.writer();
        let mut broken = Cx::new(30, (10.0, 1), (10.0, 50)).scenario();
        broken["faults"] = json!({ "account/rateLimits/read": { "kind": "malformed" } });
        lab.managed_codex(
            &s,
            "codex-acc30",
            "acc30",
            "codex:user-0030:acct-0030",
            &broken,
        );
        let mut slow = Cx::new(31, (10.0, 1), (10.0, 50)).scenario();
        slow["faults"] = json!({ "account/rateLimits/read": { "kind": "hang" } });
        lab.managed_codex(
            &s,
            "codex-acc31",
            "acc31",
            "codex:user-0031:acct-0031",
            &slow,
        );
    }
    aq(&lab, &["read", "--refresh"]).json();
    let c = db(&lab.cfg.root);
    let mut q = c
        .prepare(
            "SELECT correlation_id, app_version, component, event, unit, stage, reason, outcome,
                    freshness, attempt FROM log ORDER BY ts, rowid",
        )
        .unwrap();
    let rows: Vec<Vec<Option<String>>> = q
        .query_map([], |r| {
            (0..10)
                .map(|i| r.get::<_, Option<String>>(i))
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(!rows.is_empty());
    let mut events = std::collections::BTreeMap::<String, [usize; 5]>::new();
    for r in &rows {
        let text = r.iter().flatten().cloned().collect::<Vec<_>>().join(" ");
        assert!(secrets_in(&text).is_empty(), "{text}");
        assert!(
            !text.contains("@example.invalid"),
            "no address in the log: {text}"
        );
        let e = events
            .entry(format!(
                "{}/{}",
                r[2].clone().unwrap(),
                r[3].clone().unwrap()
            ))
            .or_default();
        e[0] += 1;
        e[1] += usize::from(r[0].is_some());
        e[2] += usize::from(r[1].as_deref() == Some(VERSION));
        e[3] += usize::from(r[5].is_some());
        e[4] += usize::from(r[7].is_some());
    }
    println!("log rows by event: [rows, correlationId, version, stage, outcome]");
    for (k, v) in &events {
        println!("  {k}: {v:?}");
    }
    // Every row carries all four; each simulated error has its row.
    for (k, v) in &events {
        assert_eq!([v[1], v[2], v[3], v[4]], [v[0]; 4], "{k}: {v:?}");
    }
    let failed: Vec<(String, String)> = rows
        .iter()
        .filter(|r| r[3].as_deref() == Some("read.failed"))
        .map(|r| (r[4].clone().unwrap(), r[7].clone().unwrap()))
        .collect();
    println!("failed reads logged: {failed:?}");
    for (unit, outcome) in [
        ("codex-acc11", "authFailure"),
        ("codex-acc30", "malformed"),
        ("codex-acc31", "timeout"),
    ] {
        assert!(
            failed.contains(&(unit.to_string(), outcome.to_string())),
            "{unit} {outcome}: {failed:?}"
        );
    }
}

// --- T48 on the shipped programs ------------------------------------------------------------

/// §6.7 on test data with the shipped programs: install, upgrade and rollback, each quiescing a
/// running shipped window.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_activation_procedure_quiesces_the_shipped_window() {
    let lab = seeded();
    install(&lab, VERSION);
    install(&lab, "0.2.2");
    let root = lab.cfg.root.clone();
    for to in [VERSION, "0.2.2", VERSION].iter() {
        // A window of the installed build is running (the first time: of the package).
        let gui = root.bin_dir().join("aq-gui.exe");
        let exe = if gui.exists() {
            gui
        } else {
            release_dir().join("aq-gui.exe")
        };
        let cycles = || {
            q1::<i64>(
                &db(&root),
                "SELECT count(*) FROM log WHERE event = 'refresh.cycle'",
            )
        };
        let before = cycles();
        let mut g = Proc(Command::new(exe).envs(lab.env()).spawn().unwrap());
        // A cycle row is written only by the writer: the window holds the lock.
        wait_until("the window to finish a refresh", 60, || cycles() > before);
        if let Ok(w) = WriterLock::try_acquire(&root, 1) {
            drop(w);
            panic!(
                "{to}: the window does not hold the writer lock; it exited: {:?}; journal {:?}",
                g.0.try_wait(),
                journal(&root)
            );
        }
        let o = aq_of(&lab, VERSION, &["activate", to]);
        assert_eq!(o.code, 0, "{to}: {} {}", o.stdout, o.stderr);
        assert!(o.stdout.contains("Done."), "{}", o.stdout);
        // The window closed itself.
        wait_until("the window to exit", 30, || {
            g.0.try_wait().unwrap().is_some()
        });
        assert_eq!(bin_version(&root).as_deref(), Some(*to));
        assert_eq!(journal(&root).unwrap().state, JournalState::Done);
        assert_suspended(&root);
        let (_w, s) = lab.writer();
        opt_in(&s);
        let _ = g.0.kill();
    }
}

/// A real kill of the shipped `aq.exe` during step 2 (waiting for a window that does not
/// close); the next `aq activate` resumes and applies step 3.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_kill_shipped_aq_in_step_2_then_resume() {
    let lab = seeded();
    install(&lab, VERSION);
    let root = lab.cfg.root.clone();
    let writer = WriterLock::try_acquire(&root, 1).unwrap();
    let mut a = Proc(
        Command::new(root.versions_dir().join(VERSION).join("aq.exe"))
            .args(["activate", VERSION])
            .envs(lab.env())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_until("step 2 in the journal", 20, || {
        journal(&root).is_some_and(|j| j.step == Step::Activation(2))
    });
    std::thread::sleep(Duration::from_millis(500));
    a.0.kill().unwrap();
    a.0.wait().unwrap();
    // The journal stays not done: every gate is closed.
    assert_eq!(journal(&root).unwrap().state, JournalState::InProgress);
    assert!(aq_store::admission::Admission::enter(&root, Duration::from_millis(50)).is_err());
    aq(&lab, &["pick", "codex"]).error(7);
    assert_eq!(
        aq(&lab, &["read"]).json()["recoveryState"],
        "activation_pending"
    );
    drop(writer);

    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert_eq!(journal(&root).unwrap().state, JournalState::Done);
    assert_suspended(&root);
    assert_eq!(bin_version(&root).as_deref(), Some(VERSION));
}

/// Quiesce timeout → exit 8, `blocked`, nothing changed. Admission lock not obtained in 10 s →
/// exit 8 and no journal.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_quiesce_and_admission_timeouts_exit_8() {
    let lab = seeded();
    install(&lab, VERSION);
    let root = lab.cfg.root.clone();

    let shared = AdmissionLock::shared(&root, Duration::from_secs(1)).unwrap();
    let t = Instant::now();
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 8, "{} {}", o.stdout, o.stderr);
    assert!(t.elapsed() >= Duration::from_secs(10), "{:?}", t.elapsed());
    assert!(journal(&root).is_none(), "no journal");
    drop(shared);

    let writer = WriterLock::try_acquire(&root, 1).unwrap();
    let t = Instant::now();
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 8, "{} {}", o.stdout, o.stderr);
    assert!(t.elapsed() >= Duration::from_secs(30), "{:?}", t.elapsed());
    let j = journal(&root).unwrap();
    assert_eq!(j.state, JournalState::Blocked);
    assert!(j.reason.unwrap().contains("quiesce"));
    drop(writer);
    // Nothing changed: step 3 never ran.
    let c = db(&root);
    assert_eq!(q1::<i64>(&c, "SELECT automation_suspended FROM catalog"), 0);
    assert_eq!(
        q1::<i64>(&c, "SELECT count(*) FROM optin WHERE enabled = 1"),
        2
    );
    assert!(bin_version(&root).is_none());
    // Running it again is the resume.
    assert_eq!(aq_of(&lab, VERSION, &["activate", VERSION]).code, 0);
}

/// Two initiators: while the release-built activation holds `activation.lock` at each step, the
/// shipped `aq activate` exits 9 and a shipped window waits read-only, then takes over normally.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_second_initiator_exits_9_and_window_waits() {
    let lab = seeded();
    install(&lab, VERSION);
    let root = lab.cfg.root.clone();
    for point in ["A1", "A2", "A3", "A4", "A5", "A6", "A7"] {
        let h = Held::start(activation_request(&root, VERSION), point, Value::Null);
        let j = journal(&root).unwrap();
        let o = aq_of(&lab, VERSION, &["activate", VERSION]);
        assert_eq!(o.code, 9, "{point}: {} {}", o.stdout, o.stderr);
        aq(&lab, &["pick", "codex"]).error(7);
        assert_eq!(
            journal(&root).unwrap().owner,
            j.owner,
            "{point}: owner unchanged"
        );
        if point == "A3" {
            // A shipped window started now waits read-only and does not take the journal.
            let mut g = Proc(
                Command::new(release_dir().join("aq-gui.exe"))
                    .envs(lab.env())
                    .spawn()
                    .unwrap(),
            );
            std::thread::sleep(Duration::from_secs(3));
            assert!(
                g.0.try_wait().unwrap().is_none(),
                "the window is still open"
            );
            assert_eq!(journal(&root).unwrap().owner, j.owner);
            assert_eq!(h.finish(Value::Null)["ok"], "done");
            // After the activation, the window becomes the writer and reads.
            let before: i64 = q1(&db(&root), "SELECT count(*) FROM log");
            wait_until("the window to read", 60, || {
                q1::<i64>(&db(&root), "SELECT count(*) FROM log") > before
            });
            g.0.kill().unwrap();
            let _ = g.0.wait();
        } else {
            assert_eq!(h.finish(Value::Null)["ok"], "done", "{point}");
        }
        let (_w, s) = lab.writer();
        opt_in(&s);
    }
}

/// Same-major rollback needs no restore; another major opens read-only (`aq read` works,
/// `pick` and `read --refresh` exit 7). A non-terminal action blocks the shipped activation
/// (exit 8) until blocked mode resolves it.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_blocked_action_gate_and_cross_major() {
    use aq_store::actions::Claim;
    let lab = seeded();
    install(&lab, VERSION);
    let root = lab.cfg.root.clone();
    {
        let (_w, s) = lab.writer();
        let claim = Claim {
            id: "w1".into(),
            unit: "codex-acc1".into(),
            grp: "".into(),
            identity: "codex:user-0001:acct-0001".into(),
            generation: 1,
            binary_id: Some("codex.exe|1|1".into()),
            cli_version: Some("0.179.0".into()),
            observed: None,
            correlation_id: None,
        };
        s.claim_wake(&claim, aq_store::now_epoch()).unwrap();
    }
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 8, "{} {}", o.stdout, o.stderr);
    assert!(o.stdout.contains("not terminal"), "{}", o.stdout);
    // Blocked mode (what the window offers): the restart rules, then the user resumes.
    {
        let now = aq_store::now_epoch();
        let b = aq_store::activation::BlockedMode::take_over(&root, now, now).unwrap();
        b.apply_restart_rules(now).unwrap();
    }
    let o = aq_of(&lab, VERSION, &["activate", VERSION]);
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert_eq!(
        q1::<String>(&db(&root), "SELECT state FROM action WHERE id = 'w1'"),
        "aborted"
    );

    // Another major: read-only.
    {
        let c = Connection::open(root.state_db()).unwrap();
        c.pragma_update(None, "user_version", 200).unwrap();
    }
    let d = aq(&lab, &["read"]).json();
    assert_eq!(d["recoveryState"], "schema_unsupported");
    aq(&lab, &["read", "--refresh"]).error(7);
    aq(&lab, &["pick", "codex"]).error(7);
}

// --- T53, T57 on the shipped programs -------------------------------------------------------

/// A data root with a backup K; with `damage`, its `state.db` then fails its integrity check.
fn lost_state(lab: &Lab, damage: bool) -> String {
    let root = &lab.cfg.root;
    {
        let (_w, s) = lab.writer();
        s.backup(aq_store::now_epoch()).unwrap();
    }
    let backup = aq_store::backup::list_backups(&root.backups_dir())
        .unwrap()
        .last()
        .unwrap()
        .clone();
    if !damage {
        return backup;
    }
    let mut bytes = std::fs::read(root.state_db()).unwrap();
    let n = bytes.len();
    for b in &mut bytes[n / 2..n / 2 + 4096.min(n / 2)] {
        *b = 0x5a;
    }
    std::fs::write(root.state_db(), bytes).unwrap();
    backup
}

/// The release-built recovery killed inside R7a; the shipped window resumes it on its own, from
/// the recorded choice, to R10. While it is not done, the shipped `aq` keeps every gate closed,
/// and a second initiator gets exit 9 at every step.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t53_release_killed_recovery_resumed_by_the_shipped_window() {
    let lab = seeded();
    install(&lab, VERSION);
    let root = lab.cfg.root.clone();
    let backup = lost_state(&lab, false);
    let choice = merge_forward(&backup);

    for point in ["R1", "R2", "R3", "R4", "R5", "R6", "R7a", "R7b", "R8", "R9"] {
        let h = Held::start(recovery_request(&root), point, choice.clone());
        assert_eq!(
            aq_of(&lab, VERSION, &["activate", VERSION]).code,
            9,
            "{point}"
        );
        aq(&lab, &["pick", "codex"]).error(7);
        aq(&lab, &["read", "--refresh"]).error(7);
        assert_eq!(
            aq(&lab, &["read"]).json()["recoveryState"],
            "recovery_required",
            "{point}"
        );
        h.kill();
        if point == "R9" {
            break;
        }
    }
    // Killed after R9: still not done.
    assert!(!journal(&root).unwrap().is_done());

    let mut g = Proc(
        Command::new(release_dir().join("aq-gui.exe"))
            .envs(lab.env())
            .spawn()
            .unwrap(),
    );
    wait_until("the window to finish the recovery", 60, || {
        journal(&root).is_some_and(|j| j.is_done())
    });
    assert!(g.0.try_wait().unwrap().is_none());
    g.0.kill().unwrap();
    let _ = g.0.wait();
    let j = journal(&root).unwrap();
    assert_eq!(j.choice.unwrap().backup.as_deref(), Some(backup.as_str()));
    assert_eq!(aq(&lab, &["read"]).json()["recoveryState"], "ok");
    assert_suspended(&root);
}

/// T57 with real processes: a blocked recovery is left by Try again in a release-built process;
/// a second process at that moment gets exit 9 from the shipped `aq activate`.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t57_release_try_again_and_second_process() {
    let lab = seeded();
    let root = lab.cfg.root.clone();
    install(&lab, VERSION);
    let backup = lost_state(&lab, false);
    // Block R3: a live `-shm` appears after the manifest.
    let mut h = Held::start(recovery_request(&root), "R2", merge_forward(&backup));
    std::fs::write(root.state_shm(), b"written by someone else").unwrap();
    let r = {
        h.say(&json!("go"));
        loop {
            let v = h.next();
            if let Some(r) = v.get("result") {
                break r.clone();
            }
            h.say(&json!("go"));
        }
    };
    assert_eq!(r["ok"], "blocked", "{r}");
    aq(&lab, &["pick", "codex"]).error(7);
    let d = aq(&lab, &["read"]).json();
    assert_eq!(d["recoveryState"], "recovery_required");
    assert!(
        d["units"]
            .as_array()
            .unwrap()
            .iter()
            .all(|u| u["fresh"] == false)
    );
    // The cause is still there: Try again blocks again.
    let mut req = recovery_request(&root);
    req["op"] = json!("leave");
    req["leave"] = json!("try_again");
    let h = Held::start(req.clone(), "D20:published", merge_forward(&backup));
    assert_eq!(aq_of(&lab, VERSION, &["activate", VERSION]).code, 9);
    let r = h.finish(merge_forward(&backup));
    assert_eq!(r["ok"], "blocked", "{r}");
    // The user moves the file away; Try again reaches R10 with the same recovery.
    let id = journal(&root).unwrap().recovery_id;
    std::fs::rename(root.state_shm(), lab.dir.join("moved-away.shm")).unwrap();
    // D26: the shipped `aq pick` and `aq read` above read the state immutable while the
    // recovery was open; they made no `-wal` that R4 would block on.
    assert!(!root.path().join("state.db-wal").exists());
    let h = Held::start(req, "D20:published", merge_forward(&backup));
    let r = h.finish(merge_forward(&backup));
    assert_eq!(r["ok"], "done", "{r}");
    let j = journal(&root).unwrap();
    assert_eq!(j.recovery_id, id);
    assert_eq!(j.retries.len(), 2);
    assert_eq!(aq(&lab, &["read"]).json()["recoveryState"], "ok");
}

/// M8 finding, on the shipped programs: a damaged `state.db` that passes R5 as readable-partial
/// blocks R7a (it used to fail and leave every gate closed); Try again with K alone finishes.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t57_release_damaged_state_blocks_r7a_then_backup_only() {
    let lab = seeded();
    let root = lab.cfg.root.clone();
    let backup = lost_state(&lab, true);
    let h = Held::start(recovery_request(&root), "R1", merge_forward(&backup));
    let r = h.finish(merge_forward(&backup));
    assert_eq!(r["ok"], "blocked", "{r}");
    assert!(
        r["reason"]
            .as_str()
            .unwrap()
            .contains("could not be read during the merge")
    );
    aq(&lab, &["pick", "codex"]).error(7);
    let mut req = recovery_request(&root);
    req["op"] = json!("leave");
    req["leave"] = json!("try_again");
    let only_k = json!({ "branch": "b", "backup": backup });
    let h = Held::start(req, "D20:published", only_k.clone());
    assert_eq!(h.finish(only_k)["ok"], "done");
    assert_eq!(aq(&lab, &["read"]).json()["recoveryState"], "ok");
    assert_suspended(&root);
}

// --- Installer (install.cmd in the package) ------------------------------------------------

/// Runs the package's `install.cmd` for `lab`'s data root, with no shortcut and no window.
fn install_cmd(lab: &Lab, package: &Path) -> Out {
    let o = Command::new("cmd")
        .arg("/c")
        .arg(package.join("install.cmd"))
        .arg("-DataRoot")
        .arg(lab.cfg.root.path())
        .args(["-NoShortcut", "-NoLaunch"])
        .envs(lab.env())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// T48 by the installer: `install.cmd` copies the package to `versions\<v>\` and runs the
/// activation procedure with that copy's `aq.exe`. Running it again changes nothing; with the
/// shipped window open from `bin\`, the activation asks the window to close and finishes.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_install_cmd_installs_and_runs_again() {
    let lab = Lab::new();
    let root = lab.cfg.root.clone();
    let o = install_cmd(&lab, &release_dir());
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert!(
        o.stdout
            .contains(&format!("Installed: AI Quota {VERSION} is active.")),
        "{}",
        o.stdout
    );
    assert_eq!(bin_version(&root).as_deref(), Some(VERSION));
    assert!(journal(&root).unwrap().is_done());
    for f in [
        "aq.exe",
        "aq-gui.exe",
        "codex.exe",
        "capability-matrix.json",
        "SHA256SUMS",
        "install.cmd",
        "uninstall.cmd",
    ] {
        assert!(root.versions_dir().join(VERSION).join(f).is_file(), "{f}");
    }
    assert_eq!(aq(&lab, &["read"]).json()["recoveryState"], "ok");

    // Again: harmless.
    let o = install_cmd(&lab, &release_dir());
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);

    // Again with the shipped window open from bin\: it is asked to close (quiesce).
    let mut g = Proc(
        Command::new(root.bin_dir().join("aq-gui.exe"))
            .envs(lab.env())
            .spawn()
            .unwrap(),
    );
    wait_until("the window to take the writer lock", 60, || {
        WriterLock::try_acquire(&root, 1).is_err()
    });
    let o = install_cmd(&lab, &release_dir());
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    wait_until("the window to close", 30, || {
        matches!(g.0.try_wait(), Ok(Some(_)))
    });
    assert!(journal(&root).unwrap().is_done());
}

/// T25/T48: a package whose files do not match SHA256SUMS is refused before anything is copied.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_install_cmd_refuses_a_damaged_package() {
    let lab = Lab::new();
    let pkg = lab.dir.join("package");
    std::fs::create_dir_all(&pkg).unwrap();
    for e in std::fs::read_dir(release_dir()).unwrap() {
        let p = e.unwrap().path();
        std::fs::copy(&p, pkg.join(p.file_name().unwrap())).unwrap();
    }
    let gui = pkg.join("aq-gui.exe");
    let mut bytes = std::fs::read(&gui).unwrap();
    let n = bytes.len() / 2;
    bytes[n] ^= 0xff;
    std::fs::write(&gui, bytes).unwrap();
    let o = install_cmd(&lab, &pkg);
    assert_eq!(o.code, 2, "{} {}", o.stdout, o.stderr);
    assert!(
        o.stdout.contains("aq-gui.exe does not match SHA256SUMS"),
        "{}",
        o.stdout
    );
    assert!(!lab.cfg.root.versions_dir().exists());
    assert!(journal(&lab.cfg.root).is_none());
}

// --- D47: the shim in the package, and the uninstaller ----------------------------------------

/// The package's `uninstall.cmd` (or the installed copy in `bin\`) for `lab`'s data root.
fn uninstall_cmd(lab: &Lab, script: &Path) -> Out {
    let o = Command::new("cmd")
        .arg("/c")
        .arg(script)
        .arg("-DataRoot")
        .arg(lab.cfg.root.path())
        .args(["-NoShortcut", "-Yes"])
        .envs(lab.env())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// T36 on the release package (D47): the package lists `codex.exe` in SHA256SUMS; the installer
/// puts it in `bin\` and does not touch the User PATH; the installed `codex.exe` is the shim; the
/// uninstaller runs `aq shim disable` first and removes `bin\` and `versions\`, keeping the data.
///
/// The release `aq.exe` writes the real User PATH, so the shim is never enabled here: the data root
/// is a temporary folder that is not in the User PATH, and `aq shim disable` finds nothing to
/// remove. The real User PATH is only read, before and after, and compared (never printed). The
/// enable-then-uninstall round trip runs on a debug build in `d47_install_uninstall.rs`.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t36_release_package_ships_the_shim_and_uninstall_keeps_the_user_path() {
    use aq_shim::path_entry::{PathStore, Registry};
    let sums = std::fs::read_to_string(release_dir().join("SHA256SUMS")).unwrap();
    for f in ["codex.exe", "uninstall.cmd"] {
        assert!(sums.lines().any(|l| l.ends_with(&format!("  {f}"))), "{f}");
    }
    let before = Registry::user_path().read().unwrap();

    let lab = Lab::new();
    let root = lab.cfg.root.clone();
    let o = install_cmd(&lab, &release_dir());
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert!(root.bin_dir().join("codex.exe").is_file());
    assert!(
        Registry::user_path().read().unwrap() == before,
        "install changed the User PATH"
    );

    // The installed codex.exe is the shim: with no real codex stored it says so and exits 127.
    let shim = Command::new(root.bin_dir().join("codex.exe"))
        .arg("--version")
        .envs(lab.env())
        .output()
        .unwrap();
    assert_eq!(shim.status.code(), Some(127));
    assert!(shim.stdout.is_empty());
    assert!(String::from_utf8_lossy(&shim.stderr).starts_with("aq: "));

    // The window's switch (D40) is available: the shim is present in bin\.
    let st = run(
        &root.bin_dir().join("aq.exe"),
        &lab,
        &["shim", "status"],
        None,
    );
    assert_eq!(st.code, 0, "{}", st.stderr);
    assert!(st.stdout.contains("shim present: yes"), "{}", st.stdout);
    assert!(st.stdout.contains("first in PATH: no"), "{}", st.stdout);

    let u = uninstall_cmd(&lab, &root.bin_dir().join("uninstall.cmd"));
    assert_eq!(u.code, 0, "{} {}", u.stdout, u.stderr);
    assert!(
        u.stdout
            .contains("The shim was not in the User PATH; nothing changed."),
        "{}",
        u.stdout
    );
    assert!(u.stdout.contains("Uninstalled: AI Quota."), "{}", u.stdout);
    assert!(!root.bin_dir().exists());
    assert!(!root.versions_dir().exists());
    assert!(root.state_db().is_file(), "the data is kept");
    assert!(
        Registry::user_path().read().unwrap() == before,
        "uninstall changed the User PATH"
    );
}

/// The v0.2.0 package (`AQ_PREVIOUS_RELEASE_DIR`, the released zip extracted).
fn previous_release_dir() -> PathBuf {
    PathBuf::from(
        std::env::var_os("AQ_PREVIOUS_RELEASE_DIR")
            .expect("AQ_PREVIOUS_RELEASE_DIR: the v0.2.0 package folder"),
    )
}

/// v0.2.1 over v0.2.0 (PLAN §7.5, D77): install the v0.2.0 package with its own `install.cmd`,
/// then this package's. The data is kept and automation stays suspended (OD-3). There is no way
/// back: both `aq.exe` refuse `activate 0.2.0` with exit 7 and change nothing.
#[test]
#[ignore = "M8 end to end on the release package: scripts/m8-e2e.ps1"]
fn t48_release_upgrade_from_the_v0_2_0_package_and_no_way_back() {
    let lab = seeded();
    let root = lab.cfg.root.clone();
    // The state as v0.2.0 writes it.
    {
        let c = Connection::open(root.state_db()).unwrap();
        c.execute("UPDATE meta SET min_writer_minor = 0", [])
            .unwrap();
        c.pragma_update(None, "user_version", 100).unwrap();
    }
    let units = |v: &str| {
        aq_of(&lab, v, &["read", "--refresh", "--provider", "codex"]).json()["units"]
            .as_array()
            .unwrap()
            .len()
    };

    let o = install_cmd(&lab, &previous_release_dir());
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert_eq!(bin_version(&root).as_deref(), Some("0.2.0"));
    // The two managed accounts and the default login.
    let n = units("0.2.0");
    assert_eq!(n, 3);

    let o = install_cmd(&lab, &release_dir());
    assert_eq!(o.code, 0, "{} {}", o.stdout, o.stderr);
    assert!(
        o.stdout
            .contains(&format!("Installed: AI Quota {VERSION} is active.")),
        "{}",
        o.stdout
    );
    assert_eq!(bin_version(&root).as_deref(), Some(VERSION));
    assert!(journal(&root).unwrap().is_done());
    assert!(root.bin_dir().join("codex.exe").is_file());
    assert_eq!(q1::<i64>(&db(&root), "PRAGMA user_version"), 101);
    assert_eq!(
        q1::<i64>(&db(&root), "SELECT min_writer_minor FROM meta"),
        1
    );
    assert_suspended(&root);
    assert_eq!(units(VERSION), n);
    let st = aq_of(&lab, VERSION, &["shim", "status"]);
    assert_eq!(st.code, 0, "{}", st.stderr);
    assert!(st.stdout.contains("shim present: yes"), "{}", st.stdout);
    assert!(st.stdout.contains("first in PATH: no"), "{}", st.stdout);

    let before = std::fs::read(root.activation_json()).unwrap();
    for aq_exe in [VERSION, "0.2.0"] {
        let o = aq_of(&lab, aq_exe, &["activate", "0.2.0"]);
        assert_eq!(o.code, 7, "{aq_exe}: {} {}", o.stdout, o.stderr);
        assert_eq!(std::fs::read(root.activation_json()).unwrap(), before);
        assert_eq!(bin_version(&root).as_deref(), Some(VERSION), "{aq_exe}");
    }
    assert_eq!(units(VERSION), n);
}
