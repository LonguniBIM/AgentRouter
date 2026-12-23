# RESP-20261222-05 — Planner response to Final Design Review, Round 1

**Task** TP-20261222-02 · **Responds to** `TP-20261222-02-AgentRouter-AI-Quota-5.1-Final-Design-Review-Round-1.md` (verdict REVISION_REQUIRED)
**Package status** CANDIDATE — pending round-2 review and Owner approval. No production code, approved document or ADR was changed.

## 0. Package

| Label | File | Note |
|---|---|---|
| S2 | [SPEC-AI-Quota-5.1-candidate.md](SPEC-AI-Quota-5.1-candidate.md) | Exact round-2 SPEC candidate. R2 markers show changes. |
| P2 | [PLAN-AI-Quota-5.1-candidate.md](PLAN-AI-Quota-5.1-candidate.md) | Exact round-2 PLAN candidate. |
| S1, P1 | [round1/](round1/) | Round-1 candidates, byte-identical to the hashes the reviewer pinned (`CF7CBE58…E2FE`, `2E992B8B…E1C8`). |
| C | [CR-20261222-04…](CR-20261222-04-AI-Quota-5.0-Counter-Review.md) | Unchanged. |
| E | [evidence/](evidence/README.md) | **New.** Answers "no raw schema, schema digest, sanitized fixtures or probe transcripts were supplied". |

SHA-256 values for S2, P2 and this file are in §5. The 5.0 SPEC/PLAN hashes are unchanged (`4A6E9D7D…3FF`, `B90AA703…4B76`).

### Evidence added (read-only, 22 Dec 2026, no quota spent)

- **C01–C03.** Codex 0.179.0 app-server schema bundle `codex_app_server_protocol.v2.schemas.json`, SHA-256 `9d6e1292…3a67c`. Regenerated twice with identical bytes. Verbatim excerpt of 14 definitions.
- **C04.** Redacted `account/read` + `rateLimits/read` transcript, with the probe script.
- **C05.** A fixed `resetsAt` across three reads of an active window. One earlier idle observation, where `resetsAt` slid by 13 s over about 13 s. This is **one** observation; V3 still requires ≥ 3.
- **C06.** `codex` resolution order for PowerShell 7, `where.exe` and Python. The desktop `codex.exe` 0.179.0 is only in User PATH; the npm `codex` is 0.170.0.
- **C07.** `agy usage --json`: 5 runs of 3.1–3.8 s with peak working set 198–235 MB, plus a sanitized response.
- **C08b — correction to my own earlier report.** `agy` was 1.6.1 at 12:39 UTC and 1.6.2 at 15:58 UTC; I did not update it. The weekly-only response (12:41) and the four-bucket responses had **different weekly reset times**, so they were most likely different accounts. The weekly-only shape cannot be attributed to version or plan. This supports DR-001's "no inference from history".

Not supplied: golden byte-level fixtures (V1, M2 exit) and any live wake/reset result (outside authorization).

## 1. Dispositions and amended clauses

