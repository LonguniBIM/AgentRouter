# AI Quota 5.7

Rust rewrite of AI Quota: a Windows dashboard for Codex and Antigravity quota across many accounts.

- Specification (authoritative): [SPEC 5.7](docs/review/SPEC-AI-Quota-5.7-candidate.md), approved through amendments A1–A6 (approval records in [docs/review](docs/review))
- Plan and acceptance tests: [PLAN 5.7](docs/review/PLAN-AI-Quota-5.7-candidate.md)
- Progress by milestone: [docs/PROGRESS.md](docs/PROGRESS.md) (M0–M4b done; v0.1.0 released, [download](https://github.com/LonguniBIM/AgentRouter/releases/tag/v0.1.0); M5 · Accounts, v0.2, done on its branch and waiting for the merge)
- Decisions: [docs/adr](docs/adr)
- Superseded: [SPEC 5.0](SPEC-AI-Quota-5.0.md), [PLAN 5.0](PLAN-AI-Quota-5.0.md)
- Previous version, for reference: [SPEC 4.1](SPEC-AI-Quota-4.1.md), [PLAN 4.1](PLAN-AI-Quota-4.1.md)

## Build

```powershell
cargo build --release
./scripts/check.ps1
```

Binaries: `aq-gui` (window), `aq` (CLI), `aq-shim` (v0.2 `codex.exe` shim), `fake-codex` and `fake-agy` (test doubles).
