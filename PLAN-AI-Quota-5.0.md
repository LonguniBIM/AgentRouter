# AI Quota 5.0 — Delivery and Acceptance Plan

Read with the [specification](SPEC-AI-Quota-5.0.md). The target is a Rust Windows app for Codex and Antigravity, delivered in three phases, installable next to 4.1 and reversible. This is a work plan, not a test report.

## 1. Starting point

- **Machine facts (22 Dec 2026)** · Rust stable 1.100.1 (MSVC), VS Build Tools 2022, `codex-cli` 0.179.0, `agy` 1.6.1, Antigravity app installed. The 4.1 scripts and `codex-accounts` bundle are not on this machine, so nothing from 4.1 is reused at runtime.
- **Already proven by spikes** (`spike/`, not shipped):
  - Codex app-server JSON-RPC read works; schema generated with `codex app-server generate-json-schema`.
  - Codex idle-5h detection: `usedPercent == 0` and a sliding `resetsAt`.
  - `agy usage --json` shape; `USERPROFILE` is the only working isolation for `agy`.
  - A `CODEX_HOME` with junctioned `skills/` and `rules/` works; file symlinks need admin.
  - egui card grid renders at 2/3/4 columns; Vietnamese glyphs need Segoe UI.
  - Rotation simulation (`spike/rotation-sim/sim.py`): weekly-urgency selection cuts weekly waste 10–15% versus "5h first, weekly second"; per-refresh scoring thrashes.
- **Not yet proven** · Exact `agy` bucket behaviour on a plan with a 5h window and how a wake-up request affects it; cheapest Codex model for wake-up; egui at 125%/150% DPI and IME input; the real value of k.

**Estimate** · One Rust developer with a test environment: v0.1 ≈ 7–9 days, v0.2 ≈ 6–8 days, v0.3 ≈ 1–2 days. Excludes waiting for the user to sign in, provider protocol changes, and the review-harness change in the Lightchart repository.

## 2. Milestones

| Milestone | Days | Work, in order | Exit criteria |
|---|---:|---|---|
| M0 · Repo | 0.5 | Cargo workspace, crate skeletons, CI script (`cargo fmt --check`, `clippy -D warnings`, `test`), fakes skeleton. | Workspace builds; `aq --version` runs. |
| M1 · Core | 1.5–2 | Domain types, normalization, grouping, colours, filters, sort, eligibility, urgency, recommendation, switching state machine — test-first with a fake clock. Port the simulation as a regression test. | T01–T06, T26–T28 pass without any CLI. |
| M2 · Providers | 1.5–2 | Codex JSON-RPC client, `agy` runner, mapping, idle detection, timeouts, cancellation, Job Object. `fake-codex` and `fake-agy` with scenario files. | T11–T14 pass against fakes; one manual read-only run against real CLIs recorded. |
| M3 · Store | 1 | Paths, settings, catalog, snapshot cache, SQLite history, action log, atomic writes, path validation. Learning of k and burn. | T22, T29 pass. |
| M4 · GUI + CLI (v0.1) | 2–2.5 | egui dashboard, cards, menus, search/filter/sort/pin/rename, rotation line, badge, tray, toasts, refresh coordinator. `aq read/pick/plan`. | T06–T10, T19, T30 pass. Screenshots of both tabs at three widths and 125%/150%. **v0.1 release.** |
| M5 · Accounts (v0.2) | 2–3 | Add, re-login with identity check, hide/restore, Manage window. | T15–T18 pass in a test profile root. Default login unchanged. |
| M6 · Shim + auto (v0.2) | 2–3 | `aq-shim`, PATH install/uninstall, config sync, switching, wake-up, working hours, keep-awake, action log, auto cadence. | T31–T36 pass. **v0.2 release.** |
| M7 · Reset (v0.3) | 1–2 | Eligibility, confirmation, idempotency key, pending-retry, re-read. | T20–T21 pass against `fake-codex`. No real credit spent by automated tests. **v0.3 release.** |
| M8 · Release | 1 per release | Regression, ACL and dependency check, package, upgrade and rollback test. | T23–T25 pass. |

M1 must finish before M2–M4. M2 and M3 can run in parallel. Write flows (M5–M7) start only after read paths are stable. Do not change the JSON contract, account ids and storage format in the same release.

