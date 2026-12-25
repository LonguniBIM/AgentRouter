//! Codex adapter (SPEC 5.1 §3.1): JSON-RPC 2.0 over stdio to `codex app-server`, with
//! `CODEX_HOME` = the profile directory.
//!
//! Sequence: `initialize` (with `clientInfo`), the `initialized` notification, `account/read`
//! (`refreshToken: false`), `account/rateLimits/read`. Unrecognised notifications are ignored.
//! The client refuses any method outside [`READ_ONLY_METHODS`] before anything is written, so this
//! build cannot send `account/rateLimitResetCredit/consume` or any other side effect.
//!
//! Mapping ([`map_account`], [`map_rate_limits`]) is pure and feeds the `aq-core` validity rules.

use crate::job::Job;
use crate::version::VersionCache;
use crate::{Cancel, ReadError};
use aq_core::contract::WindowDoc;
use aq_core::freshness::{BinaryId, UnitValues};
use aq_core::idle::CodexIdleRead;
use aq_core::model::{Credit, CreditList, Epoch, ResetCredits, Restrictions, Window};
use aq_core::validity::{CodexRawWindow, Raw, codex_windows};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// The only requests this build sends (§3.1). Everything else is refused before it is written.
/// `model/list` is asked only before a wake (§5.6 W6 step 4).
pub const READ_ONLY_METHODS: [&str; 4] = [
    "initialize",
    "account/read",
    "account/rateLimits/read",
    "model/list",
];
/// The only notification this build sends.
pub const INITIALIZED: &str = "initialized";
/// Per-unit read timeout (§6.2).
pub const TIMEOUT: Duration = Duration::from_secs(15);

// ---------------------------------------------------------------------------------------------
// Mapping

/// Stable identity (§3.1): (`userId`, `workspaceRouting.chatgptAccountId`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StableIdentity {
    pub user_id: String,
    pub chatgpt_account_id: String,
}

impl StableIdentity {
    /// The catalog form, e.g. for `aq pick` `stableIdentity`.
    pub fn key(&self) -> String {
        format!("codex:{}:{}", self.user_id, self.chatgpt_account_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexIdentity {
    Verified(StableIdentity),
    /// Either id is missing: shown, never `PRIMARY APP`, never used for actions or `aq pick`.
    Unverified {
        missing: Vec<&'static str>,
    },
}

impl CodexIdentity {
    pub fn stable(&self) -> Option<&StableIdentity> {
        match self {
            CodexIdentity::Verified(s) => Some(s),
            CodexIdentity::Unverified { .. } => None,
        }
    }
}

/// `account/read`, display fields and identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexAccount {
    pub account_type: Option<String>,
    /// Display only (§3.1).
    pub email: Option<String>,
    pub plan_type: Option<String>,
    pub workspace_name: Option<String>,
    pub identity: CodexIdentity,
}

/// `account/rateLimits/read`, mapped.
#[derive(Debug, Clone, PartialEq)]
pub struct CodexLimits {
    /// `rateLimitsByLimitId.codex` when it is an object, else `rateLimits`.
    pub source: &'static str,
    pub five_hour: Window,
    pub weekly: Window,
    pub restrictions: Restrictions,
    pub credits: ResetCredits,
    pub plan_type: Option<String>,
    /// Integer `usedPercent` of the 5h window, for the idle rule (§3.1).
    pub five_hour_used_percent: Option<i64>,
}

fn non_empty_str(o: &Map<String, Value>, k: &str) -> Option<String> {
    o.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Maps an `account/read` result. No ChatGPT account (`account: null`) is an auth failure.
pub fn map_account(v: &Value) -> Result<CodexAccount, ReadError> {
    let o = v
        .as_object()
        .ok_or_else(|| ReadError::Malformed("account/read result is not an object".into()))?;
    let account = match o.get("account") {
        None | Some(Value::Null) => return Err(ReadError::Auth("not signed in".into())),
        Some(Value::Object(a)) => a,
        Some(_) => return Err(ReadError::Malformed("account is not an object".into())),
    };
    let user_id = non_empty_str(o, "userId");
    let chatgpt_account_id = o
        .get("workspaceRouting")
        .and_then(Value::as_object)
        .and_then(|w| non_empty_str(w, "chatgptAccountId"));
    let identity = match (user_id, chatgpt_account_id) {
        (Some(user_id), Some(chatgpt_account_id)) => CodexIdentity::Verified(StableIdentity {
            user_id,
            chatgpt_account_id,
        }),
        (u, c) => CodexIdentity::Unverified {
            missing: [(u.is_none(), "userId"), (c.is_none(), "chatgptAccountId")]
                .into_iter()
                .filter_map(|(m, n)| m.then_some(n))
                .collect(),
        },
    };
    Ok(CodexAccount {
        account_type: non_empty_str(account, "type"),
        email: non_empty_str(account, "email"),
        plan_type: non_empty_str(account, "planType"),
        workspace_name: non_empty_str(account, "workspaceName"),
        identity,
    })
}

fn raw_window(v: Option<&Value>) -> Option<CodexRawWindow> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Object(w)) => Some(CodexRawWindow {
            used_percent: Raw::from_json(w.get("usedPercent")),
            window_duration_mins: Raw::from_json(w.get("windowDurationMins")),
            resets_at: Raw::from_json(w.get("resetsAt")),
        }),
        // A slot of the wrong type has no duration, so no window matches it (that window is `na`).
        Some(_) => Some(CodexRawWindow {
            used_percent: Raw::Obj,
            window_duration_mins: Raw::Obj,
            resets_at: Raw::Missing,
        }),
    }
}

