# AI Quota 5.1 — Product and Technical Specification (CANDIDATE, round 2)

> **Candidate pending Final Design Review round 2 and Owner approval.** It revises the approved [SPEC 5.0](../../SPEC-AI-Quota-5.0.md) (SHA-256 `4A6E9D7D…3FF`, commit `f9e86a0`), which stays authoritative until approval. The round-1 candidate (SHA-256 `CF7CBE58…E2FE`) is kept at [round1/](round1/SPEC-AI-Quota-5.1-candidate-r1.md). Markers: **Δ** = changed since 5.0, with finding ID; **R2** = changed in round 2. Responses to each finding are in [RESP-R2](RESP-20261222-05-Round-2-Response.md). Evidence is in [evidence/](evidence/README.md).

## 0. Status of this candidate

| Item | State |
|---|---|
| Conditional on validation (implementation gates) | Codex wake: V3, V4 · Antigravity wake: V5 · shim: V6a, V6b · reset: V7 · rotation rule: V8 · DPI/Unicode: V2 · makespan: V9 · fixtures: V1 |
| Owner decisions | OD-1 reset with no automatic replay · OD-2 `Claude & GPT` wake not offered · OD-3 opt-ins off after any activation change · OD-4 single `state.db` · **R2** OD-5 keep-awake removed from v0.2 (**approved by the Owner, 22 Dec 2026**) · **R2** OD-6 "Add account" and "Register existing profile" move to v0.1 (**approved by the Owner, 22 Dec 2026**) |
| Explicitly disabled until provider guarantees exist | Automatic replay of a reset after an ambiguous dispatch (§5.8). Wake for the Antigravity `Claude & GPT` group. |
| ADR amendments due after approval | ADR 0002 (concurrency, version keying), ADR 0003 (band, runway estimate), ADR 0004 (generations, read-only shim, validity horizon), ADR 0006 (keep-awake removed, reset quarantine) |

**Goal** · A Windows app, written in Rust, for one person who uses many Codex and Antigravity accounts. It shows the 5-hour and weekly quota of every account and recommends which account to use next. Only for accounts the user opts in, it also switches the Codex CLI to that account and wakes idle 5-hour windows. The UI is in English.

**Phases** · v0.1 read-only quota board, plus account inventory (**R2 OD-6**). v0.2 re-login, hide/restore, Codex shim, auto-switch, wake-up. v0.3 Codex reset.

## 1. Outcomes

| ID | Situation | Observable result | Phase |
|---|---|---|---|
| F01 | Open the app | Last snapshot shows at once, every unit marked stale until re-read in this run (§3.5). Providers refresh independently; units appear as they finish. No browser opens. | v0.1 |
| F02 | Many accounts | Codex and Antigravity tabs with card counts. One Antigravity card per email; each model group is a section of that card. | v0.1 |
| F03 | Which account is the default login | Cyan border and `PRIMARY APP` only on a stable-identity match (§3.1). Email-only match shows `EMAIL APP`. | v0.1 |
| F04 | Which account to use next | At most one `RECOMMENDED` badge per tab (§4.2). No eligible unit → no badge, header `No eligible account` with the main reason. | v0.1 |
| F05 | How long can I keep working | **R2 DR-008** `Runway ≈ 2h10 at your recent pace` (an estimate, not a guarantee) or `Runway unknown (reason)`, next 5h reset, next three ranked candidates. | v0.1 |
| F06 | Find an account | Instant search, filters, sort, pin, copy email, rename. | v0.1 |
| F07 | Other tools need the recommendation | `aq read`, `aq pick`, `aq plan` with the frozen contract of §6.5. | v0.1 |
| F08 | **R2 OD-6** Add an account | Official interactive login into a new managed profile, identity read-back. Never changes the default login. | **v0.1** |
| F09 | Re-login a broken account | New profile generation, promoted only after the stable identity matches (§5.4). | v0.2 |
| F10 | Tidy the board | Hide with confirmation, find in Manage, restore. Credentials are never deleted. | v0.2 |
| F11 | Codex 5h nearly used up | For opted-in accounts the next `codex` launch uses the target of §4.3. A run in progress is not switched. | v0.2 (V6a/b) |
| F12 | Idle 5h windows | **R2 DR-005** On app start, at most one wake attempt per unit per 5-hour slot of the local day, only after idle is confirmed (§3), inside working hours. | v0.2 (V3–V5) |
| F13 | Codex reset credit | **R2 DR-004** Reset with confirmation bound to the observed credit state; one dispatch per intent; an ambiguous outcome quarantines resets for that account until the user reconciles it. | v0.3 (V7, OD-1) |
| F14 | A provider is down | Keep existing values marked stale per unit, warn, never blank the other provider. | v0.1 |
| F15 | **R2 DR-NEW-001** First run with existing logins | Default logins are discovered automatically. Existing profile folders can be registered read-only after their identity is verified. | v0.1 |

**Out of scope** · Writing into the Antigravity app's login store. An `agy` shim. Resuming an interrupted Codex run under another account. Automatic use of reset credits. Automatic replay of an ambiguous reset. Keep-awake (**R2 OD-5**). Bypassing sign-in verification. Signing out the whole machine. Deleting credentials. Syncing to any server. Importing 4.1 state files.

