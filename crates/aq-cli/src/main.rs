//! `aq`: `read`, `pick`, `plan` (SPEC §6.5, JSON) and `activate` (§6.7, plain text).
//!
//! Success prints one JSON document on stdout. A failure prints nothing on stdout, one JSON
//! error document on stderr, and exits non-zero.

use aq_app::config::Config;
use aq_app::docs;
use aq_app::model::{LearnCache, Model, parse_provider};
use aq_app::runtime::{Runtime, now_epoch};
use aq_core::contract::{ACTIVATE_BLOCKED, ExitCode, stderr_bytes, stdout_bytes};
use aq_core::model::Provider;
use aq_store::hooks::NoHooks;
use aq_store::journal::{Journal, JournalKind};
use aq_store::lock::WriterLock;
use aq_store::settings::Settings;
use aq_store::store::{Access, ReadOnlyReason};
use aq_store::{BUILD_SCHEMA, Error, OpenOutcome, Store};
use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

struct Failure(ExitCode, String);

type Run = Result<Vec<u8>, Failure>;

fn fail<T>(code: ExitCode, msg: impl Into<String>) -> Result<T, Failure> {
    Err(Failure(code, msg.into()))
}

/// Store errors may hold paths; the document says only that it was internal.
fn internal(e: Error) -> Failure {
    let _ = e;
    Failure(ExitCode::Internal, "internal error".into())
}

fn unavailable(why: &str) -> Failure {
    Failure(
        ExitCode::StateUnavailable,
        format!("state not available: {why}"),
    )
}

#[derive(Default)]
struct Args {
    provider: Option<Provider>,
    refresh: bool,
    all: bool,
}

fn parse(args: &[String], refresh: bool, provider: bool) -> Result<Args, Failure> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => {}
            "--refresh" if refresh => a.refresh = true,
            "--all" if refresh => a.all = true,
            "--provider" if provider => {
                let v = it.next().map(String::as_str);
                a.provider = v.and_then(parse_provider);
                if a.provider.is_none() {
                    return fail(ExitCode::Usage, "--provider needs codex or antigravity");
                }
            }
            other => return fail(ExitCode::Usage, format!("unknown argument: {other}")),
        }
    }
    Ok(a)
}

/// §6.7 *A 1.0 state is never used by v0.2.1*.
const NOT_ACTIVATED: &str = concat!(
    "the update is not activated; run `aq activate ",
    env!("CARGO_PKG_VERSION"),
    "`"
);

/// What a reader finds.
struct Reader {
    /// `None`: a clean install without a database.
    store: Option<Store>,
    model: Model,
    /// `ok`, or why nothing may be decided.
    state: String,
}

impl Reader {
    fn open(cfg: &Config) -> Result<Reader, Failure> {
        let mut state = "ok".to_string();
        match Journal::read(&cfg.root) {
            Ok(Some(j)) if !j.is_done() => {
                state = match j.kind.what {
                    JournalKind::Recovery => "recovery_required",
                    JournalKind::Activation => "activation_pending",
                }
                .into();
            }
            Ok(_) => {}
            Err(_) => state = "activation_pending".into(),
        }
        let store = match Store::open_reader(&cfg.root, BUILD_SCHEMA) {
            Ok(s) => s,
            Err(_) => {
                if cfg.root.state_db().exists() || cfg.root.shows_earlier_use() {
                    state = "recovery_required".into();
                }
                return Ok(Reader {
                    store: None,
                    model: Model {
                        recovery_ok: state == "ok",
                        ..Model::default()
                    },
                    state,
                });
            }
        };
        if matches!(
            store.access(),
            Access::ReadOnly(ReadOnlyReason::OtherMajor { .. })
        ) {
            state = "schema_unsupported".into();
        } else if state == "ok" && store.found_schema() < BUILD_SCHEMA {
            // §6.7: the update was not activated; this build does not use such a state.
            state = "activation_pending".into();
        }
        let loaded = Model::load(
            &store,
            now_epoch(),
            &mut LearnCache::default(),
            &HashMap::new(),
        );
        let mut model = match loaded {
            Ok(m) => m,
            // Another major may have other tables; a damaged file cannot be read at all.
            Err(_) => {
                if state == "ok" {
                    state = "recovery_required".into();
                }
                Model::default()
            }
        };
        if state == "ok" && !model.recovery_ok {
            state = "recovery_required".into();
        }
        model.recovery_ok = state == "ok";
        Ok(Reader {
            store: Some(store),
            model,
            state,
        })
    }

    fn gate(&self) -> Result<(), Failure> {
        match self.state.as_str() {
            "ok" => Ok(()),
            "schema_unsupported" => Err(unavailable("written by another version")),
            "activation_pending" => Err(unavailable(
                match self.store.as_ref().map(Store::found_schema) {
                    Some(v) if v < BUILD_SCHEMA => NOT_ACTIVATED,
                    _ => "activation not finished",
                },
            )),
            _ => Err(unavailable("recovery required")),
        }
    }
}

