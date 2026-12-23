# AI Quota 5.3 — Progress

This file tracks progress against the approved **PLAN 5.3** (`docs/review/PLAN-AI-Quota-5.3-candidate.md`, SHA-256 `9F970D6B…2414`) and **SPEC 5.3** (`C8DE7466…F8C6`). Approved amendments, both on 2026-12-23:
- A1, Antigravity single-account: `docs/review/AMD-20261223-11-A1-Approval.md`.
- A2, Antigravity multi-account on isolation-verified `agy` versions, with OD-8: `docs/review/AMD-20261223-12-A2-Approval.md`.

PLAN 5.1 (`0C36DA7D…F150`) is the base. M0–M2 were done under it, and neither amendment changes their results. The PLAN is hash-pinned and is not edited, so its milestone table has no checkboxes. Exit criteria and gates are defined only in the PLAN.

## Milestones

- [x] **M0 · Repo** — workspace skeleton, `scripts/check.ps1`, fakes skeleton. Commit `f9e86a0`.
- [x] **M1 · Core** — `aq-core` domain rules, V8 harness, frozen §6.5 golden files. Commit `b51bce1` (2026-12-23).
  - All M1 tests pass: T01–T05, T06a, T13a, T26–T28, T33, T37, T38a, T42, T45a, T49, T50a. `scripts/check.ps1` exits 0.
  - V8: FAIL under the no-margin rule, by noise-level margins in 3 of 6 configurations. The Owner kept ADR 0003 (decision D1). T26 is a regression lock on the accepted result. See `docs/review/evidence/V8-result.md`.
  - The Owner accepted SPEC interpretations Q1–Q8 (decision D2). See `docs/review/evidence/M1-owner-decisions.md`.
  - Open follow-up: Q7, where a catalog change stales every unit. Review it in M3/M4.
- [x] **M2 · Providers** — exit criteria met. Commit `1eafdf7` (2026-12-23).
  - On fakes and fixtures, T11, T12, T13b, the T14 adapter part and the T27 adapter part pass. `scripts/check.ps1` passes, and the M1 tests stay green.
  - Read-only real-CLI runs were recorded. See `docs/review/evidence/M2-real-cli-run.md`.
  - V1 PASS. Real fixtures exist for:
    - `codex-cli 0.179.0`;
    - `agy 1.6.2 5h-weekly`;
    - `agy 1.6.2 weekly-only`.
  - `agy 1.6.1` was dropped from the capability matrix (Owner decision D3). See `docs/review/evidence/V1-result.md`.
  - C11: agy 1.6.2 keeps its token in Windows Credential Manager, so `USERPROFILE` does not isolate the login. Owner decision **D6**: Antigravity is single-account, read-only, monitoring the machine's default login. It took effect through amendment A1 (SPEC/PLAN 5.2, ADR 0007). See `docs/review/evidence/C11-agy-profile-isolation.md`. **Superseded by A2:** with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`, `agy` 1.6.3 isolates logins (C12, V10 PASS). Multi-account is allowed on isolation-verified versions; on every other version A1's single-account behaviour applies.
  - The Owner accepted SPEC interpretations Q9–Q11 as proposed. Q9 covers the `agy` `"disabled": true` bucket; **D7** tightens it so a disabled bucket is never idle. See `docs/review/evidence/M2-owner-decisions.md`.
  - Deferred: fake-codex reset outcomes (M7); the model list and wake recording (M6b); the GUI part of T14 (M4); V9.
- [ ] **M3 · Store** — T48, T51 and T53 must pass, including T51(a8) and (a12–a15). These conditions come from the design approval.
- [ ] **M4 · GUI + CLI** — M4b covers:
  - Antigravity Register on isolation-verified versions;
  - the `agy` runner's two run kinds and the identity bracket;
  - `aq-capture --profile`, which must set the variable and refuse unverified versions;
  - T54 and T55.

  Before M4b, add V1 fixtures for `agy` 1.6.3, and the attempt statuses `isolation_unverified` and `identity_changed`; these add to the golden files without changing existing entries.
- [ ] **M5 · Accounts** — Codex, plus Antigravity Add/Re-login with the isolation protocol (A2). T56 is part of its exit, and one Owner-run Antigravity Add is recorded.
- [ ] **M6a · Shim**
- [ ] **M6b · Wake** — the gates are V3–V5. W2 must bind to the finished terminal reply, and an inconclusive follow-up read must suspend the unit. Implement D7 here: a disabled `agy` bucket is never idle. V5 and T35 run on `agy` 1.6.3 with a managed profile (OD-8).
- [ ] **M7 · Reset** — the gates are V6–V7.
- [ ] **M8 · Release** — the gates are V2, V8 and V9, and T51/T53 must pass on the release build.

**Gate V10** (Antigravity login isolation) is Owner-run, per new `agy` version, with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`. `agy` 1.6.3 is PASS (`docs/review/evidence/V10-result.md`); `agy` 1.6.2 is not tested. After `agy` updates itself, profiles stay unread until V10 passes on the new version.