**Risk accepted by the user** · Rotating accounts and automated wake-ups may conflict with provider terms. Both are off by default, enabled per account, and logged locally.

## 2. Screens and interaction

The layout follows 4.1 (header, tab row, filter row, card grid, footer), in English.

| Area | Content |
|---|---|
| Header | Logo, visible card count, low-quota count, error/N/A count, legend. Right: the recommended account with 5h and weekly, or `No eligible account`. |
| Rotation line | `Runway ≈ 2h10 at your recent pace · next 5h reset 21:40 (acc3) · next: acc3, acc7, acc1`, or `Runway unknown (learning 4/8)`. Hover: per-unit usable points, burn, k, sample counts, formula, and the warning "estimate; heavier work ends sooner". |
| Tab row | Codex and Antigravity with counts before filtering. Right: Add, Register existing (v0.1), Manage (v0.2), Refresh. The Antigravity tab has a model-group toggle `Gemini` / `Claude & GPT`. |
| Filter row | Search, filter, sort, auto-refresh switch, interval 1/5/10 min (default 5). |
| Grid | Dark background, rounded cards, vertical scroll, rows as tall as the tallest card; scroll position kept on refresh. |
| Footer | Oldest and newest observation time in the tab, countdown or `off`, number of units whose last attempt failed. |
| Banners | Unsupported CLI version (§6.3), read-only state database (§6.7), automation suspended (§6.7), reset quarantine (§5.8), corrupt catalog recovered (§5.1). |
| Tray | Icon with the recommendation in its tooltip; optional toasts on recommendation change and auto-switch. |

**Sizes at 100%** · Default ≈ 958 × 824, limited to usable height; minimum 650 × 520. Margin 17, column gap 12, row gap 10. Columns = floor((card area width + 10) / 282), clamped to 1–4 and to the card count, after subtracting the scrollbar width; 650/958/1250 → 2/3/4. Must stay usable at 125% and 150%.

**Font and text** · Load Segoe UI from `C:\Windows\Fonts`. **R2 DR-011** Nicknames and account names keep any Unicode text exactly, including Vietnamese typed through an IME. If V2 fails, the release is held; there is no ASCII fallback unless the Owner approves a scope change.

### Card

- Line 1: nickname, `•••`, label `accN` / `AG N` / `Desktop` / `Ext N` (registered external, §5.2). Line 2: email and plan. Name priority: nickname, provider display name, part before `@`, label. Truncate with tooltip.
- Left: 5h ring; right: weekly percentage and bar. Each window shows `dd/MM HH:mm`, `—` when unknown, `idle` when confirmed idle, `not reported` when the provider did not declare it.
- Codex ≈ 168 px; Antigravity ≈ 91 + 102 × groups. Groups never add percentages.
- Background red → amber → green by weekly remaining; neutral when stale or the weekly window is not `valid`.
- Metric colour: red ≤ 15%, amber > 15% to 40%, green > 40%, grey N/A; always with a number or text.
- Borders: cyan `PRIMARY APP`; separate accent for the shim target (v0.2). `RECOMMENDED` badge top-right.
- Footer: status text from §3.4. Spend cap and rate limit are different states; a restriction never turns weekly into 0.
- Menu: pin, copy email, rename (F2, max 60 characters, empty restores default), manage all; v0.2 adds re-login, hide, `Auto-switch`, `Wake-up`; v0.3 adds reset.

### Search, filter, sort

Order: provider → drop hidden → group Antigravity rows → search and filter → sort → pinned first, keeping relative order. Tab counts are before search/filter; header statistics and the badge are after filtering. Filtering never changes the shim target (§4.3).

| Option | Rule |
|---|---|
| Search | Case-insensitive substring on name, email, label, workspace, plan. |
| Pinned / Primary | Pinned ids / stable-identity match with the default login, fresh. |
| Error / N/A | Any declared window `invalid` or `na`, last attempt failed, or re-login needed. |
| ≤ 15% | At least one `valid` window ≤ 15%, including 0. |
| Reset available | Codex, reset-eligible (§4.1). |
| Healthy | Fresh, every declared window `valid` and > 15%, no restriction. |
| Sort | Default, 5h desc, weekly desc, weekly asc, next reset, name A–Z. N/A last; ties by stable account id. |

Shortcuts: Ctrl+F, Esc, Ctrl+Tab, F5 (reads only). Switching tab clears search and filter. Tab, pins, order, auto-refresh and interval persist. "No results", "not signed in", "loading" and "read failed" look different.

## 3. Identity and quota rules

### 3.1 Codex

