# V5 · Antigravity wake (agy 1.6.4): NOT RUN YET

2026-12-25. The Owner approved one request (`gemini-4-neon-low`) on one profile, provided it was confirmed idle. The gate tool did not confirm idle, so **nothing was sent**. Antigravity wake stays off.

**What was seen (read-only, agy 1.6.4).** The Gemini 5h bucket of the profile showed fraction 1 **with** a reset time, and that time moved with the clock:

| Read (UTC) | Fraction | Reset (UTC) |
|---|---|---|
| 06:44:10 | 1.0 | 11:44:09 |
| 06:47:57 | 1.0 | 11:47:57 |

The reset is always 5 h after the read, as for an unused Codex window. In the 06:44 read the default login's Gemini bucket looked the same (06:44:12 → 11:44:10). The `Claude and GPT models` bucket still shows fraction 1 and no reset time.

**Consequences for SPEC 5.9**
- §3.2 "Idle 5h" asks for fraction 1 and **no** `reset_time`. A Gemini bucket in this state is therefore never idle: the error is on the safe side, but Antigravity wake would never run.
- §5.6 W5 and the V5 pass rule take "the 5h bucket has a `reset_time`" as proof that the window started. A moving reset time would satisfy that without any window.

**Q69 (for the Owner).** How should an Antigravity 5h bucket with fraction 1 and a moving reset time be read? **Recommend:** use the Codex two-read rule when a reset time is present. Idle: fraction 1 on both reads, and the reset time moves with the clock. Active: fraction below 1, or a reset time that stands still. Fraction 1 without a reset time stays idle, and `disabled` stays never idle. Use the same test after a wake, so a moving reset time never counts as a started window. This needs amendment A9, a code change with tests in T27/T34, and then V5.

**Answered (2026-12-25): adopted as D60.** With the new rule the gate tool confirmed the same profile as idle at 13:57 (UTC+7), read-only. V5 runs once amendment A9 is approved.

**Also needed for V5:** a second idle profile for the killed run.
