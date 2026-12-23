# AI Quota 5.1 — Delivery and Acceptance Plan (CANDIDATE, round 2)

> **Candidate pending Final Design Review round 2 and Owner approval.** It revises the approved [PLAN 5.0](../../PLAN-AI-Quota-5.0.md) (SHA-256 `B90AA703…4B76`). The round-1 candidate (SHA-256 `2E992B8B…E1C8`) is kept at [round1/](round1/PLAN-AI-Quota-5.1-candidate-r1.md). Read with the [SPEC 5.1 candidate, round 2](SPEC-AI-Quota-5.1-candidate.md). Responses to findings are in [RESP-R2](RESP-20261222-05-Round-2-Response.md). **R2** marks round-2 changes.

## 1. Starting point

- **Machine facts (22 Dec 2026)** · Rust 1.100.1 (MSVC), VS Build Tools 2022, Intel i7-14650HX, 16 GB. `codex-cli` 0.179.0 (desktop bundle, User PATH) plus npm `codex` 0.170.0. **R2** `agy` 1.6.2 (it was 1.6.1 earlier the same day; cause unknown, C08b). Weekly-only and 5h+weekly responses were both seen, most likely from different accounts. Antigravity app installed. No 4.1 scripts on this machine.
- **Evidence package** · [evidence/README.md](evidence/README.md) holds C01–C08b with scripts, the schema identity (deterministic regeneration), and redacted transcripts. These are observations on one machine and one account per provider, not vendor guarantees.
- **Open until gated** · V1–V9 (§3).

**Estimate** · v0.1 ≈ 11–13 days (**R2**: +2 for Discover, Register and Add, now in v0.1 per OD-6, approved by the Owner on 22 Dec 2026). v0.2 ≈ 8–10 days. v0.3 ≈ 2 days (**R2**: no-replay quarantine is simpler than replay). These exclude the Owner's sign-ins and live wake tests, and the Lightchart harness change.

## 2. Milestones

| Milestone | Days | Work, in order | Exit gate |
|---|---:|---|---|
| M0 · Repo | done | Workspace skeleton, `scripts/check.ps1`, fakes skeleton (commit `f9e86a0`). | Builds. |
| M1 · Core | 3–3.5 | (1) **V8**: fix `sim.py` (warm-up, dwell, floors, band), run it, record the result. (2) In `aq-core`, test-first with a fake clock: validity table, freshness (§3.5), eligibility (advisory/routing/reset), ranking, routing decision table (§4.3), learning, runway estimate, wake and reset state machines, and **R2** the pure refresh-coordinator machine (revision guard, coalescing, staleness). (3) Freeze the §6.5 golden files. | T01–T05, T06a, **T13a**, T26–T28, T33, T37, **T38a**, T42, **T45a**, **T49** pass with no CLI and no GUI. V8 PASS recorded. |
| M2 · Providers | 2–2.5 | (1) **V1**: capture and sanitize real fixtures for `codex-cli 0.179.0`, `agy 1.6.1` (weekly-only shape, from the transcript) and `agy 1.6.2`. (2) Codex JSON-RPC client, `agy` runner, version capture, capability matrix data file, two-read idle reads, timeouts, cancellation, Job Object. (3) Fakes with scenario files, version strings, latency distributions, fault injection. | T11, T12, **T13b**, T14 (adapter part) pass on fakes and fixtures. V1 PASS. One recorded read-only run against the real CLIs. |
| M3 · Store | 2 | Writer lock (`state.lock`), `settings.json`, `snapshot.json`, `state.db` schema 1.0 (tables §6.6), integrity check and corrupt-file recovery, online backup, activation journal and steps (§6.7), path validation, sanitized log. | T22, T29, T43, **T48** (store part) pass. |
| M4 · GUI + CLI | 2.5–3 | GUI coordinator runtime (drives the M1 machine), egui dashboard, cards, menus, search/filter/sort/pin/rename, rotation line, badge, banners, tray, toasts. `aq read/pick/plan` with exit codes 0–7. **V2**, **V9**. | T06b, T07–T10, **T13c**, T14, T19, T30a–c, **T38b**, **T45b** pass. V2, V9 PASS. |
| **R2** M4b · Inventory (v0.1, OD-6) | 2 | Discover default logins, Register existing profile (Codex, Antigravity), Add account (managed `g1`), duplicate handling, failure reasons. | T15, **T44** pass. Screenshots of both tabs at three widths and 125%/150%. **v0.1 release (M8).** |
| M5 · Accounts (v0.2) | 2 | Re-login with generations, hide/restore, Manage window, unpromoted-generation cleanup at start, manual Clean up old logins (§5.9). | T16–T18, T40, **T47** pass in a temporary data root. Default login unchanged. |
| M6a · Shim (v0.2) | 2 | Routing writer with `validUntil` (§4.3), `aq-shim` with the read-snapshot contract, real-binary resolution, config copy, launch/pass-through, `aq run codex`, PATH install/uninstall. **V6a**, **V6b**. | T31–T33, T36, T39, T41, **T46** pass. V6a/b PASS, or V6a fails on a host and that host uses `aq run codex` only. |
| M6b · Wake (v0.2) | 1.5 | Wake ledger with (`unit`, `wake_slot`) uniqueness, generation binding, restart rules, working hours. **V3**, then **V4** and **V5** with the Owner. Capability matrix updated per result. | T34, T35 pass on fakes; V3 PASS. Wake is enabled per provider only after its V4/V5 passes. **v0.2 release (M8).** |
| M7 · Reset (v0.3) | 2 | Reset ledger: observe, confirm, claim, revalidate, dispatch once, quarantine, Reconcile UI. `resetReplaySupported = false`. **V7**. | T20, T21 pass on `fake-codex` in every fault mode. V7 PASS, OD-1 decided. **v0.3 release (M8).** |
| M8 · Release | 1 per release | Regression, ACL and dependency check, activation procedure (§6.7) on test data, package, log redaction. | T23–T25, **T48** (end to end) pass. |

