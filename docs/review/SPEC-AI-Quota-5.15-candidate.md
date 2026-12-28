# AI Quota 5.15 — Product and Technical Specification (CANDIDATE, amendment A14: the shim and the background server of codex, D84)

> **Amendment candidate pending Owner approval.** It amends the **approved** [SPEC 5.14](SPEC-AI-Quota-5.14-candidate.md) (SHA-256 `519EF91C…D597`, amendment A13, approved 28 Dec 2026), which stays authoritative until this amendment is approved. Scope: proposal D84. **A14** marks every change; every other line is byte-identical to 5.14 and keeps its markers. Change note: [AMD-20261229-30](AMD-20261229-30-A14-Shim-Background-Server.md).

## 0. Status of this candidate

| Item | State |
|---|---|
| Conditional on validation (implementation gates) | Codex wake: V3, V4 · Antigravity wake: V5, **A2** on managed profiles of an isolation-verified `agy` version only · **A2** Antigravity multi-account: V10 per `agy` version (1.6.3 PASS, [V10](evidence/V10-result.md)) · shim: V6a, V6b (**A7** both PASS for `codex-cli` 0.179.0 on 25 Dec 2026, [V6a](evidence/V6a-result.md), [M6a report](evidence/M6a-shim-report.md)) · reset: V7 · rotation rule: V8 · DPI/Unicode: V2 · makespan: V9 · fixtures: V1 |
| Owner decisions | OD-1 reset with no automatic replay · OD-2 `Claude & GPT` wake not offered · OD-3 opt-ins off after any activation change · OD-4 single `state.db` · **R2** OD-5 keep-awake removed from v0.2 · **R2** OD-6 managed "Add account" moves to v0.1. **A1** D3 `agy` 1.6.1 dropped · D6 Antigravity single-account (C11) · D7 a disabled bucket is never idle (all 23 Dec 2026, [M2-owner-decisions.md](evidence/M2-owner-decisions.md)). **A2** OD-7 (Antigravity wake withheld) applied to the single-account design; under A2 it is replaced by **OD-8** ([AMD-20261223-12](AMD-20261223-12-A2-Antigravity-Verified-Isolation.md) §4). **A3** D8 display changes do not increment `catalog.revision` · D9 no generation is taken from a remapped id · D10 incomplete history keeps a gate's specific suspend reason · D11 `bin\` junction retargeted in place · D12 G9 only during recovery (all 23 Dec 2026, [M3-owner-decisions.md](evidence/M3-owner-decisions.md)). **A4** D13–D22 (all 23 Dec 2026, [M4-owner-decisions.md](evidence/M4-owner-decisions.md)). **A5** D23–D30 (all 24 Dec 2026, [M8-owner-decisions.md](evidence/M8-owner-decisions.md)); D31 one folder per card and D32 moving a card on Register ([AMD-20261224-15](AMD-20261224-15-A5-M8-Decisions.md)). **A6** D33–D38 (all 24 Dec 2026, [M5-owner-decisions.md](evidence/M5-owner-decisions.md)). **A7** D39–D48 (all 25 Dec 2026, [M6a-owner-decisions.md](evidence/M6a-owner-decisions.md)). **A8** D49–D59 (all 25 Dec 2026, [M6b-owner-decisions.md](evidence/M6b-owner-decisions.md)). **A9** D60 the Antigravity idle rule (25 Dec 2026, same file). **A10** D65 the shim and an unreadable override file · D66 what uninstall removes · D67 a release-build round trip on the real User PATH (all 25 Dec 2026, [D47-shim-packaging.md](evidence/D47-shim-packaging.md)). **A11** D68–D76 deleting an account, and which folders the start-up cleanup may delete (all 26 Dec 2026, [M5b-owner-decisions.md](evidence/M5b-owner-decisions.md)). **R3** OD-1, OD-2, OD-3, OD-5 and OD-6 were approved by the Owner in the planning conversation on 22 Dec 2026; direct confirmation to the reviewer is pending, and Discover + Register (F15) do not depend on OD-6. **A12** D80 the shim follows Codex Desktop · D81 so does a running window · D82 an unlisted version is still refused at enable (proposed 28 Dec 2026, [AMD-20261228-28](AMD-20261228-28-A12-Follow-Codex-Desktop.md)). **A13** D83 the text for an account that Google asks to verify ([AMD-20261228-29](AMD-20261228-29-A13-Verification-Text.md)). **A14** D84 a routed `codex` runs without its background server (proposed 29 Dec 2026, [AMD-20261229-30](AMD-20261229-30-A14-Shim-Background-Server.md)). |
| Explicitly disabled or withheld | Automatic replay of a reset after an ambiguous dispatch (§5.8). Wake for the Antigravity `Claude & GPT` group. **A2** For any `agy` version that is not isolation-verified: all Antigravity wake, and Antigravity Add, Register and Re-login (A1 behaviour; §3.2, §4.1, §5). **R3** Deleting promoted login generations (§5.9), **A11** except all of them together when the user deletes the account (§5.10). Every action capability while state recovery is pending (§6.7). **R5** Wake for a unit after any wake whose outcome is not known, until the user re-enables it (§5.6 W8); wake for any CLI version without a recorded completion signal. |
| ADR amendments due after approval | ADR 0002 (concurrency, version keying), ADR 0003 (band, runway estimate), ADR 0004 (generations, read-only shim, validity horizon), ADR 0006 (keep-awake removed, reset quarantine) |

**Goal** · A Windows app, written in Rust, for one person who uses many Codex and Antigravity accounts. It shows the 5-hour and weekly quota of every account and recommends which account to use next. Only for accounts the user opts in, it also switches the Codex CLI to that account and wakes idle 5-hour windows. **A2** For Antigravity, several accounts are supported only while the installed `agy` version is isolation-verified (§3.2); otherwise only the account signed in to the machine's default login is shown, and Antigravity wake is withheld. The UI is in English.

**Phases** · v0.1 read-only quota board, plus account inventory (**R2 OD-6**). v0.2 re-login, hide/restore, Codex shim, auto-switch, wake-up. **A11** v0.2.1 delete an account. v0.3 Codex reset.

## 1. Outcomes

| ID | Situation | Observable result | Phase |
|---|---|---|---|
| F01 | Open the app | **R3** The last published observations show at once; each unit is labelled fresh or stale by the shared rule of §3.5. Providers refresh independently; units appear as they finish. No browser opens. | v0.1 |
| F02 | Many accounts | Codex and Antigravity tabs with card counts. **A2** One Antigravity card per email when the `agy` version is isolation-verified; otherwise one card, the default login (§3.2). Each model group is a section of a card. | v0.1 |
| F03 | Which account is the default login | Cyan border and `PRIMARY APP` only on a stable-identity match (§3.1). Email-only match shows `EMAIL APP`. | v0.1 |
| F04 | Which account to use next | At most one `RECOMMENDED` badge per tab (§4.2). No eligible unit → no badge, header `No eligible account` with the main reason. | v0.1 |
| F05 | How long can I keep working | **R2 DR-008** `Runway ≈ 2h10 at your recent pace` (an estimate, not a guarantee) or `Runway unknown (reason)`, next 5h reset, next three ranked candidates. | v0.1 |
| F06 | Find an account | Instant search, filters, sort, pin, copy email, rename. | v0.1 |
| F07 | Other tools need the recommendation | `aq read`, `aq pick`, `aq plan` with the frozen contract of §6.5. | v0.1 |
| F08 | **R2 OD-6** Add an account | Official interactive login into a new managed profile, identity read-back. Never changes the default login. | **v0.1** |
| F09 | Re-login a broken account | New profile generation, promoted only after the stable identity matches (§5.4). | v0.2 |
| F10 | Tidy the board | Hide with confirmation, find in Manage, restore. **A11** Hide never deletes credentials. | v0.2 |
| F16 | **A11** Remove an account for good | Delete with confirmation. A managed account's login folder is deleted; a registered folder is only taken off the list (§5.10). | v0.2.1 |
| F11 | Codex 5h nearly used up | For opted-in accounts the next `codex` launch uses the target of §4.3. A run in progress is not switched. | v0.2 (V6a/b) |
| F12 | Idle 5h windows | **R3 DR-005** On app start, inside working hours, one wake attempt for an opted-in unit whose 5h window is confirmed idle (§3). **R5** After a completed wake, the unit is woken again only once the provider reports its window idle. After a wake whose outcome is not known, the unit is paused until the user re-enables it (§5.6). | v0.2 (V3–V5) |
| F13 | Codex reset credit | **R2 DR-004** Reset with confirmation bound to the observed credit state; one dispatch per intent; an ambiguous outcome quarantines resets for that account. **R3** The user can acknowledge it; the outcome stays `unknown`, and any later reset needs a separate, explicitly worded confirmation. | v0.3 (V7, OD-1) |
| F14 | A provider is down | Keep existing values marked stale per unit, warn, never blank the other provider. | v0.1 |
| F15 | **R2 DR-NEW-001** First run with existing logins | Default logins are discovered automatically. Existing profile folders can be registered read-only after their identity is verified. | v0.1 |

**Out of scope** · Writing into the Antigravity app's login store. **A1** Writing Windows Credential Manager. **A2** Reading `agy` token files. Running `agy` with any `USERPROFILE` other than the real one, except with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` on an isolation-verified version (§3.2). An `agy` shim. Resuming an interrupted Codex run under another account. Automatic use of reset credits. Automatic replay of an ambiguous reset. Keep-awake (**R2 OD-5**). Deleting promoted login generations (**R3 DR-006**), **A11** except by deleting the whole account (§5.10). Bypassing sign-in verification. Signing out the whole machine. Deleting credentials, **A11** except the managed login folder of an account the user deletes (§5.10). Signing out at the provider. Syncing to any server. Importing 4.1 state files.

**Risk accepted by the user** · Rotating accounts and automated wake-ups may conflict with provider terms. Both are off by default, enabled per account, and logged locally.

## 2. Screens and interaction

The layout follows 4.1 (header, tab row, filter row, card grid, footer), in English.

| Area | Content |
|---|---|
| Header | Logo, visible card count, low-quota count, error/N/A count, legend. Right: the recommended account with 5h and weekly, or `No eligible account`. |
| Rotation line | `Runway ≈ 2h10 at your recent pace · next 5h reset 21:40 (acc3) · next: acc3, acc7, acc1`, or `Runway unknown (learning 4/8)`. Hover: per-unit usable points, burn, k, sample counts, formula, and the warning "estimate; heavier work ends sooner". |
| Tab row | Codex and Antigravity with counts before filtering. Right: Add, Register existing (v0.1), Manage (v0.2; **A4** in v0.1 a small Manage list opens from the card menu, D17), Refresh. The Antigravity tab has a model-group toggle `Gemini` / `Claude & GPT`. **A2** When the installed `agy` version is not isolation-verified, the Antigravity tab shows only Refresh on the right (no Add, Register existing or Manage) and a banner naming the version. |
| Filter row | Search, filter, sort, auto-refresh switch, interval 1/5/10 min (default 5). |
| Grid | Dark background, rounded cards, vertical scroll, rows as tall as the tallest card; scroll position kept on refresh. |
| Footer | Oldest and newest observation time in the tab, countdown or `off`, number of units whose last attempt failed. |
| Banners | Unsupported CLI version (§6.3), read-only state database (§6.7), automation suspended (§6.7), reset quarantine (§5.8), **R3** activation in progress or blocked, state recovery required (§6.7). |
| Tray | Icon with the recommendation in its tooltip; optional toasts on recommendation change and auto-switch. **A4** Toasts are off by default and switched in the tray menu (`toasts` in `settings.json`, D18). |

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
- Menu: pin, copy email, rename (F2, max 60 characters, empty restores default), manage all (**A4** in v0.1 a list of accounts with Restore for hidden ones, and no Hide command, D17); v0.2 adds re-login, hide, `Auto-switch`, `Wake-up`; **A11** v0.2.1 adds `Delete…` (managed) or `Remove from list…` (registered), last in the menu and also in Manage, hidden accounts included (D73); v0.3 adds reset.

### Search, filter, sort

