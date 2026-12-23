//! The sanitized `log` table (SPEC §6.6, §6.8): rows carry correlation id, version, stage and
//! outcome; tokens, login URLs with codes, cookies and email addresses never reach it.
//! Retention is 30 days.

use crate::Result;
use crate::store::Store;
use rusqlite::params;

pub const RETENTION_SECS: i64 = 30 * 86_400;

#[derive(Debug, Clone, Default)]
pub struct LogEntry {
    pub ts: i64,
    pub correlation_id: Option<String>,
    pub app_version: String,
    pub component: String,
    pub event: String,
    pub unit: Option<String>,
    pub stage: Option<String>,
    pub reason: Option<String>,
    pub outcome: Option<String>,
    pub freshness: Option<String>,
    pub attempt: Option<String>,
}

const SECRET_KEYS: [&str; 9] = [
    "token", "code", "cookie", "session", "secret", "password", "key", "auth", "bearer",
];

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '=' | '+' | '/')
}

fn sanitize_word(w: &str) -> String {
    let lower = w.to_ascii_lowercase();
    // URLs: keep scheme and host only.
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = &w[w.find("//").unwrap() + 2..];
        let host: String = rest
            .chars()
            .take_while(|c| *c != '/' && *c != '?' && *c != '#')
            .collect();
        let host = host.rsplit('@').next().unwrap_or("").to_string();
        return format!("{}//{host}/<redacted>", &w[..w.find("//").unwrap()]);
    }
    // Email addresses.
    if let Some(at) = w.find('@') {
        let (l, r) = (&w[..at], &w[at + 1..]);
        if !l.is_empty() && r.contains('.') {
            return "<email>".into();
        }
    }
    // key=value or key:value with a secret-looking key.
    for sep in ['=', ':'] {
        if let Some(i) = w.find(sep) {
            let k = lower[..i].trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if SECRET_KEYS.iter().any(|s| k.contains(s)) && i + 1 < w.len() {
                return format!("{}{sep}<redacted>", &w[..i]);
            }
        }
    }
    // JWTs and long opaque tokens.
    let core: String = w.chars().filter(|c| is_token_char(*c)).collect();
    if core.starts_with("eyJ") && core.matches('.').count() >= 2 {
        return "<redacted>".into();
    }
    let longest_run = w
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .map(str::len)
        .max()
        .unwrap_or(0);
    if longest_run >= 32 {
        return "<redacted>".into();
    }
    w.to_string()
}

/// Remove secrets and personal data from free text. Words after `Bearer` are redacted too.
pub fn sanitize(text: &str) -> String {
    let mut out = Vec::new();
    let mut redact_next = false;
    for w in text.split(' ') {
        if redact_next && !w.is_empty() && !w.eq_ignore_ascii_case("bearer") {
            out.push("<redacted>".to_string());
            redact_next = false;
            continue;
        }
        if w.eq_ignore_ascii_case("bearer") || w.eq_ignore_ascii_case("authorization:") {
            redact_next = true;
        }
        out.push(sanitize_word(w));
    }
    out.join(" ")
}

impl Store {
    /// Insert a sanitized row and drop rows older than 30 days.
    pub fn log(&self, e: &LogEntry) -> Result<()> {
        self.require_writer()?;
        let s = |v: &Option<String>| v.as_deref().map(sanitize);
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO log (id, ts, correlation_id, app_version, component, event, unit, stage,
                              reason, outcome, freshness, attempt)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                uuid::Uuid::new_v4().to_string(),
                e.ts,
                s(&e.correlation_id),
                sanitize(&e.app_version),
                sanitize(&e.component),
                sanitize(&e.event),
                s(&e.unit),
                s(&e.stage),
                s(&e.reason),
                s(&e.outcome),
                s(&e.freshness),
                s(&e.attempt),
            ],
        )?;
        tx.execute("DELETE FROM log WHERE ts < ?1", [e.ts - RETENTION_SECS])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn redacts_secrets_and_personal_data() {
        let cases = [
            ("user a.b@example.com signed in", "user <email> signed in"),
            (
                "open https://auth.example.com/cb?code=abc123&state=x",
                "open https://auth.example.com/<redacted>",
            ),
            ("access_token=xyz", "access_token=<redacted>"),
            (
                "Authorization: Bearer abc.def",
                "Authorization: Bearer <redacted>",
            ),
            ("jwt eyJhbGciOi.eyJzdWIi.c2ln", "jwt <redacted>"),
            ("id 0123456789abcdef0123456789abcdef01", "id <redacted>"),
            ("stage R7b outcome blocked", "stage R7b outcome blocked"),
        ];
        for (input, want) in cases {
            assert_eq!(sanitize(input), want, "{input}");
        }
    }
}
