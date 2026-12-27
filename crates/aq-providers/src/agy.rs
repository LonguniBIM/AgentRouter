//! Antigravity adapter (SPEC 5.4 §3.2): `agy login --status` and `agy usage --json`, in one of
//! exactly two kinds of run ([`AgyRun`]): the default login, or an isolated profile. Every read is
//! an identity bracket: status → usage → status.
//!
//! The declared windows of a group are exactly the `window` values present in the current
//! response; nothing is inferred from the version, the plan or earlier reads. The response shape
//! (weekly-only or 5h + weekly) is therefore never derived from the CLI version.

use crate::capabilities::Matrix;
use crate::job::Job;
use crate::version::VersionCache;
use crate::{Cancel, ReadError};
use aq_core::contract::WindowDoc;
use aq_core::freshness::{BinaryId, UnitValues};
use aq_core::idle::AgyIdleRead;
use aq_core::model::{Epoch, Window};
use aq_core::validity::{
    AgyCard, AgyGroupWindows, AgyProfileRead, AgyRawBucket, Raw, agy_cards, agy_group_windows,
    agy_key, agy_normalize_email,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;

pub const USAGE_ARGS: [&str; 2] = ["usage", "--json"];
pub const LOGIN_ARGS: [&str; 1] = ["login"];
/// Makes `agy` keep its login in a file under `USERPROFILE` (V10). Set for profile runs only and
/// removed for the default login, even when the app itself inherited it.
pub const ISOLATION_VAR: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";
pub const STATUS_ARGS: [&str; 2] = ["login", "--status"];
/// Per-unit read timeout (§6.2).
pub const TIMEOUT: Duration = Duration::from_secs(20);

/// One group of `agy usage --json`, mapped.
#[derive(Debug, Clone, PartialEq)]
pub struct AgyGroup {
    pub name: String,
    pub windows: AgyGroupWindows,
    /// The raw 5h bucket for the idle rule (§3.2).
    pub five_hour_raw: Option<AgyRawFiveHour>,
}

/// The raw 5h bucket: what the idle rule and the `disabled` note need (§3.2, D7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgyRawFiveHour {
    pub remaining_fraction: f64,
    pub has_reset_time: bool,
    /// `"disabled": true`; the value is shown with a note and never counts as idle.
    pub disabled: bool,
}

impl AgyGroup {
    pub fn values(&self) -> UnitValues {
        UnitValues {
            five_hour: self.windows.five_hour,
            weekly: self.windows.weekly,
        }
    }

    pub fn idle_read(&self, at: i64, generation: u32) -> Option<AgyIdleRead> {
        self.five_hour_raw.map(|r| AgyIdleRead {
            at,
            generation,
            remaining_fraction: r.remaining_fraction,
            has_reset_time: r.has_reset_time,
            resets_at: self.windows.five_hour.resets_at,
            disabled: r.disabled,
        })
    }

    /// The provider marks the 5h bucket `disabled` (D7).
    pub fn five_hour_disabled(&self) -> bool {
        self.five_hour_raw.is_some_and(|r| r.disabled)
    }
}

fn reset_raw(v: Option<&Value>) -> Raw {
    match v {
        None => Raw::Missing,
        Some(Value::Null) => Raw::Null,
        Some(Value::String(s)) if s.is_empty() => Raw::Missing,
        Some(Value::String(s)) => crate::time::parse_rfc3339(s)
            .map_or_else(|| Raw::Str(s.clone()), |t| Raw::Num(t as f64)),
        Some(other) => Raw::from_json(Some(other)),
    }
}

fn percent_raw(v: Option<&Value>) -> Raw {
    match Raw::from_json(v) {
        Raw::Num(f) => Raw::Num(f * 100.0),
        other => other,
    }
}

fn parse_json_document(stdout: &str) -> Option<Value> {
    let t = stdout.trim();
    serde_json::from_str(t).ok().or_else(|| {
        let (a, b) = (t.find('{')?, t.rfind('}')?);
        serde_json::from_str(t.get(a..=b)?).ok()
    })
}

