# V5 · Antigravity wake (agy 1.6.4): PASS

Both runs pass on 2026-12-25, so agy 1.6.4 is on in the matrix (D62). They ran on the same profile in different windows; the plan asked for a second profile, but none was idle.

## The killed run (2026-12-25, 20:30 UTC+7)

The Owner allowed one request on this profile at 20:28, after a read-only check of several profiles found it idle. The gate tool confirmed idle again by two reads right before the send. Exactly one request was sent (`gemini-4-neon-low`), and its process was ended after 1.07 s.

- `killed: true`, outcome `Unknown`, as the plan requires. Classified after 35.2 s; same login before and after.
- Right after it the Gemini bucket was still full and its reset time still moved: no window had started. `Claude and GPT models` was untouched (100%, no reset time).
- **31 minutes later (21:01 UTC+7, read-only) the profile was still idle:** Gemini 5h full with a reset time that moved, weekly quota unchanged at 97.47%, `Claude and GPT models` unchanged. The killed request started no window and used no visible quota. `Unknown` is still the right outcome, because the app cannot know this at the time.
- No `agy` process was left (process list sampled every 0.4 s during the run and read again after it).
- **The chained window went away by itself.** At 19:16 this bucket was `Active` with the fixed reset time 17:11:39 UTC. At 13:24:46 UTC (20:24) it was full with a reset time 5 h ahead that moved, and two reads at 20:28 said idle. So a full bucket with a fixed reset time can become idle again before that time. The two-read rule was right in each state, because it reads the present state only.

## The completed run (2026-12-25, 14:11 UTC+7)

After the Owner approved the idle rule (D60, amendment A9), exactly one request was sent: `gemini-4-neon-low`, prompt `OK`, the arguments of SPEC §5.6 W6. The profile was confirmed idle by two reads right before.

| | Before | After |
|---|---|---|
| Gemini 5h | 100%, reset time moving | 99%, resets 5 h 0 min 3 s after the send |
| `Claude and GPT models` 5h | 100%, no reset time | the same |

- Exit code 0 after 6.1 s; classified `Done` after 12.4 s; same login before and after.
- A minute later the two-read rule called Gemini `Active`, with the same reset time (12:11:39 UTC).
- **Cost:** right after the run about 1 point of the 5h window and 1 point of the weekly quota. Eight minutes later the provider showed 99.86% and 99.97%, so the first figure was corrected downwards; the reset time stayed 12:11:39 UTC.
- **D57:** no `agy` process was left after the run (process list sampled every 0.7 s during it and read again after it). `--no-server` is not needed.
- **The reply is free text**, not `OK`: 93 characters starting "Ready to plan. What task would you like me to research". The model answers the prompt `OK` as a conversation in plan mode.

**Q70 (for the Owner).** The completion signal needs a recorded message format, and this reply has no fixed beginning. **Recommend:** record exit code 0 plus any non-empty message (`finalMessagePrefix: ""`) for agy 1.6.4. `done` still needs the reads to show a started window, so a wrong message alone cannot count as success. The remaining risk: an error printed as text with exit code 0 would be `ineffective` and turn wake off for the version. Alternative: change the request to `--output-format json` and check its status field, which needs an amendment and one more real request.

**Answered (2026-12-25): accepted as recommended, D61.** To record in the matrix row of agy 1.6.4 after a V5 PASS: `wakeCompletionSignal: { "exitCode": 0, "finalMessagePrefix": "" }`, `wakeModel: "gemini-4-neon-low"`.

**The killed run** was first planned on a second idle profile. The Owner allowed the use of a second registered profile.

**The try at 15:41 (UTC+7) on 2026-12-25 sent nothing: the second profile was not idle.** Its window ended at 08:37:27 UTC. At 08:39:06 and again at 08:42 its Gemini bucket showed fraction 1 and the reset time 13:37:27 UTC, which stood still, so the two-read rule said `Active`. The new window starts exactly where the old one ended. Whether a request at that moment started it, or the provider chains windows after heavy use, was not known then; see the next try. The first gate check at 15:41 ended in a read timeout; the reads after it worked.

This also shows, on a real account, a running window that is still full: its reset time stands still, as D60 assumes (the second residual risk of A9).

**The try at 19:16 (UTC+7) on 2026-12-25, on the profile of the completed run, also sent nothing: it was `Active`.** The window of the completed run ended at 12:11:39 UTC. At 12:14:46 its Gemini bucket showed 100% and the reset time 17:11:39 UTC, exactly 5 h after the old end, and the gate check at 12:16 said `Active`. `Claude and GPT models` was still at 100% with no reset time.

What the app's own five-minute samples show (read from a copy of its database):

- The weekly quota of this profile was 97.47% both at 11:39 UTC, before the window ended, and at 12:14 UTC, after it. No use shows in the numbers around the change, so the new window most likely started without a request. The same happened on the other profile at 08:37:27 UTC. A request too small to move the numbers cannot be excluded.
- The profile was used between about 10:15 and 11:39 UTC, not by the gate tool: its 5h value fell from 99.86% to 87.24% at the lowest. In both cases the window that ended had been used.
- A chain does end: the other profile had a window to 20:25 (UTC+7) on 2026-12-24 and was idle at 08:48 the next morning. What ends it is not known. A window that nobody uses may be the last one; this is a guess.

So "shortly after the window ends" is a poor time for the killed run. A better time is after a long pause, such as the morning before first use, when both profiles were idle on 2026-12-25. For the feature this is harmless: a chained window is `Active`, so wake has nothing to do.

## The first attempt, and the idle rule

2026-12-25, 13:46. The Owner approved one request (`gemini-4-neon-low`) on one profile, provided it was confirmed idle. The gate tool did not confirm idle, so **nothing was sent**. Antigravity wake stays off.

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

**Answered (2026-12-25): adopted as D60.** With the new rule the gate tool confirmed the same profile as idle at 13:57 (UTC+7), read-only. The Owner approved amendment A9 the same day.
