# AI Quota 5.1 — Product and Technical Specification (CANDIDATE)

> **Candidate pending Final Design Review and Owner approval.** It revises the approved [SPEC 5.0](../../SPEC-AI-Quota-5.0.md) (SHA-256 `4A6E9D7D…3FF`, commit `f9e86a0`), which stays authoritative until approval. Changes are marked **Δ** with the finding ID from [TP-20261222-02](CR-20261222-04-AI-Quota-5.0-Counter-Review.md). Unmarked text is carried over from 5.0 unchanged.

## 0. Status of this candidate

| Item | State |
|---|---|
| Conditional on validation | Codex wake (V3, V4) · Antigravity wake (V5) · shim enablement (V6) · reset enablement (V7) · rotation rule (V8) |
| Owner decisions | OD-1 reset enablement policy · OD-2 `Claude & GPT` wake hidden until V5 · OD-3 opt-ins off after restore · OD-4 `state.db` replaces `accounts.json`/`history.db` |
| Unresolved questions | Exact Antigravity 5h-bucket behaviour on plans that return it; Codex reset key retention; real k and burn |
| ADR amendments due after approval | ADR 0002 (concurrency), ADR 0003 (tie band, runway), ADR 0004 (generations, read-only shim) |

**Goal** · A Windows app, written in Rust, for one person who uses many Codex and Antigravity accounts. It shows the 5-hour and weekly quota of every account, recommends which account to use next, and — only for accounts the user opts in — switches the Codex CLI to that account and wakes idle 5-hour windows. The UI is in English.

**Baseline** · Replaces AI Quota Weekly 4.1. Talks to the official CLIs directly; no PowerShell layer. Decisions in [docs/adr](../adr). Delivery plan in [PLAN 5.1 candidate](PLAN-AI-Quota-5.1-candidate.md).

**Release phases** · v0.1 read-only. v0.2 account management, Codex shim, auto-switch, wake-up. v0.3 Codex reset.

## 1. Outcomes

| ID | Situation | Observable result | Phase |
|---|---|---|---|
| F01 | Open the app | Last good snapshot shows at once, marked stale per unit. Both providers refresh independently; units appear as they finish. No browser opens. | v0.1 |
| F02 | Many accounts | Codex and Antigravity tabs with card counts. One Antigravity card per email; each model group is a section of that card. | v0.1 |
| F03 | Which account is the default login | Cyan border and `PRIMARY APP` only on a full identity match (§3.1). Email-only match shows `EMAIL APP`. | v0.1 |
| F04 | Which account to use next | **Δ DR-011** At most one `RECOMMENDED` badge per tab, chosen by §4.2. With no eligible unit, no badge; the header says `No eligible account` with the main reason. Tooltip explains the choice. | v0.1 |
| F05 | How long can I keep working | **Δ DR-008** Header line per tab: conservative runway or `unknown (reason)`, next 5h reset, next three ranked candidates. | v0.1 |
| F06 | Find an account | Instant search, filters, sort, pin, copy email, rename. | v0.1 |
| F07 | Other tools need the recommendation | **Δ DR-007** `aq read`, `aq pick`, `aq plan` print one versioned JSON document each, with defined exit codes (§6.5). | v0.1 |
| F08 | Add an account | Official interactive login into a new isolated profile, then identity read-back. Never changes the default login. | v0.2 |
| F09 | A session is broken or N/A | **Δ DR-006** Re-login into a new profile generation; promote only after the stable identity matches. Mismatch keeps the old generation. | v0.2 |
| F10 | Tidy the board | Hide with confirmation, find in Manage, restore. Credentials are never deleted. | v0.2 |
| F11 | Codex 5h nearly used up | For opted-in accounts the next `codex` launch uses the target chosen by §4.3. A run in progress is not switched. | v0.2 |
| F12 | Idle 5h windows | **Δ DR-005** For opted-in units, at most one wake request per unit per day, only when idle is confirmed by two reads (§3), inside working hours. | v0.2, gated by V3–V5 |
| F13 | Codex reset credit available | **Δ DR-004** Request a reset with confirmation, a durable intent, an idempotency key and the credit id; never more than one debit per intent. | v0.3, gated by V7 and OD-1 |
| F14 | A provider is down | Keep existing data marked stale per unit, warn, never blank the other provider. | v0.1 |

