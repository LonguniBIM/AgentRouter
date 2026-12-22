# AI Quota 5.0 — Product and Technical Specification

**Goal** · A Windows app, written in Rust, for one person who uses many Codex and Antigravity accounts. It shows the 5-hour and weekly quota of every account, recommends which account to use next, and — only for accounts the user opts in — switches the Codex CLI to that account and wakes idle 5-hour windows. The UI is in English.

**Baseline** · This replaces AI Quota Weekly 4.1 ([SPEC 4.1](SPEC-AI-Quota-4.1.md), [PLAN 4.1](PLAN-AI-Quota-4.1.md)). 4.1 was C# WinForms over PowerShell scripts. 5.0 talks to the official CLIs directly and keeps no PowerShell layer. Decisions are recorded in [docs/adr](docs/adr). The delivery plan and acceptance tests are in [PLAN 5.0](PLAN-AI-Quota-5.0.md).

**Release phases** · v0.1 is read-only. v0.2 adds account management, the Codex shim, auto-switch and wake-up. v0.3 adds the Codex reset. Each requirement below names the phase that delivers it.

## 1. Outcomes

| ID | Situation | Observable result | Phase |
|---|---|---|---|
| F01 | Open the app | Last good snapshot shows at once, marked stale. Both providers refresh independently; whichever finishes first is shown first. No browser opens. | v0.1 |
| F02 | Many accounts | Codex and Antigravity tabs with card counts. One Antigravity card per email; each model group is a section of that card. | v0.1 |
| F03 | Which account is the default login | Cyan border and `PRIMARY APP` only on a full identity match (email and workspace for Codex). Email-only match shows `EMAIL APP`. | v0.1 |
| F04 | Which account to use next | Exactly one `RECOMMENDED` badge per tab, chosen by the rotation rule (§4), with a tooltip that explains the choice. | v0.1 |
| F05 | How long can I keep working | Header line per tab: runway estimate, next 5h reset, planned rotation order. Shows `learning…` until enough history exists. | v0.1 |
| F06 | Find an account | Instant search, filters, sort, pin, copy email, rename. | v0.1 |
| F07 | Other tools need the recommendation | `aq read`, `aq pick`, `aq plan` print JSON for scripts such as the review harness. | v0.1 |
| F08 | Add an account | Official interactive login into a new isolated profile, then identity read-back. Never changes the default login. | v0.2 |
| F09 | A session is broken or N/A | Re-login into a temp profile; replace the old profile only after the identity matches. Wrong email or workspace keeps the old profile. | v0.2 |
| F10 | Tidy the board | Hide with confirmation, find in Manage, restore. Credentials are never deleted. | v0.2 |
| F11 | Codex 5h nearly used up | For opted-in accounts the next `codex` launch uses the recommended account. A run already in progress is not switched. | v0.2 |
| F12 | Idle 5h windows | For opted-in accounts, on app start within working hours, idle 5h windows get one minimal request so their reset clock starts. | v0.2 |
| F13 | Codex reset credit available | Request a reset with confirmation and an idempotency key; repeated clicks never spend a second credit. | v0.3 |
| F14 | A provider is down | Keep existing data marked stale, warn, never blank the other provider. | v0.1 |

**Out of scope** · Writing into the Antigravity app's own login store. A shim for the `agy` CLI. Resuming an interrupted Codex run under another account. Automatic use of reset credits. Bypassing sign-in verification. Signing out the whole machine. Deleting credentials. Syncing accounts to any server.

**Risk accepted by the user** · Rotating several accounts and sending automated wake-up requests may conflict with provider terms. Auto-switch and wake-up are therefore off by default, enabled per account, and every switch or wake-up is written to a local action log. Use only accounts you are entitled to use.

## 2. Screens and interaction

The layout follows 4.1 (header, tab row, filter row, card grid, footer), in English.

