# AI Quota 5.1 — Product and Technical Specification (CANDIDATE, bounded round 4)

> **Candidate pending the bounded additional review (DR-003/004/005/010 only) authorized by the Owner, and Owner approval.** It revises the approved [SPEC 5.0](../../SPEC-AI-Quota-5.0.md) (SHA-256 `4A6E9D7D…3FF`, commit `f9e86a0`), which stays authoritative until approval. Earlier candidates are kept at [round1/](round1/SPEC-AI-Quota-5.1-candidate-r1.md) (SHA-256 `CF7CBE58…E2FE`) [round2/](round2/SPEC-AI-Quota-5.1-candidate-r2.md) (`3E178856…60FE`) and [round3/](round3/SPEC-AI-Quota-5.1-candidate-r3.md) (`8E50FE27…DE80`). Markers: **Δ** = changed since 5.0, with finding ID; **R2** / **R3** / **R4** = changed in round 2 / 3 / the bounded round 4. Responses: [RESP-R2](RESP-20261222-05-Round-2-Response.md), [RESP-R3](RESP-20261222-06-Round-3-Response.md), [RESP-R4](RESP-20261222-07-Round-4-Bounded-Response.md). Evidence is in [evidence/](evidence/README.md).

## 0. Status of this candidate

| Item | State |
|---|---|
| Conditional on validation (implementation gates) | Codex wake: V3, V4 · Antigravity wake: V5 · shim: V6a, V6b · reset: V7 · rotation rule: V8 · DPI/Unicode: V2 · makespan: V9 · fixtures: V1 |
| Owner decisions | OD-1 reset with no automatic replay · OD-2 `Claude & GPT` wake not offered · OD-3 opt-ins off after any activation change · OD-4 single `state.db` · **R2** OD-5 keep-awake removed from v0.2 · **R2** OD-6 managed "Add account" moves to v0.1. **R3** OD-1, OD-2, OD-3, OD-5 and OD-6 were approved by the Owner in the planning conversation on 22 Dec 2026; direct confirmation to the reviewer is pending, and Discover + Register (F15) do not depend on OD-6. |
| Explicitly disabled or withheld | Automatic replay of a reset after an ambiguous dispatch (§5.8). Wake for the Antigravity `Claude & GPT` group. **R3** Deleting promoted login generations (§5.9). Every action capability while state recovery is pending (§6.7). |
| ADR amendments due after approval | ADR 0002 (concurrency, version keying), ADR 0003 (band, runway estimate), ADR 0004 (generations, read-only shim, validity horizon), ADR 0006 (keep-awake removed, reset quarantine) |

**Goal** · A Windows app, written in Rust, for one person who uses many Codex and Antigravity accounts. It shows the 5-hour and weekly quota of every account and recommends which account to use next. Only for accounts the user opts in, it also switches the Codex CLI to that account and wakes idle 5-hour windows. The UI is in English.

**Phases** · v0.1 read-only quota board, plus account inventory (**R2 OD-6**). v0.2 re-login, hide/restore, Codex shim, auto-switch, wake-up. v0.3 Codex reset.

## 1. Outcomes

| ID | Situation | Observable result | Phase |
|---|---|---|---|
| F01 | Open the app | **R3** The last published observations show at once; each unit is labelled fresh or stale by the shared rule of §3.5. Providers refresh independently; units appear as they finish. No browser opens. | v0.1 |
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
| F12 | Idle 5h windows | **R3 DR-005** On app start, inside working hours, one wake attempt for an opted-in unit whose 5h window is confirmed idle (§3). **R4** After an attempt, that unit is not woken again until any window the attempt may have started has surely ended (§5.6), whatever the outcome. | v0.2 (V3–V5) |
| F13 | Codex reset credit | **R2 DR-004** Reset with confirmation bound to the observed credit state; one dispatch per intent; an ambiguous outcome quarantines resets for that account. **R3** The user can acknowledge it; the outcome stays `unknown`, and any later reset needs a separate, explicitly worded confirmation. | v0.3 (V7, OD-1) |
| F14 | A provider is down | Keep existing values marked stale per unit, warn, never blank the other provider. | v0.1 |
| F15 | **R2 DR-NEW-001** First run with existing logins | Default logins are discovered automatically. Existing profile folders can be registered read-only after their identity is verified. | v0.1 |

**Out of scope** · Writing into the Antigravity app's login store. An `agy` shim. Resuming an interrupted Codex run under another account. Automatic use of reset credits. Automatic replay of an ambiguous reset. Keep-awake (**R2 OD-5**). Deleting promoted login generations (**R3 DR-006**). Bypassing sign-in verification. Signing out the whole machine. Deleting credentials. Syncing to any server. Importing 4.1 state files.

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
| Banners | Unsupported CLI version (§6.3), read-only state database (§6.7), automation suspended (§6.7), reset quarantine (§5.8), **R3** activation in progress or blocked, state recovery required (§6.7). |
| Tray | Icon with the recommendation in its tooltip; optional toasts on recommendation change and auto-switch. |

**Sizes at 100%** · Default ≈ 958 × 824, limited to usable height; minimum 650 × 520. Margin 17, column gap 12, row gap 10. Columns = floor((card area width + 10) / 282), clamped to 1–4 and to the card count, after subtracting the scrollbar width; 650/958/1250 → 2/3/4. Must stay usable at 125% and 150%.

**Font and text** · Load Segoe UI from `C:\Windows\Fonts`. **R2 DR-011** Nicknames and account names keep any Unicode text exactly, including Vietnamese typed through an IME. **R3** "Exactly" means the same UTF-8 bytes as received from the input method; no normalization is applied when storing or displaying. If V2 fails, the release is held; there is no ASCII fallback unless the Owner approves a scope change.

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
| Unit stale, identity `unverified`, or the account hidden | excluded | excluded | excluded |
| Any declared window `invalid` | excluded | excluded | **R3** not considered (windows only inform the consent text) |
| **R3** `availableCount` missing, not a non-negative integer, or `credits[]` present but malformed | not considered | not considered | excluded |