- **Source** · `codex app-server` over JSON-RPC 2.0, `CODEX_HOME` = the profile directory (§6.4). `initialize` with `clientInfo`, `initialized`, then `account/read` (`refreshToken: false`) and `account/rateLimits/read`. Unrecognised notifications are ignored. The CLI version is recorded with every read.
- **Identity** · Stable identity = (`userId`, `workspaceRouting.chatgptAccountId`) (evidence C01, C04). Email, `workspaceName`, `planType` are display only. If either id is missing, identity is `unverified`: shown, never `PRIMARY APP`, never used for actions or `aq pick`. Two stable identities are never merged.
- **R2 DR-001 Declared windows** · Codex declares a 5h and a weekly window for every account (provider-level declaration). Use `rateLimitsByLimitId.codex`, else `rateLimits`. Classify each of `primary`/`secondary` by `windowDurationMins`: 300 → 5h, 10080 → weekly. A declared window that is null, missing or has another duration is `na`. Two windows with the same duration → both `invalid`. Remaining = 100 − `usedPercent`.
- **Status** · `rateLimitReachedType`, `spendControlReached`, `ordinaryUsageAllowed`, `rateLimitResetCredits.availableCount`, and `credits[]` (`id`, `status`) when present.
- **Idle 5h** · `usedPercent` is an integer (C01), so 0 can mean "under 1%". Idle = two reads in the same profile generation, at least 10 s apart, both with `usedPercent == 0`, where `resetsAt` advanced by ≥ (elapsed − 2 s) and `resetsAt − now` is within 2 min of 300 min. One read alone gives `possibly idle`.

### 3.2 Antigravity

- **Source** · `agy usage --json` and `agy login --status`, `USERPROFILE` = the profile directory. The CLI version is recorded with every read; the version changed from 1.6.1 to 1.6.2 during the review without the planner updating it (C08b).
- **Identity** · Email from `agy login --status`, trimmed and lower-cased. Key `Antigravity:agy-<SHA-256 of normalized email>`. Deduplicate by key before grouping; prefer the profile that most recently re-logged in successfully.
- **R2 DR-001 Declared windows** · A group's declared windows are exactly the `window` values present in **the current response** for that group. Nothing is inferred from earlier reads, the cache or the plan. A window not present is `absent` (not an error): a weekly-only group is valid. If the previous read of the same unit declared a window that is now absent, the card shows `not reported` as information only; eligibility follows the current response. Two buckets with the same `window` → both `invalid`. Unknown `window` values → `unrecognised`, shown but not ranked.
- **Idle 5h** · A `5h` bucket with `remaining_fraction == 1` and no `reset_time`, on two consecutive reads in the same profile generation.

### 3.3 Normalization

Inputs become "percent remaining" 0–100, converted once in the adapter; display at most one decimal. One bad field never drops the list. A malformed whole response is a failed attempt (§3.5).

### 3.4 Validity and restriction table

| Input | Field state |
|---|---|
| Percent in [0, 100] (0 = exhausted) | `valid` |
| Percent < 0 or > 100, NaN, wrong type, `{}` (not clamped) | `invalid` |
| Declared window null or missing | `na` |
| Window not declared (§3.1, §3.2) | `absent` |
| **R2** Reset time missing on a non-idle `valid` window | window `valid`, reset `unknown`; urgency is `none` (§4.2) |
| Reset time in the past | unit `stale` (§3.5) |

| Restriction | Advisory (badge, `aq pick`) | Routing actions (shim target, wake) | Reset (§4.1) |
|---|---|---|---|
| `ordinaryUsageAllowed == false` | excluded | excluded | not considered |
| `ordinaryUsageAllowed == null` | allowed, flagged `usage permission unknown` | excluded | not considered |
| `rateLimitReachedType != null` | excluded | excluded | not considered |
| `spendControlReached == true` with `ordinaryUsageAllowed == true` (C04) | allowed, flagged `spend cap` | allowed | not considered |
| `spendControlReached == true` otherwise | excluded | excluded | not considered |
| Unit stale, any declared window `invalid`, identity `unverified` | excluded | excluded | excluded |

### 3.5 R2 DR-002 Freshness

A unit is **fresh** only when all of these hold:
1. Its last attempt in this process succeeded (`attemptStatus == ok`). A timeout, error, malformed response or auth failure makes it **stale immediately**; values are kept and labelled.
2. `now − observedAt ≤ TTL_u`, where `TTL_u = 2 × interval_u + timeout_u`, using that unit's current scheduled interval (§6.2) and its provider timeout. With the 15-minute background cadence this is 30 min 20 s, so a healthy cycle never goes stale.
3. No reset time of the unit is in the past.
4. It was read at least once in this process. Units loaded from `snapshot.json` are stale until then.

## 4. Rotation, recommendation and runway

All rules live in `aq-core` as pure functions of (unit states, history, clock, settings).

### 4.1 Units and eligibility

A rotation unit is a Codex account, or an (Antigravity account, model group). The Antigravity tab recommends for the group chosen by the toggle.

- **Advisory-eligible** · Fresh; not excluded by §3.4; at least one declared window `valid`; 5h remaining > `switch_floor` (default 10%) if a 5h window is declared; weekly remaining > `weekly_floor` (default 3%) if declared.
- **Routing-eligible** (shim target, wake) · Advisory-eligible; `ordinaryUsageAllowed == true` (Codex); stable identity verified; **managed** profile (§6.4); opted in for that action; not hidden.
- **R2 DR-001 Reset-eligible** (independent of rotation) · Codex; managed profile; stable identity verified; fresh; CLI version supports reset (§6.3); `availableCount > 0`; no reset intent for this identity in `claimed`, `dispatched` or `quarantined` (§5.8). Low or exhausted windows, `rateLimitReachedType`, `spendControlReached` and `ordinaryUsageAllowed` do **not** affect reset eligibility; resets are meant for exhausted accounts.

