# ADR 0002 — Read quota through the official CLIs, no PowerShell layer

Date: 2026-12-22 · Status: accepted

## Context
4.1 spawned PowerShell scripts that called the CLIs. We measured: PowerShell start ≈ 150–190 ms, Codex `account/rateLimits/read` 1–2 s (network), `agy usage --json` ≈ 3.8 s. The network calls dominate; PowerShell adds a layer without benefit.

## Decision
- Codex: talk JSON-RPC 2.0 to `codex app-server` over stdio, `CODEX_HOME` per profile. One short-lived process per account per refresh, concurrency 4. Methods: `initialize`, `account/read`, `account/rateLimits/read`, later `account/rateLimitResetCredit/consume`.
- Antigravity: run `agy usage --json` and `agy login --status` with `USERPROFILE` per profile.
- Do not call private HTTP endpoints (e.g. `cloudcode-pa.googleapis.com/v1internal:*`) and do not read tokens ourselves.

## Rejected
- Keeping app-server processes warm: ≈ 106 MB each, saves only ≈ 0.3 s of start-up.
- Private Google endpoints (as the Cockpit extension does): brittle and needs our own OAuth client.

## Consequences
Auth stays inside the vendor CLIs. Protocol drift is caught by the fakes plus a recorded real run per release. `GEMINI_CLI_HOME` and similar do not isolate `agy`; only `USERPROFILE` does, which is why there is no `agy` shim (ADR 0005).