fn map_credits(v: Option<&Value>) -> ResetCredits {
    let o = match v {
        None | Some(Value::Null) => return ResetCredits::none(),
        Some(Value::Object(o)) => o,
        Some(other) => {
            return ResetCredits {
                available_count: Raw::from_json(Some(other)),
                credits: CreditList::Malformed,
            };
        }
    };
    let credits = match o.get("credits") {
        None | Some(Value::Null) => CreditList::Absent,
        Some(Value::Array(items)) => items
            .iter()
            .map(|c| {
                let c = c.as_object()?;
                Some(Credit {
                    id: non_empty_str(c, "id")?,
                    status: non_empty_str(c, "status")?,
                })
            })
            .collect::<Option<Vec<_>>>()
            .map_or(CreditList::Malformed, CreditList::WellFormed),
        Some(_) => CreditList::Malformed,
    };
    ResetCredits {
        available_count: Raw::from_json(o.get("availableCount")),
        credits,
    }
}

/// Maps an `account/rateLimits/read` result (§3.1, §3.4). One bad field never fails the read;
/// a result that is not an object, or has no rate-limit snapshot, is malformed.
pub fn map_rate_limits(v: &Value) -> Result<CodexLimits, ReadError> {
    let o = v
        .as_object()
        .ok_or_else(|| ReadError::Malformed("rateLimits result is not an object".into()))?;
    let by_id = o
        .get("rateLimitsByLimitId")
        .and_then(Value::as_object)
        .and_then(|m| m.get("codex"))
        .and_then(Value::as_object);
    let (source, snap) = match (by_id, o.get("rateLimits").and_then(Value::as_object)) {
        (Some(s), _) => ("rateLimitsByLimitId.codex", s),
        (None, Some(s)) => ("rateLimits", s),
        (None, None) => {
            return Err(ReadError::Malformed("no rate-limit snapshot".into()));
        }
    };
    let primary = raw_window(snap.get("primary"));
    let secondary = raw_window(snap.get("secondary"));
    let (five_hour, weekly) = codex_windows(primary.as_ref(), secondary.as_ref());
    let five_hour_used_percent = [&primary, &secondary]
        .into_iter()
        .flatten()
        .find(|w| w.window_duration_mins == Raw::Num(aq_core::validity::CODEX_FIVE_HOUR_MINS))
        .and_then(|w| match w.used_percent {
            Raw::Num(u) if u.fract() == 0.0 => Some(u as i64),
            _ => None,
        })
        .filter(|_| five_hour.is_valid());
    let restrictions = Restrictions {
        ordinary_usage_allowed: o.get("ordinaryUsageAllowed").and_then(Value::as_bool),
        // An unknown or wrong-typed value still restricts (fail closed).
        rate_limit_reached_type: match snap.get("rateLimitReachedType") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => Some("<malformed>".into()),
        },
        spend_control_reached: snap.get("spendControlReached").and_then(Value::as_bool),
    };
    Ok(CodexLimits {
        source,
        five_hour,
        weekly,
        restrictions,
        credits: map_credits(o.get("rateLimitResetCredits")),
        plan_type: non_empty_str(snap, "planType"),
        five_hour_used_percent,
    })
}