Order: provider → drop hidden → group Antigravity rows → search and filter → sort → pinned first, keeping relative order. Tab counts are before search/filter; header statistics and the badge are after filtering. Filtering never changes the shim target (§4.3).

| Option | Rule |
|---|---|
| Search | Case-insensitive substring on name, email, label, workspace, plan. |
| Pinned / Primary | Pinned ids / stable-identity match with the default login, fresh. |
| Error / N/A | Any declared window `invalid` or `na`, last attempt failed, or re-login needed. |
| ≤ 15% | At least one `valid` window ≤ 15%, including 0. |
| Reset available | Codex, reset-eligible (§4.1). **A4** The filter is present from v0.1 and stays empty until a CLI version has reset enabled (D21). |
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

- **Source** · `agy usage --json` and `agy login --status`. **A2** Two kinds of run, and no other:
  - **default login:** the real `USERPROFILE`, with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE` **removed** from the child environment. The default login lives in Windows Credential Manager (`gemini:antigravity-unified`, C11).
  - **profile run** (managed or registered profile): `USERPROFILE` = the profile directory **and** `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`, **only** when the version observed for this read is isolation-verified (§6.3). The login is then a file under the profile (`.gemini\antigravity-cli\`, V10), which the app never reads.
  - Without the variable, or on a version that is not isolation-verified, a profile run would read or replace the shared default login (C11). So a profile is **not read** on such a version: each refresh publishes an attempt with `attemptStatus = isolation_unverified` and no `agy` run, so the unit is stale by §3.5 rule 2, keeps its previous values, shows a banner naming the version, and is not advisory-, routing- or reset-eligible. The default login is still read.
  - **Identity bracket:** every read is `login --status` → `usage --json` → `login --status`. If the two identities differ, or differ from the profile's bound key (§5.3), the usage result is discarded (`attemptStatus = identity_changed`) and nothing is published from it.
  - **A13 (D83) Account to verify:** when `usage --json` gives no usable result and its output says that the account must be verified, the card, Manage and the empty tab say "Not read: Google asks you to verify this account" in place of "Read failed: CLI error", and the log reason is `verification_required`. This is display only: the published `attemptStatus` stays `error`, so the unit is stale by §3.5 rule 2, and `aq read` does not name the reason. Only the window that made the read knows it, until the next read of that unit.
  - AI Quota never reads or writes Credential Manager, and runs `agy login` only in Add and Re-login (§5.3, §5.4). The CLI version is recorded with every read; the version changed from 1.6.1 to 1.6.2 during the review without the planner updating it (C08b).
- **Identity** · Email from `agy login --status`, trimmed and lower-cased. Key `Antigravity:agy-<SHA-256 of normalized email>`. **A2** Deduplicate by key before grouping; the profile wins over the default login, and among profiles the one that most recently re-logged in successfully. A profile's key is **bound** at Add or Re-login and never changes. The **default login** is not bound: its card follows the key of the current read; when that key changes (the user switched accounts in the Antigravity app), the previous key's default-login card leaves the board, its rows are kept, and no decision (freshness, idle, learning, badge) combines reads of two keys. If the default login's key equals a profile's key, the profile's card shows `PRIMARY APP`.
- **R2 DR-001 Declared windows** · A group's declared windows are exactly the `window` values present in **the current response** for that group. Nothing is inferred from earlier reads, the cache or the plan. A window not present is `absent` (not an error): a weekly-only group is valid. If the previous read of the same unit declared a window that is now absent, the card shows `not reported` as information only; eligibility follows the current response. Two buckets with the same `window` → both `invalid`. Unknown `window` values → `unrecognised`, shown but not ranked.
- **Idle 5h** · A `5h` bucket with `remaining_fraction == 1` and no `reset_time`, on two consecutive reads in the same profile generation. **A1** For the default login, "same profile generation" means the same Antigravity key on both reads, with no key change between them. **A2** For a profile, it means the same generation and the bound key on both reads. **A9** `agy` 1.6.4 reports an unused bucket with a `reset_time` that is always 5 h after the read. So a bucket with `remaining_fraction == 1` **and** a `reset_time` on both reads is also idle when the §3.1 rule holds for that time: reads at least 10 s apart, `reset_time` advanced by ≥ (elapsed − 2 s), and `reset_time − now` within 2 min of 300 min. A `reset_time` that stood still means active. When only one of the two reads has a `reset_time`, the result is `possibly idle` (D60).
- **A1 (D7) Disabled bucket** · A bucket with `"disabled": true` maps like any other (`remaining_fraction` × 100, `reset_time`), and the card shows the value with a `disabled` note. A disabled bucket is **never idle**.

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

Every read attempt, by the GUI or by `aq read --refresh`, is **published**: the writer commits one `unit_state` row per unit (§6.6) with `observedAt`, `attemptAt`, `attemptStatus`, `ttlSeconds`, `generation`, `catalogRevision`, `cliVersion`, `binaryId` (path + size + mtime of the CLI used), `producerEpoch` (start time of the writer process) and the values. **A4** Other observed data (email, plan, identity, restrictions, credits, idle flag) goes in one additional key, `info`, inside the JSON of `observed_values`; a reader that knows only the windows ignores it, and the schema version does not change (D14). A failed attempt updates `attemptAt`/`attemptStatus` and keeps the previous values.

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
- **Routing-eligible** (shim target, wake) · Advisory-eligible; `ordinaryUsageAllowed == true` (Codex); stable identity verified; **managed** profile (§6.4); opted in for that action; not hidden. **A2** An Antigravity unit is routing-eligible only on a managed profile whose last read used an isolation-verified version. The default-login card and registered profiles never are.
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
- `renewedAt` and `validUntil = renewedAt + 30 min` change on every renewal. A renewal never touches `lastSwitchedAt`. **A7** A renewal also writes the current `catalog.revision` into `catalogRevision`, so a catalog change (an Add, a hide) does not stop the shim from using T until the next switch (D44).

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
- the real binary's current `binaryId` (path + size + mtime) equals the `binaryId` in the target's `unit_state`, and that observed version is in the capability matrix for the shim (§6.3). After a CLI update, the shim passes through until the next published read observes the new binary. **A12** Before each refresh and each wake, a running window whose `codex` is a desktop path that no longer exists applies the rule of §5.7 (D81), so this read comes without a restart. Between the two reads of an idle check and until the wake has finished, the binary does not change.

Otherwise it passes through.

**A11** **Lease.** Before it spawns the child for a target, still inside the admission, the shim or `aq run codex` opens a handle on the target's generation directory (list access; read, write and delete sharing) and keeps it until the child has ended. It writes nothing and does not restrict the child. Windows then refuses to rename the account's folder, so a deletion (§5.10) cannot take the login from a running `codex`, even one that has not opened a file yet. If the handle cannot be opened, the shim passes through.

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

1. **R2 DR-NEW-001 Discover (v0.1)** · At start-up, read the default logins: `~/.codex` for Codex, and the real `USERPROFILE` for `agy`. Each appears as a `Desktop` card (read-only, never a routing or reset target), or is marked `PRIMARY APP` on the matching managed or registered card. **A2** On a version that is not isolation-verified, the Antigravity `Desktop` card is the only card that is read (§3.2). If the data root has no `state.db` and no trace of earlier use (no `profiles\`, `backups\` or `activation.json`), it is a clean install: create an empty database. **R3** Any other missing, unreadable or corrupt `state.db` is **state loss** and follows §6.7 Recovery: nothing is silently recreated with actions enabled. Profile folders are never touched.
2. **R2 DR-NEW-001 Register existing profile (v0.1)** · The user picks a folder that already holds a login: a Codex home such as a 4.1 `accounts\accN` folder or `~/.codex-runtime/<role>`. **A2** Or an `agy` user folder, only when the installed `agy` version is isolation-verified; it is verified with a profile run (§3.2), and a folder that is not signed in under the variable fails with "no login found".
   - **Checks:** a real directory (not a reparse point); for Codex, contains `auth.json`; **A2** for Antigravity, contains `.gemini\antigravity-cli\` (the app checks file names only and never reads token files).
   - **Verification:** the app runs one read with `CODEX_HOME` set to it, **A2** or one profile run (§3.2) for Antigravity. The stable identity (or the Antigravity key) must be verified, and the identity must not already be in the catalog, **A5** except for the move below (D32). **A5** Before any read, the folder must not already be registered for a card (D31). Paths are compared without case, with `/` read as `\`, and without a trailing separator.
   - **Effect:** the folder is stored as an **external** profile reference. The app never writes into it and never moves or copies its files. The CLIs may refresh their own tokens there, as when the user runs them.
   - **Failure reasons shown:** not a folder, no login found, identity unverified, already registered (link to the card), **A5** folder already registered (names the card; D31), CLI missing or unsupported.
   - External profiles are advisory only: no shim target, no wake, no reset, not returned by `aq pick`.
   - **A5** **Moving a card** (D32). If the verified identity belongs to an external card of the same provider that points at another folder, the app reads that old folder once more. If the old folder is no longer a folder, holds no login, or holds another identity, the card's path is changed to the new folder in one transaction that increments `catalog.revision`, as for a re-login. The card keeps its id, name, opt-ins and wake gates. Any other result (the old folder still holds the same identity, or the read fails) leaves the card in place and reports "already registered". Managed cards are never moved.
3. **R2 OD-6 Add (v0.1; v0.2 if OD-6 is not confirmed)** · Separable from Discover and Register. **A2** Antigravity Add is offered only on an isolation-verified version, and follows the **isolation protocol**: (1) read the default login's key K0; (2) profile run `login --status` in the new `g1` must report not signed in, else fail `PROFILE`; (3) profile run `login` (timeout 300 s); (4) profile run `login --status` gives key K; (5) the default login must still report K0, else fail `MAIN_CHANGED`, delete `g1` and tell the user the default Antigravity login changed; (6) bind K to the profile in the catalog. Failure reasons are classified from the CLI output: rate limit, verification required, ineligible, workspace policy, setup required, expired code, denied, callback/port, timeout, browser, network, storage, code exchange, cancel, `PROFILE`, `MAIN_CHANGED`, no session saved, duplicate, unknown. A verification link printed by the CLI is shown as text for the user to open; the app never opens it. Create a managed profile with generation `g1`. Run the official interactive login only when the user clicks, and read the identity back; on success, write the catalog entry. A duplicate identity deletes `g1` and points to the existing card or its restore path. Cancel, timeout, busy port and network error are distinguished where the CLI reports them. **A6** Text that matches no reason is shown as unknown with the exit code, never as another reason (D37). `agy login` may open the default browser by itself, where another Google account may already be signed in: the Add and Re-login dialogs say so, and tell the user to choose the account to add or to open the shown link in a private window. The app runs `agy login` without `--no-browser` and never handles an authorization code (D36).
4. **Re-login (v0.2)** · **A2** For Antigravity, only on an isolation-verified version, with the isolation protocol of §5.3 and the bound key as the expected key. Create `g<N+1>` for the managed account and log in there.
   - **On success:** verify the stable identity (**A2** or the bound Antigravity key) and that the default login did not change, then set `activeGeneration = N+1` and increment `catalog.revision` in one transaction. Nickname and settings stay.
   - **A6** The default login is checked at run time for Antigravity (step 5 of the isolation protocol). A Codex login writes only to the `CODEX_HOME` of `g<N+1>` and is not checked at run time, since that would read a token file (D34).
   - **On mismatch, cancel or error:** delete `g<N+1>`.
   - **R3 DR-006** Promoted generations are **never deleted** in 5.1 (§5.9), **A11** except with their account (§5.10). Running processes, `codexHome` values already handed out by `aq pick`, actions and backups may reference them.
   - At start-up, while holding the writer lock, only **unpromoted** generation directories are deleted: those recorded in `generation` with `promotedAt = null` whose login process is no longer running. Login children run in the GUI's kill-on-close Job Object, so a crashed GUI leaves no login running. **A6** `g<N+1>` is the highest recorded number + 1, so the number of a deleted unpromoted generation may be given again (D35). **A11** It is also higher than every `g<N>` folder that exists under the id: after an older backup is restored, such a folder can hold a login that was promoted later. Re-login never deletes or uses a folder that it did not create itself.
   - **A6** At the same start-up, a folder directly under `profiles\codex\` or `profiles\agy\` whose name is a valid id that is not in the catalog (left by an interrupted Add, whose catalog row is written only once the identity is known) is deleted, **A11** but **only if it carries the app's own mark** (D75). Files, other names and reparse points are left alone; a reparse point is never followed (D33).
   - **A11** **The app's marks** (D75): two one-line files directly in `<id>\`. `.aq-adding` (a format number, the provider, the id) is written by Add before it creates `g1`. `.aq-owner` (a format number, the provider, the id, and the identity hash `<h>` of §5.10) says **whose login the folder holds**. It is written to a temporary file, flushed, and renamed into place (write-through), and an existing one is never changed. The writer writes it:
     - **A11** in Add, and in a Re-login that had to create `<id>\`: when the identity is verified and **before** the catalog transaction. If that fails, the Add or Re-login fails. Add then deletes `.aq-adding` and commits the row;
     - **A11** for a folder from an older build: after a read of its active generation returned the card's own verified identity, and only if the folder cannot also hold another login. That is so when the data root has no `recovery\` folder (an id could be given twice only after a recovery), or when `<id>\` holds no other generation. If the write fails, the next read tries again.
   - **A11** A login folder is **proven** for a row when `<id>\` is a real directory at its exact place under `profiles\` and its `.aq-owner` is a regular file that names the row's provider, id and identity hash. The mark protects against mix-ups, not against someone who edits it. A card whose read returns another identity shows that its login folder holds another account; it is never a target, picked or woken (§3.4), and Re-login is refused for it: the user deletes the card, whose folder stays, and adds the account again.
   - **A11** **Start-up deletes** only: a folder with no catalog row that has a valid `.aq-adding` naming this provider and id **and no** `.aq-owner`; and the staged folder of a committed deletion (§5.10). Every other folder without a catalog row, an empty one included, is **kept**, since after a recovery it can hold a login that is still wanted. Manage lists the kept folders by path, with *Open folder*; the app does not delete them.
5. **Hide and restore (v0.2)** · The confirmation says it only hides. The hidden flag persists. **A3** `catalog.revision` does not change (D8): hide and restore are display changes, and every rule that must exclude a hidden account checks the flag itself (§3.4, §4.1, §4.3). Manage lists broken and hidden accounts with search and a "hidden only" option; restore clears the flag and re-reads. **A6** It lists every catalog account with its state (hidden, not read, or the last attempt's status); default logins are not in the catalog and are not listed (D38).
6. **R5 DR-005 Wake-up (v0.2, gated by V3–V5)**

   **W1 Guarantee.** For each unit, AI Quota has **at most one wake request whose provider-side effect is not known**. That request comes from the unit's single `wake_gate` state of `in_flight` or `suspended`. While that holds, **no other wake request is sent for the unit, for any length of time**, until the user explicitly re-enables wake for that unit. No guarantee depends on a provider-side acceptance or cancellation bound; none is documented (round-4 review). Time is used only for consistency checks, never to reopen a unit after an ambiguous result.

   **W2 Evidence that a request completed.** A wake request **completed** only when the CLI returns the provider's finished reply. For each CLI version this is a fixed **completion signal**, recorded from real runs in gate V4 (Codex) or V5 (Antigravity) and stored in the capability matrix (§6.3) as `wakeCompletionSignal`. Its form is: exit code 0, plus a non-empty final assistant message in the format that the V4/V5 fixture records for that version. Without a recorded signal for the observed version, wake is **off** for that version.

   **W3 `wake_gate`** — one row per unit, created with `state = open` when the unit is added, **A11** or with the state that §5.10 *Creating a wake gate* gives:

   | Column | Meaning |
   |---|---|
   | `state` | `open` · `in_flight` · `blocked` · `suspended` |
   | `attemptId` | the `action` row of the current or last attempt |
   | `windowEnd` | provider-reported end of the window started by a completed wake (Codex `resetsAt`, Antigravity `reset_time`), epoch seconds |
   | `dispatchBootId`, `dispatchTick` | `bootId` and `GetTickCount64` at the send boundary (§6.2), for the consistency check of W7. **A8** `bootId` is the `BootId` counter Windows keeps in the registry (`…\Memory Management\PrefetchParameters`); when it cannot be read, nothing is sent and no gate reopens (D50) |
   | `suspendReason` | `unresolved_outcome`, `ineffective`, `provider_contradiction`, `recovery_incomplete`, `recovery_in_flight`, **R7** `recovery_reconfirm` (§6.7; set only by recovery, never by the wake flow) |

   **W4 Gate transitions.** Each transition is one SQL statement in the writer's transaction, conditional on the current state. The statement must change exactly one row, or the step stops.

   | # | From | To | When (and statement condition) |
   |---|---|---|---|
   | G1 | `open` | `in_flight` | Claim (step 2): `WHERE unit=:u AND state='open'` |
   | G2 | `in_flight` | previous state (`open`) | Row ends `aborted` from `claimed`: nothing was sent (send boundary) |
   | G3 | `in_flight` | `blocked` | Outcome `done` (W5); sets `windowEnd` |
   | G4 | `in_flight` | `suspended` (`unresolved_outcome`) | Outcome `unknown`: timeout, kill, non-zero exit, missing or unrecognised completion signal, crash after `dispatched` |
   | G5 | `in_flight` | `suspended` (`ineffective`) | Outcome `ineffective` (W5) |
   | G6 | `blocked` | `open` | A fresh **two-read idle** confirmation (§3.1/§3.2) for the unit, both reads with `now_wall ≥ windowEnd − 120 s`, and the W7 check passes |
   | G7 | `blocked` | `suspended` (`provider_contradiction`) | The W7 check fails |
   | G8 | `suspended` | `open` | **Only** the user turning Wake on again for that unit (W8) |
   | G9 | any | `suspended` (`recovery_*`) | Recovery normalization (§6.7); **A3** only while `meta.recovery_state = 'recovering'` (D12) |

   There is no time-based transition out of `in_flight` or `suspended`.

   **W5 Outcome classification** (after the child exits or is killed at its 120 s hard timeout):
   - **Completion signal present**, then up to two reads 30 s apart:
     - window active (Codex: `usedPercent > 0`, or a fixed `resetsAt` across both reads; Antigravity: **A9** the 5h bucket has a `reset_time` and `remaining_fraction < 1`, or a `reset_time` that stood still across both reads (D60)) → `done` (G3, `windowEnd` = that reset time);
     - still idle → `ineffective` (G5). The request finished, so nothing is pending. But wake did not start a window, so **wake for that CLI version is turned off** in the local capability overrides until the next build's matrix, and the event is logged. **A8** The row is written to `capability-overrides.json` (§6.3) before the action row is finished (D51).
     - **A8** neither can be told (a failed read, a `disabled` bucket, or another identity; **A9** or an Antigravity `reset_time` present on one read only) → `unknown` (G4) (D58, D60).
   - **Completion signal absent** for any reason → `unknown` (G4).

   **W6 Steps.**
   1. **Trigger:** application start, inside working hours (default 07–23, local), for opted-in, routing-eligible units with weekly ≥ 5% whose gate is `open` and whose CLI version has a `wakeCompletionSignal` and wake enabled. **A8** Wake also needs `Idle` = yes for that version (D54). Application start is the only trigger: an opt-in, or a Yes in the W8 dialog, takes effect at the next start (D53).
   2. **Confirm idle and claim:** two reads (§3.1/§3.2) with the same generation, `binaryId` and identity/key confirm idle. Then, in one transaction, apply G1 and insert the `action` row (`kind=wake`, `claimed`, generation, identity, `binaryId`, `cliVersion`, both observation times). If G1 changes no row, stop.
   3. **Re-check:** routing-eligibility, opt-in, working hours, freshness, unchanged generation/identity/`binaryId`, and the capability. If any fails → `aborted` + G2.
   4. **Send:** inside an admission (§6.2), commit `dispatched` with `dispatchBootId` and `dispatchTick` (send boundary), then spawn:
      - Codex: `codex exec` in an empty temp directory, read-only sandbox, cheapest listed model, lowest reasoning effort, prompt `Reply OK`. **A8** `model/list` has no price, so the cheapest model is the `wakeModel` the Owner chose in V4 and the matrix records (§6.3); if Codex no longer lists it → `aborted` + G2 (D52);
      - Antigravity: `agy -p "OK" --sandbox --mode plan` with a light Gemini model (Gemini group only). **A2** As a profile run (§3.2), on a managed profile of an isolation-verified version, after V5 for that version; the identity bracket of §3.2 runs before the send and after the child exits, and a key mismatch before the send → `aborted` + G2, after → `unknown` + G4. **A8** The light model is the `wakeModel` recorded by V5 (D52). `--no-server` is added if V5 shows that a shared server outlives the child (D57).

      Hard timeout 120 s; the kill-on-close Job Object. If the admission's journal check fails → `aborted` + G2; nothing was sent.
   5. **Classify** (W5) and apply G3, G4 or G5 together with the row's final state (`done`, `unknown`, `ineffective`).
   6. **Restart:** a row in `claimed` → `aborted` + G2. A row in `dispatched` → `unknown` + G4. **A8** Quitting the application during a request ends the child, so the next start makes the row `unknown` and pauses the unit (D55).

   **W7 Consistency check (monotonic, where valid).** G6 also requires that, if the current `bootId` equals `dispatchBootId`, `now_tick − dispatchTick ≥ 290 min`. A provider reporting the window idle sooner than that contradicts A2, so the unit goes to G7 and needs re-enabling. Across boots, the check is skipped: the provider's own idle report and `windowEnd` decide. A wall-clock jump therefore cannot reopen a unit by itself: G6 always requires the provider's idle report. A clock jump detected within a boot (wall vs tick drift > 120 s) is logged only.

   **W8 Re-enabling after suspension** · The card shows "Wake paused: <reason>". Turning Wake on again opens a dialog that defaults to No. For `unresolved_outcome` and `recovery_*` it states: "A previous wake request may still be counted by the provider. Waking again can start a window at an unplanned time or use quota twice." On Yes, the dialog's text and the user's choice are logged, and G8 runs. Wake then needs a new two-read idle confirmation as usual. **A8** The card shows "Wake paused" only while the unit is opted in. Opting out and in again does not lift the pause; only this dialog does (D59).

   **W9 Assumptions** that remain, each covered by a gate:
   - (A2) a window lasts 300 min (V3–V5);
   - (A3) the Codex idle rule needs the local clock within about 2 min of the provider's (§3.1);
   - (A4) the completion signal of a version means the provider finished the request (V4/V5 record and check it).

   The former assumption A1 (an acceptance bound) is **removed**.

   - **R2 OD-2** No wake is offered for the Antigravity `Claude & GPT` group.
   - **R2 OD-5** Keep-awake is not in v0.2.
7. **Codex shim (v0.2, gated by V6a/V6b)** · `codex.exe` in `%LOCALAPPDATA%\AI-Quota\bin`, which **A7** shim enable places first in the **User** PATH; install ships it but never adds the entry, and uninstall removes it (D47) (C06: the desktop `codex` is only in User PATH). **A10** The package ships the shim as `codex.exe`, so it lands as `bin\codex.exe`; uninstall keeps the accounts, logins, settings and backups in the data root (D66).
   - **Pass-through:** `CODEX_HOME` set, `AQ_BYPASS=1`, `state.db` missing or not openable read-only within 200 ms, a newer state schema major (§6.7), **R3** `activation.json` present and not `done`, or the read-snapshot contract (§4.3) fails. Pass-through runs the real `codex` with the unchanged environment.
   - **A7** **Data root:** `AQ_DATA_ROOT` if set (development and tests); else the parent of the shim's `bin` folder when that parent holds `settings.json` or `state.db`; else `%LOCALAPPDATA%\AI-Quota`. The shim never creates it (D39).
   - **Real binary:** the path stored at install (**A7** at shim enable, D47). Prefer the desktop bundle; its version must be in the matrix. The npm `codex` (0.170.0 on this machine, C06) is never wrapped. **A7** Nor is any path inside the data root (the shim itself). Explicit-path invocations bypass the shim by design.
   - **A12** **Following Codex Desktop (D80):** a stored path is a *desktop path* when it is the classic one (`%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe`) or `app\resources\codex.exe` in the folder of an `OpenAI.Codex` package of the Microsoft Store. If a stored desktop path no longer exists, the real binary is the desktop bundle that is installed now: the classic one, else the newest Store package by version number. A package counts only if its publisher id is `2p2nqsd0c76g0` and its folder has the package's full name. The shim, `aq run codex` and `aq shim status` apply this rule at each use. They write nothing: `settings.json` keeps the stored path. Any other stored path that is gone is never replaced (exit 127, below). While the stored path exists it is used, even if a newer bundle is installed. The rule does not change admission: a version without `shimWraps` passes through (§6.3), and so does a new binary until a published read has observed it (§4.3).
   - **Before launch:** copy `config.toml` and `AGENTS.md` from `~/.codex` into the generation directory (temp file + rename). If the copy fails, use the existing copy; with none, pass through. `skills/` and `rules/` are junctions to `~/.codex`.
   - **Launch:** set `CODEX_HOME`; inherit stdin, stdout and stderr; forward Ctrl+C/Ctrl+Break; return the child's exit code. The shim never writes **A7** `state.db`, `settings.json` or anything outside the target's generation folder; inside it, only the copies and junctions above. The app creates `admission.lock` when it opens the writer; the shim creates it only if it is missing (D42). If the real `codex` cannot be found or started, the shim prints one plain-text line to stderr starting `aq: `, nothing to stdout, and exits 127, as `aq run codex` does (D48).
   - **A14** **No background server (D84):** a launch with a target puts `--disable daemon_auto_start` before the user's arguments, which follow unchanged. The interactive `codex` then works in its own process and does not start the shared background server (app-server daemon). The reason: that server listens on `<CODEX_HOME>\app-server-control\app-server-control.sock`, `codex` 0.179.0 refuses a socket path over 107 bytes, and in a managed login folder the path is longer for almost every Windows user name. The switch is always there, not only for a long path, and wins over the user's `config.toml` and `--enable`. A pass-through gets no switch. No file is changed for it. A `codex` version gets `shimWraps` only if it accepts the switch (V6b).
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
   13. **State loss:** if the action history may be incomplete (§6.7 Recovery), `meta.reset_withheld = 1` withholds reset for all identities until the user acknowledges that earlier reset outcomes are unknown. Restored `dispatched` reset rows are already `quarantined` by NORMALIZE (§6.7).
9. **R3 DR-006 Generation retention** · Promoted generations are kept for the life of the account. 5.1 has **no deletion of promoted generations**, automatic or manual. Manage shows the number and size of old generations for information only. A future cleanup feature needs its own design (leases for handed-out paths, backup references, an offline maintenance boundary) and review. **A11** The life of the account ends when the user deletes it (§5.10); that is the only way a promoted generation is deleted.
10. **A11** **Delete an account (v0.2.1)** · Only in the window, only after the confirmation, only by the writer in normal mode; `aq` has no command for it and never deletes a login folder (D74). It cannot be undone.
    - **A11** **Managed account** (D68): deletes `profiles\<provider>\<id>\` with every generation in it, **if the folder is proven** for this account (§5.4), and the account's name, opt-ins, published state, samples and generation rows, and the shim target if it points to this account. The deletion itself runs no CLI: the app does not sign out at the provider, and the dialog says so. The default login, `~/.codex` and the targets of junctions inside the folder are never touched. If the folder is not proven (for example, an account that was already signed out when v0.2.1 was installed), only the card goes; the folder is kept and listed, and the dialog says so before the user confirms.
    - **A11** **Registered folder** (D69), Codex or Antigravity: the same rows go; the folder is not opened, changed or deleted, and a program that uses it does not prevent the removal. The `Desktop` card cannot be deleted.
    - **A11** **Deleted row** (D70): the `account` row stays with `stable_identity = deleted:<id>:<h>`, or `deleted:<id>:<h>:<n>` when a folder was staged (`<n>` is the stage number of step 3), where `<h>` is the lower-case hex SHA-256 of `<provider>`, a line feed and the stable identity; `hidden = 1`; `nickname` null; `external_path` the empty string for a registered one; `updatedAt` = the time of deletion. `id`, `provider`, `kind`, `label`, `active_generation` and `createdAt` are unchanged. Its `action` rows stay unchanged and its `wake_gate` rows stay until the identity is added again (*The wake guard*), because they guard later requests; log rows expire as usual. Backups are not edited; they hold no login. `<h>` only avoids storing the identity twice: it does not make it secret, and the kept `action` rows still contain it.
    - **A11** **Live predicate:** a row is deleted exactly when `stable_identity` starts with `deleted:`, whatever its `hidden` value. No provider identity has this prefix (§3.1, §3.2). The store's normal account queries return live rows only, so listing, reading, picking, routing, Manage, duplicate checks and every change by id treat a deleted id as unknown. Only id and label allocation, gate creation, §6.7 and the start-up reconciliation read deleted rows.
    - **A11** **New ids:** the id of every account added from v0.2.1 is the old form plus 16 hex digits, 8 bytes from the operating system's random generator, for example `codex-acc4-3f9a0c71d2e85b46`. **One rule for every new id**, also in a recovery (§6.7): a candidate is **taken** if any catalog row uses it, deleted rows and the ids inside their `stable_identity` included, or if any name under `profiles\codex\` or `profiles\agy\` starts with it, compared without case, whatever that entry is (a folder, a staged or kept one, a file, a link). A taken candidate is thrown away and drawn again. Add then creates `<id>\` with a call that fails if it exists, and draws again in that case. So while any record or folder of an id remains, the id is never given again. If every record and folder of it is lost, a repeat needs an equal 64-bit random number: with `m` lost ids, a chance of at most `m`/2^64 per new account. Old-form ids are no longer given by any build that can write this state (§6.7), and existing ids do not change, except in the conflict of §6.7. The label takes the smallest number that no row uses, deleted rows included; after a recovery a label can repeat.
    - **A11** **The wake guard** belongs to a **key**: provider, stable identity (for a deleted row, its `<h>`) and group. **One key has at most one `wake_gate` row** at every commit. A deletion leaves the row where it is, under the deleted id. When the identity is added again, the row **moves** to the new id. So merge, claim, G1–G8 and W8 all act on the same row, no older copy can disagree with it, and G1–G8 and W8 stay exactly as §5.6 has them. A claim (G1) also requires that no second row of the key exists.
    - **A11** **Creating a wake gate**, in Add, in Register and when wake is turned on for a group seen for the first time, in one transaction: (1) if the key has a row → insert its values under the new id and delete the old row; (2) else, if an `unknown` wake row of the key exists → `suspended` (`recovery_reconfirm`); (3) else `open`; (4) in each case, if `reset_withheld = 1` and the result is not `suspended` → `suspended` (`recovery_incomplete`), keeping its other columns. (1) trusts the row over an older `unknown` action: that action paused this same row, and only W8 opened it again. While `reset_withheld = 1`, an account added again is therefore paused again.
    - **A11** **What ends a guard.** G7 and a later W8 act on the one row and so replace the blocked attempt that it held: after G7, W8, a deletion and a new Add the gate is `open`, as it was before the deletion. A pause ends only by W8, a `blocked` window only by G6 with its own `windowEnd`, `dispatchBootId` and `dispatchTick`. Reset rows are matched by identity (§4.1) and keep counting.
    - **A11** **Combining several gates of one key.** Only a recovery can find more than one (§6.7). They are combined **once, all together**, never in pairs, so the order of the sources does not matter. The first rule that applies:
      1. **A11** any `suspended` or `in_flight`, or a `blocked` one without `dispatchBootId` or `dispatchTick` (counted as `recovery_reconfirm`) → `suspended`, with the first reason in the order `unresolved_outcome`, `provider_contradiction`, `ineffective`, `recovery_in_flight` (also for `in_flight`), `recovery_reconfirm`, `recovery_incomplete`;
      2. **A11** any `blocked` → the `blocked` gate that **covers** every other one, with all its columns; if there is none → `suspended` (`recovery_reconfirm`);
      3. **A11** else `open`.

      **A11** Gate X covers Y if both have the same `windowEnd`, `dispatchBootId` and `dispatchTick`; or if X is clearly a later attempt: its `windowEnd` is at least 290 min later and, when Y has the same `dispatchBootId`, its tick is not earlier than Y's. Two windows of one identity cannot end closer together, so equal or close ends with different dispatch data are a contradiction, and the user confirms once (W8) instead of the app choosing one. Columns that no rule reads (all of a `suspended` or `open` gate except the reason; `attemptId` of equal `blocked` ones) come from the row that is last by `windowEnd`, `dispatchBootId`, `dispatchTick`, `attemptId`, unit, with an absent value first.
    - **A11** **Automation** (D71): a shim target, an auto-switch or wake opt-in, or a `blocked` or `suspended` gate does not prevent a deletion. A target that points to another account stays, but like every published value it is stale after the revision change (§3.5). `codex` therefore uses the default login until the next reads publish.
    - **A11** **Refused, with the reason shown and the account unchanged** (D72): an `action` row **of this account** in `claimed`, `dispatched` or `quarantined` (other accounts' rows do not matter); Register, Add or Re-login running; an activation or recovery journal not `done`; a state still at schema 1.0 (the update was not activated, §6.7); the admission lock not obtained within 2 s; the card changed since the dialog opened (below); for a managed account, `<id>` is a link, or Windows refuses the rename because a program is using the login folder. The user closes that program and tries again. There is no forced deletion.
    - **A11** **What "in use" covers.** (a) A `codex` started through the shim or `aq run codex` holds the lease of §4.3 until it ends, so it always counts, even before it opens a file. (b) Any other program counts while it has a file or folder **inside** the login folder open, or its working directory there. (c) Not detected: a program that only has `CODEX_HOME` or a path from `aq pick`, with nothing open; a handle on the `<id>` folder itself opened with delete sharing; a `codex` whose shim was killed or came from v0.2.0. Such a program loses its login. The dialog tells the user to close `codex` and `agy` sessions of this account first.
    - **A11** **Steps.** (1) Stop scheduling reads of the account and wait for its read in flight to end; a refusal resumes them. (2) Take the **exclusive** admission lock and check the conditions above. (3) Managed and proven: rename `<id>` to `<id>.deleting-<n>` in the same folder, write-through and without replacing anything; `<n>` is 16 new random hex digits for which no `<id>.deleting-<n>` and no `<id>.purging-<n>` exists. If `<id>` is missing and exactly one `<id>.deleting-<n>` is proven for this row (an earlier attempt), use it and its `<n>`. Otherwise there is nothing to rename. (4) One transaction: the deleted row, the row deletions, `catalog.revision` + 1. (5) Release the lock, drop the account from the scheduler and every view, re-decide (§4.3) and start the normal refresh. (6) **Purge** (below).
    - **A11** **Purge.** The proof stays **outside** what is deleted. (a) Create the empty folder `<id>.purging-<n>\` and in it the file `.aq-purge` (a format number, the provider, the id, `<h>` and `<n>`; temporary file, flush, rename). (b) Check the owner mark of `<id>.deleting-<n>` once more, then rename that folder to `<id>.purging-<n>\login`, write-through and without replacing anything. (c) Delete `login`, without following links. (d) Delete `.aq-purge`. (e) Remove the then empty folder with a call that fails if it is not empty. So the place records the phase: the app has deleted nothing in a `.deleting-` folder, and a `login` folder may be incomplete and is **never** put back.
    - **A11** **When a purge may act.** Before every one of (a) to (e), also at a later start, the row must be deleted, managed and carry this `<n>`, and `<id>.purging-<n>` must be a real folder that is one of: absent; **empty**, or holding only the temporary file of (a); or holding a valid `.aq-purge` that names exactly this provider, id, `<h>` and `<n>`, and besides it nothing but at most a real folder `login`. The purge goes on with the first of (a) to (e) that is not done. A folder without `.aq-purge` is never deleted with its content: if it is empty, (a) writes the mark while `<id>.deleting-<n>` exists, and (e) removes it otherwise. **Anything else stops the purge**: another or no valid mark, a further entry, a link, or a `login` while `<id>.deleting-<n>` exists as well. Then nothing in either folder is changed, both are listed, and Manage shows "cleanup pending" with the path that is in the way. A matching suffix alone never permits a deletion.
    - **A11** **After a failure**, the row, the stage number and the mark decide together, never the folder name alone. If (4) reports an error, the row is read again: live → rename back; deleted with this `<n>` → continue; unreadable → no more folder changes, and until the next start the window reads no account, publishes no target and starts no wake; if the state is then still unreadable, §6.7 applies and every gate is closed. If the rename back fails, the card says that its login folder could not be put back and that the next start tries again; the shim passes through, because the generation folder is missing. If (6) fails, Manage shows "cleanup pending" until a later start has finished it.
    - **A11** **Reconciliation** at every start of the window in normal mode, under the writer lock, before any read, routing decision or wake; also at the first start after a recovery. `aq read --refresh` does only the first row, before its first read. The first row that applies; each can be repeated safely. `<id>` of a deleted row is the one inside its `stable_identity`:

      | **A11** Catalog row | Folder found | Action |
      |---|---|---|
      | **A11** live, managed; `<id>` missing | exactly one `<id>.deleting-<n>`, proven for this row | rename back to `<id>`, without replacing |
      | **A11** deleted, managed, with this `<n>` | `<id>.deleting-<n>`, proven for this row, or `<id>.purging-<n>`, or both | continue the purge, if *When a purge may act* allows it; else keep and list |
      | **A11** anything else: no row, a live or registered one, another `<n>`, no mark or another owner's, two candidates | any `<id>.deleting-…` or `<id>.purging-…` | keep and list |
      | **A11** deleted, or no row | `<id>` | keep and list (or §5.4, for an interrupted Add) |

      **A11** A name that is a link or not a folder is never renamed or deleted. A live card whose folder is only found as `.purging-…` is shown as not signed in, with the text that its login folder was partly deleted; nothing reads that folder.
    - **A11** **Kinds of failure covered.** The end or crash of the app or of Windows between any two steps, and an error in any step. For a power loss the design relies on the write-through renames, the flushed mark and SQLite's `synchronous = FULL` on NTFS; that is not tested. Whatever order a power loss leaves, a folder without its proof is kept, not deleted and not put back.
    - **A11** **Dialog** (D73): names the account by name and label, with the email masked to its first character, `…` and the domain; says what is deleted, what is kept, that programs using it must be closed, and that it cannot be undone. **Cancel** has the focus and is the answer of Esc or a click outside. The confirmation carries the id, provider, kind, stable identity, active generation or registered path, and whether the login folder will be deleted, as shown; step (2) compares them with the live row and refuses on any difference, so a second or late confirmation does nothing. The result is logged with the account id, without email or identity.

## 6. Technical contract

### 6.1 Stack and crates

Rust stable (≥ 1.95, currently 1.100), eframe/egui, tokio, serde/serde_json, rusqlite (bundled), `windows`, tray-icon, sha2, chrono, uuid.

| Crate | Responsibility | Depends on |
|---|---|---|
| `aq-core` | Domain types, validity table, freshness, eligibility (advisory/routing/reset), ranking, routing decision table, learning, runway, **R2** refresh-coordinator state machine (revision guard, coalescing, staleness, pure), wake and reset state machines. No I/O; takes a clock. | — |
| `aq-providers` | Codex JSON-RPC client, `agy` runner, mapping, version capture, wake commands, reset call. Timeouts, cancellation, Job Object with kill-on-close. Capability matrix. | `aq-core` |
| `aq-store` | Paths, writer lock, `settings.json`, `state.db` (schema, migrations, published unit state, backups, activation journal, recovery), path validation, sanitized log. | `aq-core` |
| `aq-gui` | egui dashboard, coordinator runtime (drives the `aq-core` machine), tray, toasts. | all |
| `aq-cli` | `aq read`, `aq pick`, `aq plan`, `aq run codex` (v0.2), **A7** `aq shim enable | disable | status` (v0.2). | all |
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
  - **A11** **Account deletion** also takes the exclusive lock (§5.10): no launch, wake or reset is between its check and its spawn while a login folder is renamed. The lock is held only for the check, the rename and the transaction; a running child is covered by the lease (§4.3), not by this lock.
  - **Publication (exclusive lock).** Activation and recovery write or change `activation.json` **only** while holding the exclusive lock. Publication therefore waits for running admissions to finish, and every admission that starts afterwards sees the journal.
  - **Boundary.** An admission that completed before publication is a finished decision: its child or request proceeds, and activation treats it like any already-running process. Nothing that starts after publication can be admitted.
- **R4 Activation lock** · `activation.lock` in the data root, opened with exclusive sharing by the single process that owns a journal: it runs an activation or a recovery, or resumes one.
  - It is taken **before** the journal is first written, and held until the journal is `done` or the process exits.
  - A second initiator fails at once: `aq activate` exits 9 ("activation already running"), and the GUI shows the banner in read-only mode.
  - After a crash the OS releases the lock, and the next initiator resumes from the journal.
- **R3 Published unit state** · §3.5 lists the fields. Each attempt is committed in its own short transaction. Provider "last success" = newest `observedAt`. There is no `snapshot.json`; the GUI shows `unit_state` at start-up.
- **Revision guard** · Every catalog or generation change increments `catalog.revision`. **A3** Display changes (nickname, hide or restore, order) are not catalog changes for this rule (D8). A read request carries the revision and generation it started with; its result is applied only if both still match. Otherwise it is discarded and the unit is re-queued. **A3** A result for a unit hidden since the request started is discarded by the hidden flag, and the unit is not re-queued.
- **Coalescing** · At most one in-flight read per unit. A refresh request during a read marks the unit "again on completion".
- **Concurrency** · Codex 4, Antigravity 2 (C07: ≈ 200–235 MB peak per `agy usage`).
- **Timeouts** · Codex 15 s, Antigravity 20 s per unit.
- **Cadence** · `interval_u` is the user's interval (1/5/10 min) for every unit. With any auto-switch opt-in:
  - the target: 1 min while its 5h < 25%, else 5 min;
  - other units: 15 min, plus a read right after their own reset.

  §3.5 derives TTL from `interval_u`. **A8** With an opt-in this cadence replaces the user's interval completely; a hidden account does not count as opted in. When a cadence gets slower, the next read still comes before the published row expires. With auto-refresh off nothing is read on schedule, so the target lapses and the shim passes through; the window says that auto-switch needs auto-refresh (D56).
- Scheduling pauses during confirmation, Manage, login, Acknowledge and recovery. The Job Object stops only children the app started.

**Measured costs** (evidence C04–C07; i7-14650HX, 16 GB) · Codex app-server start ≈ 0.3–0.4 s, first `account/read` 2–3 s, `account/rateLimits/read` 1–2 s, ≈ 66–106 MB resident per app-server. `agy usage --json` 3.1–4.7 s, peak 195–235 MB. `agy login --status` ≈ 0.65 s.

### 6.3 Capability matrix (keyed by the CLI version observed at read time)

| CLI | Version | Read | Idle | Wake | Shim wraps | Reset | `resetReplaySupported` | Evidence |
|---|---|---|---|---|---|---|---|---|
| `codex-cli` (desktop bundle) | 0.179.0 | yes | after V3 | after V4 | **A7** yes (V6a/b PASS, D45) | after V7 + OD-1 | **false** | C01 schema SHA-256 `9d6e1292…3a67c`; fixtures (V1) |
| **A12** `codex-cli` (Microsoft Store bundle) | 0.180.0-alpha.5.1 | yes | yes (V3 PASS) | yes (V4 PASS) | yes (V6b PASS) | after V7 + OD-1 | **false** | Schema SHA-256 `68b720a4…ad57`; fixtures (V1); [gates](evidence/codex-0.180.0-alpha.5.1-gates.md) |
| `codex-cli` (npm) | 0.170.0 | read-only, unverified | no | no | **never** | no | false | C06 |
| `agy` | 1.6.2 | yes (5h + weekly; weekly-only also seen) | after V5 | **A2** no (`loginIsolation = not_isolated`: not tested with the variable) | n/a | n/a | n/a | C07, C08b, V1 fixtures, C11 |
| `agy` | **A2** 1.6.3 | after V1 (1.6.3 fixtures) | after V5 | after V5 (Gemini only) | n/a | n/a | n/a | **`loginIsolation = verified`** ([V10](evidence/V10-result.md), 23 Dec 2026) |
| any other | — | read-only if parsing succeeds; banner | no | no | no | no | false | — |

**A1** `agy` 1.6.1 is dropped (D3) and falls under "any other". For `agy`, the matrix also holds `loginIsolation`: `not_isolated` for 1.6.2 (C11), and `not_isolated` by default for every other version. Only V10 can set it to `verified`. **A2** A version change seen at read time takes effect immediately: on a version that is not isolation-verified, profiles are not read (§3.2) and their routing eligibility is lost; nothing is deleted.

**R5** For each version with wake enabled, the matrix also holds `wakeCompletionSignal` (§5.6 W2), recorded by V4/V5; without it, wake is off for that version. A local override file may only turn capabilities **off** (§5.6 W5). The matrix is a data file shipped with each build. A version change seen at read time takes effect immediately for that unit. **A7** `Shim wraps` is `yes` only for a Codex version with its own row; a new version stays `no` until it has V1 fixtures and a run of `aq run codex` on that version (D45). **A8** Wake also needs `wakeModel` in the row, recorded with the signal by V4/V5 (D52). The local override file is `capability-overrides.json` in the data root. A row the application wrote itself counts only for the build that wrote it. A file that cannot be read turns idle and wake off (D51). **A10** The shim reads the same file at each launch. For the shim, a file that cannot be read also turns `Shim wraps` off, so the launch passes through until the file can be read again (D65).

### 6.4 Profiles and path ownership

- **Managed** · `profiles\codex\<id>\g<N>\` (`CODEX_HOME`) and **A2** `profiles\agy\<id>\g<N>\` (`USERPROFILE`, always with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`; the token is a file there, never read by the app), owned by the app; credentials are written only by the CLIs. User-only ACLs. **A5** `profiles\` has a protected DACL with one inheritable entry, the current user with full control, so every profile folder and every file a CLI writes there inherits only that entry. Add applies it before it creates `g1`; applying it to an existing `profiles\` also covers folders made earlier (D23).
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
| 7 | State database schema newer than this build, activation not `done`, or `recovery_state != ok` (§6.7). **A5** Also `aq activate` run by a build that would open the state read-only (D25) |

- **`aq read [--provider codex|antigravity] [--refresh]`** → `{ schemaVersion, generatedAt, recoveryState, units: [Unit] }`. Every unit carries `fresh`, `staleReason`, `attemptStatus`, `observedAt`, `attemptAt`, `ttlSeconds`, `producerEpoch`, `cliVersion` and `cliSupported`. Unsupported, hidden-excluded and stale units are still listed (hidden only with `--all`). On `recovery_state != ok` or a newer major, `aq read` still succeeds read-only with every unit `fresh: false`; exit 7 applies to `pick`, and to `read --refresh`. **A4** `recoveryState` is one of `ok`, `recovery_required`, `activation_pending`, `schema_unsupported` (D16).
- **`aq pick codex`** → `{ schemaVersion, generatedAt, accountRef, stableIdentity, codexHome, generation, catalogRevision, reason, fiveHourRemaining, weeklyRemaining, urgency, observedAt, freshUntil }`. **A4** `stableIdentity` is the catalog key, `codex:<userId>:<chatgptAccountId>`; the value in the golden file is only an example (D15).
  - **Candidate set C** = managed, not hidden, identity-verified, advisory-eligible Codex profiles, ignoring freshness and version.
  - **Precedence:**
    1. If any member of C is fresh **and** has a supported CLI version, return the best of those by §4.2 → exit 0. Unsupported fresh candidates are skipped, never returned.
    2. Else, if any member of C is fresh (all unsupported) → exit 5.
    3. Else, if C is not empty (only stale members) → exit 4.
    4. Else → exit 3.
  - Activation or recovery not `ok` → exit 7 before any of the above.
  - **`freshUntil`** = `observedAt + ttlSeconds`. It is advisory: the consumer should start the process with `CODEX_HOME = codexHome` promptly.
  - **Path lifetime:** promoted generation directories are never deleted in 5.1 (§5.9), so a returned `codexHome` stays usable for a consumer that starts later, even after a re-login or hide, **A11** until the user deletes the account (§5.10). A path of a deleted account does not lead to another account's login, because ids are not given again (§5.10 *New ids*). It may then hold an older login; the consumer can call `pick` again.
- **`aq plan [--provider …]`** → `{ schemaVersion, generatedAt, provider, runway: { estimateMinutes | null, basis: "learned pace", assumptions: [..], reason }, nextCandidates: [≤ 3 accountRef], nextFiveHourReset, units: [{ accountRef, usable, burn, burnConfident, k, kConfident }] }`.
- **`aq run codex -- <args>`** (v0.2) · the explicit launcher of §5.7. It is **transparent**: it applies the shim decision, then runs the real `codex` with `<args>` unchanged, inherits stdin/stdout/stderr, and exits with the child's exit code. It writes nothing of its own to stdout. If the real `codex` cannot be found or started, it prints one plain-text line to stderr starting `aq: ` and exits 127.
- **A7** **`aq shim enable | disable | status`** (v0.2) · plain text, like `aq activate`, and exempt from the JSON contract. `enable` picks the real `codex` (§5.7), checks its version against the matrix, stores its path in `settings.json`, then puts `<root>\bin` first in the User PATH; `disable` removes exactly that entry; `status` prints the entry, whether it is first, whether the shim is present, and the stored real path. **A12** If the real path in use is another one than the stored path (§5.7, D80), `status` prints the one in use and says so. `enable` still refuses a version that is not in the matrix (D82), and then says that Codex works without the shim. A usage error exits 2. The window's Settings switch "Route `codex` through AI Quota" calls the same code, and the card menu has "Auto-switch" (D40).

Golden byte-level fixtures exist for every JSON command and every exit code.

### 6.6 Storage

Everything lives under `%LOCALAPPDATA%\AI-Quota`:

| Path | Content |
|---|---|
| `state.lock` | Writer lock (§6.2). |
| `admission.lock`, `activation.lock` | **R4** Admission and journal-ownership locks (§6.2). |
| `settings.json` | UI options (**A4** `toasts` included, D18), interval, working hours, floors, dwell, real `codex` path; `schemaVersion`. |
| **A8** `capability-overrides.json` | Local rows that only turn capabilities off (§6.3, D51). |
| `state.db` | SQLite (WAL). `PRAGMA user_version = major × 100 + minor`. Tables `meta` (`min_writer_minor`, `recovery_state`, **R5** `reset_withheld`), `catalog` (`revision`, `automation_suspended`), `account` (managed/external, identity, active generation, hidden, nickname), `generation` (`promotedAt`), `optin`, `unit_state` (§3.5), `shim_target` (§4.3), `wake_gate` (§5.6 W3: `state`, `attemptId`, `windowEnd`, `dispatchBootId`, `dispatchTick`, `suspendReason`), `action`, `sample`, `log`. |
| `activation.json` | Activation journal (§6.7). Written with temp file + rename. |
| `backups\` | `state-<user_version>-<timestamp>.db` from the SQLite online backup API. |
| `recovery\<recoveryId>\` | **R5** Evidence and work files of one recovery (§6.7): `lost\` (verified copies of the lost trio), `work\`, `k.db`, **R6** `stage.db`, `new.db`, **A11** `promoted-<k>\` (a database of an older build, set aside). Never deleted automatically. |
| `profiles\…`, `versions\<x.y.z>\`, `bin\` | §6.4; builds and the active one. |

**`action` table** · `id`, `kind`, `unit`, `identity`, `generation`, `binaryId`, `cliVersion`, `idempotencyKey`, `creditId`, `observed` (JSON snapshot S), **R4** `creatorEpoch`, `confirmationToken`, `state`, `providerOutcome`, `operatorAssertion`, `createdAt`, `dispatchedAt`, `updatedAt`, `lastError`, `correlationId`.
- **Wake states (R5):** `claimed`, `dispatched`, `done`, `ineffective`, `unknown`, `aborted`. Transitions: `claimed` → `aborted` | `dispatched`; `dispatched` → `done` | `ineffective` | `unknown`. Wake rows are never `quarantined`. A `CHECK`/trigger pairs each final wake state with its `wake_gate` transition (§5.6 W4). Uniqueness is enforced by `wake_gate` (§5.6), not by an index on `action`.
- **Reset states:** `claimed`, `dispatched`, `done`, `done_no_debit`, `quarantined`, `acknowledged`, `aborted`. `providerOutcome` ∈ {`reset`, `alreadyRedeemed`, `noCredit`, `nothingToReset`, `unknown`}; `operatorAssertion` ∈ {null, `believe used`, `believe not used`, `don't know`} and is set only in `acknowledged`. **R4** Partial unique (`identity`) where `kind='reset'` and `state IN ('claimed','dispatched')`; the claimable predicate (§4.1) also excludes identities with a `quarantined` row, and recovery may leave more than one `quarantined` row for an identity (§6.7). Transitions: `claimed` → `aborted` | `dispatched`; `dispatched` → `done` | `done_no_debit` | `quarantined`; `quarantined` → `acknowledged`. `CHECK` constraints tie each state to its allowed `providerOutcome` and `operatorAssertion` values.

