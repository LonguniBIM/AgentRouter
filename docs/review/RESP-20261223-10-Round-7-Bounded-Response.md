# RESP-20261223-10 — Planner response for the fourth bounded review (DR-010)

**Task** TP-20261222-02 · **Responds to** `TP-20261222-02-AgentRouter-AI-Quota-5.1-Bounded-Final-Design-Review-Round-6.md` (REVISION_REQUIRED, ESCALATED)
**Authorization** The Owner authorized exactly one more review, limited to **DR-010**.
**Package status** CANDIDATE. No production code, approved document or ADR was changed. There was no live experiment and no new feature.

## 0. Package and scope

| Label | File |
|---|---|
| S7 | [SPEC-AI-Quota-5.1-candidate.md](SPEC-AI-Quota-5.1-candidate.md). Exact patched SPEC; **R7** marks changes. |
| P7 | [PLAN-AI-Quota-5.1-candidate.md](PLAN-AI-Quota-5.1-candidate.md). Exact patched PLAN. |
| S6, P6 | [round6/](round6/). Byte-identical to the pinned `6CD4514A…D59E` and `62569B3B…D14D`. |
| C10 | [evidence/C10-r7-gate-reconfirm-check.txt](evidence/C10-r7-gate-reconfirm-check.txt) and its [script](evidence/scripts/r7_gate_reconfirm_check.py). An in-memory design model, not application code. |

**Changed in S7:**
- §6.7 NORMALIZE: the preamble (action rows first, gate rows last) and one new gate row.
- §6.7 pre-load check 5: a note.
- §5.6 W3: `recovery_reconfirm` added to the `suspendReason` list. This is a cross-reference only; wake behaviour is unchanged.
- The header.

**Changed in P7:** T51 cases a12–a15, and the header.

**Unchanged:** the round-6 reset-order fix (R7a/R7b, T51 a8–a11, T53, C09), DR-005, and all earlier closures and Owner decisions.

## 1. DR-010 — historical `unknown` wake with a re-enabled gate

**Cause.** §5.6 G8/W8 lets the user re-open a gate while the `unknown` action stays in history. S6 NORMALIZE left that gate `open`, and pre-load check 5 then rejected it. A valid, readable-complete merge was blocked. C10 reproduces this: check 5 fails for unit U.

**Correction (the reviewer's first, conservative option).** S7 adds a last NORMALIZE row, applied after the action rows:
- For a unit with **any** wake row in `unknown` after normalization, a gate that is not `suspended` becomes `suspended` (`recovery_reconfirm`).
- Every action row is kept unchanged.

The rule covers both a historical `unknown` that the user re-enabled and a fresh `unknown` from `dispatched`. It applies in every branch, including a readable-complete merge. After recovery, the user re-enables the unit once more (W8). Recovery itself never reopens a unit.

Check 5 therefore holds by construction and stays only as a guard against NORMALIZE not being applied.

**Why this option and not acknowledgment state.** Persisting a "re-enabled after unknown" marker would add a new column and new merge rules for it, enlarging the surface under review. The conservative rule changes one table row. Its only cost is one extra re-enable per such unit after a recovery, which is rare. This needs no change to the approved wake scope.

**Trace of the reviewer's sequence (C10).**
1. Wake outcome `unknown`, then W8 re-enable: the gate is `open`.
2. Backup K, then a later readable-complete L with no further wake.
3. Merge: the action `w1` stays `unknown`; the gate is `open`.
4. NORMALIZE, gate row: U → `suspended` (`recovery_reconfirm`).
5. Check 5: zero rows. R7a succeeds and R7b loads.

Unit V, which has only `done` and `aborted` history, keeps its `open` gate. Opt-ins are off after R9 in every branch, and all admissions stay closed until R10.

## 2. Acceptance changes

| Item | Change |
|---|---|
| T51 (a12) | Exactly the reviewer's case, with L readable-complete. The merge succeeds; all action history is kept (`unknown` still `unknown`); the gate is `suspended` (`recovery_reconfirm`); check 5 returns zero rows; no reset or wake is replayed; opt-ins are off; admissions stay closed until R10; W8 is needed again afterwards. |
| T51 (a13) | As (a12), with a later `done` wake (gate `blocked`) → `suspended`. |
| T51 (a14) | `open` in K and `suspended` after a second `unknown` in L → `suspended`, with both rows kept. |
| T51 (a15) | No `unknown` history → the gate stays `open`, so the rule is not over-broad. |

## 3. Carried forward

The round-5 implementation notes for M6b (W2 parser binding; an explicit suspended outcome when follow-up reads fail) remain recorded in RESP-09 §3. They are not applied here.

## 4. Owner decisions

None are needed.

## 5. Hashes (SHA-256)

| File | SHA-256 |
|---|---|
| S7 SPEC-AI-Quota-5.1-candidate.md | `A47813AF298069400B9520C125E5A8C7F604504102960BA137F9ABD16B7F36DD` |
| P7 PLAN-AI-Quota-5.1-candidate.md | `0C36DA7D3BF790ACC517487F5CDCA3E8EBCF391F783FEB7FDA690CE82138F150` |
| C10 output | `DFFB16A7A2098952E130176B021404D82BCA2B8F78EC354B83AA58F96BB8052D` |

This file's own hash is given in the planner's handoff message.
