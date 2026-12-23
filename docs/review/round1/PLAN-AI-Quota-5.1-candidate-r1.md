# AI Quota 5.1 — Delivery and Acceptance Plan (CANDIDATE)

> **Candidate pending Final Design Review and Owner approval.** It revises the approved [PLAN 5.0](../../PLAN-AI-Quota-5.0.md) (SHA-256 `B90AA703…4B76`, commit `f9e86a0`), which stays authoritative until approval. Read with [SPEC 5.1 candidate](SPEC-AI-Quota-5.1-candidate.md). Changes are marked **Δ** with finding IDs from the [counter-review](CR-20261222-04-AI-Quota-5.0-Counter-Review.md).

## 1. Starting point

- **Machine facts (22 Dec 2026)** · Rust 1.100.1 (MSVC), VS Build Tools 2022, `codex-cli` 0.179.0 (desktop bundle in User PATH, plus an npm install), `agy` 1.6.1, Antigravity app. The 4.1 scripts are not on this machine.
- **Proven by spikes and probes** (`spike/`, `docs/review` C01–C08):
  - The Codex app-server read works.
  - The Codex 5h `resetsAt` slides while idle and is fixed once used.
  - `usedPercent` is an integer.
  - The reset API offers `idempotencyKey`, `creditId` and `alreadyRedeemed`.
  - `ordinaryUsageAllowed: null` means unknown.
  - `agy usage --json` shape, 3.2–4.7 s and ≈ 200 MB per run.
  - `USERPROFILE` is the only isolation for `agy`.
  - Junctioned `skills/`/`rules/` work in `CODEX_HOME`.
  - The egui grid renders and needs Segoe UI.
- **Δ Not yet proven (now gated, §3)** · Codex two-read idle rule (V3). Wake-up effect and cost (V4, V5). Shim transparency (V6). Reset ledger safety and provider semantics (V7). Rotation rule against a corrected simulation (V8). Makespan (V9). DPI/IME (V2). Real CLI fixtures (V1).

**Estimate** · v0.1 ≈ 9–11 days (was 7–9; the frozen contracts, validity table and per-unit freshness add work). v0.2 ≈ 8–10 days (was 6–8; generations, ledger, single writer, V3–V6). v0.3 ≈ 2–3 days (was 1–2; ledger recovery and V7). These exclude waiting for the Owner's sign-ins and live wake tests, and the Lightchart harness change.

## 2. Milestones

| Milestone | Days | Work, in order | Exit gate |
|---|---:|---|---|
| M0 · Repo | done | Workspace, crate skeletons, `scripts/check.ps1`, fakes skeleton (commit `f9e86a0`). | Builds; `aq --version`. |
| **Δ M1 · Contracts + core** | 2.5–3 | (1) **V8**: fix and rerun the simulation; record the result. (2) Domain types with the §3.4 validity table, unit state, eligibility (advisory/action), urgency band, recommendation, switching transition table (§4.3, pure), learning (§4.5), conservative runway (§4.4), action state machines (wake, reset) — test-first with a fake clock. (3) Freeze the §6.5 CLI JSON schemas as golden files. | T01–T05, T06a, T26–T28, T37, T42 pass with no CLI. V8 PASS recorded. |
| **Δ M2 · Providers** | 2–2.5 | (1) **V1**: capture and sanitize real fixtures for `codex-cli 0.179.0` and `agy 1.6.1`. (2) Codex JSON-RPC client, `agy` runner, mapping, two-read idle reads, capability matrix, timeouts, cancellation, Job Object. (3) `fake-codex` and `fake-agy` with scenario files, latency distributions and fault injection (hang, truncate, malformed, reset dedupe on/off). | T11–T14 pass against fakes and fixtures. V1 PASS. One recorded read-only run against the real CLIs. |
| **Δ M3 · Store** | 1.5 | `settings.json`, `snapshot.json`, `state.db` schema v1 (tables §6.6), migrations scaffold, backup API, single-writer access modes, path validation, sanitized log. | T22, T29, T38, T43 (schema part) pass. |
| **Δ M4 · GUI + CLI (v0.1)** | 2.5–3 | Single-instance guard, refresh coordinator with catalog revision and coalescing, egui dashboard, cards, menus, search/filter/sort/pin/rename, rotation line, badge, tray, toasts. `aq read/pick/plan` with exit codes. **V2** (DPI/IME), **V9** (makespan). | T06b, T07–T10, T19, T30a–c pass. V2, V9 PASS. Screenshots of both tabs at three widths and 125%/150%. **v0.1 release (M8).** |
| **Δ M5 · Accounts (v0.2)** | 2.5–3 | Catalog writes, add, re-login with generations and stable identity, hide/restore, Manage window, start-up pruning of generations. | T15–T18, T40 pass in a temporary data root. Default login unchanged. |
| **Δ M6a · Shim (v0.2)** | 1.5–2 | `aq-shim` read-only validation, real-binary resolution, config copy, launch and pass-through; PATH install/uninstall; target writer in the coordinator (§4.3). **V6**. | T31–T33, T36, T39, T41 pass. V6 PASS. |
| **Δ M6b · Wake-up (v0.2)** | 1.5–2 | Wake ledger, epochs, working hours, keep-awake, reconcile. **V3**, then **V4** and **V5** with the Owner. Capability matrix updated per result. | T34, T35 pass against fakes; V3 PASS. Wake for a provider is enabled only if its V4/V5 passed. **v0.2 release (M8).** |
| **Δ M7 · Reset (v0.3)** | 2–3 | Reset ledger with creditId, recovery, UI states. **V7**. | T20, T21 pass against `fake-codex` in every fault mode. V7 PASS and OD-1 decided. **v0.3 release (M8).** |
| M8 · Release | 1 per release | Regression, ACL and dependency check, package, upgrade and rollback test, log redaction. | T23–T25, T43 pass. |