**Dependencies**
- M1 → M2, M3; M2 and M3 can run in parallel. M2 + M3 → M4 → M4b.
- M5 → M6a, M6b; M6a and M6b can run in parallel. M3 + M2 → M7, scheduled after v0.2.
- Do not change the JSON contract, account ids and the state schema major in one release.

**Seam vs integration tests (R2 DR-011)** · The suffix `a` marks pure state-machine tests in `aq-core` (M1). Suffix `b`/`c` marks adapter and GUI integration (M2/M4). The coordinator logic lives in `aq-core`, so M1 does not depend on M4.

**Follow-up outside this repo** · After v0.1 the Lightchart harness can call `aq pick codex`. Its practice of copying `auth.json` into several homes is reviewed in that change (NF-08).

## 3. Validation gates (R2 rewritten)

| Gate | When | Hypothesis | Workload and method | Metrics and PASS | On FAIL | Budget |
|---|---|---|---|---|---|---|
| V1 fixtures | M2 exit | Adapters parse the real shapes of the supported versions | Sanitized recordings for codex 0.179.0, agy 1.6.1, agy 1.6.2 (§6.3), plus synthetic degradations from SPEC §3.4 | Every fixture maps to its golden unit JSON byte for byte | Fix the adapter, or drop that version from the matrix | 0.5 d |
| V2 Unicode/DPI | M4 exit | The GUI is usable at 100/125/150% and keeps IME text exactly | Windows scaling 100/125/150%; Telex input `Tên có dấu` in rename; restart | T06b passes; the stored nickname equals the typed string (NFC compare) after restart | **Release held**; no ASCII fallback without an Owner-approved scope change | 0.5 d |
| V3 Codex idle | Before Codex wake | The two-read rule recognizes idle and never calls an active window idle | Real accounts, read-only; ≥ 3 confirmed idle windows (just after a reset or never used that day) and ≥ 3 active windows | **R2** All ≥ 3 idle recognized as `idle` **and** 0 active classified `idle` | Codex wake disabled | 0.5 d + waiting |
| V4 Codex wake | Before Codex wake | One minimal `codex exec` starts the window cheaply | One idle opted-in account, Owner present | Window active ≤ 60 s; Δ5h ≤ 1 point; one request | Codex wake disabled | 0.5 d |
| V5 Antigravity wake | Before Antigravity wake | `agy -p` with a light Gemini model starts `gemini-5h` only | agy 1.6.2 account with idle 5h buckets (C07 shows `3p-5h` idle), Owner present | `gemini-5h` gets a `reset_time`; `3p-5h` stays 1.0 with no `reset_time` | Antigravity wake disabled | 0.5 d |
| **R2** V6a ambient resolution | Before shim enable, per host | With the shim first in User PATH, the bare command `codex` resolves to the shim | Real placement on this machine: PowerShell 7, Windows PowerShell 5.1, cmd, Git Bash, Python `shutil.which` and `subprocess(["codex"])`; npm `codex` present | Every host resolves to the shim | That host is documented as "use `aq run codex`"; the shim stays installed for the other hosts | 0.5 d |
| **R2** V6b forwarding | Before shim enable | The shim and `aq run codex` are transparent | `fake-codex` as the real binary; arguments with spaces, quotes, Unicode; piped stdin; Ctrl+C; exit codes 0/1/130 | Byte-identical argv, stdin, stdout, stderr; same exit code; p95 overhead ≤ 30 ms over 200 launches | Fix before release | 0.5 d |
| **R2** V7 reset ledger | Before reset enable | One intent dispatches at most once; ambiguity never produces a second dispatch | `fake-codex` modes: dedupe on/off; credit re-redeem allowed/refused; missing `creditId`; accept then drop reply; crash before and after dispatch; credit count changes by an unrelated reset; window rollover; late second confirmation; two concurrent recoveries (two processes, writer lock) | Per scenario: dispatches ≤ 1 per intent; accepted debits ≤ 1 overall; 0 when nothing was accepted; final state as specified (`done`, `done_no_debit`, `quarantined`, `aborted`) | Reset stays disabled | 1 d |
| V8 rotation | M1 exit | Band urgency with dwell is not worse than "5h first, weekly second" | Fixed `sim.py`: warm-up excluded from all counters, dwell 15 min, floors 10%/3%, band 0.95, seeds 0–19, 8 measured weeks; demand fixed (45 points/h, k = 15) and skewed (60/h, k = 6); N = 2, 4, 8 | **R2** Paired means over seeds: waste(candidate) ≤ waste(baseline) and blocked(candidate) ≤ blocked(baseline) in every configuration; switches ≤ 12/day at N = 8. No margin. | Owner decides whether to keep ADR 0003 | 0.5 d |
| **R2** V9 performance | Before v0.1 release | The refresh meets the budget | Fakes with a fixed seed: Codex lognormal p50 1.6 s / p95 3.3 s; Antigravity p50 3.6 s / p95 4.7 s; N = 14 Codex, 8 Antigravity | *First* = refresh start → first unit applied ≤ p95 + 1 s. *Makespan* = refresh start → last unit applied or timed out ≤ ⌈N/c⌉ × p95 + 2 s. *Flat* over cycles 5–30: RSS max − min ≤ 5%, GDI+USER handles max − min ≤ 4, 0 child processes after each cycle. | Tune concurrency or overhead; re-run | 0.5 d |

