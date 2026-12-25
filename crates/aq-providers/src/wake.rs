//! The one wake request of each CLI (SPEC §5.6 W6 step 4) and the reads that classify it (W5).
//!
//! Nothing here decides whether to send: the caller holds the admission, has committed
//! `dispatched`, and only then calls [`WakeCommand::spawn`]. The child runs in a job of its own, so
//! ending the wait ends the child and everything it started.
//!
//! The final assistant message is what the CLI itself reports as such: Codex writes it to the file
//! named by `--output-last-message`; `agy -p` prints the response on stdout. Its text never goes to
//! a log.

use crate::agy::{AgyReader, AgyRun, AgyTarget, STATUS_ARGS, parse_login_status};
use crate::codex::{CodexReader, CodexTarget, Session, map_account};
use crate::job::{DRAIN_GRACE, Job};
use crate::{Cancel, ReadError};
use aq_core::idle::{AgyIdleRead, IdleVerdict, agy_idle, codex_idle};
use aq_core::validity::agy_key;
use aq_core::wake::{ChildResult, PostRead};
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

/// Hard timeout of the request (W6 step 4).
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// Spacing of the two reads after it (W5).
pub const POST_READ_GAP: Duration = Duration::from_secs(30);
pub const CODEX_PROMPT: &str = "Reply OK";
pub const AGY_PROMPT: &str = "OK";
/// The only Antigravity model group that is ever woken (OD-2).
pub const AGY_GROUP: &str = "Gemini Models";
/// API keys in the environment would send the request on another account than the profile's login.
const KEY_VARS: [&str; 5] = [
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
];

/// The model of the request and, for Codex, its lowest reasoning effort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeModel {
    pub model: String,
    pub effort: Option<String>,
}

fn effort_rank(e: &str) -> usize {
    ["none", "minimal", "low", "medium", "high", "xhigh"]
        .iter()
        .position(|x| *x == e)
        .unwrap_or(usize::MAX)
}

/// The entry of `model` in one `model/list` reply, with the lowest effort it supports.
pub fn pick_codex_model(list: &Value, model: &str) -> Option<WakeModel> {
    let m = list
        .get("data")?
        .as_array()?
        .iter()
        .find(|m| m.get("model").and_then(Value::as_str) == Some(model))?;
    let effort = m
        .get("supportedReasoningEfforts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| e.get("reasoningEffort").and_then(Value::as_str))
        .filter(|e| effort_rank(e) != usize::MAX)
        .min_by_key(|e| effort_rank(e))
        .map(str::to_string);
    Some(WakeModel {
        model: model.to_string(),
        effort,
    })
}

/// What was true of the profile just before the send (W6 steps 3 and 4). Read-only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub version: String,
    pub binary_id: aq_core::freshness::BinaryId,
    /// The catalog form of the identity the profile reports now.
    pub identity: String,
    pub model: WakeModel,
}

/// Codex: version, `account/read` and the listed models.
pub async fn codex_ready(
    reader: &CodexReader,
    t: &CodexTarget,
    model: &str,
    cancel: &Cancel,
) -> Result<Ready, ReadError> {
    let work = async {
        let (version, binary_id) = reader
            .versions
            .version_of(&t.binary, &reader.job, cancel)
            .await?;
        let mut s = Session::start(&t.binary, &t.codex_home, &reader.job)?;
        let r = async {
            s.initialize().await?;
            let account = s
                .call("account/read", json!({ "refreshToken": false }))
                .await?;
            let identity = map_account(&account)?
                .identity
                .stable()
                .map(|i| i.key())
                .ok_or(ReadError::IdentityChanged)?;
            let mut cursor = Value::Null;
            // A handful of pages at most; the timeout bounds the rest.
            loop {
                let list = s.call("model/list", json!({ "cursor": cursor })).await?;
                if let Some(m) = pick_codex_model(&list, model) {
                    return Ok((identity, m));
                }
                cursor = list.get("nextCursor").cloned().unwrap_or(Value::Null);
                if cursor.is_null() {
                    return Err(ReadError::Provider("the wake model is not listed".into()));
                }
            }
        }
        .await;
        s.close().await;
        let (identity, model) = r?;
        Ok(Ready {
            version,
            binary_id,
            identity,
            model,
        })
    };
    tokio::select! {
        r = tokio::time::timeout(reader.timeout, work) => r.unwrap_or(Err(ReadError::Timeout)),
        () = cancel.cancelled() => Err(ReadError::Cancelled),
    }
}

