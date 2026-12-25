//! `aq-wake-gate`: gates V4 (Codex) and V5 (Antigravity) of PLAN §3. Run by the Owner only.
//!
//! ```text
//! aq-wake-gate codex --binary <codex.exe> --profile <CODEX_HOME> --model <model> [--kill-after-ms N] [--owner-approved]
//! aq-wake-gate agy   --binary <agy.exe>   --profile <profile>    --model <model> [--kill-after-ms N] [--owner-approved]
//! ```
//!
//! It uses the code the application would use (`aq_providers::wake`), so a pass says something
//! about the application. Steps:
//!
//! 1. Two reads 12 s apart. Unless they confirm idle, nothing is sent (exit 3).
//! 2. The read-only check: version, login, and for Codex that the model is listed.
//! 3. Without `--owner-approved` it stops here and prints what it would send (exit 0).
//! 4. **One** request. It uses quota and starts a window. `--kill-after-ms 1000` is the killed run.
//! 5. The reads of SPEC §5.6 W5, and one JSON line with the result.
//!
//! The line has no e-mail, account id, folder or token. It never retries and never sends twice.

use aq_core::wake::{CompletionSignal, PostRead, classify};
use aq_providers::agy::{AgyRead, AgyReader, AgyTarget};
use aq_providers::codex::{CodexReader, CodexTarget};
use aq_providers::idle::{agy_two_read, codex_two_read};
use aq_providers::job::Job;
use aq_providers::sanitize::Sanitizer;
use aq_providers::time::now_epoch;
use aq_providers::version::VersionCache;
use aq_providers::wake::{self, AGY_GROUP, POST_READ_GAP, TIMEOUT, WakeCommand};
use aq_providers::{Cancel, ReadError};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GAP: Duration = Duration::from_secs(12);

struct Args {
    cli: String,
    binary: PathBuf,
    profile: PathBuf,
    model: String,
    kill_after: Option<Duration>,
    approved: bool,
}

fn usage() -> ! {
    eprintln!(
        "usage: aq-wake-gate codex|agy --binary <exe> --profile <dir> --model <model> [--kill-after-ms <n>] [--owner-approved]"
    );
    std::process::exit(2)
}

fn parse() -> Args {
    let mut it = std::env::args().skip(1);
    let cli = it
        .next()
        .filter(|c| c == "codex" || c == "agy")
        .unwrap_or_else(|| usage());
    let (mut binary, mut profile, mut model, mut kill_after, mut approved) =
        (None, None, None, None, false);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--binary" => binary = it.next().map(PathBuf::from),
            "--profile" => profile = it.next().map(PathBuf::from),
            "--model" => model = it.next().filter(|m| !m.is_empty()),
            "--kill-after-ms" => {
                let ms = it.next().and_then(|n| n.parse().ok());
                kill_after = Some(Duration::from_millis(ms.unwrap_or_else(|| usage())));
            }
            "--owner-approved" => approved = true,
            _ => usage(),
        }
    }
    let profile: PathBuf = profile.unwrap_or_else(|| usage());
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if cli == "agy"
        && home
            .is_some_and(|h| std::fs::canonicalize(h).ok() == std::fs::canonicalize(&profile).ok())
    {
        eprintln!("--profile is the real USERPROFILE: V5 runs on a profile of its own");
        std::process::exit(2);
    }
    Args {
        cli,
        binary: binary.unwrap_or_else(|| usage()),
        profile,
        model: model.unwrap_or_else(|| usage()),
        kill_after,
        approved,
    }
}

fn stop(code: i32, v: Value) -> ! {
    println!("{v}");
    std::process::exit(code)
}

fn failed(stage: &str, e: &ReadError) -> ! {
    stop(
        4,
        json!({ "sent": false, "stage": stage, "error": e.kind() }),
    )
}

fn not_idle(verdict: &str) -> ! {
    stop(
        3,
        json!({ "sent": false, "stage": "idle", "verdict": verdict,
            "note": "the 5h window is not confirmed idle: nothing was sent" }),
    )
}

/// The 5h bucket of every group: V5 needs `3p-5h` untouched.
fn groups(r: &AgyRead) -> Value {
    r.observation
        .groups
        .iter()
        .map(|g| {
            json!({ "group": g.name, "fiveHour": g.five_hour_raw.map(|b| json!({
                "remainingFraction": b.remaining_fraction, "hasResetTime": b.has_reset_time,
                "disabled": b.disabled })) })
        })
        .collect()
}