### 3.5 R3 DR-002/007 Freshness (one rule for every process)

Every read attempt, by the GUI or by `aq read --refresh`, is **published**: the writer commits one `unit_state` row per unit (§6.6) with `observedAt`, `attemptAt`, `attemptStatus`, `ttlSeconds`, `generation`, `catalogRevision`, `cliVersion`, `binaryId` (path + size + mtime of the CLI used), `producerEpoch` (start time of the writer process) and the values. A failed attempt updates `attemptAt`/`attemptStatus` and keeps the previous values.

Any process — GUI, CLI or shim — treats a unit as **fresh** only when all of these hold, evaluated at its own `now`:
1. A `unit_state` row exists and every field above is present and well-formed. Missing or unknown → stale.
2. `attemptStatus == ok` for the **latest** attempt. A timeout, error, malformed response or auth failure makes the unit **stale immediately**.
3. `now − observedAt ≤ ttlSeconds`, and `observedAt ≤ now + 60 s` (a clock that went backwards does not extend freshness). The producer sets `ttlSeconds = 2 × interval_u + timeout_u` from the unit's cadence at that time (§6.2): with the 15-minute background cadence this is 1 820 s, so a healthy cycle never goes stale.
4. `generation` equals the account's current active generation and `catalogRevision` equals the current `catalog.revision`.
5. No reset time of the unit is in the past.
6. `recovery_state == ok` (§6.7).

There is no per-process "read in this run" condition: a CLI started three seconds after a successful GUI refresh sees a fresh unit.

## 4. Rotation, recommendation and runway

All rules live in `aq-core` as pure functions of (unit states, history, clock, settings).

### 4.1 Units and eligibility

A rotation unit is a Codex account, or an (Antigravity account, model group). The Antigravity tab recommends for the group chosen by the toggle.

- **Advisory-eligible** · Fresh; not excluded by §3.4; at least one declared window `valid`; 5h remaining > `switch_floor` (default 10%) if a 5h window is declared; weekly remaining > `weekly_floor` (default 3%) if declared.
- **Routing-eligible** (shim target, wake) · Advisory-eligible; `ordinaryUsageAllowed == true` (Codex); stable identity verified; **managed** profile (§6.4); opted in for that action; not hidden.
- **R2 DR-001 Reset-eligible** (independent of rotation) · Codex; managed profile; not hidden; stable identity verified; fresh; CLI version supports reset (§6.3); **R3** `availableCount` a valid integer > 0 and `credits[]` absent or well-formed; reset capability not withheld by recovery (§6.7). This base predicate is called **B**. **R4 DR-004** Two predicates use it (§5.8): **claimable**(identity) = B and no reset row for the identity in `claimed`, `dispatched` or `quarantined`; **dispatchable**(row r) = B and r is the identity's claim being executed by its creator (§5.8 step 5). Low, exhausted or `invalid` windows, `rateLimitReachedType`, `spendControlReached` and `ordinaryUsageAllowed` do **not** affect reset eligibility; resets are meant for exhausted accounts.

### 4.2 Recommendation and ranking

1. `urgency = weekly_remaining / max(hours_until_weekly_reset, 0.25)` when the weekly window is `valid` with a known future reset; otherwise urgency is `none`.
2. **R3** Rank all advisory-eligible units by these keys, compared in this order:
   1. **tier**: in band (urgency ≥ 0.95 × the maximum urgency among units that have one) = 1; other units with urgency = 2; urgency `none` = 3;
   2. **urgency descending — tier 2 only** (inside the band, urgency is deliberately ignored);
   3. **5h remaining descending** (no 5h window counts as 100);
   4. **stable account id ascending**.
3. The badge goes to the first unit. "Next three" are ranks 1–3 (fewer if fewer exist). If no unit has urgency, the order is by 5h, then id.
4. No eligible unit → no badge; reason = the most frequent exclusion.

Order independence: urgencies 100/96/92 with 5h 20/40/80 → band {100, 96} → B for every input order (E06.1).

### 4.3 R3 DR-003 Routing target (v0.2)

**Single writer.** Only the GUI coordinator, holding the writer lock (§6.2), writes the `shim_target` row:
(`accountRef`, `stableIdentity`, `generation`, `catalogRevision`, `lastSwitchedAt`, `renewedAt`, `validUntil`, `reason`).
- `lastSwitchedAt` changes **only** when `accountRef` changes. Dwell is measured from it.
- `renewedAt` and `validUntil = renewedAt + 30 min` change on every renewal. A renewal never touches `lastSwitchedAt`.