/// Maps the stdout of `agy usage --json`. One bad bucket or group never fails the read; a
/// document that is not JSON, or has no `command.data.groups` array, is malformed.
pub fn map_usage(stdout: &str) -> Result<Vec<AgyGroup>, ReadError> {
    let v = parse_json_document(stdout)
        .ok_or_else(|| ReadError::Malformed("usage output is not JSON".into()))?;
    let o = v
        .as_object()
        .ok_or_else(|| ReadError::Malformed("usage output is not an object".into()))?;
    if let Some(status) = o.get("status").and_then(Value::as_str)
        && status != "SUCCESS"
    {
        let lower = status.to_lowercase();
        return Err(if lower.contains("auth") || lower.contains("login") {
            ReadError::Auth(format!("usage status {status}"))
        } else {
            ReadError::Provider(format!("usage status {status}"))
        });
    }
    let groups = o
        .get("command")
        .and_then(|c| c.get("data"))
        .and_then(|d| d.get("groups"))
        .and_then(Value::as_array)
        .ok_or_else(|| ReadError::Malformed("no command.data.groups array".into()))?;
    Ok(groups
        .iter()
        .map(|g| {
            let name = g
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let buckets: Vec<&Value> = g
                .get("buckets")
                .and_then(Value::as_array)
                .map(|b| b.iter().collect())
                .unwrap_or_default();
            let raw: Vec<AgyRawBucket> = buckets
                .iter()
                .map(|b| AgyRawBucket {
                    window: Raw::from_json(b.get("window")),
                    remaining_percent: percent_raw(b.get("remaining_fraction")),
                    reset_time: reset_raw(b.get("reset_time")),
                })
                .collect();
            let fives: Vec<&&Value> = buckets
                .iter()
                .filter(|b| b.get("window").and_then(Value::as_str) == Some("5h"))
                .collect();
            let five_hour_raw =
                match fives.as_slice() {
                    [b] => b.get("remaining_fraction").and_then(Value::as_f64).map(
                        |remaining_fraction| AgyRawFiveHour {
                            remaining_fraction,
                            has_reset_time: !matches!(
                                reset_raw(b.get("reset_time")),
                                Raw::Missing | Raw::Null
                            ),
                            disabled: b.get("disabled").and_then(Value::as_bool) == Some(true),
                        },
                    ),
                    _ => None,
                };
            AgyGroup {
                name,
                windows: agy_group_windows(&raw),
                five_hour_raw,
            }
        })
        .collect())
}

/// The email in the output of `agy login --status`: the first token that looks like an address.
/// A non-zero exit or no address means not signed in.
pub fn parse_login_status(stdout: &str, exit_code: Option<i32>) -> Result<String, ReadError> {
    if exit_code != Some(0) {
        return Err(ReadError::Auth(format!(
            "login --status exited with {}",
            exit_code.map_or("signal".to_string(), |c| c.to_string())
        )));
    }
    stdout
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | ',' | ';'))
        .map(|t| t.trim_matches(|c: char| matches!(c, '.' | ':' | '[' | ']')))
        .find(|t| {
            let mut parts = t.split('@');
            matches!((parts.next(), parts.next(), parts.next()), (Some(a), Some(d), None) if !a.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.'))
        })
        .map(str::to_string)
        .ok_or_else(|| ReadError::Auth("not signed in".into()))
}

/// One successful Antigravity read of one profile.
#[derive(Debug, Clone, PartialEq)]
pub struct AgyObservation {
    pub cli_version: String,
    pub email: String,
    pub groups: Vec<AgyGroup>,
}

impl AgyObservation {
    pub fn key(&self) -> String {
        agy_key(&self.email)
    }

    pub fn group(&self, name: &str) -> Option<&AgyGroup> {
        self.groups.iter().find(|g| g.name == name)
    }

    /// Values of one group; a group missing from the response has no declared window.
    pub fn group_values(&self, name: &str) -> UnitValues {
        self.group(name).map_or(
            UnitValues {
                five_hour: Window::absent(),
                weekly: Window::absent(),
            },
            AgyGroup::values,
        )
    }

    pub fn profile_read(&self, profile_id: &str, last_relogin_at: Option<Epoch>) -> AgyProfileRead {
        AgyProfileRead {
            profile_id: profile_id.to_string(),
            email: self.email.clone(),
            last_relogin_at,
            groups: self
                .groups
                .iter()
                .map(|g| (g.name.clone(), g.windows.clone()))
                .collect(),
        }
    }

