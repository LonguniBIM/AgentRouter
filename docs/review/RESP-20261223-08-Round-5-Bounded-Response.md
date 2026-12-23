# RESP-20261223-08 — Planner response for the second bounded review (DR-005, DR-010)

**Task** TP-20261222-02 · **Responds to** `TP-20261222-02-AgentRouter-AI-Quota-5.1-Bounded-Final-Design-Review-Round-4.md` (REVISION_REQUIRED, ESCALATED)
**Authorization** The Owner authorized exactly one more review, limited to **DR-005 and DR-010**, and asked that the patch be complete enough to avoid further rounds.
**Package status** CANDIDATE. No production code, approved document or ADR was changed. There was no live experiment and no new feature.

## 0. Package and scope

| Label | File |
|---|---|
| S5 | [SPEC-AI-Quota-5.1-candidate.md](SPEC-AI-Quota-5.1-candidate.md). Exact patched SPEC; **R5** marks changes. |
| P5 | [PLAN-AI-Quota-5.1-candidate.md](PLAN-AI-Quota-5.1-candidate.md). Exact patched PLAN. |
| S4, P4 | [round4/](round4/). Byte-identical to the pinned `6EDDAADC…5509` and `0538034F…1FDB`. |

**Changed in S5:**
- §0: the withheld list.
- F12 wording.
- §5.6: wake, fully rewritten.
- §5.8 step 13: one sentence.
- §6.3: one paragraph on `wakeCompletionSignal` and off-only overrides.
- §6.6: `meta.reset_withheld`, the `wake_gate` columns, the wake states, the `recovery\` folder.
- §6.7: Recovery, fully rewritten.
- The header.

**Changed in P5:**
- M3, M6b and M8 rows.
- V4 and V5.
- T34 and T51, rewritten.
- New T53.
- The header.

**Unchanged:** DR-003 and DR-004, closed in round 4, and the eight earlier closures. Their clauses are untouched apart from the cross-references above, which keep §5.8 and §6.6 consistent. Owner decisions OD-1–OD-6 are unchanged.

## 1. DR-005 — the acceptance-bound dependency is removed

The reviewer's counterexample rests on assumption A1 (acceptance within 10 min of the child's exit), which has no provider evidence. S5 takes the reviewer's second option: **ambiguous wake is withheld until independent resolution, and wake is off where evidence is missing.**

**Contract (S5 §5.6 W1–W9):**
1. **Evidence of completion.** A request counts as completed only on the version's **completion signal**: exit 0 plus the final assistant message format recorded by V4/V5. Each version stores this as `wakeCompletionSignal` in the capability matrix. A version without one has wake off.
2. **Gate state machine.** `open` → `in_flight` → `blocked` | `suspended`. There are nine transitions, G1–G9, each a conditional single-row SQL statement. **No transition out of `in_flight` or `suspended` depends on time.**
3. **Outcomes:**
   - completed + window active → `done` → `blocked` with the provider's `windowEnd`. It reopens only on a fresh two-read **provider idle** report, plus a same-boot monotonic consistency check of at least 290 min since dispatch.
   - completed + still idle → `ineffective`. Nothing is pending, but wake is turned off for that CLI version.
   - **no completion signal, for any reason** (kill, timeout, non-zero exit, unknown output, crash after `dispatched`) → `unknown` → `suspended`, for an unlimited time.
4. **Independent resolution** is the user's explicit re-enable for that unit (W8). The dialog defaults to No and states the risk; the text and the choice are logged.
5. **Clock.** Time never reopens a unit. A wall-clock jump alone opens nothing, because G6 always needs the provider's idle report. The monotonic check stays where it is valid (same boot). **A1 is removed.** The remaining assumptions A2–A4 are each covered by a gate.
6. **Round-4 T34 ambiguity resolved.** Case (13) now states the exact expected branch for a same-boot forward jump.

**Trace of the round-4 counterexample.** A request is sent at t0 and killed at t0 + 120 s with no signal.
- → `unknown`, gate `suspended`.
- At t0 + 320 min the provider reports idle: G6 does not apply to `suspended`, so no request is sent.
- If the provider accepts the old request at any later time, no second request exists: P5 T34 case (15).
- The unit sends again only after G8, the user's explicit re-enable.

## 2. DR-010 — a recoverable file transition, and NORMALIZE on every branch

**File transition (S5 §6.7, steps R1–R10).**
- Files are never moved. The trio is **hashed into a manifest once** (R2) and **copied** into this recovery's own folder `recovery\<recoveryId>\lost\`, through `.part` files with per-file verification and rename (R3).
- Live files are deleted **only after every manifest file is staged and verified**, one at a time, each recorded (R4). A live file with an unexpected hash → `blocked`, nothing deleted.
- Classification runs on a disposable `work\` copy (R5). The user's choice and K's hash are journaled (R6).
- `new.db` is built in one SQLite transaction with integrity check and checkpoint, and its hash is journaled (R7). It is promoted with a single `MoveFileEx` rename, verified by hash on resume (R8). Then suspend (R9) and finish (R10).
- Every step has a written resume rule. Earlier recoveries live in other folders and are never read.

**Normalization on every branch.**
- NORMALIZE runs on every row of `new.db` in branches (a), (b) and (c), before any gate can open:
  - wake `claimed` → `aborted` and wake `dispatched` → `unknown`; in both cases the gate becomes `suspended`, and any `in_flight` gate becomes `suspended`;
  - reset `claimed` → `aborted`; reset `dispatched` → `quarantined`.
- After R7, no row is in flight. Wake gates merge by the most restrictive state.
- Only branch (a) with a *readable-complete* L is complete. Otherwise every gate becomes `suspended` (`recovery_incomplete`) and `reset_withheld` is set until acknowledged.

**Trace of the round-4 counterexamples.**
- *Crash after moving only `state.db`:* this can no longer happen. Nothing is moved; a crash after copying `state.db` leaves its `staged` flag recorded and the live trio intact. Resume skips the verified file and copies `-wal` and `-shm`. A stale `state.db.lost-*` from earlier is never consulted (P5 T53).
- *K-only restore with a `dispatched` reset:* NORMALIZE in R7 turns it into `quarantined`. The identity is not claimable until Acknowledge. `reset_withheld = 1`, because branch (b) is incomplete (P5 T51 case b).

## 3. Acceptance changes

| Item | Change |
|---|---|
| V4, V5 | Record the version's completion signal; add a killed-run case (`unknown` → paused, no further request). |
| T34 | 19 cases: each outcome; time-based non-reopening (1 h, 6 h, 7 days); late provider acceptance; re-enable No/Yes; same-boot forward and backward clock jumps with exact expected branches; journal, binding, contention; a version without a signal. |
| T51 | Branches (a)/(b)/(c) with every in-flight kind, gate merge, the same-id conflict, two reset rows for one identity, WAL-only actions, and completeness effects. |
| T53 (new) | A crash after every recovery step and every per-file point; a changed source; an other-hash live file; stale artifacts from earlier recoveries; a missing WAL/SHM; disk full; a second initiator. Resume must reach the same `built` hash as an uninterrupted run. |

## 4. Owner decisions

No new decision is needed. The re-enable dialog (W8) is a per-unit user action inside the existing opt-in model (OD-3 unchanged). If the Owner prefers that ambiguous units never re-enable without a fresh account re-login, that would be a stricter variant; it is not proposed here.

## 5. Hashes (SHA-256)

| File | SHA-256 |
|---|---|
| S5 SPEC-AI-Quota-5.1-candidate.md | `0D29F857973AB0E4CD9F2093C0CCD6BCB8D520DF003E30646E91B04AB4B24371` |
| P5 PLAN-AI-Quota-5.1-candidate.md | `FEFF84AA46B0A797CE0102C2C712856636B9FEF0A95F06DA98DF2103FE786BFE` |

This file's own hash is given in the planner's handoff message.