/// One successful Codex read.
#[derive(Debug, Clone, PartialEq)]
pub struct CodexObservation {
    pub cli_version: String,
    pub account: CodexAccount,
    pub limits: CodexLimits,
}

fn raw_json(r: &Raw) -> Value {
    match r {
        Raw::Missing => json!("<missing>"),
        Raw::Null => Value::Null,
        Raw::Num(x) => json!(x),
        Raw::Str(s) => json!(s),
        Raw::Bool(b) => json!(b),
        Raw::Obj => json!({}),
        Raw::Arr => json!([]),
    }
}

impl CodexObservation {
    pub fn values(&self) -> UnitValues {
        UnitValues {
            five_hour: self.limits.five_hour,
            weekly: self.limits.weekly,
        }
    }

    /// The 5h read for the idle rule (§3.1), when the window is valid with a known reset.
    pub fn idle_read(&self, at: Epoch, generation: u32) -> Option<CodexIdleRead> {
        Some(CodexIdleRead {
            at,
            generation,
            used_percent: self.limits.five_hour_used_percent?,
            resets_at: self.limits.five_hour.resets_at?,
        })
    }

    /// Canonical adapter output (the V1 golden "unit JSON"): keys sorted, compact.
    pub fn doc(&self) -> Value {
        let identity = match &self.account.identity {
            CodexIdentity::Verified(s) => json!({
                "verified": true, "userId": s.user_id, "chatgptAccountId": s.chatgpt_account_id,
            }),
            CodexIdentity::Unverified { missing } => {
                json!({ "verified": false, "missing": missing })
            }
        };
        let credits = match &self.limits.credits.credits {
            CreditList::Absent => json!("absent"),
            CreditList::Malformed => json!("malformed"),
            CreditList::WellFormed(c) => json!(
                c.iter()
                    .map(|c| json!({ "id": c.id, "status": c.status }))
                    .collect::<Vec<_>>()
            ),
        };
        let r = &self.limits.restrictions;
        json!({
            "provider": "codex",
            "cliVersion": self.cli_version,
            "accountType": self.account.account_type,
            "email": self.account.email,
            "planType": self.account.plan_type,
            "workspaceName": self.account.workspace_name,
            "identity": identity,
            "limitSource": self.limits.source,
            "fiveHour": WindowDoc::from(&self.limits.five_hour),
            "weekly": WindowDoc::from(&self.limits.weekly),
            "fiveHourUsedPercent": self.limits.five_hour_used_percent,
            "restrictions": {
                "ordinaryUsageAllowed": r.ordinary_usage_allowed,
                "rateLimitReachedType": r.rate_limit_reached_type,
                "spendControlReached": r.spend_control_reached,
            },
            "resetCredits": {
                "availableCount": raw_json(&self.limits.credits.available_count),
                "validCount": self.limits.credits.valid_count(),
                "credits": credits,
            },
        })
    }
}