**Dependencies**
- M1 → M2, M3. M2 and M3 can run in parallel. M2 + M3 → M4.
- M5 → M6a, M6b. M6a and M6b can run in parallel.
- M7 needs M3 (ledger) and M2 (reset fake), but is scheduled after v0.2.
- Write flows start only after v0.1 is released. Do not change the JSON contract, account ids and storage schema in the same release without a migration (SPEC §6.7).

**Follow-up outside this repo** · After v0.1, the Lightchart review harness can use `aq pick codex --json` → `codexHome`. Before that change, review its practice of copying `auth.json` into several runtime homes (NF-08, deferred to that change).

## 3. Δ Validation gates

The full definitions (hypothesis, baseline, workload, metrics, thresholds, budget, decision rule) are in counter-review section D. Summary:

| Gate | Before | Pass threshold | On fail |
|---|---|---|---|
| V1 real fixtures | M2 exit | All fixtures parse to the expected unit JSON; degraded cases follow SPEC §3.4 | Fix parser / add capability row |
| V2 DPI/IME | M4 exit | T06b passes; Telex text stored exactly | IME fail → ASCII-only nicknames + ADR note |
| V3 Codex idle rule | Codex wake | 0 false idle on ≥ 3 active, ≥ 3 idle observations | Codex wake disabled |
| V4 Codex wake cost | Codex wake | Window active ≤ 60 s; Δ5h ≤ 1 point | Codex wake disabled |
| V5 Antigravity wake | Antigravity wake | `gemini-5h` starts, `3p-5h` untouched | Antigravity wake disabled |
| V6 shim transparency | Shim enable | Byte-identical I/O and exit codes across 5 hosts; p95 overhead ≤ 30 ms | Fix, or launcher mode for that host |
| V7 reset ledger | Reset enable | Exactly one accepted debit in every fault scenario on the fake | Reset disabled; OD-1 |
| V8 rotation rule | M1 exit | Waste ≤ baseline + 0.5 pt, blocked ≤ baseline + 0.2 h, ≤ 12 switches/day at N=8 | Revisit ADR 0003 with Owner |
| V9 makespan | v0.1 release | First card ≤ p95 + 1 s; makespan ≤ ⌈N/c⌉ × p95 + 2 s; flat RSS/handles over 30 cycles | Tune concurrency/overhead |

## 4. Test data and how tests run

