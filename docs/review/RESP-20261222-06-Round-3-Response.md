# RESP-20261222-06 — Planner response to Final Design Review, Round 2

**Task** TP-20261222-02 · **Responds to** `TP-20261222-02-AgentRouter-AI-Quota-5.1-Final-Design-Review-Round-2.md` (verdict REVISION_REQUIRED, 2/3 rounds used)
**Package status** CANDIDATE, round 3. No production code, approved document or ADR was changed. No new feature was added and no live experiment was run.

## 0. Package

| Label | File |
|---|---|
| S3 | [SPEC-AI-Quota-5.1-candidate.md](SPEC-AI-Quota-5.1-candidate.md). Exact amended SPEC; **R3** marks this round. |
| P3 | [PLAN-AI-Quota-5.1-candidate.md](PLAN-AI-Quota-5.1-candidate.md). Exact amended PLAN. |
| S2, P2 | [round2/](round2/). Byte-identical to the hashes the reviewer pinned (`3E178856…60FE`, `D7254B49…E23E`). |
| R2, E2 | [RESP-20261222-05](RESP-20261222-05-Round-2-Response.md) and [evidence/](evidence/README.md), unchanged. |

Hashes of S3 and P3 are in §4.

The order of work follows the reviewer's suggestion:
1. Shared freshness and activation (DR-007, DR-010).
2. Routing and profile lifetime bound to them (DR-003, DR-006).
3. Wake and reset recovery (DR-005, DR-004).

## 1. Dispositions for the six open findings