**`log` table** · `ts`, `correlationId`, `appVersion`, `component`, `event`, `unit`, `stage`, `reason`, `outcome`, `freshness`, `attempt`. Sanitized; 30-day retention.

### 6.7 R4/R5 DR-010 Activation, recovery, upgrade and rollback

**Gates that every process honours.** Automation (shim target use, wake) and reset are **fail-closed**. Each needs all of:
- the admission's journal check passed (§6.2): `activation.json` absent or `done`;
- `meta.recovery_state == ok`;
- `catalog.automation_suspended == 0` (automation only).

The journal is published only under the exclusive admission lock, and every side effect is admitted only under the shared one. So there is no interval in which a journal is published but a new side effect can still pass. The shim passes through; `aq pick` and `read --refresh` exit 7; the GUI shows the banner and allows only reads, Acknowledge and the recovery actions below.

**Schema policy**
- Within 5.x, schema changes are **additive only** (new tables, nullable columns, new constraints) and raise only the minor.
- `meta.min_writer_minor` names the oldest minor allowed to write. A minor that adds or changes any **action invariant** (states, transitions, constraints, gates) raises it; a build whose minor is below it opens the database **read-only**. **A5** A build that would open it read-only (a minor below `min_writer_minor`, or another major) refuses `aq activate` before step 1: exit 7, no journal published, nothing changed. The message says to run the activation with the later build's `aq.exe`. **A11** From v0.2.1, `aq activate` refuses in the same way (exit 7, nothing changed) a **target older than 0.2.1**, also one named in a journal that it finds not `done`; a build older than 0.2.1 is refused by its own rule above, since the state has `min_writer_minor = 1`, and by the journal format (*Journal format 2*). A window of such a build that finds an activation journal not `done` waits read-only and does not fail (D25). **A11** With a journal of format 2, a build older than 0.2.1 shows an error instead.
- Otherwise an older 5.x build of the same major may write. Invariants are database constraints and triggers, so it cannot break them.
- A different major is read-only for the GUI and CLI, and pass-through for the shim.