| Area | Content |
|---|---|
| Header | Logo, visible card count, low-quota count, error/N/A count, colour legend. Right side: the recommended account with its 5h and weekly values. |
| Rotation line | Per tab: `Runway ≈ 6h20 · next 5h reset 21:40 (acc3) · order: acc3 → acc7 → acc1`. Hover shows the learned k, burn rate and their confidence. |
| Tab row | Codex and Antigravity with counts before filtering. Right side: Add (v0.2), Manage (v0.2), Refresh. Antigravity tab adds a model-group toggle: `Gemini` / `Claude & GPT`. |
| Filter row | Search box, filter, sort, auto-refresh switch, interval 1/5/10 minutes (default 5). |
| Grid | Dark background, rounded cards, vertical scroll. Each row is as tall as its tallest card. Scroll position is kept on refresh. |
| Footer | Last successful read per tab in local time, countdown or `off`, warning if the last read failed. |
| Tray | Icon with the recommended account in its tooltip. Optional toast when the recommendation changes or an auto-switch happens. |

**Sizes at 100% scale** · Default window about 958 × 824, limited to the usable screen height. Minimum 650 × 520. Horizontal margin 17, column gap 12, row gap 10. Columns = floor((card area width + 10) / 282), clamped to 1–4 and to the card count, after subtracting the scrollbar width. With enough cards, widths 650, 958 and 1250 give 2, 3 and 4 columns. Must stay usable at 125% and 150% Windows scaling.

**Font** · Load Segoe UI from `C:\Windows\Fonts` at start-up. egui's built-in font has no Vietnamese glyphs, and user-supplied nicknames may contain them.

### Card

- Line 1: nickname, `•••` menu, and the label `accN`, `AG N` or `Desktop`. Line 2: email and plan. Name priority: saved nickname, provider display name, part before `@`, label. Long text is truncated with a tooltip.
- Left: 5h ring with the percentage inside. Right: large weekly percentage and bar. Each window shows its reset as `dd/MM HH:mm`, or `—` when unknown, or `idle` when the window has not started.
- Codex card height about 168 px. Antigravity: about 91 + 102 × number of groups. Groups never add their percentages together.
- Background moves continuously from red through amber to green by weekly remaining. Neutral background when data is stale or any group lacks a weekly value.
- Metric colour by its own remaining value: red ≤ 15%, amber > 15% to 40%, green > 40%, grey for N/A. Always show the number or text next to the colour.
- Borders: cyan for `PRIMARY APP`; a separate accent for the account the Codex shim currently targets (v0.2). The `RECOMMENDED` badge sits in the card's top-right corner.
- Footer: status text. Spend cap and rate limit are different states; a restriction never turns weekly into 0.
- `•••` or right-click: pin, copy email, re-login, hide, rename, manage all, and (v0.2) `Auto-switch` and `Wake-up` toggles. F2 renames; empty restores the default. Maximum 60 characters.

### Search, filter, sort

Order: provider → drop hidden cards → group Antigravity rows → search and filter → sort → pinned cards first, keeping their relative order. Tab counts are taken before search and filter. Header statistics and the recommendation are taken after filtering.

| Option | Rule |
|---|---|
| Search | Case-insensitive substring on name, email, label, workspace, plan. |
| Pinned / Primary | Pinned ids / the most recently verified default login that is still fresh. |
| Error / N/A | A group lacks a declared window, a read failed, or re-login is needed. |
| ≤ 15% | At least one known window ≤ 15%, including 0. May overlap Error / N/A. |
| Reset available | Codex only, fresh data, managed profile, `availableCount > 0`. |
| Healthy | OK status, fresh and complete data, every window > 15%. |
| Sort | Default (account order), 5h desc, weekly desc, weekly asc, next reset, name A–Z. N/A sorts last. "Next reset" takes the nearest future reset across all groups. |

Shortcuts: Ctrl+F search, Esc clears search and filter, Ctrl+Tab switches provider, F5 re-reads both providers (never resets). Switching tab clears search and filter. Tab, pins, order, auto-refresh and interval persist. "No results", "not signed in", "loading" and "read failed" must look different.

## 3. Identity and quota rules

### Codex