Each gate's result (date, version, data, PASS/FAIL) is recorded in `docs/validation/`.

## 4. Test data and how tests run

- **Fakes.** `fake-codex` covers identities (`userId`, `chatgptAccountId`), windows in either order, sliding or fixed `resetsAt`, version strings, latency distributions, malformed or truncated JSON, hangs, unknown enums, notifications, model list, every reset outcome, dedupe on/off, `creditId` re-redeem allowed/refused, and "accept then drop the reply". `fake-agy` covers per-`USERPROFILE` responses for 1.6.1 and 1.6.2 shapes, duplicate and unknown windows, and `-p` wake recording the targeted group.
- **Real fixtures (V1)** live under `tests/fixtures/protocol/`, sanitized per SPEC §6.3.
- **Isolation.** Tests point CLI paths at the fakes. Write tests use a temporary data root and never the real `%LOCALAPPDATA%\AI-Quota`, `~/.codex` or the real `USERPROFILE`.
- **Codex fixture.** 14 accounts including acc1, acc2, acc10; two workspaces sharing one email and one display name; one Desktop; one error with no email; one with missing `chatgptAccountId`; one hidden; one with a pending reset.
- **Antigravity fixture.** ≥ 8 emails; groups `Gemini Models` and `Claude and GPT models`; plans with and without 5h; one duplicate and one preferred profile; one group with 5h missing and weekly 0.
- **Values.** 0, 1, 15, 15.1, 40, 40.1, 70, 99.9, 100, −1, 101, NaN, null, `{}`, wrong string, missing. Fixed clock with past, near and future resets, time-zone offsets and a day boundary.

## 5. Acceptance matrix