/// Antigravity: version (isolation-verified) and the first half of the identity bracket.
pub async fn agy_ready(
    reader: &AgyReader,
    t: &AgyTarget,
    model: &str,
    cancel: &Cancel,
) -> Result<Ready, ReadError> {
    let work = async {
        let (version, binary_id) = reader
            .versions
            .version_of(&t.binary, &reader.job, cancel)
            .await?;
        if !matches!(t.run, AgyRun::Profile { .. }) || !reader.matrix.isolation_verified(&version) {
            return Err(ReadError::IsolationUnverified(version));
        }
        Ok(Ready {
            identity: agy_identity(reader, t).await?,
            version,
            binary_id,
            model: WakeModel {
                model: model.to_string(),
                effort: None,
            },
        })
    };
    tokio::select! {
        r = tokio::time::timeout(reader.timeout, work) => r.unwrap_or(Err(ReadError::Timeout)),
        () = cancel.cancelled() => Err(ReadError::Cancelled),
    }
}

async fn agy_identity(reader: &AgyReader, t: &AgyTarget) -> Result<String, ReadError> {
    let (out, code) = crate::agy::run(&t.binary, &t.run, &STATUS_ARGS, &reader.job).await?;
    Ok(agy_key(&parse_login_status(&out, code)?))
}

/// The second half of the identity bracket, after the child exited (§3.2).
pub async fn agy_identity_after(
    reader: &AgyReader,
    t: &AgyTarget,
    cancel: &Cancel,
) -> Result<String, ReadError> {
    tokio::select! {
        r = tokio::time::timeout(reader.timeout, agy_identity(reader, t)) => {
            r.unwrap_or(Err(ReadError::Timeout))
        }
        () = cancel.cancelled() => Err(ReadError::Cancelled),
    }
}