fn settings(cfg: &Config) -> Settings {
    match Settings::load(&cfg.root) {
        Ok(s) => s.settings(),
        Err(_) => {
            eprintln!("warning: settings.json was not read; defaults are used");
            Settings::default()
        }
    }
}

fn refresh(cfg: &Arc<Config>, provider: Option<Provider>) -> Result<(), Failure> {
    Reader::open(cfg)?.gate()?;
    let missing = |p: Provider| match p {
        Provider::Codex => cfg.codex.is_none(),
        Provider::Antigravity => cfg.agy.is_none(),
    };
    match provider {
        Some(p) if missing(p) => {
            return fail(ExitCode::CliUnavailable, "the CLI was not found");
        }
        None if missing(Provider::Codex) && missing(Provider::Antigravity) => {
            return fail(ExitCode::CliUnavailable, "neither codex nor agy was found");
        }
        _ => {}
    }
    let writer = match WriterLock::try_acquire(&cfg.root, now_epoch()) {
        Ok(w) => w,
        Err(Error::WriterBusy) => {
            return fail(
                ExitCode::WriterBusy,
                "another process holds the writer lock",
            );
        }
        Err(e) => return Err(internal(e)),
    };
    let store = match Store::open_writer(&cfg.root, &writer, BUILD_SCHEMA, now_epoch()) {
        Ok(OpenOutcome::Opened(s)) if s.is_writable() => s,
        Ok(OpenOutcome::Opened(s)) => {
            return Err(match s.access() {
                Access::ReadOnly(ReadOnlyReason::NotActivated { .. }) => unavailable(NOT_ACTIVATED),
                _ => unavailable("written by another version"),
            });
        }
        Ok(OpenOutcome::RecoveryRequired(_)) => return Err(unavailable("recovery required")),
        Ok(OpenOutcome::JournalPending(_)) => return Err(unavailable("activation not finished")),
        Err(e) => return Err(internal(e)),
    };
    let rt =
        tokio::runtime::Runtime::new().map_err(|e| Failure(ExitCode::Internal, e.to_string()))?;
    // §5.10: only the first row of the reconciliation. `aq` deletes no login folder (D74).
    store.put_back_interrupted(&NoHooks).map_err(internal)?;
    let mut run = Runtime::new(cfg.clone(), store, settings(cfg)).map_err(internal)?;
    rt.block_on(run.refresh_once(provider)).map_err(internal)?;
    rt.block_on(run.shutdown());
    drop(writer);
    Ok(())
}

fn read(cfg: &Arc<Config>, args: &[String]) -> Run {
    let a = parse(args, true, true)?;
    if a.refresh {
        refresh(cfg, a.provider)?;
    }
    let r = Reader::open(cfg)?;
    Ok(stdout_bytes(&docs::read_doc(
        &r.model,
        cfg,
        a.provider,
        a.all,
        &r.state,
        now_epoch(),
    )))
}

fn pick(cfg: &Config, args: &[String]) -> Run {
    match args.first().map(String::as_str) {
        Some("codex") => {}
        _ => return fail(ExitCode::Usage, "usage: aq pick codex"),
    }
    parse(&args[1..], false, false)?;
    let r = Reader::open(cfg)?;
    r.gate()?;
    let rules = docs::rules(&settings(cfg));
    let doc = match &r.store {
        None => Err(ExitCode::NoCandidate),
        Some(s) => docs::pick_doc(&r.model, cfg, s, &rules, now_epoch()),
    };
    match doc {
        Ok(d) => Ok(stdout_bytes(&d)),
        Err(c) => fail(
            c,
            match c {
                ExitCode::NoCandidate => "no candidate",
                ExitCode::OnlyStale => {
                    "no fresh candidate; run `aq read --refresh` or open the GUI"
                }
                ExitCode::CliUnavailable => {
                    "fresh candidates exist but none has a supported codex version"
                }
                _ => "internal error",
            },
        ),
    }
}

fn plan(cfg: &Config, args: &[String]) -> Run {
    let a = parse(args, false, true)?;
    let r = Reader::open(cfg)?;
    r.gate()?;
    let s = settings(cfg);
    Ok(stdout_bytes(&docs::plan_doc(
        &r.model,
        cfg,
        a.provider.unwrap_or(Provider::Codex),
        &s.antigravity_group,
        &docs::rules(&s),
        now_epoch(),
    )))
}

