# RESP-20261222-07 — Planner response for the bounded additional review

**Task** TP-20261222-02 · **Responds to** `TP-20261222-02-AgentRouter-AI-Quota-5.1-Final-Design-Review-Round-3.md` (verdict REVISION_REQUIRED, cycle ESCALATED)
**Authorization** The Owner authorized exactly one additional review, limited to **DR-003, DR-004, DR-005 and DR-010**. This package is the "bounded option" of the escalation packet.
**Package status** CANDIDATE. No production code, approved document or ADR was changed. There was no live experiment and no new feature.

## 0. Package and scope discipline

| Label | File |
|---|---|
| S4 | [SPEC-AI-Quota-5.1-candidate.md](SPEC-AI-Quota-5.1-candidate.md). Exact patched SPEC; **R4** marks every change. |
| P4 | [PLAN-AI-Quota-5.1-candidate.md](PLAN-AI-Quota-5.1-candidate.md). Exact patched PLAN. |
| S3, P3 | [round3/](round3/). Byte-identical to the pinned `8E50FE27…DE80` and `ECBD45C7…1660`. |

**Changed in S4** — only clauses of the four findings:
- §4.1: the reset predicate split.
- §4.3: shim admission.
- §5 intro: send boundary inside an admission.
- §5.6: wake.
- §5.8: reset.
- §6.2: the admission and activation locks.
- §6.5: the `aq activate` exit codes.
- §6.6: gate and action columns, state transitions, the reset index.
- §6.7: activation and recovery.
- F12 wording; the header.

**Changed in P4** — V7, T20, T21, T34, T46, T48, T51, the M6b description, and the header.

**Not changed:** the eight closed findings (DR-001, DR-002, DR-006, DR-007, DR-008, DR-009, DR-011, DR-NEW-001), and the Owner decisions OD-1–OD-6. The reviewer verified OD-1, OD-2, OD-3, OD-5 and OD-6 directly.

**Change to my earlier text.** The forward-clock limitation that R3 recorded is **withdrawn**: S4 §5.6 fails closed instead. No Owner risk acceptance is requested.

## 1. Dispositions

| ID | Disposition | What S4 now says | Tests (P4) |
|---|---|---|---|
| **DR-003** | ACCEPT | **One shared admission boundary** (§6.2). Every side effect — a shim/`aq run` launch, a wake dispatch, a reset dispatch — runs under a **shared** `LockFileEx` lock on `admission.lock`. Under that lock it does the journal check, the DB check (snapshot or `dispatched` commit), and the spawn or send. Activation and recovery write `activation.json` **only** under the **exclusive** lock. The decision point is the release of the shared lock. A launch admitted before publication is finished and never redirected; nothing that starts after publication is admitted. Admission waits ≤ 2 s, then fails closed. **Journal ownership:** `activation.lock` is taken before the first journal write; a second initiator exits 9. | T46: interleavings (i) publication during admission, (ii) before admission, (iii) re-login between snapshot and spawn; admission timeout; two initiators |
| **DR-004** | ADAPT | §4.1 splits the predicate. **claimable**(identity) = base B + no row in `claimed`/`dispatched`/`quarantined`. **dispatchable**(r) = B + r is the identity's only open/quarantined row, still `claimed`, created by this process (`creatorEpoch`) and carrying the dialog's `confirmationToken`. Dispatch is a CAS `UPDATE … WHERE id AND state='claimed' AND creatorEpoch AND token`, inside an admission. No other process, restart or later dialog can use the exception. A restart aborts `claimed`. V7 bounds are now **per intent** (≤ 1 dispatch, ≤ 1 debit) and **per identity** (≤ 1 open intent; none while quarantined). The post-acknowledgment reset is counted as a **second intent**. The partial unique index is narrowed to (`claimed`, `dispatched`), so recovery can hold several `quarantined` rows. | T20 (own claim dispatches exactly once; second confirmation refused), T21 (claim race, foreign-process and stale-token dispatch change 0 rows, journal between claim and dispatch), V7 |
| **DR-005** | ADAPT | §5.6 states the guarantee and its assumptions: A1, acceptance ≤ 10 min after the child exits or is killed (120 s hard timeout); A2, a 300-min window; A3, the Codex idle rule checks the local clock against the provider's within about 2 min. Horizon H = 320 min. The deadline is **anchored to the dispatch boundary** and re-anchored to `child exit + H`; it never moves earlier, except restoring the pre-claim value for a proved-unsent `claimed` → `aborted`. **Within a boot the gate uses monotonic ticks**, so wall-clock jumps have no effect, and a wall/tick drift above 120 s marks a discontinuity. **Across a boot or discontinuity:** Codex opens only when the wall clock is past the deadline **and** this attempt's idle reads passed A3. Antigravity has no clock check, so it is **withheld** until the provider shows the bucket active and then idle again, or the user re-authorizes. Restart and recovery never lower a gate. | T34 (forward 6 h in the same boot, back 1 h, reboot with a skewed or synced clock for Codex, Antigravity after a reboot, hung child plus delayed acceptance, deadline edges, journal during dispatch) |
| **DR-010** | ADAPT | §6.7: the gates are honoured under the admission lock, so the journal-to-suspension interval is closed. **Journal ownership** goes through `activation.lock`; a second initiator exits 9 and a crashed owner is resumed. **Recovery per action kind:** wake `claimed` → `aborted`, `dispatched` → `unknown` + gate raised; reset `claimed` → `aborted`, `dispatched` → `quarantined`. **`wake_gate` merges by maximum** and is never lowered. Ids in both K and L keep the more advanced state. Account/generation rows are a union by id with the later `updatedAt`. Everything is one transaction, rolled back on failure. **History completeness is classified:** complete only for a merge from a *readable-complete* lost DB. Otherwise gates are ≥ now + H, Antigravity wake is withheld, and reset is withheld until acknowledged. | T48 (dispatches between journal and suspension, two initiators, owner crash, admission timeout), T51 (restore older than a wake gate, wake vs reset `dispatched`, `claimed` of both kinds, same-id conflict, two reset rows for one identity, crash after each step, second initiator) |