- **Δ** `fake-codex` speaks the app-server subset from a scenario file: identities with `userId` and `chatgptAccountId`, windows by duration in either order, sliding or fixed `resetsAt`, latency distributions, malformed or truncated JSON, hangs, unknown enums, notifications, model list, reset outcomes (`reset`, `nothingToReset`, `noCredit`, `alreadyRedeemed`), key dedupe on/off, creditId re-redeem allowed/refused, and "accept then drop the reply".
- `fake-agy` answers `usage --json` and `login --status` per `USERPROFILE`, including plans with and without 5h buckets, duplicate buckets and unknown windows, and `-p` wake (which records the targeted group).
- **Δ Real fixtures (V1)** under `tests/fixtures/protocol/`, sanitized per SPEC §6.3.
- The app reads CLI paths from settings, so tests point at the fakes. Write tests use a temporary data root, never the real `%LOCALAPPDATA%\AI-Quota` or `~/.codex`.
- Codex fixture: 14 accounts including acc1, acc2, acc10; two workspaces sharing one email and **Δ the same workspace display name**; one Desktop; one error with no email; one with missing `chatgptAccountId`; one hidden; one pending reset. Also empty and single-account sets.
- Antigravity fixture: ≥ 8 emails; groups `Gemini Models` and `Claude and GPT models`; plans with and without 5h; one duplicate and one preferred profile; one group with 5h missing and weekly 0.
- Values: 0, 1, 15, 15.1, 40, 40.1, 70, 99.9, 100, −1, 101, NaN, null, `{}`, wrong string, missing. Fixed clock with past, near and future resets, time-zone offsets, and a day boundary.

## 5. Acceptance matrix