- **Source** · `codex app-server` over JSON-RPC 2.0 on stdio, with `CODEX_HOME` set to the profile. Handshake: `initialize` with `clientInfo`, then the `initialized` notification. Then `account/read` (`refreshToken: false`) and `account/rateLimits/read`.
- **Identity** · `account.email`, `account.workspaceName`, `account.planType`, `userId`. Managed profile key `Codex:<id>`. The default login is read from `~/.codex` the same way. Full match on email and workspace gives `PRIMARY APP`; email only gives `EMAIL APP`. Two workspaces with the same email are never merged. If no managed profile matches the default login, a read-only `Codex:Desktop` card may represent it; it is never reset or written to.
- **Quota** · Use `rateLimitsByLimitId.codex`, else `rateLimits`. `primary` is the 5h window and `secondary` the weekly window, confirmed by `windowDurationMins` (300 and 10080) rather than by position. Remaining = 100 − `usedPercent`. `resetsAt` is epoch seconds.
- **Status** · `rateLimitReachedType` (enum such as `rate_limit_reached`, `workspace_member_usage_limit_reached`), `spendControlReached`, `ordinaryUsageAllowed` (null means unknown, never "allowed"), `rateLimitResetCredits.availableCount`.
- **Idle 5h window** · `usedPercent == 0` and `resetsAt` is within 2 minutes of now + `windowDurationMins`, and moves forward between reads. Once used, `resetsAt` is fixed.

### Antigravity

- **Source** · `agy usage --json` and `agy login --status`, with `USERPROFILE` set to the profile directory. `GEMINI_CLI_HOME` and similar variables do not isolate `agy`; only `USERPROFILE` does.
- **Identity** · Email from `agy login --status`, normalized by trimming and lower-casing. Key `Antigravity:agy-<SHA-256 of normalized email>`. Deduplicate by key before grouping; prefer the profile that most recently re-logged in successfully. The primary mark follows the default login's email.
- **Quota** · `command.data.groups[]`; each group has `name` and `buckets[]` with `id` (e.g. `gemini-5h`, `gemini-weekly`, `3p-5h`, `3p-weekly`), `window` (`5h` or `weekly`), `remaining_fraction` (0–1), optional `reset_time` (ISO-8601 UTC) and optional `description`. A group declares the windows it returns; some plans return only `weekly`. Unknown window values are shown but not used for rotation.
- **Idle 5h window** · A `5h` bucket with `remaining_fraction == 1` and no `reset_time`.

### Normalization

Inputs become "percent remaining", 0–100, converted once in the provider adapter. Null, missing, empty object or wrong type become N/A for that field only; one bad field never drops the list. 0 means truly exhausted. If a whole response is malformed, keep the previous good read and report the error. Display at most one decimal.

## 4. Rotation, recommendation and runway

These rules live in `aq-core` as pure functions of (snapshots, history, clock, settings).

**Unit** · A rotation unit is an account for Codex, and an (account, model group) for Antigravity. The Antigravity tab recommends for the model group selected by the toggle.

**Eligible** · Fresh data; not in error; no `rateLimitReachedType`; `ordinaryUsageAllowed` not false; 5h remaining > `switch_floor` (default 10%) when the unit has a 5h window; weekly remaining > `weekly_floor` (default 3%).

**Weekly urgency** · `urgency = weekly_remaining_percent / max(hours_until_weekly_reset, 0.25)`. A unit whose weekly quota is large and resets soon is the most perishable.

**Recommendation** · Among eligible units, the highest urgency; when urgencies are within 5% of each other, the larger 5h remaining wins; then display order. No eligible unit gives a "no candidate" message. This replaces the 4.1 score `0.75 × 5h + 0.25 × weekly`, which in simulation caused 80–195 switches per day when used for switching.

**Switching (v0.2, opted-in Codex accounts only)** · The shim keeps the current target until its 5h remaining ≤ `switch_floor`, or it is blocked (rate limit reached, usage not allowed, weekly ≤ `weekly_floor`). Then it moves to the recommendation. After a switch it stays at least `min_dwell` (default 15 min) unless the target becomes blocked. Every switch is logged with the reason.

**Learning** · Every successful read is stored. From consecutive samples of the same window the app learns, per unit:
- `k` = weekly percent consumed per 100% of 5h consumed (median over the last 30 days);
- `burn` = 5h percent consumed per active hour (exponentially weighted).
Each comes with a sample count; below a minimum the UI shows `learning…`.