    /// Canonical adapter output (the V1 golden "unit JSON"): keys sorted, compact.
    pub fn doc(&self) -> Value {
        json!({
            "provider": "antigravity",
            "cliVersion": self.cli_version,
            "email": agy_normalize_email(&self.email),
            "key": self.key(),
            "groups": self.groups.iter().map(|g| json!({
                "name": g.name,
                "fiveHour": WindowDoc::from(&g.windows.five_hour),
                "weekly": WindowDoc::from(&g.windows.weekly),
                "unrecognised": g.windows.unrecognised.iter().map(|(w, win)| json!({
                    "window": w,
                    "state": win.state,
                    "remaining": win.remaining,
                    "resetsAt": win.resets_at.map(aq_core::contract::rfc3339),
                })).collect::<Vec<_>>(),
                "fiveHourRaw": g.five_hour_raw.map(|r| {
                    let mut v = json!({
                        "remainingFraction": r.remaining_fraction,
                        "hasResetTime": r.has_reset_time,
                    });
                    // Only when set, so a fixture without the flag keeps its golden.
                    if r.disabled {
                        v["disabled"] = json!(true);
                    }
                    v
                }),
            })).collect::<Vec<_>>(),
        })
    }
}

/// One card of the Antigravity board after Discover (§5.1, T12).
#[derive(Debug, Clone, PartialEq)]
pub struct BoardCard {
    pub card: AgyCard,
    pub primary: bool,
    pub desktop: bool,
}

/// One card per key (preferred profile's groups). The default login marks the card with its key
/// as primary; otherwise it is a read-only `Desktop` card of its own.
pub fn board(
    default_login: Option<&AgyProfileRead>,
    profiles: &[AgyProfileRead],
) -> Vec<BoardCard> {
    let default_key = default_login.map(|d| agy_key(&d.email));
    let mut cards: Vec<BoardCard> = agy_cards(profiles)
        .into_iter()
        .map(|card| BoardCard {
            primary: default_key.as_deref() == Some(card.key.as_str()),
            desktop: false,
            card,
        })
        .collect();
    if let Some(d) = default_login
        && !cards.iter().any(|c| c.primary)
    {
        let mut card = agy_cards(std::slice::from_ref(d)).remove(0);
        card.profile_id = "Desktop".into();
        cards.push(BoardCard {
            card,
            primary: false,
            desktop: true,
        });
    }
    cards
}

/// Raw output of one read, kept for fixtures (V1).
#[derive(Debug, Clone, PartialEq)]
pub struct AgyRawRead {
    pub status_stdout: String,
    pub status_exit: Option<i32>,
    pub usage_stdout: String,
    pub usage_exit: Option<i32>,
    /// The second `login --status` of the bracket.
    pub status_after_stdout: String,
}

/// The two kinds of `agy` run (§3.2, A2), and no other.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AgyRun {
    /// The shared default login: the user's home as `USERPROFILE`, the variable removed.
    DefaultLogin { home: PathBuf },
    /// A managed or registered profile: its directory as `USERPROFILE`, the variable `=true`.
    Profile { dir: PathBuf },
}

impl AgyRun {
    pub fn dir(&self) -> &Path {
        match self {
            AgyRun::DefaultLogin { home } => home,
            AgyRun::Profile { dir } => dir,
        }
    }

    /// The child command with the environment of this kind of run.
    pub fn command(&self, binary: &Path, args: &[&str]) -> Command {
        let mut cmd = Command::new(binary);
        cmd.args(args).env("USERPROFILE", self.dir());
        match self {
            AgyRun::DefaultLogin { .. } => cmd.env_remove(ISOLATION_VAR),
            AgyRun::Profile { .. } => cmd.env(ISOLATION_VAR, "true"),
        };
        cmd
    }
}

/// What to read: a binary, a kind of run, and the key bound to a profile (§5.3).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgyTarget {
    pub binary: PathBuf,
    pub run: AgyRun,
    /// `Some` for a profile whose key is bound; a read of another identity is discarded.
    pub bound_key: Option<String>,
}