| ID | Action | Required result | Milestone |
|---|---|---|---|
| T01 | **Δ** Read 15 Antigravity groups for 8 emails; one 5h field `{}`, weekly 0; one percent 101; one −1 | 8 cards. `{}`, 101 and −1 → N/A (`invalid`, not clamped); weekly 0 shows 0%. | M1 |
| T02 | Two Antigravity profiles, same email, one preferred | One card with the preferred profile's groups; no doubled quota. | M1 |
| T03 | Boundaries 15, 15.1, 40, 40.1 | Red, amber, amber, green. Missing declared weekly → neutral background. | M1 |
| T04 | **Δ** A weekly 40% in 6 h, 5h 80%; B 70% in 120 h, 5h 100%; C weekly N/A; D with `ordinaryUsageAllowed: null` | Badge A. Filter to B only → B. C never recommended. D advisory-eligible with flag, never action-eligible. Stale data never recommended. | M1 |
| T05 | **Δ** One window 0 and one missing; Codex windows given in reversed order; two windows of the same duration; an expired weekly reset | Matches "≤ 15%" and "Error / N/A"; reversed order classified by duration; duplicate → invalid for ranking; expired → stale. | M1 |
| T06a | **Δ** Column arithmetic for widths 650, 958, 1250, with and without a scrollbar, card counts 1–30 | 2, 3, 4 columns; clamped to card count. | M1 |
| T06b | **Δ** GUI at 650, 958, 1250 px at 100%, 125%, 150% | No overlapping controls, no needless horizontal scroll (V2). | M4 |
| T07 | Mixed-case search, email search, Esc, tab switch, Ctrl+F, F5 | Correct results; filters clear correctly; F5 only reads. | M4 |
| T08 | **Δ** Pin two cards, rename one (including a Vietnamese name), change sort, restart | Pinned first; nickname, pins and options persist; search not persisted. | M4 |
| T09 | Sort weekly asc and next reset | 0 before positive; missing last; past resets ignored; ties by account id. | M4 |
| T10 | Scroll, auto-refresh same cards, resize | Scroll kept; last card reachable. | M4 |
| T11 | **Δ** Same email in two workspaces with the same display name; missing `chatgptAccountId`; then full match | Two separate cards; `unverified` identity is never `PRIMARY APP`; cyan only on stable-identity match; `EMAIL APP` otherwise. | M2 |
| T12 | Default Antigravity login equals a managed profile | One primary card with all its groups. | M2 |
| T13 | **Δ** Codex A succeeds early, B times out, C returns broken JSON; Antigravity hangs | A fresh; B and C keep old values, marked stale with their attempt status; Antigravity untouched values stale; provider "last success" equals A's time. | M2 |
| T14 | Rapid refresh clicks; timer during Manage; close during a read | One in-flight read per unit; no stuck buttons; no orphan child processes (Job Object). | M2/M4 |
| T15 | Add a new login; an email already visible; one already hidden | One new card, or a pointer to the existing card or its restore path. | M5 |
| T16 | **Δ** Re-login with wrong identity, wrong workspace (same label), cancel, timeout | `g<N+1>` deleted, `g<N>` active, default login unchanged; message shown; retry possible. | M5 |
| T17 | **Δ** Successful re-login for both providers, including a broken profile, while a fake `codex` process holds `g<N>` | `activeGeneration` = N+1; nickname and settings kept; the running process's directory untouched; no duplicate Antigravity card. | M5 |
| T18 | Hide, restart, find in Manage, restore | Hidden persists; credentials untouched; correct card returns. | M5 |
| T19 | 120 cycles of menu open/close, switch card, Esc, click outside, close | No panic; no repeated commands; no action on the previous card. | M4 |
| T20 | **Δ** Codex 76% with 1 credit: No, then confirm; double-click Confirm; two confirm dialogs | No → 0 requests. Confirm → 1 `action` row and 1 request. Double actions → still 1 pending row and 1 accepted debit. Desktop, Antigravity, stale and `ordinaryUsageAllowed: null` cards cannot reset. | M7 |
| T21 | **Δ** Fake accepts then drops the reply; crash before dispatch; crash after acceptance; restart; key dedupe off with creditId re-redeem refused; key changed by a bug | Pending shown; recovery re-reads first; replays the same key and creditId; exactly one distinct accepted debit in every case; a changed key is rejected by the ledger before dispatch. | M7 |
| T22 | Unknown id, path outside the data root, extra reparse point, locked file, non-ASCII nickname | Invalid input refused; nothing lost; text intact. | M3 |
| T23 | Run from another folder; missing `codex` or `agy`; unsupported CLI version | Exit 5 or banner naming the missing/unsupported piece; never reports accounts as deleted; unsupported version → read-only. | M8 |
| T24 | **Δ** Upgrade on a prior-version fixture; interrupt the migration; roll back to the previous build | Backup exists; interrupted migration leaves the old `user_version` intact; rollback restores the matching backup; opt-ins off and target cleared (OD-3); nicknames, hidden flags, pins and profiles kept. | M8 |
| T25 | **Δ** Inspect package, fixtures, logs and simulated errors | No tokens, cookies, URLs with codes, real emails, profiles or session copies; log rows carry correlation id, version, stage, outcome. | M8 |
| T26 | **Δ** Rotation regression (V8 harness, seeds 0–19, warm-up excluded, dwell and floors per SPEC) | Thresholds of V8. | M1 |
| T27 | **Δ** Idle detection: one read only; two reads 10 s apart sliding; fixed; `used 0` with a fixed reset; Antigravity 5h 1.0 without `reset_time` once and twice | `possibly idle`, `idle`, active, active, `possibly idle`, `idle`. | M1/M2 |
| T28 | **Δ** Learning with 11 then 12 pairs; pairs across a reset; zero deltas; skewed burn | `unknown` then confident; cross-reset pairs dropped; zero deltas ignored; k and burn within 5% of generated truth. | M1 |
| T29 | Start with a snapshot and both CLIs failing | Cards show immediately as stale; no recommendation from stale data. | M3/M4 |
| T30a | **Δ** `aq read` with and without `--refresh` | Golden JSON document; `--refresh` refused while the GUI holds the lock. | M4 |
| T30b | **Δ** `aq pick codex` with a candidate, none, only stale, only Desktop/hidden | Exit 0 / 3 / 4 / 3; golden output; never returns Desktop or hidden. | M4 |
| T30c | **Δ** `aq plan` with confident and unconfident learning | Golden output; `runway.minutesAtLeast` or null with reason. | M4 |
| T31 | Shim with `CODEX_HOME` preset, `AQ_BYPASS=1`, no target, unreadable or locked `state.db` | Real `codex` with the unchanged environment in every case. | M6a |
| T32 | **Δ** Shim with a valid target; config copy fails with an existing copy; config copy fails with none | `CODEX_HOME` = active generation; I/O and exit pass through; old copy used; pass-through. | M6a |
| T33 | **Δ** Transition table (SPEC §4.3) driven by fake reads: low with and without dwell, hard block, revoke, stale, no candidate | Each row's transition and log event exactly. | M1 (pure) / M6a |
| T34 | **Δ** Wake at start inside and outside hours; idle, active, `possibly idle`, weekly < 5%; second start the same day; timeout then active; timeout then still idle | Exactly one request, to the idle unit, inside hours; none on second start; reconcile marks `done` or `failed`; no second attempt that day. | M6b |
| T35 | **Δ** Antigravity wake | Only the Gemini group is targeted; the `Claude & GPT` toggle is not shown (OD-2). | M6b |
| T36 | Install and uninstall the shim | User PATH gains and loses exactly the app's entry, first position; the real `codex` is unaffected. | M6a |
| T37 | **Δ** Validity table cases from SPEC §3.4 and the restriction matrix | Each row produces the specified state and eligibility. | M1 |
| T38 | **Δ** Catalog revision: hide an account while its read is in flight; re-login while a read of `g<N>` is in flight | Late result discarded; the hidden account does not reappear; the unit is re-read with the new generation. | M3/M4 |
| T39 | **Δ** Two shells launch `codex` at the same time while the GUI changes the target | Each launch uses one consistent target record; the shim never writes; no error. | M6a |
| T40 | **Δ** Start-up after an interrupted re-login (`g<N+1>` exists, not promoted) | `g<N+1>` deleted; `g<N>` active; at most two promoted generations kept. | M5 |
| T41 | **Δ** V6 host matrix: PowerShell 7, Windows PowerShell 5.1, cmd, Git Bash, Python `subprocess` without a shell; arguments with spaces, quotes, Unicode; piped stdin; Ctrl+C; exit 0/1/130; npm `codex.cmd` present | Byte-identical behaviour; the npm entry is never wrapped; the real binary resolved is the stored one. | M6a |
| T42 | **Δ** Recommendation permutations: every order of the E06.1 set; single unit at the floor; weekly-absent units | Same badge for every order; floor unit excluded; weekly-absent units rank after units with urgency. | M1 |
| T43 | **Δ** `state.db` newer than the build; upgrade with a pending action; backup while the GUI is running | Read-only banner; upgrade refused; the backup is consistent (opens and passes an integrity check). | M3/M8 |