### 4.2 Recommendation and ranking

1. `urgency = weekly_remaining / max(hours_until_weekly_reset, 0.25)` when the weekly window is `valid` with a known future reset; otherwise urgency is `none`.
2. **R2** Rank all advisory-eligible units with this total order:
   1. in band (urgency ≥ 0.95 × the maximum urgency among units that have one), before
   2. other units with urgency, by urgency descending, before
   3. units with urgency `none`.
   Within each tier: higher 5h remaining first (no 5h window counts as 100), then stable account id ascending.
3. The badge goes to the first unit. "Next three" are ranks 1–3 (fewer if fewer exist). If no unit has urgency, the order is by 5h, then id.
4. No eligible unit → no badge; reason = the most frequent exclusion.

Order independence: urgencies 100/96/92 with 5h 20/40/80 → band {100, 96} → B for every input order (E06.1).

### 4.3 R2 DR-003 Routing target (v0.2)

**Single writer.** Only the GUI coordinator, holding the writer lock (§6.2), writes the `shim_target` row:
(`accountRef`, `stableIdentity`, `generation`, `catalogRevision`, `decidedAt`, `validUntil`, `reason`).

`validUntil = decidedAt + 30 min`. The coordinator re-decides and rewrites the row on every read of the target, and at least every 5 min. So while the GUI runs and the target stays routing-eligible, validity keeps extending. When the GUI is closed, the target expires within 30 min and the shim passes through.

**Decision precedence**, evaluated top-down on every read of the target:

| # | Condition on current target T | Result | Log |
|---|---|---|---|
| 1 | T revoked: opt-out, hidden, removed, generation changed, identity unverified | pick the best routing-eligible unit (§4.2 order over opted-in units), else clear | `switch.revoked` |
| 2 | T hard-blocked: `rateLimitReachedType`, usage false, usage **null**, weekly ≤ floor | as 1, ignoring dwell | `switch.blocked` |
| 3 | T stale | do not renew `validUntil`; re-read T now; if it stays stale until expiry, the shim passes through | `switch.stale` |
| 4 | T 5h ≤ floor, dwell (15 min since `decidedAt` of the last change) elapsed | best other routing-eligible unit, else keep T | `switch.low` |
| 5 | T 5h ≤ floor, dwell not elapsed | keep T (still usable) | — |
| 6 | otherwise | keep T, renew `validUntil` | — |
| — | no target and ≥ 1 routing-eligible unit | set best | `switch.set` |

**Shim read-snapshot contract.** In **one** read-only SQLite transaction the shim reads `shim_target`, the account row, its active generation, opt-ins and `catalog.revision`. It launches with the target only if all of these hold:
- `shim_target.catalogRevision == catalog.revision`;
- `shim_target.generation == account.activeGeneration`, and that generation directory exists;
- the account is managed, not hidden, opted in to auto-switch, and its stable identity is verified and equal to `shim_target.stableIdentity`;
- `now < validUntil`;
- `automation_suspended == 0` (§6.7);
- the real binary's version is in the capability matrix for the shim (§6.3).

Otherwise it passes through.

### 4.4 R2 DR-008 Runway estimate (v0.1)

The runway is an **estimate at the learned pace, not a lower bound**. Heavier future work ends sooner; the UI says so.
- Usable points of unit u: `usable_u = max(0, 5h_u − switch_floor)`. When k_u is confident, cap it at `max(0, weekly_u − weekly_floor) × 100 / k_u`.
- `runway = Σ_u usable_u / burn_u` over advisory-eligible units with a 5h window, where `burn_u` is the unit's own burn if confident, else the provider's pooled burn if confident.
- If any included unit has neither, runway is `unknown (learning n/8)`. If no unit has a 5h window (weekly-only), runway is `unknown (no 5h window)`.
- No credit is given for refills. Warn when the runway is shorter than the time until the next 5h reset among eligible units.

### 4.5 Learning

- A **sample pair** is two consecutive fresh reads of the same unit, same generation, same 5h `resetsAt` and not idle, taken 1–90 min apart, where 5h usage rose by ≥ 1 point.
- Pairs spanning a reset, or where remaining increased, are discarded.
- `k_u` = median of Δweekly/Δ5h × 100 over the last 30 days, pairs with Δ5h ≥ 2. Confident at ≥ 12 pairs with IQR ≤ 50% of the median.
- `burn_u` = exponentially weighted Δ5h per hour over the last 14 days (half-life 3 days). Confident at ≥ 8 pairs.
- Pooled burn uses all units of the provider with the same rules.
- Non-positive values are never used.

## 5. State-changing flows

**R2 DR-002/004/005** · Every flow below that writes runs in the process that holds the writer lock (§6.2). Side-effecting requests write their `action` row **before** dispatch (§6.6).