impl AgyTarget {
    pub fn default_login(binary: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            run: AgyRun::DefaultLogin { home: home.into() },
            bound_key: None,
        }
    }

    pub fn profile(
        binary: impl Into<PathBuf>,
        dir: impl Into<PathBuf>,
        bound_key: Option<String>,
    ) -> Self {
        Self {
            binary: binary.into(),
            run: AgyRun::Profile { dir: dir.into() },
            bound_key,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgyRead {
    pub observation: AgyObservation,
    pub raw: AgyRawRead,
    pub binary_id: BinaryId,
}

/// Runs `agy` for one profile inside the shared job.
#[derive(Clone)]
pub struct AgyReader {
    pub job: Arc<Job>,
    pub versions: Arc<VersionCache>,
    pub timeout: Duration,
    /// Decides which versions may run a profile (§6.3 `loginIsolation`).
    pub matrix: Arc<Matrix>,
}

pub(crate) async fn run(
    binary: &Path,
    kind: &AgyRun,
    args: &[&str],
    job: &Job,
) -> Result<(String, Option<i32>), ReadError> {
    let mut cmd = kind.command(binary, args);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (stdout, code) = job.run_captured(&mut cmd).await?;
    Ok((String::from_utf8_lossy(&stdout).into_owned(), code))
}

/// `usage --json` with stderr too: the reason of a refusal may be on either stream.
async fn run_usage(
    binary: &Path,
    kind: &AgyRun,
    job: &Job,
) -> Result<(String, String, Option<i32>), ReadError> {
    let mut cmd = kind.command(binary, &USAGE_ARGS);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (stdout, stderr, code) = job.run_captured_both(&mut cmd).await?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Ok((text(&stdout), text(&stderr), code))
}

/// What `agy` says when Google wants the owner of the account to verify it in a browser.
const VERIFICATION: [&str; 6] = [
    "verification required",
    "verification is required",
    "verify your account",
    "verify it's you",
    "additional verification",
    "validation_required",
];

fn asks_verification(output: &str) -> bool {
    let t = output.to_lowercase();
    VERIFICATION.iter().any(|w| t.contains(w))
}

impl AgyReader {
    pub fn new(job: Arc<Job>, versions: Arc<VersionCache>) -> Self {
        Self {
            job,
            versions,
            timeout: TIMEOUT,
            matrix: Arc::new(Matrix::builtin()),
        }
    }

    /// Runs one bracketed read bounded by `self.timeout` and `cancel`.
    pub async fn read(&self, target: &AgyTarget, cancel: &Cancel) -> Result<AgyRead, ReadError> {
        let AgyTarget {
            binary,
            run: kind,
            bound_key,
        } = target;
        let work = async {
            let (version, binary_id) = self.versions.version_of(binary, &self.job, cancel).await?;
            if matches!(kind, AgyRun::Profile { .. }) && !self.matrix.isolation_verified(&version) {
                return Err(ReadError::IsolationUnverified(version));
            }
            let (status_stdout, status_exit) = run(binary, kind, &STATUS_ARGS, &self.job).await?;
            let email = parse_login_status(&status_stdout, status_exit)?;
            let key = agy_key(&email);
            if bound_key.as_ref().is_some_and(|b| *b != key) {
                return Err(ReadError::IdentityChanged);
            }
            let (usage_stdout, usage_stderr, usage_exit) =
                run_usage(binary, kind, &self.job).await?;
            let (status_after_stdout, after_exit) =
                run(binary, kind, &STATUS_ARGS, &self.job).await?;
            // Signed out in between is a different identity too.
            match parse_login_status(&status_after_stdout, after_exit) {
                Ok(e) if agy_key(&e) == key => {}
                _ => return Err(ReadError::IdentityChanged),
            }
            let groups = match map_usage(&usage_stdout) {
                Ok(g) => g,
                Err(_) if asks_verification(&usage_stdout) || asks_verification(&usage_stderr) => {
                    return Err(ReadError::VerificationRequired);
                }
                Err(e) if usage_exit != Some(0) => {
                    return Err(match e {
                        ReadError::Malformed(_) => ReadError::Provider(format!(
                            "usage exited with {}",
                            usage_exit.map_or("signal".to_string(), |c| c.to_string())
                        )),
                        other => other,
                    });
                }
                Err(e) => return Err(e),
            };
            Ok(AgyRead {
                observation: AgyObservation {
                    cli_version: version,
                    email,
                    groups,
                },
                raw: AgyRawRead {
                    status_stdout,
                    status_exit,
                    usage_stdout,
                    usage_exit,
                    status_after_stdout,
                },
                binary_id,
            })
        };
        tokio::select! {
            r = tokio::time::timeout(self.timeout, work) => r.unwrap_or(Err(ReadError::Timeout)),
            () = cancel.cancelled() => Err(ReadError::Cancelled),
        }
    }
}

// --- Add and Re-login (SPEC §5.3, §5.4) -------------------------------------------------------

/// Why `agy login` did not leave a login, classified from the CLI's own output (§5.3). The flow
/// adds `PROFILE`, `MAIN_CHANGED`, no session saved and duplicate itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgyLoginFailure {
    RateLimit,
    VerificationRequired,
    Ineligible,
    WorkspacePolicy,
    SetupRequired,
    ExpiredCode,
    Denied,
    /// The local callback or its port.
    Callback,
    Timeout,
    Browser,
    Network,
    Storage,
    CodeExchange,
    Cancelled,
    /// The CLI could not be started.
    Spawn(String),
    /// None of the above; the exit code, when there is one.
    Unknown(Option<i32>),
}

impl AgyLoginFailure {
    /// A short stable name, for logs and evidence.
    pub fn name(&self) -> &'static str {
        match self {
            AgyLoginFailure::RateLimit => "rate_limit",
            AgyLoginFailure::VerificationRequired => "verification_required",
            AgyLoginFailure::Ineligible => "ineligible",
            AgyLoginFailure::WorkspacePolicy => "workspace_policy",
            AgyLoginFailure::SetupRequired => "setup_required",
            AgyLoginFailure::ExpiredCode => "expired_code",
            AgyLoginFailure::Denied => "denied",
            AgyLoginFailure::Callback => "callback",
            AgyLoginFailure::Timeout => "timeout",
            AgyLoginFailure::Browser => "browser",
            AgyLoginFailure::Network => "network",
            AgyLoginFailure::Storage => "storage",
            AgyLoginFailure::CodeExchange => "code_exchange",
            AgyLoginFailure::Cancelled => "cancel",
            AgyLoginFailure::Spawn(_) => "spawn",
            AgyLoginFailure::Unknown(_) => "unknown",
        }
    }
}