**Out of scope** · Writing into the Antigravity app's login store. A shim for `agy`. Resuming an interrupted Codex run under another account. Automatic use of reset credits. Bypassing sign-in verification. Signing out the whole machine. Deleting credentials. Syncing to any server.

**Risk accepted by the user** · Rotating accounts and automated wake-ups may conflict with provider terms. Both are off by default, enabled per account, and logged locally. Use only accounts you are entitled to use.

## 2. Screens and interaction

The layout follows 4.1 (header, tab row, filter row, card grid, footer), in English.

| Area | Content |
|---|---|
| Header | Logo, visible card count, low-quota count, error/N/A count, colour legend. Right: the recommended account with its 5h and weekly values, or `No eligible account`. |
| Rotation line | **Δ DR-008** Per tab: `Runway ≥ 2h10 · next 5h reset 21:40 (acc3) · next: acc3, acc7, acc1`, or `Runway unknown (learning: 4/12 samples)`. Hover shows k, burn, sample counts and the formula. |
| Tab row | Codex and Antigravity with counts before filtering. Right: Add (v0.2), Manage (v0.2), Refresh. The Antigravity tab adds a model-group toggle `Gemini` / `Claude & GPT`. |
| Filter row | Search box, filter, sort, auto-refresh switch, interval 1/5/10 min (default 5). |
| Grid | Dark background, rounded cards, vertical scroll; each row as tall as its tallest card; scroll position kept on refresh. |
| Footer | **Δ DR-002** Oldest and newest unit observation time in the tab, countdown or `off`, count of units whose last attempt failed. |
| Tray | Icon with the recommended account in its tooltip. Optional toast when the recommendation changes or an auto-switch happens. |
| Single instance | **Δ NF-05** A second launch of `aq-gui` focuses the existing window and exits. |

**Sizes at 100%** · Default ≈ 958 × 824, limited to usable height; minimum 650 × 520. Margin 17, column gap 12, row gap 10. Columns = floor((card area width + 10) / 282), clamped to 1–4 and to the card count, after subtracting the scrollbar width; widths 650/958/1250 → 2/3/4 columns. Must stay usable at 125% and 150%.