1. **R2 DR-NEW-001 Discover (v0.1)** · At start-up, read the default logins: `~/.codex` for Codex, and the real `USERPROFILE` for `agy`. Each appears as a `Desktop` card (read-only, never a routing or reset target), or is marked `PRIMARY APP` on the matching managed or registered card. If the catalog is missing, it is created empty. If `state.db` fails its integrity check, it is renamed `state.db.corrupt-<ts>`, a new one is created, and a banner says so; profile folders are never touched.
2. **R2 DR-NEW-001 Register existing profile (v0.1)** · The user picks a folder that already holds a login: a Codex home such as a 4.1 `accounts\accN` folder or `~/.codex-runtime/<role>`, or an `agy` user folder.
   - **Checks:** a real directory (not a reparse point); for Codex, contains `auth.json`; for Antigravity, contains `.gemini`.
   - **Verification:** the app runs one read with `CODEX_HOME`/`USERPROFILE` set to it. The stable identity (or the Antigravity key) must be verified, and the identity must not already be in the catalog.
   - **Effect:** the folder is stored as an **external** profile reference. The app never writes into it and never moves or copies its files. The CLIs may refresh their own tokens there, as when the user runs them.
   - **Failure reasons shown:** not a folder, no login found, identity unverified, already registered (link to the card), CLI missing or unsupported.
   - External profiles are advisory only: no shim target, no wake, no reset, not returned by `aq pick`.
3. **R2 OD-6 Add (v0.1)** · Create a managed profile with generation `g1`. Run the official interactive login only when the user clicks, and read the identity back; on success, write the catalog entry. A duplicate identity deletes `g1` and points to the existing card or its restore path. Cancel, timeout, busy port and network error are distinguished where the CLI reports them.
4. **Re-login (v0.2)** · Create `g<N+1>` for the managed account and log in there.
   - **On success:** verify the stable identity (or Antigravity key) and that the default login did not change, then set `activeGeneration = N+1` and increment `catalog.revision` in one transaction. Nickname and settings stay.
   - **On mismatch, cancel or error:** delete `g<N+1>`.
   - **R2 DR-006** Promoted generations are **never deleted automatically**. Running processes, `codexHome` values already handed out by `aq pick`, pending or quarantined actions, and backups may still reference them.
   - At start-up, only **unpromoted** generation directories (never set active) are deleted.
   - Older promoted generations are removed only by the user, with **Clean up old logins** (§5.9).
5. **Hide and restore (v0.2)** · The confirmation says it only hides. The hidden flag persists, and `catalog.revision` increments. Manage lists broken and hidden accounts with search and a "hidden only" option; restore clears the flag and re-reads.
6. **R2 DR-005 Wake-up (v0.2, gated by V3–V5)**
   - **Policy:** at most **one attempt per unit per wake slot**. A wake slot is the local date plus the slot index 0–4 for local hours [00,05), [05,10), [10,15), [15,20), [20,24), written `2026-12-22#2`. It is enforced by an immutable unique key (`unit`, `wake_slot`) on `action` rows of kind `wake`, whatever their state. A failed or unknown attempt still uses up its slot. A 5-hour slot matches the window length, so starting the app again later in the day can wake a window that has since gone idle (the 5.0 intent of "wake on every app start"), but never twice within one window.
   - **Trigger:** application start, inside working hours (default 07–23), for opted-in, routing-eligible units with weekly ≥ 5%.
   - **Steps:**
     1. Read twice (§3.1/§3.2), keeping the generation fixed. If the generation changes between reads or before dispatch, abort without a row.
     2. If idle: insert the `action` row in state `claimed` with the generation and both observation times. If the insert conflicts, stop.
     3. Re-check routing-eligibility, opt-in, working hours and freshness. If any fails, set `aborted` (no request was sent).
     4. Set `dispatched`, then run the command:
        - Codex: `codex exec` in an empty temp directory, read-only sandbox, cheapest listed model, lowest reasoning effort, prompt `Reply OK`.
        - Antigravity: `agy -p "OK" --sandbox --mode plan` with a light Gemini model (Gemini group only).
     5. Read the unit again. Window active → `done`. The CLI reported an error → `failed`. Otherwise read once more after 30 s: active → `done`, else `unknown`.
   - **Restart:** rows left in `claimed` become `aborted`. Rows in `dispatched` are re-read once: active → `done`, else `unknown`. Neither case retries in that slot.
   - **R2 OD-2** No wake is offered for the Antigravity `Claude & GPT` group; a future feature would need its own gate.
   - **R2 OD-5** Keep-awake is not in v0.2.