/// Plain text, for operators and the installer (§6.7).
fn activate(cfg: &Config, args: &[String]) -> i32 {
    use aq_store::activation::{Env, NamedEventQuiesce, Outcome, Request, activate};
    let [to] = args else {
        eprintln!("usage: aq activate <version>");
        return ExitCode::Usage.code();
    };
    // The version becomes a folder name under `versions\`.
    if to.is_empty()
        || to.starts_with('.')
        || !to
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    {
        eprintln!("not a version: {to}");
        return ExitCode::Usage.code();
    }
    let now = now_epoch();
    println!("Activating {to}. A running AI Quota window will be asked to close.");
    let r = activate(
        &cfg.root,
        &Request {
            from: env!("CARGO_PKG_VERSION"),
            to,
            target_schema: BUILD_SCHEMA,
            owner: now,
            now,
        },
        &Env::new(&NamedEventQuiesce, &aq_store::hooks::NoHooks),
    );
    match r {
        Ok(Outcome::Done) => {
            println!("Done.");
            0
        }
        Ok(Outcome::Blocked(why)) => {
            println!("Blocked: {why}");
            // A resumed activation goes on towards the version of its journal.
            let to = Journal::read(&cfg.root)
                .ok()
                .flatten()
                .and_then(|j| j.to)
                .unwrap_or_else(|| to.clone());
            println!(
                "Open {} to resolve it, then resume.",
                aq_store::activation::window_of(&cfg.root, &to).display()
            );
            ACTIVATE_BLOCKED
        }
        Err(e) => {
            eprintln!("Not activated: {e}");
            e.activate_exit_code()
        }
    }
}

/// `aq run codex -- <args>` (§6.5): the shim's contract, invoked explicitly. Transparent: the
/// raw argument text after `--` reaches the real `codex` unchanged, and its exit code is ours.
fn run_codex() -> i32 {
    use aq_shim::{cmdline, launch};
    let Some(tail) = cmdline::tail_after(&cmdline::own(), &["run", "codex"]) else {
        eprintln!("aq: usage: aq run codex -- <codex arguments>");
        return ExitCode::Usage.code();
    };
    launch::run(&launch::Context::from_env(), &tail, &launch::NoHooks)
}

/// `aq shim enable | disable | status` (plain text, like `activate`). Changes the real User PATH.
fn shim(cfg: &Config, args: &[String]) -> i32 {
    use aq_app::shim;
    match args.first().map(String::as_str) {
        Some("enable") if args.len() == 1 => match shim::enable(cfg) {
            Ok(e) => {
                println!(
                    "Shim enabled: {} is first in the User PATH.",
                    e.entry.display()
                );
                println!("Real codex: {} ({})", e.real.display(), e.version);
                println!("Open a new terminal for the change to take effect.");
                0
            }
            Err(e) => {
                eprintln!("Not enabled: {e}");
                ExitCode::Internal.code()
            }
        },
        Some("disable") if args.len() == 1 => match shim::disable(cfg) {
            Ok(c) => {
                println!(
                    "{}",
                    if c == aq_shim::path_entry::Change::Removed {
                        "Shim disabled: its entry was removed from the User PATH."
                    } else {
                        "The shim was not in the User PATH; nothing changed."
                    }
                );
                0
            }
            Err(e) => {
                eprintln!("Not disabled: {e}");
                ExitCode::Internal.code()
            }
        },
        Some("status") if args.len() == 1 => {
            let s = shim::status(cfg);
            println!("entry:        {}", s.entry.display());
            println!("first in PATH: {}", if s.first { "yes" } else { "no" });
            println!(
                "shim present: {}",
                if s.shim_present { "yes" } else { "no" }
            );
            match s.real {
                Some(r) => println!("real codex:   {}", r.display()),
                None => println!("real codex:   not set"),
            }
            if let Some(g) = s.gone {
                println!(
                    "              used because the stored path is gone: {}",
                    g.display()
                );
            }
            0
        }
        _ => {
            eprintln!("usage: aq shim enable | disable | status");
            ExitCode::Usage.code()
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str);
    // Before the Job Object: the launched codex must outlive nothing and be contained by nothing
    // the direct `codex` would not be (V6b transparency).
    if cmd == Some("run") {
        std::process::exit(run_codex());
    }
    // Without it only a crash in one short moment could leave a child behind; reads still work.
    let _ = aq_providers::job::contain_process();
    if let Some("--version" | "-V") = cmd {
        println!(
            "aq {} (schema {})",
            env!("CARGO_PKG_VERSION"),
            aq_core::SCHEMA_VERSION
        );
        return;
    }
    let cfg = Config::from_env().map(Arc::new);
    let run = match (cmd, &cfg) {
        (Some("activate"), Ok(cfg)) => std::process::exit(activate(cfg, &args[1..])),
        (Some("shim"), Ok(cfg)) => std::process::exit(shim(cfg, &args[1..])),
        (Some("read" | "pick" | "plan"), Err(_)) => fail(ExitCode::Internal, "internal error"),
        (Some("read"), Ok(cfg)) => read(cfg, &args[1..]),
        (Some("pick"), Ok(cfg)) => pick(cfg, &args[1..]),
        (Some("plan"), Ok(cfg)) => plan(cfg, &args[1..]),
        _ => fail(
            ExitCode::Usage,
            "usage: aq read | pick codex | plan | run codex -- <args> | activate <version> | shim enable|disable|status",
        ),
    };
    let code = match run {
        Ok(doc) => match std::io::stdout().write_all(&doc) {
            Ok(()) => 0,
            Err(_) => ExitCode::Internal.code(),
        },
        Err(Failure(code, msg)) => {
            let _ = std::io::stderr().write_all(&stderr_bytes(code, &msg));
            code.code()
        }
    };
    std::process::exit(code);
}