/// Maps the two raw results of one read.
pub fn map_read(
    account: &Value,
    rate_limits: &Value,
    cli_version: &str,
) -> Result<CodexObservation, ReadError> {
    Ok(CodexObservation {
        cli_version: cli_version.to_string(),
        account: map_account(account)?,
        limits: map_rate_limits(rate_limits)?,
    })
}

/// How a card relates to the default login (§2 F03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimaryMatch {
    /// Cyan border and `PRIMARY APP`: both stable identities verified and equal.
    Primary,
    /// `EMAIL APP`: the emails match but the stable identities do not (or one is unverified).
    EmailOnly,
    None,
}

pub fn primary_match(default_login: &CodexAccount, card: &CodexAccount) -> PrimaryMatch {
    if let (Some(a), Some(b)) = (default_login.identity.stable(), card.identity.stable())
        && a == b
    {
        return PrimaryMatch::Primary;
    }
    let email = |a: &CodexAccount| a.email.as_deref().map(|e| e.trim().to_lowercase());
    match (email(default_login), email(card)) {
        (Some(a), Some(b)) if !a.is_empty() && a == b => PrimaryMatch::EmailOnly,
        _ => PrimaryMatch::None,
    }
}

/// One card of the Codex board after Discover (§5.1): the default login is marked on the card
/// with the same stable identity, or appears as its own read-only `Desktop` card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardCard {
    pub id: String,
    pub desktop: bool,
    pub primary: PrimaryMatch,
}

/// Cards for registered/managed accounts plus the default login. Two stable identities are never
/// merged, so every account keeps its own card.
pub fn board(
    default_login: Option<&CodexAccount>,
    accounts: &[(String, CodexAccount)],
) -> Vec<BoardCard> {
    let mut cards: Vec<BoardCard> = accounts
        .iter()
        .map(|(id, a)| BoardCard {
            id: id.clone(),
            desktop: false,
            primary: default_login.map_or(PrimaryMatch::None, |d| primary_match(d, a)),
        })
        .collect();
    if default_login.is_some() && !cards.iter().any(|c| c.primary == PrimaryMatch::Primary) {
        cards.push(BoardCard {
            id: "Desktop".into(),
            desktop: true,
            primary: PrimaryMatch::None,
        });
    }
    cards
}

// ---------------------------------------------------------------------------------------------
// JSON-RPC client

/// Raw results of one read, kept for fixtures (V1) and diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct CodexRawRead {
    pub initialize: Value,
    pub account: Value,
    pub rate_limits: Value,
    /// Server notifications seen during the read (ignored by the mapping).
    pub notifications: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexRead {
    pub observation: CodexObservation,
    pub raw: CodexRawRead,
    pub binary_id: BinaryId,
}

fn classify_rpc_error(method: &str, e: &Value) -> ReadError {
    let msg = e
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("error")
        .to_string();
    let lower = msg.to_lowercase();
    if [
        "auth",
        "login",
        "log in",
        "logged in",
        "signed in",
        "sign in",
        "unauthorized",
        "401",
        "token",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        ReadError::Auth(format!("{method}: {msg}"))
    } else {
        ReadError::Provider(format!("{method}: {msg}"))
    }
}

/// One `codex app-server` process speaking newline-delimited JSON-RPC 2.0.
pub struct Session {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
    next_id: i64,
    notifications: Vec<Value>,
}