| ID | Disposition | Amended clauses (S3) | Acceptance (P3) |
|---|---|---|---|
| **DR-007** | **ACCEPT** | §3.5 now has **one freshness rule for every process**. Every attempt, by the GUI or by a headless `aq read --refresh`, is **published** to `unit_state`. The published fields are `observedAt`, `attemptAt`, `attemptStatus`, `ttlSeconds`, `generation`, `catalogRevision`, `cliVersion`, `binaryId` and `producerEpoch`. A reader is fresh only when all of these hold: every field is present; the latest attempt is ok; it is within the published TTL; it is not dated more than 60 s ahead; generation and revision are current; there is no past reset; and `recovery_state` is ok. The per-process "read in this run" condition is deleted. §6.2 says `read --refresh` publishes. §6.5 defines `pick` precedence: fresh and supported → 0, skipping unsupported; fresh but all unsupported → 5; stale-only → 4; none → 3; activation or recovery not ok → 7. `aq run codex` and `aq activate` are **exempt** from the JSON and exit-code contract: `run` is transparent and returns the child's exit code, or 127 with an `aq:` line when the CLI is missing. `freshUntil` replaces `validUntil` in `pick` output. | T50a (second reader 3 s later, missing field, future timestamp, generation change), T50b (separate process after GUI refresh, after headless publication, after a failed attempt, after TTL), T30a, T30b (mixed supported/unsupported and stale cases, activation), T29, V6b |
| **DR-010** | **ADAPT** | §6.7 is rewritten. **Fail-closed gates** that every process honours: journal absent or `done`, `recovery_state == ok`, and `automation_suspended == 0`. The **journal is written first**, so the shim passes through between the journal write and the DB suspension. **Writer-minor rule:** `meta.min_writer_minor` is raised by any minor that changes an action invariant. Older builds below it open read-only, and invariants are DB constraints. **Activation:** journal → quiesce with timeout (`blocked` if the lock is not obtained) → suspend → action gate (`blocked` mode in the GUI allows only restart rules and Acknowledge) → WAL checkpoint and verified backup → migrate → atomic junction rename → done; restart-safe from the journal. **Recovery (state loss)** replaces the silent recreate of §5.1. The DB, WAL and SHM files are moved aside together. The user chooses: restore with **merge-forward** from the lost DB (missing rows copied unchanged, later `updatedAt` wins, `dispatched` → `quarantined`), or start empty. With incomplete history, reset is withheld and every wake gate is set to now + 5 h 10 min after an explicit acknowledgment. Opt-ins are never re-authorized. Disaster restore no longer exists as a separate path. | T24 (old writer vs a new constraint; `min_writer_minor`), T43, T48 (failure after each step 1–8, shim between step 1 and step 3, blocked mode, quiesce timeout, WAL), T51 (missing/corrupt DB, merge-forward keeps a later `done` and quarantines a later `dispatched`, start empty) |
| **DR-003** | **ACCEPT** | §4.3 splits `lastSwitchedAt` (changes only on a target change; dwell counts from it) from `renewedAt`/`validUntil`. Precedence: revoked → **not fresh** (any failed latest attempt, including auth or provider) → hard block, **including 5h == 0** → low after dwell → low within dwell, only when 0 < 5h ≤ floor → keep. While the GUI runs, a stale or exhausted target is replaced or cleared at the next decision. The shim snapshot adds: journal/recovery/suspend gates, `renewedAt` sanity, the target's **published `unit_state` fresh with 5h > 0** (so a closed GUI cannot extend use past TTL), and a `binaryId` match. The **launch decision point** is the commit of the read transaction; a spawned child is never redirected. | T33 (5h = 0 in dwell, auth failure, timeout, renewal at minute 5 then dwell at minute 16), T46 (each condition, TTL expiry with the GUI closed, changes after the decision point), T52 |
| **DR-006** | **ACCEPT** (the reviewer's minimal correction) | §5.9: **deletion of promoted generations is withheld from 5.1** (automatic and manual). Manage only shows count and size. §5.4: at start-up, only generations with `promotedAt = null` are deleted, under the writer lock. Their login children were in the kill-on-close Job Object. §6.5: a returned `codexHome` stays usable for a later consumer. "Clean up old logins" is removed from SPEC, PLAN M5 and T47. | T47 (path returned and used after two promotions, backup referencing g1, no deletion path), T17, T40, T30b |
| **DR-005** | **ADAPT** | §5.6: the local slot key is replaced by a **provider-window horizon**. `wake_gate(unit, blockedUntil)` is claimed with one compare-and-set `UPDATE … WHERE blockedUntil <= now` in the same transaction as the `action` insert, setting now + 18 600 s (5 h 10 min). Any accepted request starts a window that ends within 5 h, so **no window is woken twice**, including after a lost response or a restart. Only `claimed` → `aborted`, which is proved unsent by the send boundary, releases the gate. The times are UTC epoch, so time-zone and DST changes have no effect and a backward clock only lengthens the block; a forward jump beyond the horizon is a recorded limitation. Both reads and the dispatch are bound to generation, identity/key and `binaryId`, and the version's wake capability is re-checked before dispatch. | T34 (09:59/10:00, lost response then a start 1 h later, ± 1 s at `blockedUntil`, time-zone change, clock back, binding change, contention), T52 |
| **DR-004** | **ADAPT** (no replay kept) | §5 defines the **send boundary**: `dispatched` is committed before the first byte is sent. §5.8: restart in `claimed` → `aborted`; in `dispatched` → `quarantined`. **Revalidation before the first dispatch** re-checks reset-eligibility (including hidden and recovery withholding) and equality on credits, identity, generation, `binaryId`, version, capability, and **every value shown in the dialog**. **Acknowledge** records an `operatorAssertion` (`believe used` / `believe not used` / `don't know`) in state `acknowledged`; `providerOutcome` **stays `unknown`**, since there is no correlated provider source in 5.1. A reset after an acknowledged unknown is a **distinct action**: explicit wording, default No, an extra checkbox. After state loss, reset is withheld until acknowledged. DB `CHECK` constraints tie states to outcomes and assertions. | T20, T21 / V7 (adds crash in `claimed`, crash after `dispatched` before and after the write, hide during confirmation, missing/invalid `availableCount`, malformed `credits[]`, binary change, acknowledged-then-new, store loss with and without a readable lost DB), T37 |

### Residual actions on closed rows (no reopening)

- **DR-001.** One interpretation now applies (§3.4, §4.1): `invalid` windows do not affect reset. Missing or invalid `availableCount`, or malformed `credits[]`, excludes reset. Hidden excludes all three. T37 covers both.
- **DR-002.** The cross-session lock is now part of T45b with fake providers in two Windows sessions.
- **DR-008.** §4.2 lists the ranking keys in strict order, with "urgency descending — tier 2 only". §4.4 adds assumption labels (`pooled pace`, `weekly cap not applied`, `weekly unknown`), which are also in `aq plan`.
- **DR-009.** V1 fixtures include **both** Antigravity shapes for each supported `agy` version, and the full schema bundle is committed with the fixtures. T52 tests a binary change between observation and dispatch.
- **DR-011.** V2 compares stored text **byte for byte**, with no normalization, for precomposed and decomposed input. V9 now fixes seed 20261222 and measures only the `aq-gui.exe` process, 2 s after each cycle.
- **DR-NEW-001.** Discover + Register are separate from Add (§5.3, P3 M4b). If OD-6 is not confirmed, Add stays in v0.2 and v0.1 still has inventory. The provider CLIs may refresh their own tokens in registered folders. T44 checks only that the app itself writes and copies nothing there.

## 2. Owner decisions

All scope decisions are now made by the Owner. Only OD-4 remains as a storage design choice. **The Owner is asked to confirm OD-1, OD-2, OD-3, OD-5 and OD-6 directly to the reviewer**, since the reviewer cannot see the planning conversation.

| OD | State | Record |
|---|---|---|
| OD-5 remove keep-awake | Approved by the Owner in the planning conversation, 22 Dec 2026 ("Approve OD-5, OD-6"). | The reviewer could not see that record. **The Owner is asked to confirm it directly with the reviewer.** If it is not confirmed, the 5.0 keep-awake would need a gate-compatible design, and S3 does not include one. |
| OD-6 Add account in v0.1 | Same as OD-5. | If not confirmed: Add returns to v0.2, and v0.1 keeps Discover + Register (≈ −1 day). |
| OD-1 enable reset in v0.3 without replay | Approved by the Owner in the planning conversation, 22 Dec 2026 ("Approve OD-1, OD-2, OD-3"). | Reset is enabled in v0.3 only after V7 passes; replay stays disabled. Direct confirmation to the reviewer requested, as for OD-5/OD-6. |
| OD-2 no `Claude & GPT` wake | Approved, same record. | Not offered in 5.1; any future version needs its own contract and gate. |
| OD-3 opt-ins off on every activation and recovery | Approved, same record. | S3 §6.7 as written: no revalidation step is needed. |
| OD-4 single `state.db` | Storage design choice (reviewer) | Kept. |

## 3. What is withheld in 5.1

The following are explicitly withheld:
- automatic reset replay;
- `Claude & GPT` wake;
- **deletion of promoted generations** (new);
- **every action capability while activation or recovery is not `ok`** (new);
- each wake, shim and reset capability per version until its gate passes;
- the shim on hosts that fail V6a (use `aq run codex`);
- the npm `codex`.

Recorded limitations:
- A wall-clock jump forwards beyond 5 h 10 min can allow an early wake.
- With the GUI closed, the shim may use a target for up to the earlier of `validUntil` (30 min) and the target's TTL, without re-evaluating hard blocks.

## 4. Hashes (SHA-256)

| File | SHA-256 |
|---|---|
| S3 SPEC-AI-Quota-5.1-candidate.md | `8E50FE27D22E681B4C5DEE2FB1162DC14206B3EC4766BF430EDE3C63E9EDDE80` |
| P3 PLAN-AI-Quota-5.1-candidate.md | `ECBD45C720392E927B99840CAEA9A0C2475C3EBC16571A4CEFD49DB3C3441660` |

This file's own hash is in the planner's handoff message.
