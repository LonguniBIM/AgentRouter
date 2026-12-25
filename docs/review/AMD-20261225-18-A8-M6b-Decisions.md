# AMD-20261225-18 — Amendment A8: decisions from M6b (SPEC/PLAN 5.9 candidate)

**Trigger:**
- M6b raised SPEC questions Q58–Q68 ([M6b-wake-report.md](evidence/M6b-wake-report.md)).
- The Owner answered them as D49–D59 ([M6b-owner-decisions.md](evidence/M6b-owner-decisions.md)).

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.8 (A7) stay authoritative and unchanged until then.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.9 | [SPEC-AI-Quota-5.9-candidate.md](SPEC-AI-Quota-5.9-candidate.md) | Approved 5.8 + A8 |
| P5.9 | [PLAN-AI-Quota-5.9-candidate.md](PLAN-AI-Quota-5.9-candidate.md) | Approved 5.8 + A8 |
| Base | [SPEC 5.8](SPEC-AI-Quota-5.8-candidate.md) `326392CE…6435`, [PLAN 5.8](PLAN-AI-Quota-5.8-candidate.md) `F7F236B5…EF97` | Approved (A7); byte-unchanged |

Every changed or added line carries **A8**. Every other line is byte-identical to 5.8.
- SPEC: 13 lines change, including the title, the header and §0. 2 lines are added.
- PLAN: 6 lines change, including the title and the header.

No ADR changes.

## 1. What needs your attention

**A8 does not turn wake on.** Wake stays off for every version until V3 and V4 (Codex) or V5 (Antigravity) pass and the matrix records a completion signal and a model. Approving A8 is not the yes for V4 or V5, which use quota.

The decision users will notice most is **D53**: wake is tried only when the application starts. An application left open for days wakes nothing after its first turn.

## 2. Changes

**SPEC 5.9:**

| Clause | Decision | Change |
|---|---|---|
| §0 | — | Lists D49–D59 among the Owner decisions. |
| §5.6 W3 | **D50** | Source of `bootId`, and what happens without it. |
| §5.6 W5 | **D51**, **D58** | The override is written before the row is finished; inconclusive reads are `unknown`. |
| §5.6 W6 | **D52**–**D55**, **D57** | Idle is a condition; start is the only trigger; recorded model; `--no-server` if V5 shows the need; quitting during a request. |
| §5.6 W8 | **D59** | When "Wake paused" shows, and what lifts it. |
| §6.2 | **D56** | How the cadence relates to the user's interval, auto-refresh and hidden accounts. |
| §6.3 | **D51**, **D52** | `wakeModel`; the override file and its rules. |
| §6.6 | **D51** | `capability-overrides.json` in the storage table. |
| §6.7 step 8 | **D49** | A wake opt-in also lifts the suspension. |

**PLAN 5.9:** M6b, V4 and V5 record `wakeModel` (D52); V5 checks for a shared server (D57); T34 adds inconclusive reads (D58) and the second start (D53).

## 3. Effect on code

None now: `f516f82` already behaves as D49–D56, D58 and D59 say. Left to build or check:
- D55: the note in the v0.2 release notes (M8).
- D56: the auto-refresh text, with the auto-switch item of D40.
- D57: decided by V5.

## 4. Residual risks

- **D49:** turning wake on for one unit also resumes auto-switch. After a suspension every other opt-in is off, so only that unit is affected.
- **D50:** the registry value is not a documented interface. A missing value stops wake. A value that did not change across a reboot would make the W7 check compare ticks of two boots; at worst the unit is paused, and it still never reopens before the provider reports idle and `windowEnd` has passed. A real reboot has not been tested.
- **D51:** the shim does not read the override file, so a local `shimWraps: false` has no effect on it.

## 5. Approval

Approving A8 means approving the exact files below by SHA-256, and accepting the M6b code (`f516f82`) as the approved behaviour for D49–D56, D58 and D59.

| File | SHA-256 |
|---|---|
| S5.9 SPEC-AI-Quota-5.9-candidate.md | `A66BF15CCFED8F2D7B8DD2D8889DB466ACB120DA6F5B76D11D965373954670FE` |
| P5.9 PLAN-AI-Quota-5.9-candidate.md | `2D6D1A1B74C0EF98006D192E6E2ECDE2000EA7896B8C980932953AB318813A66` |