7. **Codex shim (v0.2, gated by V6a/V6b)** · `codex.exe` in `%LOCALAPPDATA%\AI-Quota\bin`, which install places first in the **User** PATH (C06: the desktop `codex` is only in User PATH).
   - **Pass-through:** `CODEX_HOME` set, `AQ_BYPASS=1`, `state.db` not openable read-only within 200 ms, a newer state schema major (§6.7), or the read-snapshot contract (§4.3) fails. Pass-through runs the real `codex` with the unchanged environment.
   - **Real binary:** the path stored at install. Prefer the desktop bundle; its version must be in the matrix. The npm `codex` (0.170.0 on this machine, C06) is never wrapped. Explicit-path invocations bypass the shim by design.
   - **Before launch:** copy `config.toml` and `AGENTS.md` from `~/.codex` into the generation directory (temp file + rename). If the copy fails, use the existing copy; with none, pass through. `skills/` and `rules/` are junctions to `~/.codex`.
   - **Launch:** set `CODEX_HOME`; inherit stdin, stdout and stderr; forward Ctrl+C/Ctrl+Break; return the child's exit code. The shim never writes.
   - **R2 DR-006 Launcher fallback:** `aq run codex -- <args>` applies exactly the same contract when invoked explicitly. It is the supported path on any host where V6a (ambient resolution) fails.
8. **R2 DR-004 Codex reset (v0.3, gated by V7 and OD-1)** · There is **no automatic replay**, because key retention and consumed-credit semantics are undocumented (C02).
   1. **Observe:** a fresh read gives the snapshot S (`availableCount`, credit ids and statuses, window resets, generation, `observedAt`). The unit must be reset-eligible (§4.1).
   2. **Confirm:** the dialog defaults to No and names the account, the cost (one credit) and S's credit count.
   3. **Claim:** insert an `action` row (`kind=reset`, identity, generation, new UUID key, `creditId` = first `available` credit in S or null, the snapshot of S, `state=claimed`). A partial unique index allows only one row per identity in `claimed`, `dispatched` or `quarantined`.
   4. **Revalidate:** take a new fresh read. If `availableCount`, the credit list, identity, generation or capability differ from S, set `aborted` and ask the user to confirm again.
   5. **Dispatch once:** set `dispatched`, call `account/rateLimitResetCredit/consume` with the key and creditId.
   6. **Terminal outcomes come only from the response to this call:**
      - `reset` or `alreadyRedeemed` → `done`;
      - `noCredit` or `nothingToReset` → `done_no_debit`.
   7. **Ambiguity:** a timeout, transport error, or a crash while `dispatched` puts the row in `quarantined`. Credit counts and window changes are **never** used to infer the outcome.
   8. **Quarantine:** resets for that identity are disabled, and a banner shows "Reset outcome unknown". The user opens **Reconcile**. The app shows a fresh read next to S and records the user's choice: "credit was used" → `done_reconciled`, or "credit was not used" → `aborted_reconciled`. Only then can a new intent be created, with a new key and a new confirmation.
   9. **Another reset** after a terminal row needs a fresh read observed after that row's completion, plus a new confirmation.
   10. A capability flag `resetReplaySupported` stays **false** for every version in the matrix until the provider documents retention. If it ever becomes true, a separate design change is needed.
9. **R2 DR-006 Clean up old logins (v0.2, manual)** · The dialog lists promoted, inactive generations. It deletes only those that meet every condition:
   - not referenced by `shim_target`;
   - not referenced by any `action` row in a non-terminal state;
   - older than the newest backup;
   - not in use: no `codex.exe` or `agy.exe` process is running (checked at the moment of deletion).

   Otherwise it explains which reference blocks the deletion.

## 6. Technical contract

### 6.1 Stack and crates

Rust stable (≥ 1.95, currently 1.100), eframe/egui, tokio, serde/serde_json, rusqlite (bundled), `windows`, tray-icon, sha2, chrono, uuid.

| Crate | Responsibility | Depends on |
|---|---|---|
| `aq-core` | Domain types, validity table, freshness, eligibility (advisory/routing/reset), ranking, routing decision table, learning, runway, **R2** refresh-coordinator state machine (revision guard, coalescing, staleness, pure), wake and reset state machines. No I/O; takes a clock. | — |
| `aq-providers` | Codex JSON-RPC client, `agy` runner, mapping, version capture, wake commands, reset call. Timeouts, cancellation, Job Object with kill-on-close. Capability matrix. | `aq-core` |
| `aq-store` | Paths, writer lock, `settings.json`, `snapshot.json`, `state.db` (schema, migrations, backups, activation state), path validation, sanitized log. | `aq-core` |
| `aq-gui` | egui dashboard, coordinator runtime (drives the `aq-core` machine), tray, toasts. | all |
| `aq-cli` | `aq read`, `aq pick`, `aq plan`, `aq run codex` (v0.2). | all |
| `aq-shim` | `codex.exe` shim (v0.2). No async runtime; read-only `state.db`. | `aq-store` |
| `tools/fake-codex`, `tools/fake-agy` | Scripted fakes with latency distributions, version strings and fault injection. | — |

### 6.2 R2 DR-002 Coordination, locking and cadence

- **Writer lock** · `state.lock` in the data root, opened with exclusive sharing (`share_mode = 0`) and held for the process lifetime by the single writer. The OS releases it when the process exits or crashes, so there is no stale-lock reclamation. It covers every Windows session that uses the same data root.
  - The GUI acquires it at start. If it is busy, the GUI focuses the existing window through a named event and exits.
  - `aq read --refresh` tries it without waiting. If it is busy, it exits 6 (§6.5).
  - Every other `aq` command and the shim only read, and never need it.