The coordinator re-decides after every published read of the target and at least every 5 min. While the GUI runs and T stays routing-eligible, `validUntil` keeps moving forward. When the GUI is closed, nothing renews it, and the shim stops using T within 30 min (and sooner if T's published observation goes stale, see below).

**Decision precedence**, evaluated top-down. The first matching row wins:

| # | Condition on current target T | Result | Log |
|---|---|---|---|
| 1 | T revoked: opt-out, hidden, removed, generation changed, identity unverified, automation suspended | pick the best routing-eligible unit (§4.2 order over opted-in units), else **clear** | `switch.revoked` |
| 2 | T not fresh (§3.5), including any failed latest attempt (auth, timeout, provider error) | as 1 | `switch.stale` |
| 3 | T hard-blocked: 5h remaining **== 0**, `rateLimitReachedType != null`, usage false or **null**, weekly ≤ `weekly_floor` | as 1, ignoring dwell | `switch.blocked` |
| 4 | 0 < T 5h ≤ `switch_floor` and `now − lastSwitchedAt ≥ dwell` (15 min) | best other routing-eligible unit (sets `lastSwitchedAt`), else keep T and renew | `switch.low` |
| 5 | 0 < T 5h ≤ `switch_floor` and dwell not elapsed | keep T and renew (T still has quota) | — |
| 6 | otherwise | keep T and renew | — |
| — | no target and ≥ 1 routing-eligible unit | set best (sets `lastSwitchedAt`) | `switch.set` |

So while the GUI runs, a stale or exhausted T is replaced or cleared at the next decision, never kept until expiry.

**Shim read-snapshot contract.** **R4 DR-003** The shim decides inside an **admission** (§6.2): holding the shared admission lock, it reads the journal, then in **one** read-only SQLite transaction reads `catalog`, `shim_target`, the account row, its active generation, opt-ins and the target's `unit_state`, then spawns the child, and only then releases the lock. The **launch decision point** is the release of the admission lock: a child spawned inside an admission whose journal check passed is a decision completed before any activation or recovery could publish its journal, and it runs to its end with its `CODEX_HOME`; it is never redirected. It launches with the target only if all of these hold:
- the journal check inside the admission passed (journal absent or `done`), `recovery_state == ok`, and `automation_suspended == 0`;
- `shim_target.catalogRevision == catalog.revision`;
- `shim_target.generation == account.activeGeneration`, and that generation directory exists;
- the account is managed, not hidden, opted in to auto-switch, and its stable identity is verified and equal to `shim_target.stableIdentity`;
- `now < validUntil` and `renewedAt ≤ now + 60 s`;
- the target's `unit_state` is fresh (§3.5) and its 5h remaining > 0;
- the real binary's current `binaryId` (path + size + mtime) equals the `binaryId` in the target's `unit_state`, and that observed version is in the capability matrix for the shim (§6.3). After a CLI update, the shim passes through until the next published read observes the new binary.

Otherwise it passes through.

### 4.4 R2 DR-008 Runway estimate (v0.1)

The runway is an **estimate at the learned pace, not a lower bound**. Heavier future work ends sooner; the UI says so.
- Usable points of unit u: `usable_u = max(0, 5h_u − switch_floor)`. When k_u is confident, cap it at `max(0, weekly_u − weekly_floor) × 100 / k_u`.
- `runway = Σ_u usable_u / burn_u` over advisory-eligible units with a 5h window, where `burn_u` is the unit's own burn if confident, else the provider's pooled burn if confident.
- If any included unit has neither, runway is `unknown (learning n/8)`. If no unit has a 5h window (weekly-only), runway is `unknown (no 5h window)`.
- **R3 Assumption labels.** The estimate states its assumptions in the UI and in `aq plan`: `pooled pace` when any unit uses the pooled burn; `weekly cap not applied` when any unit's k is not confident; `weekly unknown` when a unit has no `valid` weekly window (its usable points then come from 5h only).
- No credit is given for refills. Warn when the runway is shorter than the time until the next 5h reset among eligible units.

### 4.5 Learning

- A **sample pair** is two consecutive fresh reads of the same unit, same generation, same 5h `resetsAt` and not idle, taken 1–90 min apart, where 5h usage rose by ≥ 1 point.
- Pairs spanning a reset, or where remaining increased, are discarded.
- `k_u` = median of Δweekly/Δ5h × 100 over the last 30 days, pairs with Δ5h ≥ 2. Confident at ≥ 12 pairs with IQR ≤ 50% of the median.
- `burn_u` = exponentially weighted Δ5h per hour over the last 14 days (half-life 3 days). Confident at ≥ 8 pairs.
- Pooled burn uses all units of the provider with the same rules.
- Non-positive values are never used.

## 5. State-changing flows

**R2 DR-002/004/005** · Every flow below that writes runs in the process that holds the writer lock (§6.2). **R3 Send boundary.** For every side-effecting request, the `dispatched` state is committed (durable, WAL synced) **before** the first byte of the request is written or the process is spawned. **R4** The commit of `dispatched` and the send happen **inside one admission** (§6.2), after its journal check, so no wake or reset is sent once an activation or recovery journal is published. A row found in `claimed` therefore proves nothing was sent; a row in `dispatched` may have been sent.

1. **R2 DR-NEW-001 Discover (v0.1)** · At start-up, read the default logins: `~/.codex` for Codex, and the real `USERPROFILE` for `agy`. Each appears as a `Desktop` card (read-only, never a routing or reset target), or is marked `PRIMARY APP` on the matching managed or registered card. If the data root has no `state.db` and no trace of earlier use (no `profiles\`, `backups\` or `activation.json`), it is a clean install: create an empty database. **R3** Any other missing, unreadable or corrupt `state.db` is **state loss** and follows §6.7 Recovery: nothing is silently recreated with actions enabled. Profile folders are never touched.
2. **R2 DR-NEW-001 Register existing profile (v0.1)** · The user picks a folder that already holds a login: a Codex home such as a 4.1 `accounts\accN` folder or `~/.codex-runtime/<role>`, or an `agy` user folder.
   - **Checks:** a real directory (not a reparse point); for Codex, contains `auth.json`; for Antigravity, contains `.gemini`.
   - **Verification:** the app runs one read with `CODEX_HOME`/`USERPROFILE` set to it. The stable identity (or the Antigravity key) must be verified, and the identity must not already be in the catalog.
   - **Effect:** the folder is stored as an **external** profile reference. The app never writes into it and never moves or copies its files. The CLIs may refresh their own tokens there, as when the user runs them.
   - **Failure reasons shown:** not a folder, no login found, identity unverified, already registered (link to the card), CLI missing or unsupported.
   - External profiles are advisory only: no shim target, no wake, no reset, not returned by `aq pick`.
3. **R2 OD-6 Add (v0.1; v0.2 if OD-6 is not confirmed)** · Separable from Discover and Register. Create a managed profile with generation `g1`. Run the official interactive login only when the user clicks, and read the identity back; on success, write the catalog entry. A duplicate identity deletes `g1` and points to the existing card or its restore path. Cancel, timeout, busy port and network error are distinguished where the CLI reports them.
4. **Re-login (v0.2)** · Create `g<N+1>` for the managed account and log in there.
   - **On success:** verify the stable identity (or Antigravity key) and that the default login did not change, then set `activeGeneration = N+1` and increment `catalog.revision` in one transaction. Nickname and settings stay.
   - **On mismatch, cancel or error:** delete `g<N+1>`.
   - **R3 DR-006** Promoted generations are **never deleted** in 5.1 (§5.9). Running processes, `codexHome` values already handed out by `aq pick`, actions and backups may reference them.
   - At start-up, while holding the writer lock, only **unpromoted** generation directories are deleted: those recorded in `generation` with `promotedAt = null` whose login process is no longer running. Login children run in the GUI's kill-on-close Job Object, so a crashed GUI leaves no login running.
5. **Hide and restore (v0.2)** · The confirmation says it only hides. The hidden flag persists, and `catalog.revision` increments. Manage lists broken and hidden accounts with search and a "hidden only" option; restore clears the flag and re-reads.
6. **R4 DR-005 Wake-up (v0.2, gated by V3–V5)**
   - **Guarantee.** No wake request is dispatched for a unit while an earlier wake request of that unit **may still have started a window that has not ended**. A window lasts 5 h (300 min) from the provider's acceptance of the request.
   - **Assumptions (provider and timing)**, each checked by a gate or test:
     - (A1) The provider accepts a wake request no later than **10 min** after the wake child process has exited or been killed. The child has a hard timeout of 120 s and runs in the kill-on-close Job Object.
     - (A2) A 5h window lasts 300 min from acceptance (C05, V3/V4/V5).
     - (A3) For Codex, the idle rule (§3.1) requires `resetsAt − now` within 2 min of 300 min. That is a check of the local wall clock against the provider's clock: a local clock that is wrong by more than about 2 min never yields `idle`.
   - **Gate record.** `wake_gate(unit PRIMARY KEY, deadlineWall, bootId, deadlineTick, timeVerified)`. The row is created with no deadline when the unit is added.
     - `bootId` is the system boot instant rounded to the second, derived as (wall − `GetTickCount64`) at writer start.
     - `deadlineTick` is a `GetTickCount64` value. Ticks are monotonic within one boot and unaffected by wall-clock changes.
   - **Horizon H** = 300 + 10 + 10 min = **19 200 s**: window + acceptance delay (A1) + safety margin.
   - **Gate open** (evaluated by the writer at claim time). Either:
     - (a) the gate has no deadline; or
     - (b) same boot (`bootId` equal) and current tick ≥ `deadlineTick`; or
     - (c) different boot **and** wall ≥ `deadlineWall` **and** the wall clock is verified for this unit:
       - for **Codex**, the idle confirmation of this very attempt satisfied A3;
       - for **Antigravity**, which has no such check, (c) never opens. The unit stays withheld until one of two things happens: a provider read in this boot shows its 5h bucket **active** (a `reset_time` is present) and a later read shows it idle again; or the user turns Wake off and on for that unit (an explicit re-authorization, shown on the card).
   - **Clock discontinuity.** The writer compares wall and tick progress on every scheduler tick. A difference of more than 120 s marks a **discontinuity**: every gate whose deadline lies in the future gets `bootId = null`. That treats it as "different boot", so rule (c) applies with its stricter wall-clock check.
   - **Claim** (one transaction, writer lock held). Check that the gate is open, then set it **closed provisionally**: `deadlineTick = now_tick + H + 120 s`, `deadlineWall = now_wall + H + 120 s`, current `bootId`. Then insert the `action` row in `claimed`.
   - **Re-anchoring.** At the commit of `dispatched` (send boundary), set the deadline to `dispatch + 120 s + H`, the latest exit of the child. When the child exits or is killed, set it to `exit + H`, using whichever is **later** than the current deadline. A deadline is never moved earlier, except as follows.
   - **Release.** Only a row that ends in `aborted` from `claimed` (proved unsent) resets the gate to the value it had before the claim. That value is kept in the action row.
   - **Trigger:** application start, inside working hours (default 07–23, local time), for opted-in, routing-eligible units with weekly ≥ 5%.
   - **Steps:**
     1. Read twice (§3.1/§3.2). Both reads must have the same generation, `binaryId` and stable identity (Codex) or key (Antigravity).
     2. If idle and the gate is open: claim (above). Otherwise stop.
     3. Re-check routing-eligibility, opt-in, working hours, freshness, that the generation, identity and `binaryId` are unchanged, and that the wake capability for that version is enabled (§6.3). If any fails → `aborted`, release.
     4. Inside an admission (§6.2): commit `dispatched` (re-anchor), then spawn:
        - Codex: `codex exec` in an empty temp directory, read-only sandbox, cheapest listed model, lowest reasoning effort, prompt `Reply OK`, timeout 120 s.
        - Antigravity: `agy -p "OK" --sandbox --mode plan` with a light Gemini model (Gemini group only), timeout 120 s.

        If the admission's journal check fails → `aborted`, release; nothing was sent.
     5. On child exit: re-anchor. Read the unit again: window active → `done`. The CLI reported an error → `failed`. Otherwise read once more after 30 s: active → `done`, else `unknown`.
   - **Restart:** rows left in `claimed` → `aborted` and release. Rows left in `dispatched` → `unknown`, and the deadline becomes the later of its current value and `dispatchedAt + 120 s + H` (wall, with `bootId = null`).
   - **Recovery** (§6.7) never lowers a gate.
   - **R2 OD-2** No wake is offered for the Antigravity `Claude & GPT` group.
   - **R2 OD-5** Keep-awake is not in v0.2.
7. **Codex shim (v0.2, gated by V6a/V6b)** · `codex.exe` in `%LOCALAPPDATA%\AI-Quota\bin`, which install places first in the **User** PATH (C06: the desktop `codex` is only in User PATH).
   - **Pass-through:** `CODEX_HOME` set, `AQ_BYPASS=1`, `state.db` missing or not openable read-only within 200 ms, a newer state schema major (§6.7), **R3** `activation.json` present and not `done`, or the read-snapshot contract (§4.3) fails. Pass-through runs the real `codex` with the unchanged environment.
   - **Real binary:** the path stored at install. Prefer the desktop bundle; its version must be in the matrix. The npm `codex` (0.170.0 on this machine, C06) is never wrapped. Explicit-path invocations bypass the shim by design.
   - **Before launch:** copy `config.toml` and `AGENTS.md` from `~/.codex` into the generation directory (temp file + rename). If the copy fails, use the existing copy; with none, pass through. `skills/` and `rules/` are junctions to `~/.codex`.
   - **Launch:** set `CODEX_HOME`; inherit stdin, stdout and stderr; forward Ctrl+C/Ctrl+Break; return the child's exit code. The shim never writes.
   - **R2 DR-006 Launcher fallback:** `aq run codex -- <args>` applies exactly the same contract when invoked explicitly. It is the supported path on any host where V6a (ambient resolution) fails. **R3** Like the shim, it is transparent and is **exempt from the JSON and exit-code contract** of §6.5 (see there).
8. **R4 DR-004 Codex reset (v0.3, gated by V7 and OD-1)** · There is **no automatic replay**, because key retention and consumed-credit semantics are undocumented (C02). Each **intent** is one confirmed request. At most one intent per identity is open (`claimed` or `dispatched`) at a time, and no new intent may start while one is `quarantined`.
   1. **Observe:** a fresh read gives the snapshot S: `availableCount`, credit ids and statuses, the 5h and weekly values and resets shown in the dialog, identity, generation, `binaryId`, `cliVersion`, `observedAt`. The identity must be **claimable** (§4.1).
   2. **Confirm:** the dialog defaults to No and shows exactly the fields of S that it names: account, cost (one credit), credit count, 5h and weekly values. The dialog holds a random **confirmation token**.
   3. **Claim** (one transaction, writer lock held): check that the identity is **claimable**; insert the `action` row with:
      - `kind=reset`, identity, generation;
      - a new UUID `idempotencyKey`;
      - `creditId` = the first `available` credit in S, or null;
      - S;
      - `state=claimed`;
      - `creatorEpoch` = this writer's `producerEpoch`;
      - `confirmationToken`.

      A partial unique index allows one row per identity in (`claimed`, `dispatched`). The claimable check also rejects an identity with a `quarantined` row.
   4. **Revalidate:** take a new fresh read S′. Check **dispatchable**(r) for this row r. That holds when B holds, `r.state == claimed`, `r.creatorEpoch` equals this process's epoch, `r.confirmationToken` equals the dialog's token, and r is the identity's only row in `claimed`, `dispatched` or `quarantined`. Also require that S′ equals S on: credit count and list, identity, generation, `binaryId`, `cliVersion`, capability, and every value shown in the dialog (5h and weekly as whole percent). Any failure → `aborted`, and the user must confirm again from S′.
      - Only the creating process, with the dialog's own token, can satisfy dispatchable. No other intent, process or later session can use r's exception, and r cannot be dispatched after a restart (step 7).
   5. **Dispatch once:** inside an admission (§6.2), run `UPDATE action SET state='dispatched', dispatchedAt=:now WHERE id=:r AND state='claimed' AND creatorEpoch=:epoch AND confirmationToken=:token`. Continue only if exactly one row changed; then call `account/rateLimitResetCredit/consume` with the key and creditId, using the profile directory and binary recorded in the row. If the admission's journal check fails → `aborted`; nothing was sent.
   6. **Terminal outcomes come only from the response to this call** (`providerOutcome`):
      - `reset` or `alreadyRedeemed` → `done`;
      - `noCredit` or `nothingToReset` → `done_no_debit`.
   7. **Restart:** a row in `claimed` → `aborted` (the send boundary proves nothing was sent). A row in `dispatched` → `quarantined`.
   8. **Ambiguity:** a timeout, transport error, malformed response, or a crash while `dispatched` → `quarantined`, with `providerOutcome = unknown`. Credit counts and window changes are **never** used to infer the outcome.
   9. **Quarantine and acknowledgment:** while a `quarantined` row exists, the identity is not claimable, and a banner shows "Reset outcome unknown". **Acknowledge** shows a fresh read next to S and records the user's belief as an `operatorAssertion` (`believe used`, `believe not used` or `don't know`). The row becomes `acknowledged`, and `providerOutcome` **stays `unknown`**.
   10. **After an acknowledged unknown,** a new reset is a **separate intent**, which may itself debit one credit. Its dialog states in words that a previous reset may already have used a credit, defaults to No, and needs an extra checkbox. Then steps 1–8 apply with a new key and token.
   11. **Another reset after a terminal row** needs a fresh read observed after that row's completion, plus a new confirmation.
   12. The capability flag `resetReplaySupported` stays **false** for every version in the matrix.
   13. **State loss:** if the action history may be incomplete (§6.7 Recovery), reset is withheld for all identities until the user acknowledges that earlier reset outcomes are unknown.
9. **R3 DR-006 Generation retention** · Promoted generations are kept for the life of the account. 5.1 has **no deletion of promoted generations**, automatic or manual. Manage shows the number and size of old generations for information only. A future cleanup feature needs its own design (leases for handed-out paths, backup references, an offline maintenance boundary) and review.

## 6. Technical contract

### 6.1 Stack and crates

Rust stable (≥ 1.95, currently 1.100), eframe/egui, tokio, serde/serde_json, rusqlite (bundled), `windows`, tray-icon, sha2, chrono, uuid.

| Crate | Responsibility | Depends on |
|---|---|---|
| `aq-core` | Domain types, validity table, freshness, eligibility (advisory/routing/reset), ranking, routing decision table, learning, runway, **R2** refresh-coordinator state machine (revision guard, coalescing, staleness, pure), wake and reset state machines. No I/O; takes a clock. | — |
| `aq-providers` | Codex JSON-RPC client, `agy` runner, mapping, version capture, wake commands, reset call. Timeouts, cancellation, Job Object with kill-on-close. Capability matrix. | `aq-core` |
| `aq-store` | Paths, writer lock, `settings.json`, `state.db` (schema, migrations, published unit state, backups, activation journal, recovery), path validation, sanitized log. | `aq-core` |
| `aq-gui` | egui dashboard, coordinator runtime (drives the `aq-core` machine), tray, toasts. | all |
| `aq-cli` | `aq read`, `aq pick`, `aq plan`, `aq run codex` (v0.2). | all |
| `aq-shim` | `codex.exe` shim (v0.2). No async runtime; read-only `state.db`. | `aq-store` |
| `tools/fake-codex`, `tools/fake-agy` | Scripted fakes with latency distributions, version strings and fault injection. | — |

### 6.2 R2 DR-002 Coordination, locking and cadence

- **Writer lock** · `state.lock` in the data root, opened with exclusive sharing (`share_mode = 0`) and held for the process lifetime by the single writer. The OS releases it when the process exits or crashes, so there is no stale-lock reclamation. It covers every Windows session that uses the same data root.
  - The GUI acquires it at start. If it is busy, the GUI focuses the existing window through a named event and exits.
  - `aq read --refresh` tries it without waiting. If it is busy, it exits 6 (§6.5). If it gets it, it is a headless producer: it reads, **publishes** every attempt to `unit_state` (§3.5), then releases the lock on exit.
  - Every other `aq` command and the shim only read, and never need it.
  - The lock is a file in the data root, so it serializes writers from every Windows session that uses that root (gated by T45b with fake providers).
- **R4 DR-003/010 Admission lock** · `admission.lock` in the data root, locked with `LockFileEx` on one byte range.
  - **Admission (shared lock).** Every side effect runs inside one: a shim or `aq run codex` launch, a wake dispatch, a reset dispatch. Under the lock it (1) reads `activation.json` and stops if it is present and not `done`; (2) does its database check (the §4.3 snapshot, or the `dispatched` commit of §5.6/§5.8); (3) spawns the child or sends the request; then (4) releases the lock. An admission waits at most 2 s for the lock; on timeout it fails closed: the shim passes through, and wake/reset → `aborted`.
  - **Publication (exclusive lock).** Activation and recovery write or change `activation.json` **only** while holding the exclusive lock. Publication therefore waits for running admissions to finish, and every admission that starts afterwards sees the journal.
  - **Boundary.** An admission that completed before publication is a finished decision: its child or request proceeds, and activation treats it like any already-running process. Nothing that starts after publication can be admitted.
- **R4 Activation lock** · `activation.lock` in the data root, opened with exclusive sharing by the single process that owns a journal: it runs an activation or a recovery, or resumes one.
  - It is taken **before** the journal is first written, and held until the journal is `done` or the process exits.
  - A second initiator fails at once: `aq activate` exits 9 ("activation already running"), and the GUI shows the banner in read-only mode.
  - After a crash the OS releases the lock, and the next initiator resumes from the journal.
- **R3 Published unit state** · §3.5 lists the fields. Each attempt is committed in its own short transaction. Provider "last success" = newest `observedAt`. There is no `snapshot.json`; the GUI shows `unit_state` at start-up.
- **Revision guard** · Every catalog or generation change increments `catalog.revision`. A read request carries the revision and generation it started with; its result is applied only if both still match. Otherwise it is discarded and the unit is re-queued.
- **Coalescing** · At most one in-flight read per unit. A refresh request during a read marks the unit "again on completion".
- **Concurrency** · Codex 4, Antigravity 2 (C07: ≈ 200–235 MB peak per `agy usage`).
- **Timeouts** · Codex 15 s, Antigravity 20 s per unit.
- **Cadence** · `interval_u` is the user's interval (1/5/10 min) for every unit. With any auto-switch opt-in:
  - the target: 1 min while its 5h < 25%, else 5 min;
  - other units: 15 min, plus a read right after their own reset.

  §3.5 derives TTL from `interval_u`.
- Scheduling pauses during confirmation, Manage, login, Acknowledge and recovery. The Job Object stops only children the app started.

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

### 6.5 R3 DR-007 CLI contract (`schemaVersion: 1`)

Applies to `aq read`, `aq pick`, `aq plan`. **Not** to `aq run codex` (below) or the operator command `aq activate <version>` (§6.7), which prints plain-text progress and exits 0 on `done`, 8 when `blocked` or when the admission lock cannot be taken, and 9 when another process owns the journal.
- **Success** · exactly one UTF-8 JSON document plus a newline on **stdout**; nothing on stderr except lines starting `warning:`.
- **Failure** · **nothing on stdout**; exactly one JSON document `{ "schemaVersion": 1, "error": { "code", "message" } }` on **stderr**; a non-zero exit.
- **`--json`** is accepted on every JSON command as a no-op. `--allow-stale` is **removed**.
- **Freshness** · every command uses the shared rule of §3.5 on published `unit_state`. A reader never needs its own read.

| Exit | Meaning |
|---|---|
| 0 | Success |
| 1 | Internal error |
| 2 | Usage error |
| 3 | `pick`: no candidate at all (see precedence) |
| 4 | `pick`: no fresh candidate, but one exists in the stale set. Nothing is returned; run `aq read --refresh` or open the GUI. |
| 5 | A required CLI is missing, or `pick`: fresh candidates exist but none has a supported CLI version |
| 6 | `read --refresh`: another process holds the writer lock |
| 7 | State database schema newer than this build, activation not `done`, or `recovery_state != ok` (§6.7) |

- **`aq read [--provider codex|antigravity] [--refresh]`** → `{ schemaVersion, generatedAt, recoveryState, units: [Unit] }`. Every unit carries `fresh`, `staleReason`, `attemptStatus`, `observedAt`, `attemptAt`, `ttlSeconds`, `producerEpoch`, `cliVersion` and `cliSupported`. Unsupported, hidden-excluded and stale units are still listed (hidden only with `--all`). On `recovery_state != ok` or a newer major, `aq read` still succeeds read-only with every unit `fresh: false`; exit 7 applies to `pick`, and to `read --refresh`.
- **`aq pick codex`** → `{ schemaVersion, generatedAt, accountRef, stableIdentity, codexHome, generation, catalogRevision, reason, fiveHourRemaining, weeklyRemaining, urgency, observedAt, freshUntil }`.
  - **Candidate set C** = managed, not hidden, identity-verified, advisory-eligible Codex profiles, ignoring freshness and version.
  - **Precedence:**
    1. If any member of C is fresh **and** has a supported CLI version, return the best of those by §4.2 → exit 0. Unsupported fresh candidates are skipped, never returned.
    2. Else, if any member of C is fresh (all unsupported) → exit 5.
    3. Else, if C is not empty (only stale members) → exit 4.
    4. Else → exit 3.
  - Activation or recovery not `ok` → exit 7 before any of the above.
  - **`freshUntil`** = `observedAt + ttlSeconds`. It is advisory: the consumer should start the process with `CODEX_HOME = codexHome` promptly.
  - **Path lifetime:** promoted generation directories are never deleted in 5.1 (§5.9), so a returned `codexHome` stays usable for a consumer that starts later, even after a re-login or hide. It may then hold an older login; the consumer can call `pick` again.
- **`aq plan [--provider …]`** → `{ schemaVersion, generatedAt, provider, runway: { estimateMinutes | null, basis: "learned pace", assumptions: [..], reason }, nextCandidates: [≤ 3 accountRef], nextFiveHourReset, units: [{ accountRef, usable, burn, burnConfident, k, kConfident }] }`.
- **`aq run codex -- <args>`** (v0.2) · the explicit launcher of §5.7. It is **transparent**: it applies the shim decision, then runs the real `codex` with `<args>` unchanged, inherits stdin/stdout/stderr, and exits with the child's exit code. It writes nothing of its own to stdout. If the real `codex` cannot be found or started, it prints one plain-text line to stderr starting `aq: ` and exits 127.

Golden byte-level fixtures exist for every JSON command and every exit code.

### 6.6 Storage

Everything lives under `%LOCALAPPDATA%\AI-Quota`:

| Path | Content |
|---|---|
| `state.lock` | Writer lock (§6.2). |
| `admission.lock`, `activation.lock` | **R4** Admission and journal-ownership locks (§6.2). |
| `settings.json` | UI options, interval, working hours, floors, dwell, real `codex` path; `schemaVersion`. |
| `state.db` | SQLite (WAL). `PRAGMA user_version = major × 100 + minor`. Tables `meta` (`min_writer_minor`, `recovery_state`), `catalog` (`revision`, `automation_suspended`), `account` (managed/external, identity, active generation, hidden, nickname), `generation` (`promotedAt`), `optin`, `unit_state` (§3.5), `shim_target` (§4.3), `wake_gate` (§5.6: `deadlineWall`, `bootId`, `deadlineTick`, `timeVerified`), `action`, `sample`, `log`. |
| `activation.json` | Activation journal (§6.7). Written with temp file + rename. |
| `backups\` | `state-<user_version>-<timestamp>.db` from the SQLite online backup API. |
| `profiles\…`, `versions\<x.y.z>\`, `bin\` | §6.4; builds and the active one. |

**`action` table** · `id`, `kind`, `unit`, `identity`, `generation`, `binaryId`, `cliVersion`, `idempotencyKey`, `creditId`, `observed` (JSON snapshot S), **R4** `creatorEpoch`, `confirmationToken`, `gateBefore` (wake), `state`, `providerOutcome`, `operatorAssertion`, `createdAt`, `dispatchedAt`, `updatedAt`, `lastError`, `correlationId`.
- **Wake states:** `claimed`, `dispatched`, `done`, `failed`, `unknown`, `aborted`. Transitions: `claimed` → `aborted` | `dispatched`; `dispatched` → `done` | `failed` | `unknown`. Wake rows are never `quarantined`. Uniqueness is enforced by `wake_gate` (§5.6), not by an index on `action`.
- **Reset states:** `claimed`, `dispatched`, `done`, `done_no_debit`, `quarantined`, `acknowledged`, `aborted`. `providerOutcome` ∈ {`reset`, `alreadyRedeemed`, `noCredit`, `nothingToReset`, `unknown`}; `operatorAssertion` ∈ {null, `believe used`, `believe not used`, `don't know`} and is set only in `acknowledged`. **R4** Partial unique (`identity`) where `kind='reset'` and `state IN ('claimed','dispatched')`; the claimable predicate (§4.1) also excludes identities with a `quarantined` row, and recovery may leave more than one `quarantined` row for an identity (§6.7). Transitions: `claimed` → `aborted` | `dispatched`; `dispatched` → `done` | `done_no_debit` | `quarantined`; `quarantined` → `acknowledged`. `CHECK` constraints tie each state to its allowed `providerOutcome` and `operatorAssertion` values.

**`log` table** · `ts`, `correlationId`, `appVersion`, `component`, `event`, `unit`, `stage`, `reason`, `outcome`, `freshness`, `attempt`. Sanitized; 30-day retention.

### 6.7 R4 DR-010 Activation, recovery, upgrade and rollback

**Gates that every process honours.** Automation (shim target use, wake) and reset are **fail-closed**. Each needs all of:
- the admission's journal check passed (§6.2): `activation.json` absent or `done`;
- `meta.recovery_state == ok`;
- `catalog.automation_suspended == 0` (automation only).

The journal is published only under the exclusive admission lock, and every side effect is admitted only under the shared one. So there is no interval in which a journal is published but a new side effect can still pass. The shim passes through; `aq pick` and `read --refresh` exit 7; the GUI shows the banner and allows only reads, Acknowledge and the recovery actions below.

**Schema policy**
- Within 5.x, schema changes are **additive only** (new tables, nullable columns, new constraints) and raise only the minor.
- `meta.min_writer_minor` names the oldest minor allowed to write. A minor that adds or changes any **action invariant** (states, transitions, constraints, gates) raises it; a build whose minor is below it opens the database **read-only**.
- Otherwise an older 5.x build of the same major may write. Invariants are database constraints and triggers, so it cannot break them.
- A different major is read-only for the GUI and CLI, and pass-through for the shim.

**Journal ownership.** Exactly one process owns a journal: the holder of `activation.lock` (§6.2), taken before the journal is first written. Every journal write is a temp file plus rename, made under the exclusive admission lock.

**Activation procedure** (install, upgrade, rollback; run by `aq activate <version>`, or resumed by the GUI)
1. **Own and publish:** take `activation.lock` (busy → exit 9). Under the exclusive admission lock (wait ≤ 10 s, else exit 8 with nothing changed), write `{ state: "in_progress", kind: "activation", from, to, step: 1, owner: producerEpoch }`. From here on, no side effect can be admitted.
2. **Quiesce:** signal the GUI to exit through a named event, wait up to 30 s, then take the writer lock. If that fails, set `state: "blocked"` with the reason.
3. **Suspend:** in one transaction, set `automation_suspended = 1`, clear `shim_target`, and turn every auto-switch and wake opt-in off (OD-3).
4. **Action gate:** if any row is `claimed` or `dispatched`, or any reset row is `quarantined`, set `state: "blocked"`. A GUI started in blocked mode takes over `activation.lock` and the writer lock, and allows only the restart rules of §5.6/§5.8 and Acknowledge. Then the user resumes.
5. **Checkpoint and back up:** `PRAGMA wal_checkpoint(TRUNCATE)`, then an online backup to `backups\`, verified with `PRAGMA integrity_check`.
6. **Migrate:** only when the target build has a higher minor or major. One transaction.
7. **Switch:** create the new `bin\` junction under a temp name, then rename it over the old one.
8. **Finish:** under the exclusive admission lock, set the journal to `done`; release `activation.lock`. Automation stays suspended until the user turns an opt-in back on.

**Restart safety.** Each step is idempotent and is recorded in the journal before it runs. A process that finds the journal not `done` either takes `activation.lock` and resumes from the recorded step while holding the writer lock, or stays read-only. Step 3 is never skipped.

**Recovery (state loss)** · Triggered by a missing, unreadable or corrupt `state.db` when the data root shows earlier use (§5.1), or by a failed integrity check.
1. **Own and publish:** as activation step 1, with `kind: "recovery"`; then take the writer lock.
2. **Set aside:** move `state.db`, `state.db-wal` and `state.db-shm` together to `state.db.lost-<ts>.*`.
3. **Classify the lost database L:**
   - *readable-complete* if L opens with its WAL and passes `PRAGMA integrity_check`;
   - *readable-partial* if it opens but fails the integrity check, or reads fail;
   - *unreadable* otherwise.
4. **Build the new database N** in one transaction, from the user's choice. If the transaction fails, it rolls back and recovery stays `in_progress`.
   - **(a) Restore backup K, then merge L forward** (L readable):
     - **Accounts and generations:** the union by id. On an id in both, keep the row with the later `updatedAt`. `activeGeneration` = the highest promoted generation whose directory exists.
     - **`wake_gate`:** for each unit, the **latest** deadline of K and L (compared by `deadlineWall`, with `bootId = null`), so a gate is never lowered.
     - **Action rows**, by id:
       - on an id in both, keep the more advanced state, ranked `claimed` < `dispatched` < (`quarantined`, `unknown`, `failed`) < terminal; on a tie, the later `updatedAt`;
       - then normalize **by kind**:
         - **wake:** `claimed` → `aborted`; `dispatched` → `unknown`, with the gate raised to at least `dispatchedAt + 120 s + H`;
         - **reset:** `claimed` → `aborted`; `dispatched` → `quarantined`.
       - Reset rows never conflict on the partial unique index, because after normalization none is `claimed` or `dispatched`.
   - **(b) Restore backup K without L** (L unreadable), or **(c) start empty.**
5. **History completeness.** History is **complete** only for (a) with L *readable-complete*. Otherwise it is **incomplete**:
   - every unit's wake gate is set to the latest of its value and `now + H`, with `bootId = null`;
   - every Antigravity unit is wake-withheld under the rule of §5.6 (c);
   - reset is withheld for every identity until the user acknowledges that earlier reset and wake outcomes are unknown (§5.8 step 13).
6. **Suspend** (activation step 3) on N. Opt-ins stay off, so recovery never re-authorizes automation.
7. **Finish:** set `meta.recovery_state = ok` and, under the exclusive admission lock, the journal to `done`; release `activation.lock`. Wake gates and reset withholding from step 5 stay in force.

**Competition and restart.** A second recovery or activation fails on `activation.lock`. A crash at any step leaves the journal `in_progress`, so every gate stays closed. The next owner restarts recovery from step 2 if `state.db.lost-*` is absent, else from step 3. Step 4 is a single transaction.

**Rollback** is the activation procedure towards an older build of the same major: no restore, no data loss. Towards an older major there is no automatic path; the older build opens read-only.

- **4.1 coexistence** · 4.1 files (`weekly4.json`, `account-manager.json`, its Antigravity folder) are never read or written. Their profile folders can be registered read-only (§5.2).
- **Shim PATH entry** · owned by the app; added at shim enable and removed at disable or uninstall, matched by exact path.

### 6.8 Security

Tokens, login URLs with codes, cookies and session files never appear in logs, screenshots, fixtures or packages. Profile folders get user-only ACLs. Environment changes are per child process; the User PATH shim entry is the only persistent one.

## 7. Handover

Run the acceptance tests of [PLAN 5.1 candidate](PLAN-AI-Quota-5.1-candidate.md) for the phase. Provide screenshots, run instructions, dependency list, rollback steps, the gate results (V1–V9), the capability matrix in force, and which tests used fakes versus real services.