## 2. Synthetic state transitions for the reviewer's counterexamples

**1. Reset claim blocks itself (round-3 check 1).** Identity X has no rows.
1. Claim: claimable(X) holds; insert r1 (`claimed`, epoch E, token T).
2. Revalidate: dispatchable(r1) holds — B holds, r1 is `claimed`, E and T match, r1 is X's only row.
3. CAS → 1 row changes → send once.
4. A second dialog for X during step 1–3: claimable(X) is false, so it is refused.
5. A GUI restarted with epoch E′ finds r1 `claimed` → `aborted`; its CAS with E′ changes 0 rows.

**2. Readable restore older than a wake gate (round-3 check 2).**
- K: gate(u) = none. L: gate(u).`deadlineWall` = 19 200 s with `dispatchedAt` = 0, and wake w1 is `dispatched`.
- Merge: gate(u) = max(K, L) = 19 200. w1 → `unknown`, and the gate becomes ≥ 0 + 120 + 19 200 = 19 320 (`bootId = null`).
- At t = 60 s: the gate is not open (wall 60 < 19 320, and the unit is Codex across a boot) → claim refused.
- w1 is never `quarantined`, because a wake has no such state.

**3. Journal vs shim snapshot (round-3 check 3).**
- Shim: takes the shared lock at t = 10, reads a clean journal, commits its snapshot at t = 12, spawns at t = 13, releases at t = 13.
- Activation: requests the exclusive lock at t = 11, gets it at t = 13, publishes `in_progress`.
- The t = 13 launch was admitted before publication and runs to its end. A shim starting at t = 14 sees the journal and passes through.
- There is no interleaving where publication precedes the check of an admission that is later granted.

**4. Forward clock jump.** A wake is dispatched at tick τ, the child exits at τ + 30 s, so the deadline is τ + 30 s + H.
- The wall clock is moved forward 6 h in the same boot: ticks are unaffected, so the unit stays blocked until τ + 30 s + H (a discontinuity is logged).
- After a reboot with the clock still 6 h ahead, Codex idle reads show `resetsAt − now ≈ −60 min`, which is not idle, so there is no wake. Antigravity is withheld.

**5. Two reset intents after acknowledgment.**
- r1 `quarantined` → Acknowledge → `acknowledged`, outcome `unknown`.
- r2 is claimable only after the explicit dialog, and is a new intent.
- V7 counts r1 and r2 separately: ≤ 1 debit each.

These are design traces. Nothing was executed.

## 3. Owner decisions

No new decision is needed. OD-1–OD-6 stand as verified by the reviewer. The forward-clock residual from R3 needs no acceptance, because S4 withholds instead.

## 4. Hashes (SHA-256)

| File | SHA-256 |
|---|---|
| S4 SPEC-AI-Quota-5.1-candidate.md | `6EDDAADC2D6DF50B28F4CA55241D4694156D4C7522BC4314BB1D39D987615509` |
| P4 PLAN-AI-Quota-5.1-candidate.md | `0538034F0B46D7E3ED56F4AD1B335573829F4D6B46EAF9F6364B2046F4541FDB` |

This file's own hash is given in the planner's handoff message.
