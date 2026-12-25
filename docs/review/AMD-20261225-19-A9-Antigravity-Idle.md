# AMD-20261225-19 — Amendment A9: the Antigravity idle rule (SPEC/PLAN 5.10 candidate)

**Trigger:** gate V5 could not confirm an unused Antigravity account as idle ([V5-status.md](evidence/V5-status.md)). The Owner answered Q69 as **D60** ([M6b-owner-decisions.md](evidence/M6b-owner-decisions.md)).

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.9 (A8) stay authoritative and unchanged until then.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.10 | [SPEC-AI-Quota-5.10-candidate.md](SPEC-AI-Quota-5.10-candidate.md) | Approved 5.9 + A9 |
| P5.10 | [PLAN-AI-Quota-5.10-candidate.md](PLAN-AI-Quota-5.10-candidate.md) | Approved 5.9 + A9 |
| Base | [SPEC 5.9](SPEC-AI-Quota-5.9-candidate.md) `A66BF15C…70FE`, [PLAN 5.9](PLAN-AI-Quota-5.9-candidate.md) `2D6D1A1B…3A66` | Approved (A8); byte-unchanged |

Every changed line carries **A9**. SPEC: 6 lines, including the title, the header and §0. PLAN: 5 lines, including the title and the header. No ADR changes.

## 1. What needs your attention

- **The idle rule gets wider.** An Antigravity bucket that shows a reset time can now count as idle, if it is full and that time moves with the clock.
- **The "window started" rule gets stricter.** A reset time alone no longer proves that a wake worked.
- **A9 does not turn wake on**, and does not itself allow a request.

## 2. Changes

| Clause | Change |
|---|---|
| SPEC §3.2 Idle 5h | Fraction 1 with a `reset_time` on both reads is idle when that time moves with the clock, by the Codex rule of §3.1. Standing still is active. Present on one read only is `possibly idle`. |
| SPEC §5.6 W5 | A window started when the fraction is below 1 with a `reset_time`, or the `reset_time` stood still across both reads. A `reset_time` on one read only is `unknown`. |
| PLAN V5, T27, T35 | The pass rule and the cases for the above. |

Unchanged: fraction 1 without a `reset_time` on both reads is idle, and a `disabled` bucket is never idle.

## 3. Effect on code

Built with this change note: `aq_core::idle::agy_idle`, `aq_providers::wake::agy_post_reads`. Tests: `m1_rotation` (T27), `t35_d60_*`, `v5_tool_starts_gemini_only`. On the real profile of V5 the new rule confirmed idle, read-only.

After a wake, a bucket that is still full now needs the second read 30 s later before it counts as started.

## 4. Residual risks

- The moving reset time was seen on two accounts, on agy 1.6.4 only.
- That the time stands still once a window runs is expected from Codex and from used Antigravity buckets, but not yet seen on a bucket that is still full. V5 checks it. If it kept moving, a completed wake would be `ineffective` and turn wake off for that version: the safe side.
- The rule compares the provider's time with the local clock, as for Codex (assumption A3 of §5.6): a clock wrong by more than 2 minutes means never idle.

## 5. Approval

Approving A9 means approving the exact files below by SHA-256, and accepting the code of this commit as the approved behaviour for D60.

| File | SHA-256 |
|---|---|
| S5.10 SPEC-AI-Quota-5.10-candidate.md | `904CBDFDB7C2529A098E5381C2D23284C87C73B5405D01681DE46E3870BEEEBA` |
| P5.10 PLAN-AI-Quota-5.10-candidate.md | `4633C643360B7D2BF5C54BFD1A920D72C68D5668ABC9713B30ED5AB8B8DA3EC8` |
