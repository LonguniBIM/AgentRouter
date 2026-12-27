//! Runs activation and recovery either in this process (the default) or, when
//! `AQ_E2E_DRIVER` names the release-built `aq-e2e-driver.exe`, end to end in a process of its
//! own (PLAN M8: T48, T51, T53 and T57 on the release build).
//!
//! End to end, the driver stops at every numbered point and this process runs the test's own
//! hook there while the driver waits. A hook that returns a crash makes this process **kill**
//! the driver (`TerminateProcess`): nothing in it is unwound or flushed, and the OS releases its
//! locks. A full-disk hook is passed back to the driver, which fails that point itself. A hook
//! that starts a second initiator or an admission does so from this process, so the two really
//! are two processes. Quiesce and the R6 choice are answered here in the same way.

use aq_store::activation;
use aq_store::recovery::{self, Leave};
use aq_store::{DataRoot, Error, Result};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};

pub fn driver() -> Option<PathBuf> {
    std::env::var_os("AQ_E2E_DRIVER")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Kills the driver if the test fails while it waits.
struct Driven(Child);
impl Drop for Driven {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn say(stdin: &mut ChildStdin, v: Value) {
    writeln!(stdin, "{v}").expect("driver stdin");
    stdin.flush().expect("driver stdin");
}

fn error_of(v: &Value) -> Error {
    let msg = v["msg"].as_str().unwrap_or_default().to_string();
    match v["err"].as_str().unwrap_or_default() {
        "activation_busy" => Error::ActivationBusy,
        "writer_busy" => Error::WriterBusy,
        "admission_timeout" => Error::AdmissionTimeout,
        "storage_full" => Error::Io(std::io::Error::new(std::io::ErrorKind::StorageFull, msg)),
        "journal" => Error::Journal(msg),
        "read_only" => Error::ReadOnly(msg),
        "refused" => Error::Refused(msg),
        _ => Error::Invalid(format!("e2e: {msg}")),
    }
}

/// One driver run. `on_quiesce` and `on_choose` answer the driver's questions.
fn drive(
    exe: &PathBuf,
    request: Value,
    hooks: &dyn aq_store::hooks::Hooks,
    on_quiesce: &dyn Fn(),
    on_choose: &dyn Fn(&Value) -> Value,
) -> Result<Value> {
    let child = Command::new(exe)
        .arg(request.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start aq-e2e-driver");
    let mut d = Driven(child);
    let mut stdin = d.0.stdin.take().unwrap();
    let out = BufReader::new(d.0.stdout.take().unwrap());
    for line in out.lines() {
        let v: Value = serde_json::from_str(&line.expect("driver stdout")).expect("driver JSON");
        if let Some(p) = v["at"].as_str() {
            match hooks.at(p) {
                Ok(()) => say(&mut stdin, json!("go")),
                Err(e) if e.is_storage_full() => say(&mut stdin, json!("diskfull")),
                Err(e) => {
                    // A crash at this point: end the process from outside, at once.
                    d.0.kill().expect("kill the driver");
                    d.0.wait().expect("driver exit");
                    return Err(e);
                }
            }
        } else if v.get("quiesce").is_some() {
            on_quiesce();
            say(&mut stdin, json!("go"));
        } else if let Some(c) = v.get("choose") {
            say(&mut stdin, on_choose(c));
        } else if let Some(r) = v.get("result") {
            let r = r.clone();
            let status = d.0.wait().expect("driver exit");
            let busy = r["err"] == "activation_busy";
            assert_eq!(status.code(), Some(if busy { 9 } else { 0 }), "{r}");
            return if r.get("err").is_some() {
                Err(error_of(&r))
            } else {
                Ok(r)
            };
        }
    }
    panic!("the driver stopped without a result")
}

/// The `aq-e2e-driver.exe` that was built from the source of the real v0.2.0 (packaged T62).
pub fn old_driver() -> Option<PathBuf> {
    std::env::var_os("AQ_PREVIOUS_DRIVER")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// A run of the real v0.2.0 code. `on_choose` answers its R6.
pub fn old_run(
    exe: &PathBuf,
    request: Value,
    hooks: &dyn aq_store::hooks::Hooks,
    on_choose: &dyn Fn(&Value) -> Value,
) -> Result<Value> {
    drive(exe, request, hooks, &|| {}, on_choose)
}

fn ms(d: std::time::Duration) -> u64 {
    d.as_millis() as u64
}

fn recovery_outcome(v: Value) -> recovery::Outcome {
    match v["ok"].as_str() {
        Some("done") => recovery::Outcome::Done {
            history_complete: v["historyComplete"].as_bool().unwrap(),
        },
        _ => recovery::Outcome::Blocked(v["reason"].as_str().unwrap_or_default().into()),
    }
}

fn recover(
    root: &DataRoot,
    owner: i64,
    now: i64,
    env: &recovery::Env<'_>,
    leave: Option<Leave>,
) -> Result<recovery::Outcome> {
    // The test-only flags of `aq-store` do not exist in a release build.
    let in_process = env.hooks.skip_preload_check().is_some();
    let Some(exe) = driver().filter(|_| !in_process) else {
        return match leave {
            None => recovery::run(root, owner, now, None, env),
            Some(how) => recovery::leave_blocked(root, owner, now, None, env, how),
        };
    };
    let request = json!({
        "op": if leave.is_some() { "leave" } else { "recover" },
        "root": root.path(),
        "owner": owner,
        "now": now,
        "leave": leave.map(|l| match l { Leave::TryAgain => "try_again", Leave::StartOver => "start_over", Leave::Rebuild => "rebuild", Leave::WithoutLost => "without_lost" }),
        "publicationWaitMs": ms(env.publication_wait),
        "writerWaitMs": ms(env.writer_wait),
    });
    let choose = |c: &Value| {
        let classification = serde_json::from_value(c["classification"].clone()).unwrap();
        let backups: Vec<String> = serde_json::from_value(c["backups"].clone()).unwrap();
        serde_json::to_value(env.chooser.choose(classification, &backups)).unwrap()
    };
    drive(&exe, request, env.hooks, &|| {}, &choose).map(recovery_outcome)
}

/// [`recovery::run`] with no writer lock held by the caller.
pub fn recovery_run(
    root: &DataRoot,
    owner: i64,
    now: i64,
    env: &recovery::Env<'_>,
) -> Result<recovery::Outcome> {
    recover(root, owner, now, env, None)
}

/// [`recovery::leave_blocked`] with no writer lock held by the caller.
pub fn recovery_leave(
    root: &DataRoot,
    owner: i64,
    now: i64,
    env: &recovery::Env<'_>,
    how: Leave,
) -> Result<recovery::Outcome> {
    recover(root, owner, now, env, Some(how))
}

/// [`activation::activate`].
pub fn activate(
    root: &DataRoot,
    req: &activation::Request<'_>,
    env: &activation::Env<'_>,
) -> Result<activation::Outcome> {
    let Some(exe) = driver() else {
        return activation::activate(root, req, env);
    };
    let migrations: Vec<Value> = env
        .migrations
        .iter()
        .map(|m| {
            json!({
                "from": [m.from.major, m.from.minor],
                "to": [m.to.major, m.to.minor],
                "sql": m.sql,
            })
        })
        .collect();
    let request = json!({
        "op": "activate",
        "root": root.path(),
        "owner": req.owner,
        "now": req.now,
        "from": req.from,
        "to": req.to,
        "targetSchema": [req.target_schema.major, req.target_schema.minor],
        "publicationWaitMs": ms(env.publication_wait),
        "quiesceWaitMs": ms(env.quiesce_wait),
        "migrations": migrations,
    });
    let v = drive(
        &exe,
        request,
        env.hooks,
        &|| env.quiesce.signal_exit(root),
        &|_| unreachable!("activation asks no choice"),
    )?;
    Ok(match v["ok"].as_str() {
        Some("done") => activation::Outcome::Done,
        _ => activation::Outcome::Blocked(v["reason"].as_str().unwrap_or_default().into()),
    })
}