- **Per-unit state** · `observedAt`, `attemptAt`, `attemptStatus`, `generation`, `cliVersion`, values. Provider "last success" = newest `observedAt`.
- **Revision guard** · Every catalog or generation change increments `catalog.revision`. A read request carries the revision and generation it started with; its result is applied only if both still match. Otherwise it is discarded and the unit is re-queued.
- **Coalescing** · At most one in-flight read per unit. A refresh request during a read marks the unit "again on completion".
- **Concurrency** · Codex 4, Antigravity 2 (C07: ≈ 200–235 MB peak per `agy usage`).
- **Timeouts** · Codex 15 s, Antigravity 20 s per unit.
- **Cadence** · `interval_u` is the user's interval (1/5/10 min) for every unit. With any auto-switch opt-in:
  - the target: 1 min while its 5h < 25%, else 5 min;
  - other units: 15 min, plus a read right after their own reset.

  §3.5 derives TTL from `interval_u`.
- Scheduling pauses during confirmation, Manage, login and reconcile. The Job Object stops only children the app started.

**Measured costs** (evidence C04–C07; i7-14650HX, 16 GB) · Codex app-server start ≈ 0.3–0.4 s, first `account/read` 2–3 s, `account/rateLimits/read` 1–2 s, ≈ 66–106 MB resident per app-server. `agy usage --json` 3.1–4.7 s, peak 195–235 MB. `agy login --status` ≈ 0.65 s.

### 6.3 Capability matrix (keyed by the CLI version observed at read time)

| CLI | Version | Read | Idle | Wake | Shim wraps | Reset | `resetReplaySupported` | Evidence |
|---|---|---|---|---|---|---|---|---|
| `codex-cli` (desktop bundle) | 0.179.0 | yes | after V3 | after V4 | after V6a/b | after V7 + OD-1 | **false** | C01 schema SHA-256 `9d6e1292…3a67c`; fixtures (V1) |
| `codex-cli` (npm) | 0.170.0 | read-only, unverified | no | no | **never** | no | false | C06 |
| `agy` | 1.6.1 | yes (weekly-only response seen, C08b) | no | no | n/a | n/a | n/a | C08b |
| `agy` | 1.6.2 | yes (5h + weekly) | after V5 | after V5 (Gemini only) | n/a | n/a | n/a | C07, C08b |
| any other | — | read-only if parsing succeeds; banner | no | no | no | no | false | — |

The matrix is a data file shipped with each build. A version change seen at read time takes effect immediately for that unit.

### 6.4 Profiles and path ownership