**Runway** · For each eligible unit, usable 5h = min(5h remaining, weekly remaining × 100 / k). Runway = Σ usable 5h / burn, capped by resets that will refill units during the horizon. The planned order is the sequence the switching rule would take. Recompute after each refresh and whenever accounts are added, hidden or restored. Warn when runway is shorter than the time until the next 5h reset.

**Example** · A has weekly 40% resetting in 6 h (urgency 6.7%/h) and 5h 80%. B has weekly 70% resetting in 120 h (0.6%/h) and 5h 100%. Recommend A.

## 5. State-changing flows

1. **Add (v0.2)** · Create an isolated profile, run the official interactive login only when the user clicks, read the identity back. If an Antigravity email already exists, go to its card or explain how to restore the hidden one. If verification is required, show guidance and let the user finish. Distinguish cancel, timeout, busy port and network error where the CLI reports it.
2. **Re-login (v0.2)** · Pick the exact account. If a Codex profile has no known email, ask for the expected one. Log into a temp profile. Verify email, Codex workspace when known, Antigravity key, and that the default login did not change. Only then atomically replace the profile's `auth.json` (Codex, with backup) or mark the new Antigravity profile preferred. Keep nickname and settings. A `Desktop` card produces a new managed profile and never writes to `~/.codex`.
3. **Hide and restore (v0.2)** · Confirmation says it only hides. Hidden ids persist. Manage lists broken and hidden accounts with search and a "hidden only" option. Restore removes the id and re-reads.
4. **Wake-up (v0.2)** · On app start, only inside the configured working hours (default 07–23), for each opted-in unit whose 5h window is idle and whose weekly remaining ≥ 5%:
   - Codex: `codex exec` in an empty temp directory with read-only sandbox, the cheapest model listed by the app-server and the lowest reasoning effort, prompt `Reply OK`.
   - Antigravity: `agy -p "OK" --sandbox --mode plan` with a light Gemini model. This wakes only the Gemini group. The `Claude & GPT` group has a separate per-account toggle because waking it costs that group's quota.
   - Optional "keep awake": during working hours, wake again right after each 5h reset.
   - Re-read the unit afterwards; log the result. If the user also runs the Antigravity Cockpit extension, its Auto Wake-up should be turned off to avoid double pings.
5. **Codex shim (v0.2)** · `codex.exe` placed first on the user PATH:
   - If `CODEX_HOME` is already set, or `AQ_BYPASS=1`, run the real `codex` unchanged.
   - Otherwise read the current target from the state store. If auto-switch is off for every account or the store is unreadable, run the real `codex` unchanged.
   - Before launch, copy `config.toml` and `AGENTS.md` from `~/.codex` into the target profile; `skills/` and `rules/` are junctions to `~/.codex`. Each profile keeps its own `auth.json` and databases.
   - Find the real `codex` by scanning PATH and skipping the shim's own directory. Pass arguments, stdin, stdout, stderr and exit code through unchanged.
   - A run already in progress keeps its account. If it hits the limit, the run is lost; the next launch uses the new target.
6. **Codex reset (v0.3)** · Managed profiles only, fresh data, not busy, `availableCount > 0` or a pending request. Confirmation defaults to No and names the account and the cost (one credit). Call `account/rateLimitResetCredit/consume` with a new UUID `idempotencyKey`; if the outcome is unknown, retry with the same key, never a new one. Re-read afterwards. F5 never resets.

## 6. Technical contract

**Stack** · Rust stable (≥ 1.95, currently 1.100), eframe/egui, tokio, serde/serde_json, rusqlite (bundled), `windows` crate, tray-icon, sha2, chrono.

| Crate | Responsibility | Depends on |
|---|---|---|
| `aq-core` | Domain types, normalization, grouping, colours, filters, sort, eligibility, urgency, recommendation, switching state machine, learning, runway. No I/O; takes a clock. | — |
| `aq-providers` | Codex app-server JSON-RPC client, `agy` runner, mapping to domain rows, idle-window detection, wake-up commands. Process timeouts and cancellation; children in a Job Object with kill-on-close. | `aq-core` |
| `aq-store` | Paths, settings, account catalog (hidden, known, preferred, nicknames, opt-ins), snapshot cache, SQLite history, action log. UTF-8, lock + temp file + atomic replace. | `aq-core` |
| `aq-gui` | egui dashboard, cards, menus, tray, toasts, refresh coordinator. | all |
| `aq-cli` | `aq read`, `aq pick`, `aq plan`, later `aq wake`, `aq switch`. JSON on stdout. | all |
| `aq-shim` | The `codex.exe` shim (v0.2). Small, no GUI, no async runtime. | `aq-store` |
| `tools/fake-codex`, `tools/fake-agy` | Scripted fakes of the two CLIs for tests. | — |