**Follow-up outside this repo** · After v0.1, change `codex_room_sync.py` in the Lightchart review harness to take `auth.json` from `aq pick codex --json` → `codexHome` instead of `~/.codex`. This is a separate change in that repository.

## 3. Test data and how tests run

- `fake-codex` speaks the app-server JSON-RPC subset from a scenario file: identities, windows, sliding or fixed `resetsAt`, delays, malformed JSON, hangs, reset outcomes (including "accepted then no response").
- `fake-agy` answers `usage --json` and `login --status` from a scenario file, keyed by the `USERPROFILE` it is started with.
- The app reads CLI paths from settings, so tests point it at the fakes. Write tests use a temporary data root and never the real `%LOCALAPPDATA%\AI-Quota` or `~/.codex`.
- Codex fixture: 14 accounts including acc1, acc2, acc10; two workspaces sharing one email; one Desktop; one error with no email; one hidden; one pending reset. Also empty and single-account sets.
- Antigravity fixture: at least 8 emails; groups `Gemini Models` and `Claude and GPT models`; plans with and without a 5h bucket; one duplicate profile and one preferred after re-login; one group with 5h missing and weekly 0.
- Values: 0, 1, 15, 15.1, 40, 40.1, 70, 99.9, 100, null, `{}`, wrong string, missing field. Fixed clock with past, near and future resets and time-zone offsets.

## 4. Acceptance matrix

