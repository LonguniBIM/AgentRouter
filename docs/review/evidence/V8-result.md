# V8 rotation gate — result

| Item | Value |
|---|---|
| Gate | V8 (PLAN 5.1 candidate §3, M1 exit) |
| Date | 2026-12-23 |
| Result | **FAIL** (3 of 6 configurations fail the no-margin criterion) |
| Script | `tools/rotation-sim/sim.py`, SHA-256 `ecabea59d267ceeeb240cd964f1696efece107b7fbfbdbd25a89deaf2ddb391` |
| Source fixed | `spike/rotation-sim/sim.py` (gitignored), SHA-256 `179c313a…e177c`, left unchanged |
| Runtime | Python 3.14.3, `python -I tools/rotation-sim/sim.py` (≈ 5 s) |
| Raw output | `crates/aq-core/tests/data/v8-expected.json` (`--json`); seed offsets in `v8-offsets.json` (`--offsets`) |

## Method

The PLAN V8 workload, run as specified:
- seeds 0–19, 8 measured weeks plus 1 warm-up week; the warm-up week is excluded from **every** counter: blocked, waste and switches. CR C08 found the spike counted warm-up switches.
- working hours 08–23, 5-minute steps, no wake;
- floors: switch 10%, weekly 3%; dwell 15 min, measured from `lastSwitchedAt`;
- demand: *fixed* is 45 points/h with k = 15; *skewed* is 60 points/h with k = 6; N = 2, 4, 8.

Both policies use the same switching mechanics: SPEC §4.3 rows 3–6 and "set", with eligibility 5h > 10 and weekly > 3. Only the ranking differs:
- **Candidate:** SPEC §4.2 ranking. Tier first (band ≥ 0.95 × max urgency = 1, otherwise 2), then urgency descending in tier 2 only, then 5h descending, then id.
- **Baseline:** the spike's "5h first, weekly second" ranking: `round(5h)` descending, then weekly descending, then id.

The two policies are paired: each seed gives both of them the same weekly reset offsets.

**PASS criterion (PLAN, "no margin"):** in every configuration, mean waste(candidate) ≤ mean waste(baseline) and mean blocked(candidate) ≤ mean blocked(baseline). At N = 8, switches must be ≤ 12/day.

## Results (means over 20 seeds)

| Demand | N | Waste baseline (%/acc/wk) | Waste candidate | Blocked baseline (h/wk) | Blocked candidate | Switches/day baseline | Switches/day candidate | Result |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| fixed (45/h, k=15) | 2 | 2.6775 | 2.6787 | 75.9125 | 75.9125 | 0.393 | 0.393 | FAIL (waste +0.0012) |
| fixed (45/h, k=15) | 4 | 2.6837 | 2.6852 | 47.0292 | 46.9625 | 2.071 | 2.076 | FAIL (waste +0.0015) |
| fixed (45/h, k=15) | 8 | 12.9347 | 11.3263 | 0.0000 | 0.0000 | 7.003 | 7.125 | PASS |
| skewed (60/h, k=6) | 2 | 2.8000 | 2.8000 | 50.8849 | 50.9021 | 1.946 | 1.967 | FAIL (blocked +0.0172 h/wk) |
| skewed (60/h, k=6) | 4 | 6.1952 | 5.6603 | 0.5812 | 0.0547 | 8.835 | 8.993 | PASS |
| skewed (60/h, k=6) | 8 | 53.4039 | 52.7418 | 0.0000 | 0.0000 | 9.000 | 9.000 | PASS |

**Per-seed paired deltas** (candidate − baseline; seeds where the candidate is worse / better):
- fixed N=2: waste +0.0012 (1 / 1); blocked 0.
- fixed N=4: waste +0.0015 (7 / 5); blocked −0.0667 (0 / 10).
- fixed N=8: waste −1.6084 (0 / 20).
- skewed N=2: waste 0; blocked +0.0172 (8 / 3).
- skewed N=4: waste −0.5348 (3 / 14); blocked −0.5266 (4 / 9).
- skewed N=8: waste −0.6621 (0 / 20).

Switch rates are ≤ 9/day everywhere, so the N = 8 switch criterion passes.

## Reading

- **The failures are tiny:**
  - two of them are waste increases of about 0.001 points per account-week;
  - the third is about one extra blocked minute per week (0.017 h) at N = 2 in the skewed case.
- **They are not float noise:** individual seeds differ in both directions.
- **They all happen when capacity is short:** N = 2–4, where blocked time is 47–76 h/week and almost no weekly quota is left to waste.
- **Where weekly quota really is wasted, the candidate is clearly better:** at N = 8, and skewed N = 4, the candidate cuts waste by 0.5–1.6 points per account-week and blocked time by 0.53 h/week.
- **Strict criterion:** under the "no margin" criterion that PLAN 5.1 adopted, V8 is a **FAIL**. The CR's original proposal had a margin (waste ≤ baseline + 0.5 pt, blocked ≤ baseline + 0.2 h) and would PASS. That criterion is **not** the approved one.

**On FAIL (PLAN):** the Owner decides whether to keep ADR 0003. This gate result was not tuned. The baseline keeps the spike's definition, and both baseline tie rules (exact 5h, and `round(5h)`) give identical numbers.

## Owner decision (2026-12-23)

**Keep ADR 0003.** The V8 result above is accepted and the criterion is unchanged. Reasons and consequences are in [M1-owner-decisions.md](M1-owner-decisions.md), D1. From now on, T26 locks the accepted candidate numbers as a regression floor.