async fn run(a: Args) {
    let job = Arc::new(Job::new().expect("job object"));
    let versions = Arc::new(VersionCache::new());
    let cancel = Cancel::new();
    let id = format!("wake-gate-{}-{}", std::process::id(), now_epoch());
    let codex = CodexReader::new(job.clone(), versions.clone());
    let agy = AgyReader::new(job, versions);
    let ct = CodexTarget {
        binary: a.binary.clone(),
        codex_home: a.profile.clone(),
    };
    let at = AgyTarget::profile(&a.binary, &a.profile, None);
    let is_codex = a.cli == "codex";

    // 1. Idle?
    let before = if is_codex {
        let p = codex_two_read(&codex, &ct, 1, GAP, &cancel)
            .await
            .unwrap_or_else(|e| failed("idle", &e));
        if p.verdict != aq_core::idle::IdleVerdict::Idle {
            not_idle(&format!("{:?}", p.verdict));
        }
        json!({ "fiveHourUsedPercent": p.second.observation.idle_read(p.second_at, 1).map(|r| r.used_percent) })
    } else {
        let p = agy_two_read(&agy, &at, AGY_GROUP, 1, GAP, &cancel)
            .await
            .unwrap_or_else(|e| failed("idle", &e));
        if p.verdict != aq_core::idle::IdleVerdict::Idle {
            not_idle(&format!("{:?}", p.verdict));
        }
        groups(&p.second)
    };

    // 2. The check the application makes before a send.
    let ready = if is_codex {
        wake::codex_ready(&codex, &ct, &a.model, &cancel).await
    } else {
        wake::agy_ready(&agy, &at, &a.model, &cancel).await
    }
    .unwrap_or_else(|e| failed("check", &e));
    let command = if is_codex {
        WakeCommand::codex(&id, &ct, &ready.model)
    } else {
        WakeCommand::agy(&id, &at, &ready.model)
    }
    .expect("temp folder");
    let request = json!({ "model": ready.model.model, "effort": ready.model.effort,
        "prompt": if is_codex { wake::CODEX_PROMPT } else { wake::AGY_PROMPT } });

    // 3. The Owner's yes.
    if !a.approved {
        stop(
            0,
            json!({ "cli": a.cli, "cliVersion": ready.version, "sent": false, "idle": true,
                "before": before, "wouldSend": request,
                "note": "read-only run; --owner-approved sends one request" }),
        );
    }

    // 4. One request.
    let (t0, sent_at) = (Instant::now(), now_epoch());
    let child = command.spawn().expect("the CLI starts");
    let result = child
        .wait(tokio::time::sleep(a.kill_after.unwrap_or(TIMEOUT)))
        .await;
    let request_ms = t0.elapsed().as_millis() as u64;
    let same_login = is_codex
        || wake::agy_identity_after(&agy, &at, &cancel)
            .await
            .is_ok_and(|k| k == ready.identity);

    // 5. What it did. The reads run after a kill too: the provider may have counted it.
    let gap = tokio::time::sleep(POST_READ_GAP);
    let reads = if is_codex {
        wake::codex_post_reads(&codex, &ct, &ready.identity, now_epoch, gap, &cancel).await
    } else {
        wake::agy_post_reads(&agy, &at, AGY_GROUP, now_epoch, gap, &cancel).await
    };
    let classified_ms = t0.elapsed().as_millis() as u64;
    let window_end = reads.iter().find_map(|r| match r {
        PostRead::Active { window_end } => Some(*window_end),
        _ => None,
    });
    let after = if is_codex {
        let r = codex.read(&ct.binary, &ct.codex_home, &cancel).await.ok();
        json!({ "fiveHourUsedPercent": r.and_then(|r| r.observation.idle_read(now_epoch(), 1)).map(|r| r.used_percent) })
    } else {
        agy.read(&at, &cancel)
            .await
            .map_or(Value::Null, |r| groups(&r))
    };
    // Any non-empty message at exit 0: what the recorded signal will narrow.
    let any = CompletionSignal {
        exit_code: 0,
        final_message_prefix: String::new(),
    };
    let outcome = if same_login {
        format!("{:?}", classify(Some(&any), &result, &reads))
    } else {
        "Unknown".into()
    };
    let mut clean = Sanitizer::new().with_environment();
    let head: String = result
        .final_message
        .as_deref()
        .unwrap_or("")
        .chars()
        .take(80)
        .collect();
    println!(
        "{}",
        json!({
            "cli": a.cli, "cliVersion": ready.version, "sent": true, "requests": 1,
            "request": request, "before": before, "after": after,
            "exitCode": result.exit_code, "killed": result.killed,
            "finalMessage": { "chars": result.final_message.as_deref().map(|m| m.chars().count()),
                              "head": clean.text(&head) },
            "requestMs": request_ms, "classifiedMs": classified_ms,
            "windowActive": window_end.is_some(),
            "windowEndMinusSendSecs": window_end.map(|w| w - sent_at),
            "sameLogin": same_login, "outcome": outcome,
        })
    );
}

fn main() {
    let a = parse();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(run(a));
    rt.shutdown_background();
}