**Refresh coordination** · Providers read asynchronously and never block the UI thread. Each provider has its own last-success time and status. No overlapping reads of the same provider; per-account timeouts (Codex 15 s, Antigravity 20 s) so one slow account never holds the rest; results stream to the UI one account at a time. Concurrency limit 4 per provider. Pause scheduling during confirmation, manage and login. On exit, only children the app started are stopped.

**Cadence** · Manual interval 1/5/10 min (default 5). When auto-switch is on for any account: the current target every 1 min while its 5h < 25%, else 5 min; other accounts every 15 min and right after their own reset time.

**Measured costs (this machine, 22 Dec 2026)** · Codex app-server start ≈ 0.3–0.4 s; first `account/read` 2–3 s, then cached (≈ 4 ms); `account/rateLimits/read` 1–2 s per call (network); ≈ 106 MB RAM per app-server process, so processes are not kept warm. `agy usage --json` ≈ 3.8 s; `agy login --status` ≈ 0.65 s. egui spike: 5.4 MB exe, ≈ 95 MB working set, ≈ 0 idle CPU.

**CLI output** · `aq read --json` prints one JSON object per unit. `aq pick codex --json` prints `{ "provider", "accountRef", "codexHome", "reason", "fiveHourRemaining", "weeklyRemaining", "urgency", "stale" }`. `aq plan --json` prints the runway, the order and the learned parameters. Every document carries `"schemaVersion": 1`. Errors go to stderr as `{ "code", "message" }` with a non-zero exit code; raw CLI stderr is never shown to the user.

Example normalized unit:

~~~json
{
  "schemaVersion": 1,
  "provider": "codex", "accountRef": "Codex:acc2", "label": "acc2",
  "email": "demo@example.com", "workspace": "Studio", "plan": "team",
  "status": "ok", "hidden": false, "primary": "full", "group": null,
  "fiveHour": { "remaining": 76.0, "resetsAt": "2027-01-15T14:20:00+07:00", "idle": false },
  "weekly":   { "remaining": 0.0,  "resetsAt": "2027-01-19T08:00:00+07:00", "idle": false },
  "ordinaryUsageAllowed": true, "rateLimitReachedType": null, "spendControlReached": false,
  "resetCreditsAvailable": 1, "urgency": 0.0, "recommended": false, "fetchedAt": "2027-01-15T10:02:11+07:00"
}
~~~

**Local storage** · Everything under `%LOCALAPPDATA%\AI-Quota`:

| Path | Content |
|---|---|
| `settings.json` | UI options, interval, working hours, floors, dwell. |
| `accounts.json` | Catalog: ids, labels, hidden, preferred, nicknames, auto-switch and wake-up opt-ins, shim target. |
| `snapshot.json` | Last good read per provider, for instant start-up. |
| `history.db` | SQLite samples (30-day retention) and the action log. |
| `profiles\codex\<id>\` | `CODEX_HOME` per managed Codex account. |
| `profiles\agy\<id>\` | `USERPROFILE` per managed Antigravity account. |
| `versions\<x.y.z>\`, `bin\` | Installed builds and the active one. |

Accept only valid ids inside these folders; refuse paths that redirect outside them. Child processes get their environment per process; machine-wide variables are never changed (the user PATH entry for the shim is the one exception, added and removed by the app). Tokens, login URLs with codes, cookies and session files never appear in logs, screenshots or release packages. Profile folders hold credentials and get user-only ACLs.

## 7. Handover

Run the acceptance tests in [PLAN 5.0](PLAN-AI-Quota-5.0.md) for the phase, with screenshots of both tabs, run instructions, dependency list and rollback steps. State which tests used fakes and which were confirmed against real services.