impl Session {
    pub fn start(binary: &Path, codex_home: &Path, job: &Job) -> Result<Self, ReadError> {
        let mut cmd = Command::new(binary);
        cmd.arg("app-server")
            .env("CODEX_HOME", codex_home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = job
            .spawn(&mut cmd)
            .map_err(|e| ReadError::Spawn(e.to_string()))?;
        let stdin = child.stdin.take().expect("piped stdin");
        let out = BufReader::new(child.stdout.take().expect("piped stdout"));
        Ok(Self {
            child,
            stdin,
            out,
            next_id: 0,
            notifications: Vec::new(),
        })
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    async fn write(&mut self, msg: &Value) -> Result<(), ReadError> {
        let mut line = serde_json::to_vec(msg).expect("serializable");
        line.push(b'\n');
        self.stdin
            .write_all(&line)
            .await
            .map_err(|e| ReadError::Provider(format!("write failed: {e}")))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| ReadError::Provider(format!("write failed: {e}")))
    }

    /// Sends one request from [`READ_ONLY_METHODS`] and waits for its reply.
    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value, ReadError> {
        if !READ_ONLY_METHODS.contains(&method) {
            return Err(ReadError::Refused(format!(
                "{method} is not a read-only method"
            )));
        }
        self.next_id += 1;
        let id = self.next_id;
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        let mut line = String::new();
        loop {
            line.clear();
            let n = self
                .out
                .read_line(&mut line)
                .await
                .map_err(|e| ReadError::Provider(format!("read failed: {e}")))?;
            if n == 0 {
                return Err(ReadError::Provider(format!(
                    "app-server exited before replying to {method}"
                )));
            }
            let text = line.trim();
            if text.is_empty() {
                continue;
            }
            let msg: Value = match serde_json::from_str(text) {
                Ok(m) => m,
                Err(_) if text.starts_with('{') => {
                    return Err(ReadError::Malformed(format!(
                        "truncated or invalid JSON-RPC message during {method}"
                    )));
                }
                Err(_) => continue, // a stray non-JSON line is ignored
            };
            let is_reply =
                msg.get("id").and_then(Value::as_i64) == Some(id) && msg.get("method").is_none();
            if !is_reply {
                if msg.get("method").is_some() && msg.get("id").is_none() {
                    self.notifications.push(msg);
                }
                continue; // other ids and server requests are not ours
            }
            if let Some(e) = msg.get("error") {
                return Err(classify_rpc_error(method, e));
            }
            return msg.get("result").cloned().ok_or_else(|| {
                ReadError::Malformed(format!("reply to {method} has neither result nor error"))
            });
        }
    }

    pub async fn notify_initialized(&mut self) -> Result<(), ReadError> {
        self.write(&json!({ "jsonrpc": "2.0", "method": INITIALIZED }))
            .await
    }

    /// `initialize` and the `initialized` notification.
    pub async fn initialize(&mut self) -> Result<Value, ReadError> {
        let r = self
            .call(
                "initialize",
                json!({
                    "clientInfo": { "name": "aq", "title": "AI Quota", "version": env!("CARGO_PKG_VERSION") },
                    "capabilities": { "experimentalApi": true },
                }),
            )
            .await?;
        self.notify_initialized().await?;
        Ok(r)
    }

    /// `initialize`, `initialized`, `account/read`, `account/rateLimits/read`.
    pub async fn read_all(&mut self) -> Result<CodexRawRead, ReadError> {
        let initialize = self.initialize().await?;
        let account = self
            .call("account/read", json!({ "refreshToken": false }))
            .await?;
        let rate_limits = self.call("account/rateLimits/read", json!({})).await?;
        Ok(CodexRawRead {
            initialize,
            account,
            rate_limits,
            notifications: std::mem::take(&mut self.notifications),
        })
    }

    /// Closes stdin and kills the process (the job also kills any descendant).
    pub async fn close(mut self) {
        // Dropping closes the pipe; every request was flushed when it was sent. Flushing again here
        // panics inside tokio when the runtime is shutting down and has cancelled the last write.
        drop(self.stdin);
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}

/// Reads Codex profiles: one short-lived app-server per read, inside the shared job.
#[derive(Clone)]
pub struct CodexReader {
    pub job: Arc<Job>,
    pub versions: Arc<VersionCache>,
    pub timeout: Duration,
}

impl CodexReader {
    pub fn new(job: Arc<Job>, versions: Arc<VersionCache>) -> Self {
        Self {
            job,
            versions,
            timeout: TIMEOUT,
        }
    }

    /// One read of the profile at `codex_home` with `binary`, bounded by `self.timeout` and
    /// `cancel`. On timeout or cancellation the child is killed.
    pub async fn read(
        &self,
        binary: &Path,
        codex_home: &Path,
        cancel: &Cancel,
    ) -> Result<CodexRead, ReadError> {
        let work = async {
            let (version, binary_id) = self.versions.version_of(binary, &self.job, cancel).await?;
            let mut session = Session::start(binary, codex_home, &self.job)?;
            let raw = session.read_all().await;
            session.close().await;
            let raw = raw?;
            let observation = map_read(&raw.account, &raw.rate_limits, &version)?;
            Ok(CodexRead {
                observation,
                raw,
                binary_id,
            })
        };
        tokio::select! {
            r = tokio::time::timeout(self.timeout, work) => r.unwrap_or(Err(ReadError::Timeout)),
            () = cancel.cancelled() => Err(ReadError::Cancelled),
        }
    }
}

/// Why an interactive `codex login` did not finish (§5.3), as far as the CLI reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginError {
    Cancelled,
    Timeout,
    PortBusy,
    Network,
    Denied,
    Spawn(String),
    /// Any other exit, with its code.
    Failed(Option<i32>),
}

fn classify_login(output: &str, code: Option<i32>) -> LoginError {
    let t = output.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&[
        "address already in use",
        "port is already",
        "os error 10048",
    ]) {
        LoginError::PortBusy
    } else if has(&["cancelled", "canceled"]) {
        LoginError::Cancelled
    } else if has(&["access_denied", "access denied", "was denied"]) {
        LoginError::Denied
    } else if has(&["timed out", "timeout"]) {
        LoginError::Timeout
    } else if has(&[
        "network",
        "dns error",
        "connection refused",
        "error sending request",
    ]) {
        LoginError::Network
    } else {
        LoginError::Failed(code)
    }
}

