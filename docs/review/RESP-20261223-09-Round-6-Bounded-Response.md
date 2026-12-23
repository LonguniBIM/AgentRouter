# RESP-20261223-09 — Planner response for the third bounded review (DR-010)

**Task** TP-20261222-02 · **Responds to** `TP-20261222-02-AgentRouter-AI-Quota-5.1-Bounded-Final-Design-Review-Round-5.md` (REVISION_REQUIRED, ESCALATED)
**Authorization** The Owner authorized exactly one more review, limited to **DR-010**.
**Package status** CANDIDATE. No production code, approved document or ADR was changed. There was no live experiment and no new feature.

## 0. Package and scope

| Label | File |
|---|---|
| S6 | [SPEC-AI-Quota-5.1-candidate.md](SPEC-AI-Quota-5.1-candidate.md). Exact patched SPEC; **R6** marks changes. |
| P6 | [PLAN-AI-Quota-5.1-candidate.md](PLAN-AI-Quota-5.1-candidate.md). Exact patched PLAN. |
| S5, P5 | [round5/](round5/). Byte-identical to the pinned `0D29F857…4371` and `FEFF84AA…6BFE`. |
| C09 | [evidence/C09-r6-merge-order-check.txt](evidence/C09-r6-merge-order-check.txt) and its [script](evidence/scripts/r6_merge_order_check.py). An in-memory design model, not application code. |

**Changed in S6:** §6.7 Recovery only — the R7 row (split into R7a/R7b), the R8 resume rule, the merge rules, the NORMALIZE preamble, the new pre-load checks, post-load assertions and `logicalDigest`, and the journal field list. Also the §6.6 `recovery\` row (adds `stage.db`) and the header.

**Changed in P6:** T51 (new cases a8–a11), T53 (R7a/R7b crash points, digest rule, missing-check injection), and the header.

**Unchanged:** DR-005, closed in round 5, and all earlier closures. The reviewer's implementation notes on DR-005 (W2 parser binding, follow-up reads that fail) are recorded in §3 for M6b. They are **not** applied, because they are outside this round's scope.

## 1. DR-010 — merge order versus immediate uniqueness

**Cause.** S5 loaded the raw union into the constrained `new.db` before NORMALIZE ran. SQLite checks the partial unique index on insert, so two valid sources with different open reset ids for one identity abort the build. C09 reproduces this: `UNIQUE constraint failed: action.identity`.

**Correction (S6 §6.7 R7a/R7b).**
1. **R7a Transform** runs in `recovery\<id>\stage.db`: the same columns as the live schema, but **no unique indexes, foreign keys, CHECKs or triggers**. K and L are attached read-only. In one transaction:
   1. source-tagged copy;
   2. the merge rules (same id → the more advanced state; **different ids are all kept**; accounts with the same stable identity are merged and every reference **remapped**; generations keyed by (account, N); gates by the restrictive rule; opt-ins off; `unit_state` and `shim_target` not merged);
   3. **NORMALIZE**;
   4. completeness;
   5. **five pre-load checks**, each of which must return zero rows: no `claimed`/`dispatched` rows; no duplicate key for any primary or unique key; no dangling reference; no CHECK violation; no non-suspended gate on a unit with an `unknown` wake.

   Output: `transformed.logicalDigest`.
2. **R7b Load** creates `new.db` with the **full** schema and inserts the transformed rows in dependency order in one transaction. Then it runs `integrity_check`, `foreign_key_check`, the same five queries as post-load assertions, and checks that the row counts and `logicalDigest` equal R7a's. If a constraint fails here, a pre-load check is missing: the transaction rolls back, the state becomes `blocked`, and nothing is promoted.
3. **Resume and comparison.** `built.sha256` identifies the one file this run built, and R8 promotes exactly that file. Separate builds are compared only by `logicalDigest`, which is canonical JSON per row, sorted by primary key. SQLite byte determinism is not assumed.

**Trace of the reviewer's fixture (C09).** K holds reset `r-K` `dispatched` for `acct-1`; L holds reset `r-L` `dispatched` for `acct-1` and wake `w-L` `claimed`.
- Raw union into the constrained schema → rolled back on the unique index.
- R7a → three rows; NORMALIZE gives `r-K` and `r-L` → `quarantined` (`providerOutcome = unknown`) and `w-L` → `aborted`.
- Pre-load checks pass.
- R7b loads all three with no constraint error, and the digests are equal.
- Result: both intents are preserved, no replay, `acct-1` is not claimable, and every gate stays closed until R10.

## 2. Acceptance changes

| Item | Change |
|---|---|
| T51 (a8) | Two different reset ids for one identity, `dispatched` in K and in L → the merge succeeds, both are `quarantined`, nothing is sent, the identity is not claimable, and the gates stay closed until R10. This is exactly the fixture the reviewer requested. |
| T51 (a9)–(a11) | Two `claimed` resets for one identity → both `aborted`. Two account ids with the same stable identity → kept, remapped, no FK/unique errors. A gate `blocked` in K and `in_flight` in L → `suspended`. For every case, pre-load and post-load checks return zero rows and the digests are equal. |
| T53 | Crash points inside and after the R7a and R7b transactions. A resume must reach the same `logicalDigest`; byte hashes are compared only for the recorded file. Disk full in R7a/R7b. A test-only build without one pre-load check must end `blocked` with nothing promoted. |

## 3. Implementation notes recorded for M6b (DR-005 closed; not applied in this round)

The round-5 review gives two implementation-time requirements:
1. The W2 completion-signal parser must bind to the current run's finished provider reply. Exit 0 with assistant-shaped or partial stdout is not enough.
2. Follow-up quota reads that fail or are inconclusive after a completed request need an explicit suspended outcome, tested in T34.

They will be applied as a DR-005 implementation clarification when the Owner authorizes it, or at M6b. Until then, wake stays disabled per version by the V4/V5 gates, as S6 already states.

## 4. Owner decisions

None are needed.

## 5. Hashes (SHA-256)

| File | SHA-256 |
|---|---|
| S6 SPEC-AI-Quota-5.1-candidate.md | `6CD4514AF04B3600534C7203078FF8D2591CDFD9D5C203761BC7D34D001AD59E` |
| P6 PLAN-AI-Quota-5.1-candidate.md | `62569B3B5A3951618D8EF0CED98C9FE0EA792D968F62A77E224893E55CBED14D` |
| C09 output | `198D74371BC3F708F5A197B63DAAE1C1F535F8A253AE372EB3F24E04C3D9A841` |

This file's own hash is given in the planner's handoff message.