## 6. Performance targets

Measure on the target machine and record specs and conditions; these are targets, not results.

- Cached snapshot visible ≤ 1 s after launch.
- Search or filter on 30 cards: 95% of redraws ≤ 50 ms; no CLI call while typing.
- **Δ DR-011** With fake latency distributions (V9): first valid card ≤ p95(single) + 1 s; whole provider refresh ≤ ⌈N/c⌉ × p95(single) + 2 s, with c = 4 (Codex) and c = 2 (Antigravity).
- **Δ NF-03** Peak transient memory of child processes during a refresh ≤ 4 × 110 MB (Codex) + 2 × 230 MB (Antigravity), recorded.
- 30 fake refresh cycles: child processes, memory and GDI/USER handles (`GetGuiResources`) flat after every 5 cycles.
- **Δ** Shim overhead p95 ≤ 30 ms (V6).
- Idle CPU ≈ 0 when nothing changes.

## 7. Packaging, release and rollback

1. `cargo build --release` with a version per release. Ship `aq-gui.exe`, `aq.exe` and (v0.2+) the `codex.exe` shim.
2. Install into `%LOCALAPPDATA%\AI-Quota\versions\<x.y.z>\`; point `bin\` at it; Start-menu shortcut; optional `HKCU\…\Run` entry starting minimized to the tray.
3. **Δ DR-010** Before switching versions: refuse while any action is pending; back up `state.db` with the SQLite online backup API, plus `settings.json` and `snapshot.json`. Never package profiles, credentials or session copies.
4. Run fakes first; then a read-only check against each real provider with one primary and one secondary account. Interactive sign-ins and live wake tests (V4, V5) are done by the Owner. Untested cases are recorded as unverified.
5. Stop the release on identity errors, lost cards, writes to the wrong profile, duplicate debits or wake-ups, or crashes. Rollback: repoint `bin\`, restore the matching `state.db` backup if the schema differs, which turns opt-ins off and clears the target (OD-3). Remove the shim PATH entry if v0.2 is rolled back to v0.1. Never overwrite a login automatically.
6. Hand over source, build commands, package, screenshots, the acceptance matrix with results, the validation gate results (V1–V9), the capability matrix, and known limits.