/// Classifies the output of a failed `agy login`. The first matching rule wins, most specific
/// first. The phrases are not yet checked against real `agy` failures: a phrase no rule knows is
/// `Unknown`, never another reason.
pub fn classify_login(output: &str, code: Option<i32>) -> AgyLoginFailure {
    use AgyLoginFailure as F;
    let t = output.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    let rules: [(&[&str], F); 14] = [
        (&["cancelled", "canceled", "aborted by user"], F::Cancelled),
        (
            &[
                "rate limit",
                "rate-limit",
                "ratelimit",
                "too many requests",
                "resource_exhausted",
            ],
            F::RateLimit,
        ),
        (&VERIFICATION, F::VerificationRequired),
        (
            &[
                "not eligible",
                "ineligible",
                "not available in your country",
                "not available in your region",
            ],
            F::Ineligible,
        ),
        (
            &[
                "workspace",
                "administrator",
                "admin policy",
                "organization policy",
            ],
            F::WorkspacePolicy,
        ),
        (
            &[
                "setup required",
                "complete setup",
                "finish setting up",
                "accept the terms",
                "terms of service",
            ],
            F::SetupRequired,
        ),
        (&["expired", "invalid_grant"], F::ExpiredCode),
        (
            &[
                "access_denied",
                "access denied",
                "was denied",
                "consent denied",
            ],
            F::Denied,
        ),
        (
            &[
                "callback",
                "address already in use",
                "eaddrinuse",
                "port is in use",
                "port already in use",
            ],
            F::Callback,
        ),
        (&["exchange"], F::CodeExchange),
        (
            &[
                "token storage",
                "keyring",
                "credential store",
                "failed to save",
                "failed to write",
                "storage",
            ],
            F::Storage,
        ),
        (&["timed out", "timeout", "deadline exceeded"], F::Timeout),
        (
            &[
                "network",
                "dns",
                "no such host",
                "connection refused",
                "connection reset",
                "unreachable",
                "tls handshake",
            ],
            F::Network,
        ),
        (
            &[
                "could not open browser",
                "failed to open browser",
                "unable to open browser",
                "no browser",
                "open the browser failed",
            ],
            F::Browser,
        ),
    ];
    rules
        .into_iter()
        .find(|(words, _)| has(words))
        .map_or(F::Unknown(code), |(_, f)| f)
}