- **Managed** · `profiles\codex\<id>\g<N>\` (`CODEX_HOME`) and `profiles\agy\<id>\g<N>\` (`USERPROFILE`), owned by the app; credentials are written only by the CLIs. User-only ACLs.
- **External (registered)** · a user-chosen folder outside the data root, stored by absolute path in the catalog. The app never writes it, and validates it at every use as a real directory (not a reparse point).
- **Default logins** · `~/.codex` and the real `USERPROFILE`, read-only. `~/.codex` is the source of copied config. Junction targets are never written.
- Ids match `^[a-z0-9-]{1,40}$`. Managed paths must resolve under the data root.

### 6.5 R2 DR-007 CLI contract (`schemaVersion: 1`)

- **Success** · exactly one UTF-8 JSON document plus a newline on **stdout**; nothing on stderr except lines starting `warning:`.
- **Failure** · **nothing on stdout**; exactly one JSON document `{ "schemaVersion": 1, "error": { "code", "message" } }` on **stderr**; a non-zero exit.
- **`--json`** is accepted on every command as a no-op, because output is always JSON. `--allow-stale` is **removed**.

| Exit | Meaning |
|---|---|
| 0 | Success |
| 1 | Internal error |
| 2 | Usage error |
| 3 | `pick`: no advisory-eligible managed profile with fresh data, and no stale-only candidate either |
| 4 | `pick`: no fresh candidate, but a candidate would exist if stale data were accepted. Nothing is returned; refresh first. |
| 5 | Required CLI missing, or `pick`: the best profile's CLI version is not supported for picking |
| 6 | `read --refresh`: another process holds the writer lock |
| 7 | State database schema newer than this build (§6.7) |

- **`aq read [--provider codex|antigravity] [--refresh]`** → `{ schemaVersion, generatedAt, units: [Unit] }`. Every unit carries `stale`, `attemptStatus`, `cliVersion` and `cliSupported`. Units from unsupported CLI versions are still listed.
- **`aq pick codex`** → `{ schemaVersion, generatedAt, accountRef, stableIdentity, codexHome, generation, catalogRevision, reason, fiveHourRemaining, weeklyRemaining, urgency, observedAt, validUntil }`.
  - **Selection:** advisory ranking (§4.2) over **managed**, visible, identity-verified, **fresh** Codex profiles with a supported CLI version.
  - **`validUntil`** = observedAt + TTL. It is advisory: the consumer should start the process with `CODEX_HOME = codexHome` promptly.
  - **Path lifetime:** the directory is never deleted automatically (§5.4). It stays usable until the user runs Clean up, which refuses while `codex.exe` is running. A later hide or re-login does not invalidate a process already started.
- **`aq plan [--provider …]`** → `{ schemaVersion, generatedAt, provider, runway: { estimateMinutes | null, basis: "learned pace", reason }, nextCandidates: [≤ 3 accountRef], nextFiveHourReset, units: [{ accountRef, usable, burn, burnConfident, k, kConfident }] }`.
- **`aq run codex -- <args>`** (v0.2) · the explicit launcher of §5.7.

Golden byte-level fixtures exist for every command and every exit code.

### 6.6 Storage

Everything lives under `%LOCALAPPDATA%\AI-Quota`:

| Path | Content |
|---|---|
| `state.lock` | Writer lock (§6.2). |
| `settings.json` | UI options, interval, working hours, floors, dwell, real `codex` path; `schemaVersion`. |
| `snapshot.json` | Last unit states for instant start-up; `schemaVersion`. |
| `state.db` | SQLite (WAL). `PRAGMA user_version = major × 100 + minor`. Tables `catalog` (revision, automation_suspended), `account` (managed/external, identity, active generation, hidden, nickname), `generation`, `optin`, `shim_target`, `action`, `sample`, `log`. |
| `activation.json` | Activation journal (§6.7). |
| `backups\` | `state-<user_version>-<timestamp>.db` from the SQLite online backup API. |
| `profiles\…`, `versions\<x.y.z>\`, `bin\` | §6.4; builds and the active one. |

**`action` table** · `id`, `kind`, `unit`, `identity`, `generation`, `wake_slot`, `idempotencyKey`, `creditId`, `observed` (JSON snapshot S), `state`, `createdAt`, `updatedAt`, `lastError`, `correlationId`.
- **Wake states:** `claimed`, `dispatched`, `done`, `failed`, `unknown`, `aborted`. Unique (`unit`, `wake_slot`) where `kind='wake'`, whatever the state.
- **Reset states:** `claimed`, `dispatched`, `done`, `done_no_debit`, `quarantined`, `done_reconciled`, `aborted`, `aborted_reconciled`. Partial unique (`identity`) where `kind='reset'` and `state IN ('claimed','dispatched','quarantined')`.

**`log` table** · `ts`, `correlationId`, `appVersion`, `component`, `event`, `unit`, `stage`, `reason`, `outcome`, `freshness`, `attempt`. Sanitized; 30-day retention.

### 6.7 R2 DR-010 Activation, upgrade and rollback

- **Schema policy** · Within 5.x, schema changes are **additive only** (new tables, new nullable columns) and raise only the minor. Any 5.x build opens a database whose major equals its own, ignoring unknown tables and columns. So rolling back within the same major needs **no restore** and never erases later actions, generations or opt-out decisions.
  - A different major is opened read-only by the GUI and the `aq` CLI (exit 7 for writes).
  - The shim passes through on a different major.
- **Activation procedure** (install, upgrade and rollback all use it):
  1. **Quiesce:** ask the GUI to exit through a named event, then acquire the writer lock.
  2. **Suspend:** write `activation.json` `{ state: "in_progress", from, to, step: "suspend" }`, then set `catalog.automation_suspended = 1`, clear `shim_target`, and set every auto-switch and wake opt-in to off (**OD-3**, for every activation, same or different schema). From here the shim passes through.
  3. **Gate:** refuse if any `action` is `claimed`, `dispatched` or `quarantined`; the user must finish or reconcile first.
  4. **Back up:** online backup of `state.db`.
  5. **Migrate:** only when the target build has a higher minor or major. One transaction.
  6. **Switch:** repoint `bin\`. Create the new junction under a temp name, then rename it over the old one.
  7. **Finish:** mark `activation.json` `done`. Automation stays suspended until the user re-enables each account; `automation_suspended` clears when the first opt-in is turned on.
  - **Restart safety:** each step is idempotent. A process that finds `activation.json` `in_progress` resumes from the recorded step, and never skips step 2.
- **Disaster recovery** · Restoring a backup is a manual, separate action (never part of rollback). It renames the current `state.db`, restores the backup, runs step 2, and sets every reset intent that is not terminal **in the current database** to `quarantined` in the restored one. Outcomes recorded after the backup are therefore never lost silently.
- **4.1 coexistence** · 4.1 files (`weekly4.json`, `account-manager.json`, its Antigravity folder) are never read or written. Their profile folders can be registered read-only (§5.2).
- **Shim PATH entry** · owned by the app; added at shim enable and removed at disable or uninstall, matched by exact path.

### 6.8 Security

Tokens, login URLs with codes, cookies and session files never appear in logs, screenshots, fixtures or packages. Profile folders get user-only ACLs. Environment changes are per child process; the User PATH shim entry is the only persistent one.

## 7. Handover

Run the acceptance tests of [PLAN 5.1 candidate](PLAN-AI-Quota-5.1-candidate.md) for the phase. Provide screenshots, run instructions, dependency list, rollback steps, the gate results (V1–V9), the capability matrix in force, and which tests used fakes versus real services.
