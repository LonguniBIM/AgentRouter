//! Sanitization of provider output before it is written anywhere (SPEC 5.1 §6.3 fixtures, §6.8).
//!
//! Emails, account and user ids, workspace names, credit ids, balances, tokens, URL query strings,
//! user names, host names and user paths are replaced by **stable placeholders**: the same real
//! value always gets the same placeholder within one [`Sanitizer`], and the JSON structure and
//! value types are kept. [`check`] verifies a sanitized text has no leftover email, long hex or
//! base64 run, or user path.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Domain of every placeholder email.
pub const PLACEHOLDER_DOMAIN: &str = "example.invalid";

#[derive(Debug, Default)]
pub struct Sanitizer {
    maps: BTreeMap<&'static str, BTreeMap<String, String>>,
    /// Literal strings (user name, host name, profile path) replaced wherever they occur.
    literals: Vec<(String, String)>,
    /// What was replaced, by kind (counts only, never values).
    pub report: BTreeMap<&'static str, usize>,
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=' | '.')
}

/// Runs of token characters at least `min` long that look like secrets or ids: they contain a
/// digit and a letter, or are pure hex.
fn long_runs(s: &str, min: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let b: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < b.len() {
        if !is_token_char(b[i].1) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && is_token_char(b[i].1) {
            i += 1;
        }
        let end_byte = if i < b.len() { b[i].0 } else { s.len() };
        let run = &s[b[start].0..end_byte];
        let core = run.trim_matches(|c| c == '.' || c == '-' || c == '/');
        let has_digit = core.chars().any(|c| c.is_ascii_digit());
        let has_alpha = core.chars().any(|c| c.is_ascii_alphabetic());
        let is_hex = core.chars().all(|c| c.is_ascii_hexdigit()) && !core.is_empty();
        let looks_url_or_path = run.contains("://") || run.matches('/').count() > 2;
        if core.len() >= min && ((has_digit && has_alpha) || is_hex) && !looks_url_or_path {
            out.push((b[start].0, end_byte));
        }
    }
    out
}

fn email_spans(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (at, _) in s.match_indices('@') {
        let start = s[..at]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || "._%+-".contains(c)))
            .map_or(0, |i| i + 1);
        let end = s[at + 1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || ".-".contains(c)))
            .map_or(s.len(), |i| at + 1 + i);
        let domain = s[at + 1..end].trim_end_matches('.');
        if start < at && domain.contains('.') {
            out.push((start, at + 1 + domain.len()));
        }
    }
    out
}

impl Sanitizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the current user's profile paths and host name as literals to replace. (The bare user
    /// name is not replaced: a common word such as a default account name would corrupt text.)
    pub fn with_environment(mut self) -> Self {
        let mut add = |real: Option<String>, placeholder: &str| {
            if let Some(r) = real.filter(|r| r.len() >= 3) {
                self.literals.push((r, placeholder.to_string()));
            }
        };
        add(std::env::var("USERPROFILE").ok(), "%USERPROFILE%");
        add(std::env::var("LOCALAPPDATA").ok(), "%LOCALAPPDATA%");
        add(std::env::var("APPDATA").ok(), "%APPDATA%");
        add(std::env::var("COMPUTERNAME").ok(), "<host>");
        // Longest first, so a profile path wins over the bare user name inside it.
        self.literals
            .sort_by_key(|(r, _)| std::cmp::Reverse(r.len()));
        self
    }

    pub fn with_literal(mut self, real: &str, placeholder: &str) -> Self {
        self.literals
            .push((real.to_string(), placeholder.to_string()));
        self.literals
            .sort_by_key(|(r, _)| std::cmp::Reverse(r.len()));
        self
    }

    fn placeholder(
        &mut self,
        kind: &'static str,
        real: &str,
        make: impl Fn(usize) -> String,
    ) -> String {
        *self.report.entry(kind).or_default() += 1;
        let m = self.maps.entry(kind).or_default();
        if let Some(p) = m.get(real) {
            return p.clone();
        }
        let p = make(m.len() + 1);
        m.insert(real.to_string(), p.clone());
        p
    }

    pub fn email(&mut self, real: &str) -> String {
        let norm = real.trim().to_lowercase();
        if norm.ends_with(&format!("@{PLACEHOLDER_DOMAIN}")) {
            return real.to_string();
        }
        self.placeholder("email", &norm, |n| format!("user-{n}@{PLACEHOLDER_DOMAIN}"))
    }

    /// Sanitizes free text: literals, emails, URL query strings, long id/token runs.
    pub fn text(&mut self, s: &str) -> String {
        let mut out = s.to_string();
        for (real, ph) in self.literals.clone() {
            let lower = out.to_lowercase();
            let needle = real.to_lowercase();
            let mut res = String::new();
            let mut last = 0;
            for (i, _) in lower.match_indices(&needle) {
                res.push_str(&out[last..i]);
                res.push_str(&ph);
                last = i + needle.len();
                *self.report.entry("literal").or_default() += 1;
            }
            res.push_str(&out[last..]);
            out = res;
        }
        for (a, b) in email_spans(&out).into_iter().rev() {
            let ph = self.email(&out[a..b]);
            out.replace_range(a..b, &ph);
        }
        // URL query strings may carry codes or tokens.
        while let Some(q) = out
            .find("://")
            .and_then(|p| out[p..].find('?').map(|i| p + i))
        {
            let end = out[q..]
                .find(|c: char| c.is_whitespace() || c == '"')
                .map_or(out.len(), |i| q + i);
            if &out[q..end] == "?<redacted>" {
                break;
            }
            out.replace_range(q..end, "?<redacted>");
            *self.report.entry("url-query").or_default() += 1;
        }
        for (a, b) in long_runs(&out, 24).into_iter().rev() {
            let real = out[a..b].to_string();
            let ph = self.placeholder("token", &real, |n| format!("redacted-{n}"));
            out.replace_range(a..b, &ph);
        }
        out
    }

    /// Sanitizes a JSON value, keeping its structure and types.
    pub fn json(&mut self, v: &Value) -> Value {
        self.json_at(None, v)
    }

    fn json_at(&mut self, key: Option<&str>, v: &Value) -> Value {
        let k = key.map(str::to_ascii_lowercase);
        let k = k.as_deref();
        match v {
            Value::Object(m) => {
                let mut o = Map::new();
                for (kk, vv) in m {
                    o.insert(kk.clone(), self.json_at(Some(kk), vv));
                }
                Value::Object(o)
            }
            Value::Array(a) => Value::Array(a.iter().map(|x| self.json_at(key, x)).collect()),
            Value::String(s) => Value::String(match k {
                Some("email") => self.email(s),
                Some("userid" | "user_id") => {
                    self.placeholder("user-id", s, |n| format!("user-{n:04}"))
                }
                Some("chatgptaccountid" | "accountid" | "account_id") => {
                    self.placeholder("account-id", s, |n| format!("acct-{n:04}"))
                }
                Some("workspacename") => {
                    self.placeholder("workspace", s, |n| format!("Workspace {n}"))
                }
                Some("conversation_id" | "conversationid") if !s.is_empty() => {
                    self.placeholder("conversation-id", s, |n| format!("conversation-{n}"))
                }
                Some("balance") => "0".to_string(),
                // Free-text diagnostics (e.g. `configWarning`) can name local settings.
                Some("summary" | "details") => {
                    *self.report.entry("free-text").or_default() += 1;
                    "<redacted-text>".to_string()
                }
                _ => self.text(s),
            }),
            Value::Number(_) if k == Some("balance") => Value::from(0),
            other => other.clone(),
        }
    }
}