**Journal ownership.** Exactly one process owns a journal: the holder of `activation.lock` (§6.2), taken before the journal is first written. Every journal write is a temp file plus rename, made under the exclusive admission lock.

**A11** **Journal format 2.** From v0.2.1 every journal that a build writes, `done` ones included, has `kind: "activation_2"` or `"recovery_2"`; the other fields are unchanged. v0.1.0 and v0.2.0 accept only the two old words and treat any other journal as unreadable, and they read the journal before anything else: their window shows an error and waits for Quit, `aq activate` and a recovery stop with an error, `aq read --refresh` writes nothing, the shim passes through, and nothing is created, resumed or deleted. This needs no `state.db`, so it also holds in a recovery between R4 and R8 and after a later state loss. An additional field would not stop them. So there are two fences: the journal from its first publication on, and `min_writer_minor` from step 6 on. A build that is already running when the journal is published holds the writer lock or `activation.lock`; the procedure waits for the first (step 2) and fails on the second (exit 9).

**A11** **An old-format journal** that is not `done`: v0.2.1 first applies the target rule above. An activation towards v0.2.1 or later is taken over: under `activation.lock`, the first write is the same journal in format 2, before any step. A recovery is taken over by *Taking over an old recovery* below, and in no other way; `aq activate` refuses while one is pending (exit 7, nothing changed) and names the window to open, `versions\<to>\aq-gui.exe`.