| ID | Action | Required result | Milestone |
|---|---|---|---|
| T01 | 15 Antigravity groups for 8 emails; one 5h `{}`, weekly 0; one 101; one −1 | 8 cards; `{}`, 101 and −1 → `invalid`; weekly 0 shows 0%. | M1 |
| T02 | Two Antigravity profiles with one email, one preferred | One card with the preferred profile's groups; no doubled quota. | M1 |
| T03 | Boundaries 15, 15.1, 40, 40.1 | Red, amber, amber, green; weekly not `valid` → neutral background. | M1 |
| T04 | A weekly 40% in 6 h, 5h 80%; B 70% in 120 h, 5h 100%; C weekly N/A; D `ordinaryUsageAllowed: null` | Badge A; filter to B → B; C never badged; D advisory with flag, never routing-eligible; stale never badged. | M1 |
| T05 | **R2** Codex windows reversed; same-duration pair; 5h null; expired weekly reset; Antigravity weekly-only group; group whose 5h disappears between reads; plan change | Classified by duration; pair `invalid`; 5h `na`; expired → stale; weekly-only valid and eligible; vanished 5h → `absent` + `not reported` note, eligibility from the current read; no history inference. | M1 |
| T06a | Column arithmetic for 650/958/1250 with and without a scrollbar, 1–30 cards | 2/3/4 columns; clamped to card count. | M1 |
| T06b | GUI at 650/958/1250 px at 100/125/150% | No overlap; no needless horizontal scroll (V2). | M4 |
| T07 | Mixed-case search, email search, Esc, tab switch, Ctrl+F, F5 | Correct results; filters clear correctly; F5 only reads. | M4 |
| T08 | Pin two cards, rename one with IME Vietnamese text, change sort, restart | Pinned first; nickname identical (V2); options persist; search not persisted. | M4 |
| T09 | Sort weekly asc and next reset | 0 before positive; missing last; past resets ignored; ties by id. | M4 |
| T10 | Scroll, auto-refresh, resize | Scroll kept; last card reachable. | M4 |
| T11 | Same email and same workspace label in two workspaces; missing `chatgptAccountId`; full match | Two cards; `unverified` never `PRIMARY APP`; cyan only on stable-identity match. | M2 |
| T12 | Default Antigravity login equals a managed profile | One primary card with all its groups. | M2 |
| T13a | **R2** Coordinator machine: A ok early, B timeout, C malformed, D auth error | A fresh; B, C, D stale immediately with their `attemptStatus`; last success = A's time. | M1 |
| T13b | Same scenario through the adapters with fakes; Antigravity hangs | Same states; Codex unaffected by Antigravity. | M2 |
| T13c | Same scenario in the GUI | Cards show stale labels and the footer failure count. | M4 |
| T14 | Rapid refresh clicks; timer during Manage; close during a read | One in-flight read per unit; no stuck buttons; no orphan children. | M2/M4 |
| T15 | **R2** Add a new login; add an identity already visible; already hidden; already registered as external | One new managed card, or a pointer to the existing card or its restore path; `g1` deleted on a duplicate. | M4b |
| T16 | Re-login: wrong identity, same-label different workspace, cancel, timeout | `g<N+1>` deleted; `g<N>` active; default login unchanged; retry possible. | M5 |
| T17 | Successful re-login for both providers while a fake process holds `g<N>` | `activeGeneration = N+1`; nickname kept; `g<N>` untouched and **not deleted**. | M5 |
| T18 | Hide, restart, find in Manage, restore | Hidden persists; credentials untouched; correct card returns. | M5 |
| T19 | 120 cycles of menu open/close, switch card, Esc, click outside, close | No panic; no repeated commands; no action on the previous card. | M4 |
| T20 | **R2** Reset: No; Confirm; double-click Confirm; a second confirmation after the first is `done` without a fresh read; then with one; Desktop/external/stale/unverified cards | No → 0 rows; Confirm → 1 row, 1 dispatch; double-click → still 1; second without a fresh read refused; with one → a new intent; ineligible cards offer no reset. | M7 |
| T21 | **R2** V7 fault matrix (§3) | Per V7 PASS criteria; `quarantined` blocks new intents until Reconcile; Reconcile records the user's choice; no replay ever sent. | M7 |
| T22 | Unknown id, path outside the data root, reparse point, locked file, non-ASCII nickname | Refused or handled; nothing lost; text intact. | M3 |
| T23 | Run from another folder; missing `codex`/`agy`; unsupported CLI version (e.g. npm 0.170.0) | Exit 5 or banner naming the piece; never reports accounts as deleted; unsupported → read-only, not pickable. | M8 |
| T24 | **R2** Upgrade 1.0 → 1.1 (additive) on test data; roll back to the 1.0 build | No restore needed; the 1.0 build opens the 1.1 database; later actions, generations and opt-outs preserved; opt-ins off and target cleared (OD-3). | M8 |
| T25 | Inspect package, fixtures, logs, simulated errors | No tokens, cookies, URLs with codes, real emails or profiles; log rows carry correlation id, version, stage, outcome. | M8 |
| T26 | Rotation regression (V8 harness) | V8 thresholds. | M1 |
| T27 | Idle: one read; two reads 10 s apart sliding; fixed; `used 0` fixed; generation change between reads; Antigravity 5h 1.0 without `reset_time` once and twice | `possibly idle`; `idle`; active; active; no decision; `possibly idle`; `idle`. | M1/M2 |
| T28 | Learning with 7 then 8 burn pairs, 11 then 12 k pairs; cross-reset pairs; zero deltas | `unknown` then confident; cross-reset and zero pairs ignored; within 5% of generated truth. | M1 |
| T29 | Start with a snapshot and both CLIs failing | Cards shown immediately, all stale; no badge. | M3/M4 |
| T30a | `aq read` with and without `--refresh`; GUI running | Golden output; `--refresh` with the lock held → exit 6, stdout empty, stderr one JSON error. | M4 |
| T30b | **R2** `aq pick codex`: fresh candidate; none; only stale candidates; only Desktop/hidden/external; best profile on unsupported CLI; generation changes after pick | Exit 0 / 3 / 4 / 3 / 5; golden output; never Desktop, hidden or external; the picked `codexHome` still exists after a re-login. | M4 |
| T30c | `aq plan` confident and unconfident; weekly-only provider | Golden output; `estimateMinutes` or null with the reason. | M4 |
| T31 | Shim with `CODEX_HOME` preset, `AQ_BYPASS=1`, no target, unreadable or locked `state.db` | Real `codex` with the unchanged environment. | M6a |
| T32 | Shim with a valid target; config copy fails with an old copy; with none | Launch with `CODEX_HOME`; old copy used; pass-through. | M6a |
| T33 | Decision table rows 1–6 driven by a fake clock, including usage null and dwell | Each row's result and log event. | M1 |
| T34 | **R2** Wake: inside and outside hours; idle, active, `possibly idle`, weekly < 5%; second start in the same slot; start in the next slot with the window idle again; restart with a `claimed` row; restart with a `dispatched` row (active / not active); lost response; failed attempt then restart; slot boundary 09:59→10:00 and day rollover 23:59→00:00; DST-free time-zone offset; two processes contending | Exactly one row per unit per slot; `claimed` → `aborted`, no request; `dispatched` → re-read → `done` or `unknown`; no second request in that slot; the next slot allows one; the loser of the writer lock sends nothing. | M6b |
| T35 | Antigravity wake | Only the Gemini group is targeted; no `Claude & GPT` option (OD-2). | M6b |
| T36 | Install and uninstall the shim | User PATH gains and loses exactly the app's entry at the first position. | M6a |
| T37 | Validity and restriction tables (SPEC §3.4), including reset-eligibility independence | Each row gives the specified state; an exhausted, rate-limited account with credits is reset-eligible. | M1 |
| T38a | **R2** Machine: hide during an in-flight read; re-login during an in-flight read | Late result discarded; unit re-queued with the new revision and generation. | M1 |
| T38b | Same in the GUI with fakes | The hidden account never reappears. | M4 |
| T39 | Two shells launch `codex` while the GUI rewrites the target | Each launch sees one consistent snapshot; the shim never writes. | M6a |
| T40 | Start-up after an interrupted re-login (`g<N+1>` unpromoted) | `g<N+1>` deleted; promoted generations untouched. | M5 |
| T41 | V6a/V6b host matrix | Per V6a/V6b; the npm `codex` is never wrapped. | M6a |
| T42 | Ranking permutations of the E06.1 set; single unit at the floor; weekly-absent units | Same badge for every order; floor unit excluded; urgency-`none` units after the others. | M1 |
| T43 | `state.db` with a newer major; integrity failure; backup while the GUI runs | GUI read-only + banner, CLI exit 7, shim pass-through; corrupt file renamed and banner; backup opens and passes `PRAGMA integrity_check`. | M3 |
| **T44** | **R2 DR-NEW-001** Clean install, then: no default logins; default logins for both; register 3 Codex homes and 2 `agy` folders that are already authorized; register a non-folder, a folder without login, an unverified identity, a duplicate; corrupt catalog | Defaults discovered; each valid folder becomes an external card; each failure shows its reason; duplicates link to the existing card; corrupt catalog recovered with a banner; file hashes in default and registered folders unchanged by the app (fakes do not refresh tokens). | M4b |
| **T45a** | **R2 DR-002** Machine: 15-min cadence, TTL 30m20s, healthy cycles for 4 h; timeout then success; snapshot start | Never stale in healthy cycles; stale immediately on timeout, fresh after success; snapshot units stale until the first read. | M1 |
| **T45b** | Headless `aq read --refresh` while the GUI runs; GUI crash, then `aq read --refresh` | Exit 6 while held; succeeds after the crash (OS released the lock). | M4 |
| **T46** | **R2 DR-003** Shim read-snapshot: each failing condition of SPEC §4.3 (revision, generation, identity, opt-in, hidden, expiry, suspended, unsupported version); GUI closed for 31 min; re-login during launch | Pass-through in every case; after the GUI closes, the target is used until `validUntil`, then pass-through. | M6a |
| **T47** | **R2 DR-006** A long-running process on g1 across promotions to g2 and g3 and a restart; partially staged g4; a pending reset tied to g2; Clean up with `codex.exe` running and not running | g1, g2 and g3 all kept automatically; g4 deleted at start; Clean up refuses g2 (action) and refuses everything while `codex.exe` runs; otherwise deletes only eligible generations. | M5 |
| **T48** | **R2 DR-010** Activation with a failure injected after each step 1–7, then restart; a non-terminal action at the gate; same-schema and cross-major rollback; disaster restore with a later `done` reset | Resumes from the recorded step; automation stays suspended and the target cleared; gate refuses; same-major rollback without restore; cross-major opens read-only; restored DB marks intents absent from it as `quarantined`, and nothing is re-dispatched. | M3/M8 |
| **T49** | **R2 DR-008** Ranking and runway: all urgencies `none`; fewer than three candidates; missing weekly reset; per-unit burns differ (10 vs 40 points/h); one unit not learned; weekly-only provider | Order by 5h then id; "next" lists available ranks only; missing reset → urgency `none`; runway = Σ usable_u/burn_u; unknown with reason when a unit lacks burn; weekly-only → `unknown (no 5h window)`. | M1 |

