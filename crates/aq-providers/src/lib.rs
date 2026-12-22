//! Provider adapters. M2 fills these in; see SPEC-AI-Quota-5.0 §3 and ADR 0002.

/// Codex: JSON-RPC 2.0 over stdio to `codex app-server`, with `CODEX_HOME` per profile.
pub mod codex {
    /// Methods used, in call order.
    pub const METHODS: [&str; 3] = ["initialize", "account/read", "account/rateLimits/read"];
}

/// Antigravity: `agy usage --json` and `agy login --status`, with `USERPROFILE` per profile.
pub mod antigravity {
    pub const USAGE_ARGS: [&str; 2] = ["usage", "--json"];
    pub const STATUS_ARGS: [&str; 2] = ["login", "--status"];
}