/// The first `https://` link in the CLI's output: shown to the user as text, never opened.
pub fn find_link(text: &str) -> Option<String> {
    let i = text.find("https://")?;
    let link: String = text[i..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>' | '`'))
        .collect();
    let link = link.trim_end_matches(['.', ',', ')', ']', ';', ':']);
    (link.len() > "https://".len()).then(|| link.to_string())
}

/// One `login --status` of one kind of run: `Ok(Some(email))` signed in, `Ok(None)` not signed
/// in, `Err` the CLI could not answer.
pub async fn login_status(
    binary: &Path,
    kind: &AgyRun,
    job: &Job,
    timeout: Duration,
    cancel: &Cancel,
) -> Result<Option<String>, ReadError> {
    let work = run(binary, kind, &STATUS_ARGS, job);
    let (stdout, code) = tokio::select! {
        r = tokio::time::timeout(timeout, work) => r.unwrap_or(Err(ReadError::Timeout))?,
        () = cancel.cancelled() => return Err(ReadError::Cancelled),
    };
    match parse_login_status(&stdout, code) {
        Ok(email) => Ok(Some(email)),
        Err(ReadError::Auth(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The official interactive `agy login`, as a profile run in `dir` (§5.3 step 3): `USERPROFILE` =
/// `dir` and the isolation variable set. Each line the CLI prints is passed to `on_line` while it
/// runs (the GUI shows a verification link from it as text). Bounded by `timeout` and `cancel`;
/// the child runs in `job` and is killed on either.
pub async fn login(
    binary: &Path,
    dir: &Path,
    job: &Job,
    timeout: Duration,
    cancel: &Cancel,
    on_line: impl Fn(&str) + Send + Sync + 'static,
) -> Result<(), AgyLoginFailure> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut cmd = AgyRun::Profile {
        dir: dir.to_path_buf(),
    }
    .command(binary, &LOGIN_ARGS);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = job
        .spawn(&mut cmd)
        .map_err(|e| AgyLoginFailure::Spawn(e.to_string()))?;
    let on_line = Arc::new(on_line);
    let text = Arc::new(std::sync::Mutex::new(String::new()));
    let mut readers = Vec::new();
    let out: Box<dyn tokio::io::AsyncRead + Unpin + Send> =
        Box::new(child.stdout.take().expect("piped stdout"));
    let err: Box<dyn tokio::io::AsyncRead + Unpin + Send> =
        Box::new(child.stderr.take().expect("piped stderr"));
    for stream in [out, err] {
        let (sink, on_line) = (text.clone(), on_line.clone());
        readers.push(tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                on_line(&line);
                let mut t = sink.lock().expect("login output");
                t.push_str(&line);
                t.push('\n');
            }
        }));
    }
    let status = tokio::select! {
        s = child.wait() => s.map_err(|e| AgyLoginFailure::Spawn(e.to_string()))?,
        () = tokio::time::sleep(timeout) => {
            let _ = child.kill().await;
            return Err(AgyLoginFailure::Timeout);
        }
        () = cancel.cancelled() => {
            let _ = child.kill().await;
            return Err(AgyLoginFailure::Cancelled);
        }
    };
    for r in readers {
        let _ = tokio::time::timeout(crate::job::DRAIN_GRACE, r).await;
    }
    if status.success() {
        return Ok(());
    }
    let t = text.lock().expect("login output").clone();
    Err(classify_login(&t, status.code()))
}
