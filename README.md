# AI Quota 5.0

Rust rewrite of AI Quota: a Windows dashboard for Codex and Antigravity quota across many accounts.

- Specification: [SPEC-AI-Quota-5.0.md](SPEC-AI-Quota-5.0.md)
- Plan and acceptance tests: [PLAN-AI-Quota-5.0.md](PLAN-AI-Quota-5.0.md)
- Decisions: [docs/adr](docs/adr)
- Previous version, for reference: [SPEC 4.1](SPEC-AI-Quota-4.1.md), [PLAN 4.1](PLAN-AI-Quota-4.1.md)

## Build

```powershell
cargo build --release
./scripts/check.ps1
```

Binaries: `aq-gui` (window), `aq` (CLI), `aq-shim` (v0.2 `codex.exe` shim), `fake-codex` and `fake-agy` (test doubles).