/// A new folder of our own under the temp directory, with an empty working directory inside.
/// Removed when dropped.
#[derive(Debug)]
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(id: &str) -> io::Result<Scratch> {
        let dir = std::env::temp_dir().join(format!("aq-{id}"));
        // `create_dir` fails when it exists, so the folder is always new and empty.
        std::fs::create_dir(&dir)?;
        let s = Scratch { dir };
        std::fs::create_dir(s.cwd())?;
        Ok(s)
    }
    fn cwd(&self) -> PathBuf {
        self.dir.join("cwd")
    }
    fn last_message(&self) -> PathBuf {
        self.dir.join("last-message.txt")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The request, ready to spawn: everything that can fail before the send boundary has been done.
#[derive(Debug)]
pub struct WakeCommand {
    cmd: Command,
    scratch: Scratch,
    job: Job,
    /// Codex reports the message in a file, `agy` on stdout.
    message_in_file: bool,
}

/// The arguments of the Codex request (also what V4 records).
pub fn codex_args(m: &WakeModel, cwd: &Path, last_message: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["exec", "--model"].map(String::from).to_vec();
    a.push(m.model.clone());
    if let Some(e) = &m.effort {
        a.push("--config".into());
        a.push(format!("model_reasoning_effort=\"{e}\""));
    }
    a.extend(["--sandbox", "read-only", "--cd"].map(String::from));
    a.push(cwd.to_string_lossy().into_owned());
    // An empty temp folder is not a repository; the user's config could add servers or a profile.
    a.extend(
        [
            "--skip-git-repo-check",
            "--ephemeral",
            "--ignore-user-config",
            "--ignore-rules",
            "--color",
            "never",
            "--output-last-message",
        ]
        .map(String::from),
    );
    a.push(last_message.to_string_lossy().into_owned());
    a.push(CODEX_PROMPT.into());
    a
}

/// The arguments of the Antigravity request (also what V5 records).
pub fn agy_args(m: &WakeModel) -> Vec<String> {
    ["-p", AGY_PROMPT, "--sandbox", "--mode", "plan", "--model"]
        .into_iter()
        .map(String::from)
        .chain([m.model.clone()])
        .collect()
}

impl WakeCommand {
    pub fn codex(id: &str, t: &CodexTarget, m: &WakeModel) -> io::Result<WakeCommand> {
        let scratch = Scratch::new(id)?;
        let mut cmd = Command::new(&t.binary);
        cmd.args(codex_args(m, &scratch.cwd(), &scratch.last_message()))
            .env("CODEX_HOME", &t.codex_home);
        Self::build(cmd, scratch, true)
    }

    pub fn agy(id: &str, t: &AgyTarget, m: &WakeModel) -> io::Result<WakeCommand> {
        if !matches!(t.run, AgyRun::Profile { .. }) {
            return Err(io::Error::other("wake is a profile run"));
        }
        let args = agy_args(m);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Self::build(t.run.command(&t.binary, &args), Scratch::new(id)?, false)
    }

    fn build(mut cmd: Command, scratch: Scratch, message_in_file: bool) -> io::Result<WakeCommand> {
        cmd.current_dir(scratch.cwd())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for k in KEY_VARS {
            cmd.env_remove(k);
        }
        Ok(WakeCommand {
            cmd,
            scratch,
            job: Job::new()?,
            message_in_file,
        })
    }

    /// Sends the request: starts the child. Called at most once, after `dispatched` is committed.
    pub fn spawn(mut self) -> io::Result<WakeChild> {
        let child = self.job.spawn(&mut self.cmd)?;
        Ok(WakeChild {
            child,
            job: self.job,
            scratch: self.scratch,
            message_in_file: self.message_in_file,
        })
    }
}

#[derive(Debug)]
pub struct WakeChild {
    child: Child,
    job: Job,
    scratch: Scratch,
    message_in_file: bool,
}

/// More output than any reply to the prompt: the rest is read and dropped.
const MAX_MESSAGE: usize = 64 * 1024;

impl WakeChild {
    /// Waits for the exit, or for `timeout`, which kills the child and its descendants.
    pub async fn wait(mut self, timeout: impl Future<Output = ()>) -> ChildResult {
        let mut out = self.child.stdout.take().expect("piped stdout");
        let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = buf.clone();
        let reader = tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            while let Ok(n @ 1..) = out.read(&mut chunk).await {
                let mut b = sink.lock().expect("wake output");
                let room = MAX_MESSAGE.saturating_sub(b.len());
                b.extend_from_slice(&chunk[..n.min(room)]);
            }
        });
        let status = tokio::select! {
            s = self.child.wait() => s.ok(),
            () = timeout => {
                let _ = self.child.start_kill();
                drop(self.job); // ends every descendant
                let _ = self.child.wait().await;
                reader.abort();
                return ChildResult { exit_code: None, killed: true, final_message: None };
            }
        };
        let _ = tokio::time::timeout(DRAIN_GRACE, reader).await;
        let text = if self.message_in_file {
            std::fs::read_to_string(self.scratch.last_message()).ok()
        } else {
            let b = std::mem::take(&mut *buf.lock().expect("wake output"));
            Some(String::from_utf8_lossy(&b).into_owned())
        };
        ChildResult {
            exit_code: status.and_then(|s| s.code()),
            killed: false,
            final_message: text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
        }
    }
}

// --- W5: up to two reads, 30 s apart ------------------------------------------------------------