/// Runs the official interactive `codex login` with `CODEX_HOME` = `codex_home`. Called only
/// when the user clicks Add (§5.3). The CLI opens the browser itself; its output is used to
/// classify a failure and is never logged.
pub async fn login(
    binary: &Path,
    codex_home: &Path,
    job: &Job,
    timeout: Duration,
    cancel: &Cancel,
) -> Result<(), LoginError> {
    use tokio::io::AsyncReadExt;
    let mut cmd = Command::new(binary);
    cmd.arg("login")
        .env("CODEX_HOME", codex_home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = job
        .spawn(&mut cmd)
        .map_err(|e| LoginError::Spawn(e.to_string()))?;
    let (mut out, mut err) = (
        child.stdout.take().expect("piped stdout"),
        child.stderr.take().expect("piped stderr"),
    );
    let text = tokio::spawn(async move {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let _ = tokio::join!(out.read_to_end(&mut a), err.read_to_end(&mut b));
        a.extend(b);
        String::from_utf8_lossy(&a).into_owned()
    });
    let status = tokio::select! {
        s = child.wait() => s.map_err(|e| LoginError::Spawn(e.to_string()))?,
        () = tokio::time::sleep(timeout) => {
            let _ = child.kill().await;
            return Err(LoginError::Timeout);
        }
        () = cancel.cancelled() => {
            let _ = child.kill().await;
            return Err(LoginError::Cancelled);
        }
    };
    if status.success() {
        return Ok(());
    }
    let text = tokio::time::timeout(crate::job::DRAIN_GRACE, text)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    Err(classify_login(&text, status.code()))
}

/// Where a Codex unit lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexTarget {
    pub binary: PathBuf,
    pub codex_home: PathBuf,
}