**Font** · Load Segoe UI from `C:\Windows\Fonts` at start-up (egui's bundled font lacks Vietnamese glyphs).

### Card

- Line 1: nickname, `•••`, label `accN` / `AG N` / `Desktop`. Line 2: email and plan. Name priority: nickname, provider display name, part before `@`, label. Truncate with tooltip.
- Left: 5h ring with percentage. Right: weekly percentage and bar. Each window shows its reset as `dd/MM HH:mm`, `—` when unknown, or `idle` when confirmed idle (§3).
- Codex ≈ 168 px tall. Antigravity ≈ 91 + 102 × groups. Groups never add their percentages.
- Background red → amber → green by weekly remaining. Neutral when stale or any declared weekly window is unknown.
- Metric colour by its own remaining: red ≤ 15%, amber > 15% to 40%, green > 40%, grey N/A. Always show the number or text.
- Borders: cyan for `PRIMARY APP`; a separate accent for the shim target (v0.2). `RECOMMENDED` badge top-right.
- Footer: status text (§3.4 states). Spend cap and rate limit are different states; a restriction never turns weekly into 0.
- `•••` or right-click: pin, copy email, re-login, hide, rename, manage all, and (v0.2) `Auto-switch` and `Wake-up` toggles. F2 renames; empty restores the default; max 60 characters.

### Search, filter, sort

Order: provider → drop hidden → group Antigravity rows → search and filter → sort → pinned first, keeping relative order. Tab counts are before search/filter; header statistics and the recommendation are after filtering. **Δ DR-003** Filtering changes only the advisory badge; it never changes the shim target (§4.3).

| Option | Rule |
|---|---|
| Search | Case-insensitive substring on name, email, label, workspace, plan. |
| Pinned / Primary | Pinned ids / the most recently verified default login that is still fresh. |
| Error / N/A | **Δ DR-001** Any declared window is invalid or N/A, a read failed, or re-login is needed. |
| ≤ 15% | At least one valid window ≤ 15%, including 0. May overlap Error / N/A. |
| Reset available | Codex only, fresh, managed profile, `availableCount > 0`. |
| Healthy | Status `ok`, fresh, every declared window valid and > 15%. |
| Sort | Default (account order), 5h desc, weekly desc, weekly asc, next reset, name A–Z. N/A last. "Next reset" = nearest future reset across groups. **Δ DR-008** Ties break by stable account id. |

Shortcuts: Ctrl+F, Esc, Ctrl+Tab, F5 (reads only, never resets). Switching tab clears search and filter. Tab, pins, order, auto-refresh and interval persist. "No results", "not signed in", "loading" and "read failed" look different.

## 3. Identity and quota rules

### 3.1 Codex

- **Source** · `codex app-server` over JSON-RPC 2.0 on stdio, `CODEX_HOME` = the profile's active generation directory. `initialize` with `clientInfo`, `initialized` notification, then `account/read` (`refreshToken: false`) and `account/rateLimits/read`. Unrecognised notifications are ignored.
- **Δ DR-006 Identity** · Stable identity = (`userId`, `workspaceRouting.chatgptAccountId`). Email, `workspaceName` and `planType` are display attributes. `PRIMARY APP` requires the default login's stable identity to equal the profile's. `EMAIL APP` = same email, different or unknown stable identity. If either id is missing, identity is `unverified`: shown, never used for actions or `PRIMARY APP`. Two stable identities are never merged, whatever their labels. Profile key `Codex:<id>`. A read-only `Codex:Desktop` card may represent an unmatched default login; it is never reset, switched to or written.
- **Windows** · Use `rateLimitsByLimitId.codex`, else `rateLimits`. **Δ DR-001** Classify by `windowDurationMins`: 300 → 5h, 10080 → weekly, regardless of `primary`/`secondary`. Any other duration → `unrecognised` (shown, not ranked). Two windows with the same duration → the unit is `invalid` for ranking. Remaining = 100 − `usedPercent`.
- **Status** · `rateLimitReachedType`, `spendControlReached`, `ordinaryUsageAllowed` (null = unknown), `rateLimitResetCredits.availableCount` and, when present, `credits[]` with `id` and `status`.
- **Δ DR-005 / NF-02 Idle 5h window** · `usedPercent` is an integer, so `0` can mean "under 1% used". Idle = two reads at least 10 s apart where `usedPercent == 0` on both **and** `resetsAt` advanced by at least (elapsed − 2 s) **and** `resetsAt − now` is within 2 min of `windowDurationMins`. One read alone gives `possibly idle`, never `idle`.

### 3.2 Antigravity

- **Source** · `agy usage --json` and `agy login --status`, `USERPROFILE` = profile directory. Only `USERPROFILE` isolates `agy`.
- **Identity** · Email from `agy login --status`, trimmed and lower-cased. Key `Antigravity:agy-<SHA-256 of normalized email>`. Deduplicate by key before grouping; prefer the profile that most recently re-logged in successfully. The primary mark follows the default login's email.
- **Windows** · `command.data.groups[].buckets[]` with `id` (e.g. `gemini-5h`, `gemini-weekly`, `3p-5h`, `3p-weekly`), `window` (`5h`/`weekly`), `remaining_fraction` (0–1), optional `reset_time`, optional `description`. A group declares the windows it returns; a weekly-only group is valid. **Δ DR-001** Two buckets with the same `window` in one group → the group is `invalid` for ranking. Unknown `window` values → `unrecognised`.
- **Δ DR-005 Idle 5h window** · A `5h` bucket with `remaining_fraction == 1` and no `reset_time` on two consecutive reads.

### 3.3 Normalization

Inputs become "percent remaining", 0–100, converted once in the adapter. Display at most one decimal. One bad field never drops the list. If a whole response is malformed, keep the previous unit values marked stale and record the failure (§6.2).

### 3.4 Δ DR-001 Validity and restriction table

| Input | Rule | Field state |
|---|---|---|
| Percent in [0, 100] | Accept; 0 means exhausted | `valid` |
| Percent < 0 or > 100, NaN, wrong type, `{}` | Do not clamp | `invalid` (shown as N/A) |
| Field missing or null | — | `na` |
| Window declared by the provider shape but missing | Codex: either 300 or 10080 missing; Antigravity: a group that returned that window before for this unit | `na` |
| Window never declared (e.g. weekly-only group) | Not required | `absent` (not an error) |
| `resetsAt`/`reset_time` in the past | The window has rolled over since the read | Unit `stale` until re-read |
| `resetsAt` missing on a non-idle window | — | Window `valid`, reset `unknown`; urgency uses the provider's nominal window length from the read time |
| Read older than TTL (§6.2) | — | Unit `stale` |

| Restriction | Advisory ranking (badge, `aq pick`) | Actions (auto-switch target, wake, reset) |
|---|---|---|
| `ordinaryUsageAllowed == false` | Excluded | Excluded |
| `ordinaryUsageAllowed == null` | Allowed, flagged `usage permission unknown` | **Excluded** |
| `rateLimitReachedType != null` | Excluded | Excluded |
| `spendControlReached == true` with `ordinaryUsageAllowed == true` (**Δ NF-06**) | Allowed, flagged `spend cap` | Allowed |
| `spendControlReached == true` with `ordinaryUsageAllowed != true` | Excluded | Excluded |
| Unit `stale`, `invalid`, `unverified` identity | Excluded | Excluded |

## 4. Rotation, recommendation and runway

All rules live in `aq-core` as pure functions of (unit states, history, clock, settings).

### 4.1 Units and eligibility

A rotation unit is a Codex account, or an (Antigravity account, model group). The Antigravity tab recommends for the group selected by the toggle.

**Δ DR-001 Eligible (advisory)** · Not excluded by §3.4; 5h remaining > `switch_floor` (default 10%) when a 5h window is declared; weekly remaining > `weekly_floor` (default 3%) when declared; at least one declared window valid.

**Δ DR-001 Eligible (action)** · Eligible (advisory) **and** `ordinaryUsageAllowed == true` for Codex **and** stable identity verified **and** the unit's profile is managed, opted in for the action, and not hidden.

### 4.2 Δ DR-008 Recommendation

1. `urgency = weekly_remaining / max(hours_until_weekly_reset, 0.25)`. For a weekly-absent unit, urgency is `none` and the unit ranks after every unit with urgency.
2. Band = eligible units with `urgency ≥ 0.95 × max_urgency`.
3. Within the band: highest 5h remaining (absent 5h counts as 100), then lowest stable account id (string compare). The result does not depend on input order.
4. No eligible unit → no badge; the reason is the most common exclusion.

Example: A weekly 40% resetting in 6 h (6.7%/h, 5h 80%), B 70% in 120 h (0.58%/h). Recommend A. Order independence: urgencies 100/96/92 with 5h 20/40/80 → band {100, 96} → B in every order (E06.1).

### 4.3 Δ DR-003 Switching (v0.2, opted-in Codex accounts only)

The **GUI coordinator is the only writer** of the `shim_target` record: (`accountRef`, `generation`, `decidedAt`, `reason`, `catalogRevision`). It is written in one `state.db` transaction. The badge (advisory, filtered view) and the target (action, unfiltered, opted-in units only) are computed separately.

| Current target state | Condition | Transition | Log |
|---|---|---|---|
| none | ≥ 1 action-eligible unit | target := best action-eligible (§4.2 over opted-in units) | `switch.set` |
| none | no action-eligible unit | stay none (shim passes through) | — |
| T | T action-eligible and 5h > floor | stay T | — |
| T | 5h ≤ floor, dwell elapsed (default 15 min) | target := best other action-eligible; if none, stay T and warn | `switch.low` |
| T | 5h ≤ floor, dwell not elapsed | stay T until dwell elapses | — |
| T | hard block (`rateLimitReachedType`, usage false, weekly ≤ floor) | switch immediately, ignoring dwell; if none, clear target | `switch.blocked` |
| T | revoked (opt-out, hidden, removed, generation pruned) | switch immediately or clear | `switch.revoked` |
| T | T stale | stay T; re-read T first | — |

Already-running launches keep their generation directory and are never affected.

### 4.4 Δ DR-008 Runway (v0.1)

- Usable 5h for a unit = max(0, 5h remaining − `switch_floor`), capped by max(0, weekly remaining − `weekly_floor`) × 100 / k when k is confident.
- **Conservative runway** = Σ usable 5h over currently eligible units ÷ burn. It gives no credit to refills; the UI writes `≥`.
- If burn or k is not confident, show `unknown (reason)`.
- Warn when runway < time until the next 5h reset among eligible units.
- Show the next three ranked candidates (§4.2) instead of a time-sequenced plan. A simulated plan is deferred (DEF-1).

### 4.5 Δ DR-008 Learning

- A **sample pair** = two consecutive valid reads of the same unit, same window epoch (`resetsAt` unchanged and not idle), 1–90 min apart, with 5h usage increasing by ≥ 1 point.
- `k` = median of Δweekly / Δ5h × 100 over pairs from the last 30 days with Δ5h ≥ 2. It is confident when there are ≥ 12 pairs and the interquartile range is ≤ 50% of the median.
- `burn` = exponentially weighted Δ5h per hour over pairs from the last 14 days (half-life 3 days), computed on active time only (pairs with Δ5h > 0). It is confident when there are ≥ 8 pairs.
- Pairs spanning a reset (`resetsAt` changed or remaining increased) are discarded (censoring).
- k ≤ 0 or burn ≤ 0 is never used.

## 5. State-changing flows

All flows run in the single GUI process (§6.2). **Δ DR-004/005** Every side-effecting request writes an `action` row (§6.6) in `state.db` **before** dispatch.

1. **Add (v0.2)** · Create a new profile, generation `g1`. Run the official interactive login only when the user clicks. Read the stable identity back; on success write the catalog entry. If an Antigravity email already exists, point to its card or its restore path. If verification is required, show guidance and let the user finish. Distinguish cancel, timeout, busy port and network error where the CLI reports it.
2. **Δ DR-006 Re-login (v0.2)** · Pick the exact account. Create `g<N+1>` and log into it. Verify the stable identity (Codex) or key (Antigravity), and that the default login did not change. On success, set `activeGeneration = N+1` in one transaction; nickname and settings stay with the account. Running processes keep `g<N>`. On mismatch, cancel or error, delete `g<N+1>` and keep `g<N>`. At start-up, delete unpromoted generation directories and keep at most the two newest promoted ones. A `Desktop` card produces a new managed profile and never writes `~/.codex`.
3. **Hide and restore (v0.2)** · The confirmation says it only hides. The hidden flag persists, and `catalogRevision` increments (§6.2). Manage lists broken and hidden accounts with search and a "hidden only" option. Restore clears the flag and re-reads.
4. **Δ DR-005 Wake-up (v0.2, gated by V3–V5)**
   - **Owner:** the GUI coordinator only. The epoch key is (unit, local date, start-up session id). The `action` table enforces at most one non-failed wake per (unit, local date).
   - **When:** on app start, inside working hours (default 07–23). For each opted-in, action-eligible unit with weekly ≥ 5%, read twice (§3.1, §3.2). If it is `idle`, claim the action row, re-check opt-in, working hours and freshness, then dispatch.
   - **Codex:** `codex exec` in an empty temp directory, read-only sandbox, the cheapest model from the app-server model list, the lowest reasoning effort, prompt `Reply OK`.
   - **Antigravity:** `agy -p "OK" --sandbox --mode plan` with a light Gemini model. Wakes the Gemini group only. **Δ OD-2:** the `Claude & GPT` wake toggle is hidden until V5 proves targeted behaviour.
   - **Outcome:** re-read after the CLI exits. The window is active → `done`. The CLI reported an error → `failed`. Timeout or unknown → re-read once after 30 s; active → `done`, else `failed`. No further attempt for that unit that day.
   - **Keep awake (optional):** during working hours, the same procedure right after each 5h reset, at most once per reset epoch.
   - If the Owner also runs the Antigravity Cockpit extension, its Auto Wake-up should be off.
5. **Δ DR-003/006/NF-01 Codex shim (v0.2, gated by V6)** · `codex.exe` in `%LOCALAPPDATA%\AI-Quota\bin`, which install puts **first in the User PATH**.
   - **Pass-through:** if `CODEX_HOME` is set, `AQ_BYPASS=1`, `state.db` cannot be opened read-only within 200 ms, no `shim_target` exists, or the target fails validation, run the real `codex` with the unchanged environment.
   - **Validation:** the target account is managed, not hidden, opted in, and its active generation directory exists.
   - **Real binary:** the path stored at install. Prefer the Codex desktop bundle, otherwise the first non-shim `codex.exe` on PATH. Its `--version` must be in the capability matrix (§6.3); otherwise pass through with a one-line stderr note. The npm `codex.cmd`/`codex.ps1` are never wrapped. Explicit-path invocations bypass the shim by design.
   - **Before launch:** copy `config.toml` and `AGENTS.md` from `~/.codex` into the generation directory (temp file + rename). If the copy fails, use the existing copy; if none exists, pass through. `skills/` and `rules/` are junctions to `~/.codex`.
   - **Launch:** spawn with `CODEX_HOME` set. Inherit stdin, stdout and stderr handles. Forward Ctrl+C/Ctrl+Break to the console group. Return the child's exit code. The shim never writes `state.db`.
6. **Δ DR-004 Codex reset (v0.3, gated by V7 and OD-1)**
   - **Eligible:** managed profile, action-eligible, fresh, no pending reset for this identity, `availableCount > 0`.
   - **Confirm:** the confirmation defaults to No and names the account and the cost (one credit).
   - **Claim:** insert an `action` row (`kind=reset`, identity, generation, new UUID `idempotencyKey`, `creditId` = the first credit with status `available` if credits are listed, else null, `state=pending`). A partial unique index allows one pending reset per identity. If the insert fails, show the existing pending one.
   - **Dispatch:** call `account/rateLimitResetCredit/consume` with the key and creditId.
   - **Outcomes:** `reset` or `alreadyRedeemed` → `done`. `noCredit` or `nothingToReset` → `done_no_debit`. Transport error or timeout → stays `pending`.
   - **Pending recovery (manual retry or start-up):** re-read first. If `availableCount` dropped or the windows reset since the claim, mark `done`. Otherwise replay the **same** key and creditId. A new key is never generated for a pending intent.
   - **UI:** distinguishes "Reset (uses 1 credit)" from "Resolve pending reset (no new credit)". Re-read afterwards. F5 never resets.

## 6. Technical contract

### 6.1 Stack and crates

Rust stable (≥ 1.95, currently 1.100), eframe/egui, tokio, serde/serde_json, rusqlite (bundled), `windows`, tray-icon, sha2, chrono, uuid.

| Crate | Responsibility | Depends on |
|---|---|---|
| `aq-core` | Domain types, validity table, grouping, colours, filters, sort, eligibility, urgency, recommendation, switching transitions, learning, runway, action state machines. No I/O; takes a clock. | — |
| `aq-providers` | Codex JSON-RPC client, `agy` runner, mapping, idle reads, wake commands, reset call. Timeouts, cancellation, children in a Job Object with kill-on-close. Capability matrix. | `aq-core` |
| `aq-store` | Paths, `settings.json`, `snapshot.json`, `state.db` (catalog, generations, opt-ins, target, actions, history, log), migrations, backups, path validation. | `aq-core` |
| `aq-gui` | egui dashboard, single-instance guard, refresh coordinator, tray, toasts. | all |
| `aq-cli` | `aq read`, `aq pick`, `aq plan`; later `aq wake --dry-run`. | all |
| `aq-shim` | `codex.exe` shim (v0.2). No async runtime; read-only access to `state.db`. | `aq-store` |
| `tools/fake-codex`, `tools/fake-agy` | Scripted fakes with latency distributions and fault injection. | — |

### 6.2 Δ DR-002 / NF-03 / NF-05 Refresh coordination and freshness

- **Single instance:** named mutex `Local\AI-Quota-GUI`. `aq` CLI processes only read (except `aq read --refresh`, which takes a provider read lock in `state.db`).
- **Per-unit state:** `observedAt` (last valid read), `attemptAt`, `attemptStatus` (`ok`, `timeout`, `error:<code>`, `auth`), `generation`, `values`. Provider "last success" is derived as the newest `observedAt`.
- **TTL:** a unit is `stale` when now − `observedAt` > max(2 × interval, 10 min), or when §3.4 says so.
- **Catalog revision:** every add, hide, restore, re-login, opt-in change or generation change increments `catalogRevision`. A read request carries the revision and generation it started with. A result is applied only if both still match; otherwise it is discarded and the unit is re-queued.
- **Coalescing:** at most one in-flight read per unit. Manual refresh while a provider read runs marks pending units "refresh again on completion" and does not start duplicates.
- **Concurrency:** Codex 4, Antigravity 2 (C07: ≈ 200 MB peak per `agy usage`). Per-unit timeouts: Codex 15 s, Antigravity 20 s.
- **Cadence:** manual interval 1/5/10 min. With any auto-switch opt-in: target every 1 min while its 5h < 25%, else 5 min; other units every 15 min and right after their own reset.
- Pause scheduling during confirmation, Manage and login. On exit, the Job Object stops only the children the app started.

**Measured costs (22 Dec 2026, this machine)** · Codex app-server start ≈ 0.3–0.4 s; first `account/read` 2–3 s, then ≈ 4 ms; `account/rateLimits/read` 1–2 s; ≈ 106 MB per app-server. `agy usage --json` 3.2–4.7 s, peak 195–224 MB; `agy login --status` ≈ 0.65 s. egui shell 5.4 MB exe, ≈ 93 MB working set.

### 6.3 Δ DR-009 Capability matrix

| Provider CLI | Version | Read | Idle detection | Wake | Reset | Evidence |
|---|---|---|---|---|---|---|
| `codex-cli` | 0.179.0 | yes | after V3 | after V4 | after V7 + OD-1 | Schema v2 SHA-256 `9d6e1292…3a67c`; fixtures `tests/fixtures/protocol/codex-0.179.0/` |
| `agy` | 1.6.1 | yes | after V5 | after V5 | n/a | Fixtures `tests/fixtures/protocol/agy-1.6.1/` |
| other versions | — | read-only if parsing succeeds; banner "unverified CLI version" | no | no | no | — |

Fixtures are sanitized: emails `user<N>@example.com`, ids replaced by stable fakes, no tokens. They cover initialization and notifications, both quota shapes, unknown enums, missing and invalid fields, truncated and malformed JSON, and version drift.

### 6.4 Δ DR-006 Profiles and path ownership

- `profiles\codex\<id>\g<N>\` is a `CODEX_HOME`, owned by the app; `auth.json` is written only by the Codex CLI during login and token refresh.
- `profiles\agy\<id>\g<N>\` is a `USERPROFILE` for `agy`.
- `~/.codex` is read-only to the app, except as the source of copied config. Junction targets are never written by the app.
- Ids match `^[a-z0-9-]{1,40}$`. Resolved paths must stay under the data root; reparse points other than the two managed junctions are refused.

### 6.5 Δ DR-007 CLI contract (`schemaVersion: 1`)

Every command prints exactly one UTF-8 JSON document to stdout, terminated by a newline. Errors print `{ "schemaVersion": 1, "error": { "code", "message" } }` to stderr.

| Exit | Meaning |
|---|---|
| 0 | Success |
| 1 | Internal error |
| 2 | Usage error |
| 3 | `pick`: no eligible candidate |
| 4 | `pick`: best data is stale (use `--allow-stale` to accept it) |
| 5 | Required CLI missing or unsupported version |

- **`aq read [--provider codex|antigravity] [--refresh]`** → `{ schemaVersion, generatedAt, units: [Unit] }`. Without `--refresh` it reads `snapshot.json` and `state.db`; with it, it performs a read (one provider lock; refused while the GUI holds it, so `--refresh` is for headless use).
- **`aq pick codex [--allow-stale]`** → `{ schemaVersion, generatedAt, provider, accountRef, codexHome, generation, reason, fiveHourRemaining, weeklyRemaining, urgency, observedAt, stale }`. Only managed, visible, non-Desktop, stable-identity-verified profiles whose generation directory exists. Advisory eligibility (§4.1), unfiltered. `codexHome` is meant to be passed as `CODEX_HOME`.
- **`aq plan [--provider …]`** → `{ schemaVersion, generatedAt, provider, runway: { minutesAtLeast | null, reason }, nextCandidates: [accountRef × ≤ 3], nextFiveHourReset, k: { value, samples, confident }, burn: { value, samples, confident } }`.

Unit object:

~~~json
{
  "provider": "codex", "accountRef": "Codex:acc2", "label": "acc2",
  "identity": { "stable": "verified", "email": "user2@example.com", "workspace": "Studio" },
  "plan": "team", "status": "ok", "hidden": false, "primary": "full", "group": null,
  "fiveHour": { "state": "valid", "remaining": 76.0, "resetsAt": "2027-01-15T14:20:00+07:00", "idle": "no" },
  "weekly":   { "state": "valid", "remaining": 0.0,  "resetsAt": "2027-01-19T08:00:00+07:00", "idle": "no" },
  "restrictions": { "ordinaryUsageAllowed": true, "rateLimitReachedType": null, "spendControlReached": false },
  "resetCreditsAvailable": 1, "urgency": 0.0, "eligible": { "advisory": false, "action": false, "reason": "weekly below floor" },
  "recommended": false, "observedAt": "2027-01-15T10:02:11+07:00", "attemptStatus": "ok", "stale": false
}
~~~

Golden byte-level fixtures for each command and exit code are part of the test suite.

### 6.6 Δ DR-004 / 005 / 010 Local storage

Everything lives under `%LOCALAPPDATA%\AI-Quota`:

| Path | Content |
|---|---|
| `settings.json` | UI options, interval, working hours, floors, dwell, real `codex` path. Carries `schemaVersion`. |
| `snapshot.json` | Last unit states, for instant start-up. Carries `schemaVersion`. |
| `state.db` | SQLite, WAL mode, `PRAGMA user_version`. Tables `account`, `generation`, `optin`, `shim_target`, `action`, `sample`, `log`. |
| `backups\` | `state-<from>-<to>-<timestamp>.db` written by the online backup API before migrations and restores. |
| `profiles\…` | §6.4 |
| `versions\<x.y.z>\`, `bin\` | Builds and the active one (`bin\` also holds the shim). |

**`action` table** · `id`, `kind` (`wake`, `reset`), `unit`, `identity`, `generation`, `epoch`, `idempotencyKey`, `creditId`, `state` (`pending`, `done`, `done_no_debit`, `failed`), `createdAt`, `updatedAt`, `attempts`, `lastError`, `correlationId`. Partial unique indexes: one `pending` reset per identity; one non-`failed` wake per (unit, epoch).

**`log` table (observability)** · `ts`, `correlationId`, `appVersion`, `component` (`gui`, `cli`), `event` (`read`, `switch.*`, `wake.*`, `reset.*`, `migrate`, `restore`), `unit`, `stage`, `reason`, `outcome`, `freshness`, `attempt`. Messages are sanitized: no tokens, URLs with codes, cookies or raw CLI stderr. Retention 30 days.

Single writer: the GUI. The shim and `aq` open read-only, except `aq read --refresh`.

### 6.7 Δ DR-010 Upgrade, rollback and compatibility

- Each build declares the `user_version` it writes, and the oldest it can read.
- **Upgrade:** refused while any `action` is `pending`. Backup first, migrate in one transaction, then write the new `user_version`.
- **Newer database than the build understands:** the build starts **read-only**, with a banner.
- **Rollback:** repoint `bin\` to the previous version. If its supported `user_version` is lower, restore the matching backup from `backups\`. **Δ OD-3:** after any restore, every auto-switch and wake opt-in is set to off and the shim target is cleared.
- **4.1 coexistence:** 4.1 files (`weekly4.json`, `account-manager.json`, its Antigravity folder) are never read or written. 5.x uses only the names above.
- **Shim PATH entry:** owned by the app. It is added at shim enable and removed at disable or uninstall, matched by exact path.

### 6.8 Security

Tokens, login URLs with codes, cookies and session files never appear in logs, screenshots, fixtures or packages. Profile folders get user-only ACLs. Child processes get their environment per process; machine-wide variables are never changed (the User PATH shim entry is the only exception).

## 7. Handover

Run the acceptance tests in [PLAN 5.1 candidate](PLAN-AI-Quota-5.1-candidate.md) for the phase, with screenshots of both tabs, run instructions, dependency list and rollback steps. State which tests used fakes and which were confirmed against real services, and which validation gates (V1–V9) are closed.