/// Codex: `usedPercent > 0` on either read, or a `resetsAt` that stood still across both, is an
/// active window; the two-read idle rule says still idle; anything else cannot tell. `now` gives
/// the wall clock at each read and `gap` waits between them.
pub async fn codex_post_reads(
    reader: &CodexReader,
    t: &CodexTarget,
    identity: &str,
    now: impl Fn() -> i64,
    gap: impl Future<Output = ()>,
    cancel: &Cancel,
) -> Vec<PostRead> {
    let read = async || {
        let r = reader.read(&t.binary, &t.codex_home, cancel).await.ok()?;
        let same = r.observation.account.identity.stable().map(|i| i.key());
        (same.as_deref() == Some(identity))
            .then(|| r.observation.idle_read(now(), 0))
            .flatten()
    };
    let active = |window_end| vec![PostRead::Active { window_end }];
    let first = read().await;
    if let Some(r) = first.filter(|r| r.used_percent > 0) {
        return active(r.resets_at);
    }
    gap.await;
    match (first, read().await) {
        (_, Some(r)) if r.used_percent > 0 => active(r.resets_at),
        (Some(a), Some(b)) if (b.resets_at - a.resets_at).abs() <= 2 => active(b.resets_at),
        (Some(a), Some(b)) if codex_idle(Some(&a), &b) == IdleVerdict::Idle => {
            vec![PostRead::StillIdle; 2]
        }
        _ => vec![PostRead::Unreadable],
    }
}

/// Antigravity (D60): the 5h bucket of the group is below 1 with a reset time on either read, or
/// its reset time stood still across both, is an active window; the two-read idle rule says still
/// idle. A `disabled` bucket, a missing group, a failed read or a reset time that only just
/// appeared cannot tell.
pub async fn agy_post_reads(
    reader: &AgyReader,
    t: &AgyTarget,
    group: &str,
    now: impl Fn() -> i64,
    gap: impl Future<Output = ()>,
    cancel: &Cancel,
) -> Vec<PostRead> {
    let read = async || {
        let r = reader.read(t, cancel).await.ok()?;
        r.observation
            .group(group)
            .and_then(|g| g.idle_read(now(), 0))
            .filter(|b| !b.disabled)
    };
    let used = |b: &AgyIdleRead| b.resets_at.filter(|_| b.remaining_fraction < 1.0);
    let active = |window_end| vec![PostRead::Active { window_end }];
    let first = read().await;
    if let Some(end) = first.as_ref().and_then(used) {
        return active(end);
    }
    gap.await;
    let second = read().await;
    if let Some(end) = second.as_ref().and_then(used) {
        return active(end);
    }
    let (Some(a), Some(b)) = (first, second) else {
        return vec![PostRead::Unreadable];
    };
    match (a.resets_at, b.resets_at) {
        (Some(x), Some(y)) if (y - x).abs() <= 2 => active(y),
        _ if agy_idle(Some(&a), &b) == IdleVerdict::Idle => vec![PostRead::StillIdle; 2],
        _ => vec![PostRead::Unreadable],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codex_request_is_read_only_minimal_and_carries_the_fixed_prompt() {
        let list = json!({ "data": [
            { "model": "big", "supportedReasoningEfforts": [{ "reasoningEffort": "high" }] },
            { "model": "small", "supportedReasoningEfforts": [
                { "reasoningEffort": "medium" }, { "reasoningEffort": "low" },
                { "reasoningEffort": "new-kind" } ] },
        ]});
        assert_eq!(pick_codex_model(&list, "gone"), None);
        let m = pick_codex_model(&list, "small").unwrap();
        assert_eq!(m.effort.as_deref(), Some("low"));
        let a = codex_args(&m, Path::new("C:/t/cwd"), Path::new("C:/t/last"));
        assert_eq!(a[0], "exec");
        assert_eq!(a.last().unwrap(), "Reply OK");
        assert!(a.windows(2).any(|w| w == ["--sandbox", "read-only"]));
        assert!(a.windows(2).any(|w| w == ["--model", "small"]));
        assert!(a.contains(&"model_reasoning_effort=\"low\"".to_string()));
    }

    #[test]
    fn the_agy_request_is_the_one_of_the_spec() {
        let m = WakeModel {
            model: "light".into(),
            effort: None,
        };
        assert_eq!(
            agy_args(&m),
            [
                "-p",
                "OK",
                "--sandbox",
                "--mode",
                "plan",
                "--model",
                "light"
            ]
        );
        let t = AgyTarget::default_login("agy.exe", "C:/home");
        assert!(WakeCommand::agy("x", &t, &m).is_err(), "profile runs only");
    }
}