**A11** **Taking over an old recovery.** Principle: a database that an older build made is **never finished, converted or trusted**. It is set aside, and the state is built again from the saved copies by the rules of this version. Any v0.2.1 window offers this, whatever `bin\` points to, as **Rebuild from the saved copies**; it starts only on the user's click, under `activation.lock` and the writer lock. Until the click nothing is written. An older build never deletes `lost\`, and `k.db` only together with the recorded choice, so what is needed is normally there.
1. **A11** **Fence.** The first write is the journal in format 2, `state: in_progress`, with the same `recoveryId`, `manifest`, `classification` and `choice`. `transformed` and `built` are removed. If the old step was R2 or earlier, no live file has been deleted: the recovery goes on with the usual rules, and the points below do not apply. Otherwise `step` becomes R4 and a record `takeover` is added: `{ fromStep, oldBuilt, live, setAside: [], cleared: [], state: "open" }`, where `oldBuilt` is the old `built.sha256` and `live` the manifest of the live trio as it is now, all three possibly absent. R5 does not start while `takeover.state` is `open`.
2. **A11** **Evidence.** Every present file of `manifest` must be in `lost\` with its size and hash. If one is missing or differs → `blocked`, `reason: evidence missing`, with the file and which of the two it is. Nothing has been set aside or deleted at this point. The window offers:
   - **A11** **Try again**, after the user has put the file back;
   - **A11** **Go on without the lost state**. Its text says what is given up: everything that only the lost state knew, and that a backup or an empty list remains. **One journal write** records `excludeL: { at, files: [{ name, reason: "missing" | "changed" }] }`, `classification: unreadable`, `state: in_progress`, and removes a recorded `choice` (a). A recorded (b) or (c) needs no L and stands. `manifest` is never changed. `excludeL` holds until this recovery is `done`: from then on no step checks, copies or opens anything in `lost\`, also after a restart, after Try again, and if the file comes back. `lost\` itself is kept;
   - **A11** **Start over** (D20), only if the old step was R3 and no live file had been deleted: the live files are then still the original ones.

   **A11** After that, for a recorded choice with a backup K: `k.db`, or else K under `backups\`, must have the recorded hash and is copied again; if neither has, `choice` is removed and R6 asks again.
3. **A11** **Set aside.** Each file of `live` is copied to `recovery\<id>\promoted-<k>\` (`<k>` is the first free number from 1), flushed and verified as in R3; only when all are verified, they are deleted as in R4, `state.db` last. Each file is recorded. A live file that no longer matches `live` → `blocked`, nothing further is deleted. The dialog says beforehand which case it is: **recognised**, if only `state.db` is there and its hash is `oldBuilt`; else **not recognised**, for example because the old build had already written to it (R9). In both cases the files are kept there and never read again by the app.
4. **A11** **Rebuild.** `work\`, `stage.db` and `new.db` are deleted, `takeover.state` becomes `closed`, and the recovery runs R5 to R10 completely, R5 as its row in the table says for `excludeL`, with the folder list of R6, the split of ids, NORMALIZE and all checks. If the old `choice` stands, R6 does not ask, but records the folder list.

**A11** **Evidence that goes missing later**, or in a recovery that v0.2.1 itself began: R4 and R5 of a format 2 recovery check the files of `lost\` against `manifest` again. If one is missing or differs, the write that sets `blocked` also sets `step: R4` and opens `takeover` with `fromStep` and the live trio as it is now, and points 2 to 4 apply. So there is one rule for missing evidence, and a live file is deleted only after a verified copy of it is in `lost\` or `promoted-<k>\`.

**A11** A crash at any point leaves format 2 and `takeover`, and the next v0.2.1 window goes on from there without a new click. When the recovery is `done` and `bin\` still points to an older build, the window names `aq activate`, which finishes the update. **A pending old recovery that is finished by the old build itself** ends as v0.2.0 ends it; what that build has then lost or mixed up, no later version can see in its state. The release notes therefore say to finish a pending recovery with v0.2.1. After such an old recovery nothing is deleted on a guess: a folder with several generations gets no owner mark (§5.4), and a card whose read returns another identity is not used.

**A11** **What `done` stands for in a recovery.** R8 promotes, and R10 finishes, only a database whose `transformed` and `built` were written in format 2 by this version's R7a and R7b, and never while `takeover.state` is `open`. The schema numbers alone prove nothing.

**A11** **A 1.0 state is never used by v0.2.1.** `aq activate 0.2.1` run by the v0.2.0 `aq.exe` ends `done` without the migration. So whenever v0.2.1 finds schema 1.0 and no journal that is not `done`: the window that `bin\` points to runs the whole activation towards its own version before anything else; any other v0.2.1 window shows the state read-only and names `aq activate`; `aq read --refresh` exits 7. Outside steps 1–8, v0.2.1 writes nothing to a 1.0 state.

**Activation procedure** (install, upgrade, rollback; run by `aq activate <version>`, or resumed by the GUI)
1. **Own and publish:** take `activation.lock` (busy → exit 9). Under the exclusive admission lock (wait ≤ 10 s, else exit 8 with nothing changed), write `{ state: "in_progress", kind: "activation", from, to, step: 1, owner: producerEpoch }`. From here on, no side effect can be admitted.
2. **Quiesce:** signal the GUI to exit through a named event, wait up to 30 s, then take the writer lock. If that fails, set `state: "blocked"` with the reason.
3. **Suspend:** in one transaction, set `automation_suspended = 1`, clear `shim_target`, and turn every auto-switch and wake opt-in off (OD-3).
4. **Action gate:** if any row is `claimed` or `dispatched`, or any reset row is `quarantined`, set `state: "blocked"`. A GUI started in blocked mode takes over `activation.lock` and the writer lock, and allows only the restart rules of §5.6/§5.8 and Acknowledge. Then the user resumes. **A11** While an upgrade from an older build is blocked, only a v0.2.1 window can do this; `bin\` may still point to the old one, so `aq activate` prints the path `versions\<to>\aq-gui.exe`.
5. **Checkpoint and back up:** `PRAGMA wal_checkpoint(TRUNCATE)`, then an online backup to `backups\`, verified with `PRAGMA integrity_check`.
6. **Migrate:** only when the target build has a higher minor or major. One transaction. **A11** v0.2.1 has schema **1.1**: the same tables, columns and constraints as 1.0, with `min_writer_minor = 1`. The migration changes only these two numbers. The minor rises because the live predicate and the wake guard (§5.10) are new action invariants that an older build does not keep. While the state is below the target schema, a resume starts at step 5 at the latest, whatever step the journal names.
7. **Switch:** **A3** `bin\` is a directory junction to `versions\<x.y.z>\` (D11). If it already is one, rewrite its target in place with one reparse-point write, so `bin\` never disappears. Otherwise (first activation, or an older plain `bin\` directory), create the junction under a temp name, rename the old `bin\` aside, rename the new junction into place, then delete the aside name. A restart completes either path.
8. **Finish:** **A11** check that the state has the target's schema and at least its `min_writer_minor`, and that `bin\` points to `versions\<to>\`; if not → `blocked`, never `done`. Then under the exclusive admission lock, set the journal to `done`; release `activation.lock`. Automation stays suspended until the user turns an opt-in back on. **A7** Turning auto-switch on for an account clears `automation_suspended` in the same transaction (D41). **A8** So does turning wake on for a unit; it never changes a wake gate (D49).

**Restart safety.** Each step is idempotent and is recorded in the journal before it runs. A process that finds the journal not `done` either takes `activation.lock` and resumes from the recorded step while holding the writer lock, or stays read-only. Step 3 is never skipped.

**Recovery (state loss)** · **R5 DR-010** Triggered by a missing, unreadable or corrupt `state.db` when the data root shows earlier use (§5.1), or by a failed integrity check. The files are never moved or renamed: the database files are **copied**, verified, and only then deleted. Every step is journaled and idempotent.

*Recovery generation.* Each recovery has a new `recoveryId` (UUID) and its own folder `recovery\<recoveryId>\`. A recovery reads and writes **only** its own folder and the live database paths. Folders of earlier recoveries are never read, changed or deleted, so stale artifacts cannot be mistaken for evidence. They are listed in Manage for the user.

*Journal* `activation.json` for a recovery: `{ state, kind: "recovery", recoveryId, owner, step, manifest, choice, classification, transformed, built }`, **A4** plus `retries: [{ at, step, reason }]` (D20). Every write is temp file + rename + flush, under the exclusive admission lock (§6.2).

*Manifest.* For each of `state.db`, `state.db-wal`, `state.db-shm`: `present` (bool), and when present `size` and `sha256`. It is written **once**, in R2, and never changed.

**A5** *Readers during a recovery* (D26). While a recovery journal is not `done`, a reader (`aq read`, `aq pick`, `aq plan`, or the GUI's read-only view) opens `state.db` with SQLite `immutable=1`. It reads the main file only and never creates or changes `state.db-wal` or `state.db-shm`, so R4 cannot block on a file that a reader made. Changes still in `-wal` are not seen; every unit is stale during a recovery anyway (§6.5).

| Step | Action | Recorded in the journal when done | Idempotent resume rule |
|---|---|---|---|
| R1 Own and publish | Take `activation.lock` (busy → exit 9). Write the journal with a new `recoveryId`, `step: R1`. Take the writer lock. | `step: R1` | A journal with `kind: recovery` and `step ≥ R1` keeps its `recoveryId`; a new one is never created while it is not `done`, **A4** except by Start over (D20). |
| R2 Manifest | Hash the live trio as it is (the writer lock prevents changes). | `manifest`, `step: R2` | Present → skip. |
| R3 Stage | For each present file in manifest order: copy to `recovery\<id>\lost\<name>.part`, flush, verify `size` + `sha256` against the manifest, rename to `<name>`. | per file `staged: true`, then `step: R3` | A file already `staged` with the matching hash is skipped. A `.part` file is deleted and copied again. If a live source is missing or its hash differs from the manifest **before** it is staged → `state: blocked`, `reason: source changed`; nothing is deleted. |
| R4 Clear live | Only after every manifest file is staged and verified (**A11** in format 2, if a file in `lost\` is missing or differs → `blocked`, `reason: evidence missing`, *Taking over an old recovery*): delete the live files in the order `-shm`, `-wal`, `state.db`, each recorded. | per file `cleared: true`, then `step: R4` | A live file still present whose hash equals the manifest → delete it. One that is absent → mark `cleared`. One that is present with a different hash → `blocked`: something else wrote it, so the user decides. |
| R5 Classify | Copy the staged trio to `recovery\<id>\work\` (so SQLite's WAL replay never touches the evidence). Open it there and run `PRAGMA integrity_check`. Classify L as *readable-complete*, *readable-partial* or *unreadable* (manifest `state.db` absent counts as *unreadable*). **A11** In format 2: with `excludeL`, only delete `work\` and record *unreadable*; nothing in `lost\` is copied, opened or checked. Without it, each copy must match `manifest`; if one is missing or differs → `blocked`, `reason: evidence missing` (*Taking over an old recovery*). | `classification`, `step: R5` | `work\` is discarded and rebuilt from `lost\`, **A11** with `excludeL` it stays absent. |
| R6 Choose | Show the classification and the backups. The user picks (a) restore backup K and merge L forward (only when L is readable, **A11** and never with `excludeL`, neither offered nor accepted), (b) restore K only, or (c) start empty. For (a)/(b), copy K into `recovery\<id>\k.db` and verify it with `PRAGMA integrity_check` and its SHA-256. **A11** In every branch, record the folder list (*Merge rules*). | `choice` (+ K's name and `sha256`), **A11** `profiles`, `step: R6` | A recorded choice is never asked again, **A4** except after Try again (D20). |
| R7a Transform | **R6** Create `recovery\<id>\stage.db`, a scratch database whose tables have the same columns as the live schema but **no unique indexes, foreign keys, `CHECK` constraints or triggers**. Attach `k.db` and the `work\` copy of L read-only. In one transaction: copy the chosen sources into source-tagged staging tables (`src = 'K'` or `'L'`); apply the **merge rules** (below) to produce one row per key; apply **NORMALIZE** (below) to every resulting row, whatever the branch; apply **completeness** (below); then run the **pre-load checks** (below). Commit. | `transformed: { logicalDigest }`, `step: R7a` | `stage.db` is scratch: on resume, delete it and redo R7a. The same inputs and choice always give the same `logicalDigest`. A failed pre-load check → `state: blocked`, `reason`, with the evidence kept. |
| R7b Load | Create `recovery\<id>\new.db` with the **full** live schema (all indexes, foreign keys, `CHECK`s, triggers). In **one transaction**, **A11** set `user_version` to this build's value, whatever K and L had, and insert the transformed rows from `stage.db` in dependency order: `meta`, `catalog`, `account`, `generation`, `optin`, `unit_state`, `wake_gate`, `action`, `sample`, `log`. Commit. Then run `PRAGMA integrity_check`, `PRAGMA foreign_key_check`, the post-load assertions (below) and `wal_checkpoint(TRUNCATE)`. Compute `logicalDigest(new.db)`, which must equal the R7a value, and `sha256(new.db)`. | `built: { sha256, logicalDigest }`, `step: R7b` | `new.db` present with the recorded `built.sha256` → keep it, and R8 promotes exactly that file. Otherwise delete `new.db` and redo R7b from `stage.db` (or R7a if `stage.db` is gone). A constraint failure here means a pre-load check is missing: the transaction rolls back, `state: blocked`, and nothing is promoted. |
| R8 Promote | Rename `recovery\<id>\new.db` to the live `state.db` (`MoveFileEx` with `REPLACE_EXISTING` + `WRITE_THROUGH`; the same volume, since both are in the data root). | `step: R8` | Live `state.db` with `built.sha256` → done. Live `state.db` absent and `new.db` present with `built.sha256` → rename. Anything else → `blocked`. The **byte hash** identifies the one file this recovery built; two separate builds are compared only by `logicalDigest`, since SQLite does not promise byte-identical files. |
| R9 Suspend | Activation step 3 on the live database: suspend automation, clear the target, opt-ins off. | `step: R9` | Re-running it is harmless. |
| R10 Finish | **A11** Run all post-load checks (1 to 9) once more on the live database, except the row counts and the digest, which R9 changes; any row → `blocked`, and the window offers *Rebuild from the saved copies*. Set `meta.recovery_state = ok`. Under the exclusive admission lock, set the journal `state: done`. Release `activation.lock`. | `state: done` | — |

No gate opens before R10. Before R10, every admission sees a journal that is not `done` and fails closed (§6.2).

*Merge rules* (in `stage.db`, R7a). Branch (b) uses only K's rows and branch (c) no rows, before NORMALIZE. Branch (a):
- **A11** **Ids and login folders, first, in every branch.** (i) If one id stands for different identities in K and L (possible for ids given before v0.2.1; a deleted row counts with its `<h>`), the rows are **split**, not chosen between: a managed row for which the folder `<id>` is proven (§5.4) keeps the id, and every other one gets a new id. (ii) In branches (a) and (b), a live managed row whose folder `<id>` has a valid `.aq-owner` of **another** account also gets a new id. The new id follows the rule of §5.10 *New ids*: the old form plus the first 16 hex digits of SHA-256 of `recoveryId`, the old id, `<h>` and a counter that starts at 0; if the candidate is taken, the counter goes up by one. Taken here also means: any id in K or L, in whatever table or branch, or one given earlier in this run. The rows are handled in the order of provider, old id, `<h>`. After 100 taken candidates, R7a stops as `blocked`. **The folder list:** whether a folder is proven and which names are taken comes only from the list that R6 records in the journal (`profiles`: for every entry directly under `profiles\codex\` and `profiles\agy\` its name, its type and, if valid, the id and `<h>` of its `.aq-owner`). So a repeated R7a gives the same ids. The list is read again when R7a starts, a resumed one included, and directly before R8; if it differs in anything → `blocked`, `reason: login folders changed`, and nothing is promoted. Each row takes the generation, opt-in, sample and gate rows of its own source with it, and each action row goes to the row of its own identity (if there is none, to the row of its source). A card with a new id has no login folder: it shows as not signed in. The folder `<id>` is kept and listed. No folder is moved.
- **Accounts:** the union by id; on an id in both, **A11** a deleted row (§5.10) wins over a live one, whose folder is then kept; else the later `updatedAt`. **A11** The generation, opt-in and sample rows of a deleted id are dropped; its action and gate rows are merged like any other. **A11** Restoring only a backup older than the deletion brings the card back as it was in that backup, opt-ins off. A managed one has its login again only if its folder was staged and nothing in it had been deleted (§5.10 *Reconciliation*); otherwise it is not signed in. A registered one is read again if its folder is still signed in. **R6** Two different ids with the same stable identity (or Antigravity key): keep the one with the later `updatedAt`, and **remap** every reference to the other id (**A3** `optin`, `unit_state`, `wake_gate`, `action.unit`, `shim_target`; generations are not remapped, see below) to the kept id. For `wake_gate` on a remapped unit, **A11** both rows are kept for the wake-gate rule below.
- **Generations:** keyed by (`accountId`, `N`); on a key in both, the promoted one wins, else the later `updatedAt`. **A3** (D9) The generation rows of a remapped (dropped) id are removed, not remapped; their directories stay on disk, unreferenced. `activeGeneration` = the highest promoted generation of the account's own id whose directory exists under that id. If none exists, it is that id's highest promoted generation: its directory is missing, so the next read reports the account as not signed in and the user re-logs in. A generation is never taken from another id. **A11** Rows that are still unpromoted after the merge are removed in every branch, and their directories stay: the same number can have been promoted after the backup was made, so the start-up cleanup (§5.4) must not see them.
- **Action rows, by id:** on an id in both, the more advanced state, ranked `claimed` < `dispatched` < (`quarantined`, `unknown`, `ineffective`) < terminal; on a tie, the later `updatedAt`. Rows with **different ids are all kept**, even when they share an identity and are both open in their sources; NORMALIZE closes them before load.
- **`wake_gate`, A11 per key** (§5.10) instead of per unit: every gate of K and L is kept, with its own source and id, until the last gate row of NORMALIZE combines them. No gate is dropped before that, also not for one id in both sources or a remapped id.
- **`optin`:** a row is kept, but every value is set **off** (R9 would do the same).
- **`unit_state`, `shim_target`:** not merged. They are rebuilt by reads after R10; `shim_target` starts empty.
- **`sample`, `log`:** the union by id.
- Rows only in the WAL of L are included, because L is opened together with its WAL in R5.

*NORMALIZE* runs in `stage.db` on **every** merged row, in branches (a), (b) and (c), **before** any row reaches the constrained `new.db`. **R7** The action rows are normalized first and the gate rows last, so the gate rules see the normalized action states. **A11** In every row of this table a wake row acts on the gates of its own key (§5.10), never on another identity's gate under the same id:

| Kind | State after merge | After NORMALIZE | Gate after NORMALIZE |
|---|---|---|---|
| wake | `claimed` | `aborted` | `suspended` (`recovery_in_flight`); the claim proves nothing was sent, but its gate history may be missing |
| wake | `dispatched` | `unknown` | `suspended` (`recovery_in_flight`) |
| wake gate | `in_flight` (with no matching row) | — | `suspended` (`recovery_in_flight`) |
| reset | `claimed` | `aborted` | — |
| reset | `dispatched` | `quarantined`, `providerOutcome = unknown` | — (the identity is not claimable while it is `quarantined`) |
| any | terminal, `quarantined`, `acknowledged`, `unknown`, `ineffective` | unchanged | unchanged, except by the last row |
| wake gate | **R7** any state other than `suspended`, for a unit that has **any** wake row in `unknown` after the rows above, **A11** matched by key (§5.10: provider, stable identity, group), deleted rows included (including a historical `unknown` whose gate the user re-enabled through §5.6 W8, and one just produced from `dispatched`) | — (every action row is kept unchanged) | `suspended` (`recovery_reconfirm`, a value of the `recovery_*` family of §5.6 G9). The user must re-enable once more (W8) after recovery. |
| **A11** wake gate | **A11** last: all gates of one key, of live or deleted rows, from any source | — | **A11** combined into **one** row (§5.10 *Combining several gates of one key*), under the live account's id, or, with no live one, the first deleted id in id order. So a pause or a running window known only under another id also guards the live card. |

*Pre-load checks* (R7a, on `stage.db`). Each must return **zero** rows; otherwise R7a stops as `blocked`:
1. action rows with `state IN ('claimed','dispatched')`;
2. duplicate keys for every primary key and unique index of the live schema, including `account` stable identity, `generation (accountId, N)` and `wake_gate.unit`;
3. references to an id that is absent after remapping (the foreign keys of the live schema);
4. rows whose (`kind`, `state`, `providerOutcome`, `operatorAssertion`) pair violates the live `CHECK` table (§6.6);
5. a `wake_gate` row that is not `suspended` while the unit has a `wake` row in `unknown`, **A11** matched as in the last NORMALIZE row. **R7** After NORMALIZE this check holds by construction (the last NORMALIZE row), in every branch, including a readable-complete merge. It remains as a guard: a non-zero result means NORMALIZE was not applied, not that the evidence is invalid.
6. **A11** a second `wake_gate` row of one key, or a `blocked` one without `dispatchBootId` or `dispatchTick`;
7. **A11** a live managed row whose folder `<id>`, by the recorded list, has a valid `.aq-owner` of another account; or a row with an id given by this recovery, live or deleted, while a listed name starts with that id;
8. **A11** a `meta` row whose `min_writer_minor` is lower than this build's. R7a writes this build's value into the merged `meta` row, whatever K and L had, so it is part of `logicalDigest`.

Because NORMALIZE leaves no row `claimed` or `dispatched`, the reset partial unique index (`claimed`, `dispatched`) has nothing to index during R7b. Several `quarantined` rows for one identity load without conflict (§6.6).

*Post-load assertions* (R7b, on `new.db`): the same five, **A11** now eight, queries return zero rows; **A11** 9. `user_version` of `new.db` is this build's (only here and in R10: the scratch `stage.db` has no schema number); the row count per table equals `stage.db`'s; `logicalDigest(new.db) == transformed.logicalDigest`.

*`logicalDigest`* = SHA-256 over each table in a fixed order, each row's columns in schema order serialized as canonical JSON and the rows sorted by primary key. It is independent of SQLite page layout.

*Completeness.* History is **complete** only for branch (a) with L *readable-complete*. Otherwise it is **incomplete**:
- **A3** every `wake_gate` row that is not already `suspended` becomes `suspended` (`recovery_incomplete`); a row already `suspended` keeps its more specific reason (D10);
- a `meta.reset_withheld = 1` flag withholds reset for every identity until the user acknowledges that earlier reset and wake outcomes are unknown (§5.8 step 13). The acknowledgment clears only that flag. Each paused unit still needs its own re-enable (§5.6 W8).

Opt-ins stay off after R9 in every branch, so recovery never re-authorizes automation.

*Competition and restart.* A second recovery or activation fails on `activation.lock` (exit 9). A crash at any step leaves the journal not `done`, so every gate stays closed. The next owner resumes at the first step that is not recorded, using the rules in the table. The `blocked` states keep all evidence in `recovery\<id>\` and the live paths untouched beyond what the journal records.

**A4** *Leaving a blocked recovery* (D20). The GUI offers the two actions below, only on the user's click and never automatically. Both take `activation.lock` and the writer lock first. Both publish one journal write, so a crash leaves the recovery either still blocked or resumed. The journal is not `done` until R10, so every gate stays closed. If the cause is still there, the recovery blocks again. The app never deletes or overwrites the file that caused the block; the screen names it, and the user moves it.
- **A4** **Try again** keeps the `recoveryId`, appends the step and reason to `retries`, and continues by the step that blocked:
  - **A4** R3, R4, or R8 because of a live file: that step runs again with the same manifest and hashes.
  - **A4** R6: the choice is asked again.
  - **A4** R7a or R7b: `choice`, `transformed` and `built` are cleared, `k.db`, `stage.db` and `new.db` are deleted, and R6 asks again. The user can pick another backup, or start empty. `lost\` and `backups\` are not touched.
  - **A4** R8 because `new.db` is missing or is not the built file, while no live `state.db` exists: `built` is cleared and R7b runs again.
  - **A11** R8 because the login folders changed: as for R7a. R6 records the folder list again.
  - **A11** A takeover that blocked: the evidence is checked again. If a live file had changed, `live` is recorded anew for the files that are still there, and they go to a new `promoted-<k>\`; else it goes on with the files not yet recorded.
- **A4** **Start over** begins a new recovery with a new `recoveryId` and manifest; the old folder stays as evidence. It is offered only when R3 blocked, or when R4 blocked before it deleted any live file. After a deletion, this recovery's `lost\` can hold the only copy of the lost state, and a new recovery would not read it.

**Rollback** is the activation procedure towards an older build of the same major: no restore, no data loss. **A11** The oldest target is v0.2.1. An older build deletes every login folder without a catalog row when it starts after a state loss, so there is no way back to v0.2.0; a fault in v0.2.1 is fixed by a later build. If an older `aq-gui.exe` is started directly, it cannot read the journal: it shows an error, and reads, adds and deletes nothing, also when `state.db` is lost or damaged. If only `activation.json` is missing, it opens the state read-only. Only if **both** `activation.json` and `state.db` are lost, and the user then chooses *Start empty* in that old window, are login folders deleted. The release notes say to delete the older folders under `versions\`. Towards an older major there is no automatic path; the older build opens read-only.

- **4.1 coexistence** · 4.1 files (`weekly4.json`, `account-manager.json`, its Antigravity folder) are never read or written. Their profile folders can be registered read-only (§5.2).
- **Shim PATH entry** · owned by the app; added at shim enable and removed at disable or uninstall, matched by exact path. **A7** "Exact" ignores ASCII case; a trailing backslash, a sub-folder or a prefix is not the app's entry. Every other entry stays byte-identical and the value type is kept (D43). Install never adds the entry; uninstall runs `aq shim disable` before it deletes anything (D47). **A10** Uninstall changes nothing while a program under `bin\` or `versions\` is running, and deletes nothing if `aq shim disable` fails. It then removes the Start Menu shortcut (only one that points into `bin\`), the `bin\` junction (never its target) and `versions\`. Everything else in the data root is kept (D66).

### 6.8 Security

Tokens, login URLs with codes, cookies and session files never appear in logs, screenshots, fixtures or packages. Profile folders get user-only ACLs **A5** from v0.1, as the `profiles\` DACL of §6.4 (D23). Registered external folders belong to the user and are never changed. Environment changes are per child process; the User PATH shim entry is the only persistent one.

## 7. Handover

Run the acceptance tests of **A11** the plan paired with this version, [PLAN 5.12 candidate](PLAN-AI-Quota-5.12-candidate.md), for the phase. Provide screenshots, run instructions, dependency list, rollback steps, the gate results (V1–V9), the capability matrix in force, and which tests used fakes versus real services.