| ID | Disposition | Amended clauses (S2 / P2) | Tests |
|---|---|---|---|
| **DR-001** | **ACCEPT** | S2 §3.1: Codex declares both windows for every account. S2 §3.2: Antigravity declared windows = windows present in the **current** response only. No inference from earlier reads, the cache or the plan. A vanished window is `absent`, with an informational `not reported` note. S2 §3.4: the restriction table gets a third column, Reset. S2 §4.1: **reset-eligible** is a separate predicate (identity, managed, fresh, version, `availableCount > 0`, no open intent), independent of floors, `rateLimitReachedType`, spend cap and usage permission. | P2 T05 (weekly-only, vanished 5h, plan change, clean start = no history), T37 (exhausted + rate-limited + credits → reset-eligible), T04 (usage null) |
| **DR-002** | **ACCEPT** | S2 §3.5: one freshness rule. Any failed attempt → stale **immediately**. `TTL_u = 2 × interval_u + timeout_u`, from the unit's current cadence: 15-min cadence → 30m20s, so a healthy cycle is never stale. Snapshot units are stale until read. S2 §6.2: the writer lock is `state.lock` in the data root, opened with exclusive sharing and held for the process lifetime. The OS releases it on exit or crash, so no reclaim protocol is needed, and it covers every session that uses the same root. Headless `aq read --refresh` → exit 6 when held. | P2 T13a/b/c (timeout, malformed, auth), T45a (4 h healthy cadence, timeout then success, snapshot start), T45b (contention, GUI crash then CLI) |
| **DR-003** | **ACCEPT** | S2 §4.3: `shim_target` carries `stableIdentity`, `generation`, `catalogRevision` and `validUntil = decidedAt + 30 min`. It is renewed at least every 5 min while T stays eligible; a stale T is not renewed. Precedence table, top-down: revoked → hard block (**usage null is now a hard block** for routing) → stale → low after dwell → low within dwell (keep) → keep. One read-only transaction checks the six conditions; any failure → pass-through. The shim stays read-only. | P2 T33 (rows 1–6), T46 (each invalidation, GUI closed 31 min, re-login during launch), T39 |
| **DR-004** | **ADAPT** — the reviewer's second option | S2 §5.8: **no automatic replay**. `resetReplaySupported = false` for every version (S2 §6.3), until the provider documents retention. Confirmation is bound to the observed snapshot S. A fresh read **revalidates S before the first dispatch**; any difference → `aborted` and re-confirm. Dispatch once. Terminal status comes only from this call's response; credit counts and window changes are never used. Ambiguity → `quarantined`: resets for that identity are blocked, a banner shows, and **Reconcile** records the user's choice. A partial unique index covers `claimed`/`dispatched`/`quarantined`. A new intent after a terminal row needs a fresh read taken after completion and a new confirmation. | P2 V7 (dedupe on/off, re-redeem allowed/refused, missing creditId, accept-then-drop, crash before/after, unrelated credit change, rollover, late second confirmation, concurrent recovery): ≤ 1 dispatch per intent, ≤ 1 debit, 0 when nothing was accepted. T20, T21 |
| **DR-005** | **ADAPT** | S2 F12 and §5.6. **One key in prose and DDL:** immutable unique (`unit`, `wake_slot`) on every wake row, whatever its state. A slot is the local date + 5-hour slot index. Failed and unknown rows use up the slot. Both reads and the dispatch are bound to one generation; a change aborts. Eligibility, opt-in, hours and freshness are re-checked after the claim and before dispatch. Restart: `claimed` → `aborted`; `dispatched` → re-read once → `done`/`unknown`; never a retry in the slot. Keep-awake is removed (OD-5). `Claude & GPT` wake is not offered (OD-2). | P2 T34 (restart after `claimed`/`dispatched`, lost response, failure then restart, slot and day boundaries, two contending processes), T35 |
| **DR-006** | **ACCEPT** | S2 §5.4: promoted generations are **never deleted automatically**. At start-up only unpromoted directories are removed. S2 §5.9: manual **Clean up old logins** deletes only generations not referenced by the target, by non-terminal actions or by the newest backup, and refuses while `codex.exe`/`agy.exe` runs. S2 §5.7 + P2 V6a/V6b: ambient resolution is gated **separately** from forwarding. `aq run codex` is the bounded fallback on any host failing V6a. | P2 T17, T40, T47 (g1 kept across g2/g3 and restart, staged g4, pending reset on g2, Clean up with/without `codex.exe`), T41 |
| **DR-007** | **ACCEPT** | S2 §6.5. Success: exactly one JSON document on stdout. Failure: **empty stdout**, one JSON error on stderr. `--json` is a documented no-op on every command. **`--allow-stale` is removed**, so there is no second eligibility calculation: exit 4 means "a candidate exists only with stale data; nothing returned". `aq read` lists unsupported-version units with `cliSupported:false`. Exit 5 applies only to `pick` when the best profile's version is unsupported. `pick` covers managed, fresh, supported profiles only (never Desktop or external). Its `validUntil` is advisory. Path lifetime: the directory is never auto-deleted (DR-006), so a started process is never invalidated. New exits 6 (lock) and 7 (newer DB). | P2 T30a/b/c (every exit, stale-only, hidden/external/Desktop, unsupported version, generation change after pick), T43 |
| **DR-008** | **ACCEPT** | S2 F05/§4.4: "estimate at the learned pace, not a lower bound", shown as `≈`. `minutesAtLeast` becomes `estimateMinutes` with `basis`. Runway = **Σ usable_u / burn_u**, per unit before summing; any unlearned unit → `unknown (learning n/8)`; weekly-only → `unknown (no 5h window)`. S2 §4.2: total order — band → other urgency → urgency `none`, each by 5h then id. Missing or past weekly reset → urgency `none`. "Next three" = ranks 1–3 or fewer. | P2 T42, T49 (all `none`, < 3 candidates, missing reset, different burns 10 vs 40/h, unlearned unit, weekly-only). V8 keeps the strict comparison; **no waste margin** requested. |
| **DR-009** | RESOLVED (no change) | S2 §6.3 is now keyed by observed version, with the evidence column filled from E. | V1 |
| **DR-010** | **ADAPT** | S2 §6.7. **Within 5.x, schema changes are additive only** (minor bump), and every 5.x build opens the same major. So rollback needs no restore and never erases later intents, generations or opt-outs. One **activation procedure** for install, upgrade and rollback: quiesce + writer lock → journal `in_progress` → suspend automation, clear target and turn off all opt-ins (OD-3, same- and cross-schema) → refuse if any action is non-terminal → back up → migrate if needed → atomic junction rename → done. Every step is idempotent and resumes from the journal. Disaster restore is separate and manual: it suspends automation and marks intents missing from the restored DB `quarantined`. A newer major → GUI read-only, CLI exit 7, shim pass-through. | P2 T24, T43, T48 (failure after each step + restart, gate refusal, same-major and cross-major rollback, restore with a later `done` reset) |
| **DR-011** | **ACCEPT** | V2 fail rule: **release held**; no ASCII fallback without an Owner scope change (S2 §2, P2 V2). Seam tests `a` sit in M1, because the coordinator machine is now in `aq-core`; integration tests `b`/`c` sit in M2/M4 (P2 §2). V9: fixed seed, latency distributions, N, and definitions of *first*, *makespan* and *flat* (RSS ≤ 5%, handles ≤ 4, 0 orphans over cycles 5–30). V3 now also requires positive idle recognition. | P2 T06b, T08, T13a–c, T38a/b, V9 |
| **DR-NEW-001** | **ACCEPT** | S2 F08/F15, §5.1–5.3, §6.4. **Discover:** at start-up, read-only discovery of `~/.codex` and the real `USERPROFILE` `agy` login as `Desktop` cards. **Register existing profile:** the user picks an already-authorized folder (4.1 `accN`, `~/.codex-runtime/<role>`, an `agy` user folder); the app checks it is a real directory and not a reparse point, does one verified read, rejects duplicates, and stores an **external** reference. The app never writes, moves or copies it. External profiles are advisory only. **Add** (managed `g1`, official login) moves to v0.1 (OD-6). Corrupt `state.db` → renamed, recreated, banner. New milestone M4b. | P2 T44 (clean install, no defaults, both defaults, 3 Codex + 2 `agy` registrations, 4 failure reasons, duplicate, corrupt catalog, unchanged file hashes), T15 |