## 6. Performance targets

Targets, measured on the target machine with conditions recorded (V9 defines the method).
- Cached snapshot visible ≤ 1 s after launch.
- Search or filter on 30 cards: 95% of redraws ≤ 50 ms; no CLI call while typing.
- First unit ≤ p95 + 1 s; makespan ≤ ⌈N/c⌉ × p95 + 2 s (c = 4 Codex, 2 Antigravity).
- Peak transient child memory ≤ 4 × 110 MB + 2 × 240 MB, recorded.
- Flat resources over 30 cycles per V9.
- Shim overhead p95 ≤ 30 ms (V6b).
- Idle CPU ≈ 0.

## 7. Packaging, release and rollback

1. `cargo build --release` with a version per release. Ship `aq-gui.exe`, `aq.exe`, and the `codex.exe` shim from v0.2. Ship the capability matrix data file with every build.
2. Install, upgrade and rollback all follow the **activation procedure** (SPEC §6.7): quiesce, suspend automation, gate on non-terminal actions, back up, migrate if needed, switch `bin\`, finish. Each step is resumable.
3. Never package profiles, credentials, session copies or real fixtures that were not sanitized.
4. Run fakes first; then a read-only check against each real provider with the default login and one registered or managed account. Interactive sign-ins and live wake tests (V4, V5) are done by the Owner. Untested cases are recorded as unverified.
5. Stop the release on identity errors, lost cards, writes to the wrong profile, more than one dispatch per intent, unexpected wake-ups or crashes. Roll back by re-running the activation procedure towards the previous build; within the same schema major no restore is needed. Disaster restore is a separate manual step (SPEC §6.7). Remove the shim PATH entry if v0.2 is rolled back to v0.1.
6. Hand over source, build commands, package, screenshots, the acceptance matrix with results, V1–V9 results, the capability matrix in force, and known limits.