/// Findings of [`check`]: each is a short description, never the offending value.
pub fn check(text: &str, allowed_hashes: &[String]) -> Vec<String> {
    let mut findings = Vec::new();
    for (a, b) in email_spans(text) {
        if !text[a..b]
            .to_lowercase()
            .ends_with(&format!("@{PLACEHOLDER_DOMAIN}"))
        {
            findings.push(format!("email-like text at byte {a}"));
        }
    }
    for (a, b) in long_runs(text, 24) {
        let run = &text[a..b];
        if !allowed_hashes.iter().any(|h| run.contains(h.as_str())) {
            findings.push(format!("long id/token run of {} chars at byte {a}", b - a));
        }
    }
    if let Ok(v) = std::env::var("COMPUTERNAME")
        && v.len() >= 3
        && text.to_lowercase().contains(&v.to_lowercase())
    {
        findings.push("contains the COMPUTERNAME value".to_string());
    }
    if text.contains(":\\Users\\") || text.contains(":\\\\Users\\\\") || text.contains("/Users/") {
        findings.push("user path".into());
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replaces_identifiers_with_stable_placeholders_and_keeps_structure() {
        let mut s = Sanitizer::new().with_literal("C:\\Users\\alice", "%USERPROFILE%");
        let v = json!({
            "account": { "email": "Alice@Corp.com", "planType": "team", "workspaceName": "Alice's team" },
            "userId": "user-AbC123xyz", "workspaceRouting": { "chatgptAccountId": "3f2a9c1e-0000-4000-8000-1234567890ab" },
            "note": "mail alice@corp.com from C:\\Users\\alice\\x at https://x.test/cb?code=SECRET123",
            "credits": [{ "id": "cr_9f8e7d6c5b4a39281706f5e4d3c2b1a0", "status": "available" }],
            "balance": "12.50", "n": 3, "list": [1, 2]
        });
        let out = s.json(&v);
        assert_eq!(out["account"]["email"], "user-1@example.invalid");
        assert_eq!(out["account"]["planType"], "team");
        assert_eq!(out["userId"], "user-0001");
        assert_eq!(out["workspaceRouting"]["chatgptAccountId"], "acct-0001");
        assert_eq!(out["account"]["workspaceName"], "Workspace 1");
        let note = out["note"].as_str().unwrap();
        assert!(note.contains("user-1@example.invalid"), "{note}");
        assert!(
            note.contains("%USERPROFILE%\\x") && note.contains("?<redacted>"),
            "{note}"
        );
        assert!(
            out["credits"][0]["id"]
                .as_str()
                .unwrap()
                .starts_with("redacted-")
        );
        assert_eq!(out["balance"], "0");
        assert_eq!(
            (out["n"].clone(), out["list"].clone()),
            (json!(3), json!([1, 2]))
        );
        assert!(
            check(&out.to_string(), &[]).is_empty(),
            "{:?}",
            check(&out.to_string(), &[])
        );
        assert!(!check(&v.to_string(), &[]).is_empty());
    }
}