## 2. Owner decisions (scope changes are listed, never silent)

| OD | Question | Planner recommendation | Effect if declined |
|---|---|---|---|
| OD-1 | Enable manual Codex reset in v0.3 **without replay**, quarantining ambiguity for manual reconciliation? | Yes, after V7 passes on fakes | Reset stays out of v0.3 |
| OD-2 | Leave `Claude & GPT` wake out entirely until it has its own contract and gate? | Yes | Needs a new design change |
| OD-3 | Turn off every auto-switch/wake opt-in and clear the target on **every** activation (install, upgrade, rollback, restore)? | Yes | The activation procedure would need a revalidation step instead |
| OD-4 | One `state.db` instead of the 5.0 file names? | Yes | Cross-file consistency rules needed |
| **OD-5 (new) — APPROVED by the Owner, 22 Dec 2026** | **Remove 5.0's optional "keep awake"** (wake again after each reset while the app runs)? | Yes, smallest path. The 5-hour slot key still lets a later app start wake an idle window. | Re-add as a slot-keyed background trigger, plus tests |
| **OD-6 (new) — APPROVED by the Owner, 22 Dec 2026** | **Move "Add account" (managed profile, official login) from v0.2 to v0.1**, alongside Discover and Register? | Yes. 4.1 bundles are not on this machine, so Register alone may leave v0.1 with few accounts. | v0.1 = Discover + Register only; Add stays in v0.2; M4b shrinks by ~1 day |

Owner intent recorded for round 2: OD-5 and OD-6 approved (scope change: keep-awake removed; Add account, Discover and Register in v0.1). OD-1 to OD-4 remain open.

Change compared with round 1: the wake key changes from "per local day" (S1) to **"per 5-hour slot"** (S2). This restores the 5.0 intent "on every app start" while keeping one attempt per window.

## 3. Features explicitly disabled until provider guarantees exist

- Automatic replay of an ambiguous reset (`resetReplaySupported = false`).
- Wake for the `Claude & GPT` group.
- Each wake and shim capability per version, until its gate passes (S2 §6.3).
- Shim on any host failing V6a; those hosts use `aq run codex`.
- npm `codex` 0.170.0: never wrapped, read-only.

## 4. Remaining risks I could not close

- **External profiles.** CLIs may refresh tokens inside a registered folder when the app reads it; this is the same as the user running the CLI there. T44 asserts "unchanged" only with fakes.
- **Writer lock across sessions.** It assumes one data root per Windows user. Two users on one machine have separate roots, and that case is out of scope.
- **Shim validity horizon.** The 30-minute `validUntil` lets a launch use a target up to 30 min after the GUI closes. Values were fresh when decided, and hard blocks are re-evaluated only while the GUI runs.
- **Evidence scope.** One machine and one account per provider. These are observations, not vendor guarantees.

## 5. Hashes (SHA-256)

| File | SHA-256 |
|---|---|
| S2 SPEC-AI-Quota-5.1-candidate.md | `3E178856C94DC05911B832CCE2749EA81EABED264745AF620B2F13C7281460FE` |
| P2 PLAN-AI-Quota-5.1-candidate.md | `D7254B49C8B94D3E12D864FA2F0B026C10FC50B495811F88984AC43C1645E23E` |

This response file's own hash is given in the handoff message, since it cannot contain itself.
