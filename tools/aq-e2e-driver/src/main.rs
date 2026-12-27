//! `aq-e2e-driver <request.json>`: one activation or recovery run of `aq-store`, built in the
//! release profile, in a process of its own (PLAN M8: T48, T51, T53 and T57 end to end).
//!
//! It is never shipped and the shipped programs carry no test seam: this driver links the same
//! library code and adds the seam on its side of the [`Hooks`] trait.
//!
//! Protocol, one JSON document per line:
//! - at every numbered point the driver writes `{"at":"<point>"}` and waits for a line:
//!   `"go"` continues, `"diskfull"` makes that point fail with a full-disk error. The test
//!   kills the process to model a crash there: the OS ends it at once and releases its locks;
//!   nothing is unwound or flushed;
//! - when the activation signals the GUI to exit (step 2), the driver signals the real named
//!   event, writes `{"quiesce":true}` and waits for `"go"`;
//! - at R6 it writes `{"choose":{"classification":…,"backups":[…]}}` and waits for one line
//!   holding the `Choice`;
//! - at the end it writes `{"result":…}` and exits 0, or 9 when `activation.lock` was busy.
//!
//! Every path comes from the request: the test's temporary data root, never the real one.

use aq_store::activation::{self, Migration, NamedEventQuiesce, Quiesce};
use aq_store::hooks::Hooks;
use aq_store::journal::{Choice, Classification};
use aq_store::recovery::{self, Chooser, Leave};
use aq_store::{DataRoot, Error, SchemaVersion};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::time::Duration;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    /// `recover`, `leave` or `activate`.
    op: String,
    root: String,
    owner: i64,
    now: i64,
    /// `leave`: `try_again`, `start_over`, `rebuild` or `without_lost`.
    leave: Option<String>,
    publication_wait_ms: Option<u64>,
    writer_wait_ms: Option<u64>,
    quiesce_wait_ms: Option<u64>,
    /// `activate`.
    from: Option<String>,
    to: Option<String>,
    target_schema: Option<(u32, u32)>,
    /// `activate`: the schema of the build that is standing in, when it is not this one (T24).
    build_schema: Option<(u32, u32)>,
    /// `activate`: the migrations of the build that is standing in (T24).
    #[serde(default)]
    migrations: Vec<MigrationReq>,
}

#[derive(Deserialize)]
struct MigrationReq {
    from: (u32, u32),
    to: (u32, u32),
    sql: String,
}

fn send(v: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn reply() -> String {
    let mut line = String::new();
    // End of input: the test is gone. Stop here, as a crash would.
    if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
        std::process::exit(101);
    }
    line.trim().to_string()
}

struct Pause;

impl Hooks for Pause {
    fn at(&self, point: &str) -> aq_store::Result<()> {
        send(json!({ "at": point }));
        match serde_json::from_str::<String>(&reply()).as_deref() {
            Ok("go") => Ok(()),
            Ok("diskfull") => Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::StorageFull,
                "e2e: disk full",
            ))),
            other => panic!("unexpected reply {other:?}"),
        }
    }
}

struct AskQuiesce;

impl Quiesce for AskQuiesce {
    fn signal_exit(&self, root: &DataRoot) {
        NamedEventQuiesce.signal_exit(root);
        send(json!({ "quiesce": true }));
        let _ = reply();
    }
}

struct AskChoice;

impl Chooser for AskChoice {
    fn choose(&self, classification: Classification, backups: &[String]) -> Choice {
        send(json!({ "choose": { "classification": classification, "backups": backups } }));
        serde_json::from_str(&reply()).expect("a Choice")
    }
}

fn err_doc(e: &Error) -> Value {
    let kind = match e {
        Error::ActivationBusy => "activation_busy",
        Error::WriterBusy => "writer_busy",
        Error::AdmissionTimeout => "admission_timeout",
        e if e.is_storage_full() => "storage_full",
        Error::Journal(_) => "journal",
        Error::ReadOnly(_) => "read_only",
        Error::Refused(_) => "refused",
        _ => "other",
    };
    json!({ "err": kind, "msg": e.to_string() })
}

fn ms(v: Option<u64>, d: Duration) -> Duration {
    v.map_or(d, Duration::from_millis)
}

fn main() {
    let arg = std::env::args()
        .nth(1)
        .expect("usage: aq-e2e-driver <request.json>");
    let req: Request = serde_json::from_str(&arg).expect("request");
    let root = DataRoot::new(&req.root).expect("data root");
    let result = match req.op.as_str() {
        "recover" | "leave" => {
            let mut env = recovery::Env::new(&Pause, &AskChoice);
            env.publication_wait = ms(req.publication_wait_ms, env.publication_wait);
            env.writer_wait = ms(req.writer_wait_ms, env.writer_wait);
            let r = match req.leave.as_deref() {
                None => recovery::run(&root, req.owner, req.now, None, &env),
                Some(how) => {
                    let how = match how {
                        "try_again" => Leave::TryAgain,
                        "start_over" => Leave::StartOver,
                        "rebuild" => Leave::Rebuild,
                        "without_lost" => Leave::WithoutLost,
                        other => panic!("leave {other}"),
                    };
                    recovery::leave_blocked(&root, req.owner, req.now, None, &env, how)
                }
            };
            match r {
                Ok(recovery::Outcome::Done { history_complete }) => {
                    json!({ "ok": "done", "historyComplete": history_complete })
                }
                Ok(recovery::Outcome::Blocked(why)) => json!({ "ok": "blocked", "reason": why }),
                Err(e) => err_doc(&e),
            }
        }
        "activate" => {
            let migrations: &'static [Migration] = Box::leak(
                req.migrations
                    .iter()
                    .map(|m| Migration {
                        from: SchemaVersion {
                            major: m.from.0,
                            minor: m.from.1,
                        },
                        to: SchemaVersion {
                            major: m.to.0,
                            minor: m.to.1,
                        },
                        sql: Box::leak(m.sql.clone().into_boxed_str()),
                    })
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
            );
            let mut env = activation::Env::new(&AskQuiesce, &Pause);
            env.publication_wait = ms(req.publication_wait_ms, env.publication_wait);
            env.quiesce_wait = ms(req.quiesce_wait_ms, env.quiesce_wait);
            if !req.migrations.is_empty() {
                env.migrations = migrations;
            }
            if let Some((major, minor)) = req.build_schema {
                env.build = SchemaVersion { major, minor };
            }
            let (major, minor) = req
                .target_schema
                .unwrap_or((aq_store::BUILD_SCHEMA.major, aq_store::BUILD_SCHEMA.minor));
            let r = activation::activate(
                &root,
                &activation::Request {
                    from: req.from.as_deref().unwrap_or("0.1.0"),
                    to: req.to.as_deref().expect("to"),
                    target_schema: SchemaVersion { major, minor },
                    owner: req.owner,
                    now: req.now,
                },
                &env,
            );
            match r {
                Ok(activation::Outcome::Done) => json!({ "ok": "done" }),
                Ok(activation::Outcome::Blocked(why)) => json!({ "ok": "blocked", "reason": why }),
                Err(e) => err_doc(&e),
            }
        }
        other => panic!("op {other}"),
    };
    let busy = result["err"] == "activation_busy";
    send(json!({ "result": result }));
    std::process::exit(if busy { 9 } else { 0 });
}
