# M1 · Owner decisions (2026-12-23)

The Owner made these decisions in the M1 implementation session on 2026-12-23, after reading the M1 test report. They interpret the approved SPEC/PLAN 5.1 candidate and do not change it. SPEC SHA-256 is `A47813AF…36DD`; PLAN SHA-256 is `0C36DA7D…F150`.

## D1 · V8 FAIL: keep ADR 0003 (PLAN §3, V8 "On FAIL")

**Decision.** Keep ADR 0003, the band-urgency ranking of SPEC §4.2. Accept the V8 result recorded in [V8-result.md](V8-result.md). The V8 criterion is **not** changed.

**Reasons:**
- The PLAN's FAIL path names exactly this decision.
- The shortfalls are below the spread between seeds:
  - waste +0.0012 (fixed N=2) and +0.0015 (fixed N=4) points per account-week;
  - blocked +0.017 h/week (skewed N=2).

  They occur only where capacity is short (47–76 blocked h/week), and in that regime no policy helps (ADR 0003).
- The candidate clearly reduces waste where weekly quota is wasted:
  - −1.61 points (fixed N=8), −0.53 (skewed N=4) and −0.66 (skewed N=8);
  - blocked time also falls by 0.53 h/week in skewed N=4.
- Relaxing the criterion after seeing the result was rejected: that would move the goalposts. Dropping the band ranking was also rejected: it would give up the gains above to avoid noise-level losses.

**Consequence for T26.** T26 becomes a regression lock on the accepted result. In every configuration, the candidate's waste and blocked time must not exceed the values accepted here (`crates/aq-core/tests/data/v8-expected.json`). At N = 8, switches must stay ≤ 12/day. The harness must still reproduce `sim.py` exactly.

## D2 · SPEC interpretations (questions Q1–Q8 of the M1 report)

| # | Topic | Decision |
|---|---|---|
| Q1 | §3.1, two Codex windows with the same duration ("both `invalid`") | The card's 5h **and** weekly windows are both `invalid`. |
| Q2 | §4.1, floors on a declared window that is `na` | A declared 5h or weekly window must be `valid` to pass its floor. A declared-but-`na` window excludes the unit (consistent with T04 "C never badged"). |
| Q3 | §5.6 W5, completion signal present but post-reads cannot tell | Outcome `unknown` (G4, the unit is paused). This fails closed. |
| Q4 | §4.4, *n* in `learning n/8` | *n* is the provider's pooled burn sample count, capped at 8. |
| Q5 | §6.5 format | Timestamps are RFC 3339 UTC with second precision. Each document is one compact JSON line plus `\n`. The `aq read` unit fields, the order of fields and the `error.code` strings are frozen in `crates/aq-core/tests/golden/`. |
| Q6 | §6.2 / T38a, a hidden unit's in-flight read | The late result is discarded and the hidden unit is never re-queued. A generation change re-queues the unit. |
| Q7 | §3.5 rule 4, catalog revision | Applied as written: any catalog change (for example, hiding one card) makes every unit stale until its next read. **Known limitation,** to review in M3/M4. A narrower rule would need a SPEC change. |
| Q8 | Where gate results are recorded | `docs/review/evidence/` (as the M1 task instructed). PLAN §3 names `docs/validation/`; move the files there when that folder is created. |