| ID | Action | Required result |
|---|---|---|
| T01 | Read 15 Antigravity groups for 8 emails; one 5h field is `{}` and weekly is 0 | 8 cards. The bad field is N/A; weekly shows 0%. |
| T02 | Two Antigravity profiles with the same email, one preferred | Exactly one card with the preferred profile's groups; no doubled quota. |
| T03 | Boundaries 15, 15.1, 40, 40.1 | Red, amber, amber, green. Missing weekly gives a neutral background. |
| T04 | A: weekly 40% in 6 h, 5h 80%. B: weekly 70% in 120 h, 5h 100%. C: weekly N/A | Recommend A. Filter to B only → B. Stale data is never recommended. |
| T05 | A card with one window 0 and one missing | Matches both "≤ 15%" and "Error / N/A"; still one card in "All". |
| T06 | Widths 650, 958, 1250 at 100%, enough cards; repeat at 125% and 150% | 2, 3, 4 columns; no overlapping controls; no needless horizontal scroll. |
| T07 | Mixed-case name search, email search, Esc, tab switch, Ctrl+F, F5 | Correct results; filters clear at the right times; F5 only reads. |
| T08 | Pin two cards, change sort, restart | Pinned first; options remembered; search not remembered. |
| T09 | Sort weekly asc and next reset | 0 before positive values; missing last; past resets ignored. |
| T10 | Scroll down, auto-refresh with the same cards, resize | Scroll position kept; last card reachable. |
| T11 | Same Codex email in two workspaces; missing workspace; then full match | Cyan border only on full match; `EMAIL APP` on email-only. |
| T12 | Default Antigravity login equals a managed profile | One primary card with all its groups. |
| T13 | Codex succeeds while Antigravity hangs or returns broken JSON, and the reverse | The good provider keeps working; the bad one keeps old data with a warning and an unchanged success time. |
| T14 | Rapid refresh clicks; timer fires during Manage; close during a read | No overlapping reads; no stuck buttons; no orphan child processes (checked via Job Object). |
| T15 | Add a new login; add an email already visible; add one already hidden | Exactly one new card, or a pointer to the existing card or its restore path. |
| T16 | Re-login with wrong email, wrong workspace, cancel, timeout | Old profile untouched; default login unchanged; message shown; retry possible. |
| T17 | Successful re-login for both providers, including a broken profile | Nickname and settings kept; reads the right identity; no duplicate Antigravity card. |
| T18 | Hide, restart, find in Manage, restore | Hidden persists; credential files untouched; the right card returns. |
| T19 | 120 cycles of open/close card menu, switch card, Esc, click outside, close window | No panic; no repeated commands; no action applied to the previous card. |
| T20 | Codex 76% with 1 credit: click No, then confirm against `fake-codex` | Button enabled. No → 0 requests. Confirm → 1 request. Desktop, Antigravity and stale cards cannot reset. |
| T21 | `fake-codex` accepts a reset then drops the reply | Shows pending; retry reuses the same idempotency key; no second credit. |
| T22 | Unknown id, path outside the data root, locked file, non-ASCII nickname | Invalid input refused; no settings lost; text intact. |
| T23 | Run from another folder; missing `codex` or `agy` | Finds dependencies or names the missing one; never reports accounts as deleted. |
| T24 | Upgrade on test data, then roll `bin\` back to the previous version | Nicknames, hidden ids, pins, opt-ins and profiles preserved. |
| T25 | Inspect package, logs and simulated errors | No tokens, cookies, login URLs with codes, real profiles, session copies or personal data. |
| T26 | Rotation regression: replay the simulation scenarios with a fixed seed | Switches/day ≤ 12 for 8 accounts; weekly waste not worse than the "5h first" baseline. |
| T27 | Idle-window detection: sliding vs fixed `resetsAt`; Antigravity 5h = 1.0 without `reset_time` | Idle exactly when the rules in SPEC §3 say so. |
| T28 | Learning with too few samples, then enough | `learning…` first; then k and burn within 5% of the generated truth. |
| T29 | Snapshot cache: start with cache and both CLIs failing | Cards show at once as stale; no recommendation from stale data. |
| T30 | `aq pick codex --json` and `aq plan --json` on fixtures | Valid JSON with `schemaVersion: 1`; exit 0; error path prints `{code,message}` and exits non-zero. |
| T31 | Shim with `CODEX_HOME` preset, with `AQ_BYPASS=1`, with no opt-ins, with an unreadable store | Runs the real `codex` unchanged in every case. |
| T32 | Shim with an opted-in target | Sets `CODEX_HOME` to the target profile; `config.toml` and `AGENTS.md` copied; exit code, stdin/stdout/stderr pass through. |
| T33 | Target reaches 5h ≤ 10%, then the next one is blocked within the dwell time | Switches once to the recommendation; leaves early only because of the block; both logged. |
| T34 | Wake-up at start inside and outside working hours; one unit idle, one active, one below 5% weekly | Exactly one wake request, inside hours only, to the idle unit; re-read and logged. |
| T35 | Antigravity wake-up with `Claude & GPT` toggle off and on | Off → only the Gemini group is pinged. On → one extra ping for that group. |
| T36 | Install and uninstall the shim | User PATH gains and loses exactly one entry; the real `codex` is unaffected. |

## 5. Performance targets

Measure on the target machine and record its specs; these are targets, not results.

- Cached snapshot visible ≤ 1 s after launch.
- Search or filter on 30 cards: 95% of redraws ≤ 50 ms; no CLI call while typing.
- 14 Codex accounts, concurrency 4: all cards updated within ≈ 3 × the slowest single account; the first card appears before the slowest finishes.
- One provider answering after 1 s and the other after 20 s: the fast one is visible first.
- 30 fake refresh cycles: child process count, memory and GDI/USER handles (`GetGuiResources`) flat after every 5 cycles.
- Idle CPU ≈ 0 when nothing changes; no redraw loop.

## 6. Packaging, release and rollback

1. Build `cargo build --release` with a version per release. Ship `aq-gui.exe`, `aq.exe` and (v0.2+) `codex.exe` shim.
2. Install into `%LOCALAPPDATA%\AI-Quota\versions\<x.y.z>\`; point `bin\` at it; create a Start-menu shortcut; optional `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` entry starting minimized to the tray.
3. Before switching versions, back up `settings.json`, `accounts.json` and `history.db` locally. Never package profiles, credentials or session copies.
4. Run fakes first; then a read-only check against each real provider with one primary and one secondary account. Interactive sign-ins are done by the user. Untested cases are recorded as unverified.
5. Stop the release on identity errors, lost cards, writes to the wrong profile, duplicate resets, unexpected wake-ups or crashes. Point `bin\` back, restore backed-up files only if needed, and remove the shim PATH entry if v0.2 was rolled back. Never overwrite a login automatically.
6. Hand over source, build commands, package, screenshots, the acceptance matrix with results, and known limits.
