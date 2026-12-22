# ADR 0003 — Recommend and rotate by weekly urgency, sticky switching

Date: 2026-12-22 · Status: accepted

## Context
4.1 recommended by `0.75 × 5h + 0.25 × weekly`. The user wants accounts with spare weekly quota used first so no account's weekly quota expires unused, and wants automatic switching when 5h runs low.

## Decision
- Eligible units: fresh, not blocked, 5h > 10%, weekly > 3%.
- Choose the highest `weekly_remaining / hours_until_weekly_reset`; near-ties go to more 5h remaining.
- Switch only when the current target's 5h ≤ 10% or it is blocked; then stay ≥ 15 minutes.
- Learn k (weekly % per 100% of 5h) and burn rate from history to compute runway and the planned order.

## Evidence
`spike/rotation-sim/sim.py`, 12 seeds × 8 weeks, assumed k and demand:
- Re-scoring every step: 80–195 switches per day. Sticky rules: 3–10.
- Weekly urgency vs "5h first, then weekly": weekly waste 13.1 → 11.3 (8 accounts), blocked hours 0.3 → 0 (4 accounts, 5h-bound case).
- When total demand exceeds total weekly capacity, no policy helps.

## Consequences
The recommendation can point at an account with less 5h than another; the tooltip must explain why. Results depend on learned k; until enough samples exist the UI says `learning…`.
