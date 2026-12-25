# V3 · Codex idle (2026-12-25): PASS

PLAN 5.9 §3, V3. The gate asks for real accounts, read-only: at least 3 confirmed idle windows all recognized as `idle`, and at least 3 active windows with none classified `idle`.

**Result: 4 of 4 idle windows recognized as idle, 0 of 3 active windows called idle.**

The gate counts windows, not accounts. The Owner has four Codex accounts, so it was done in rounds, each with `scripts/m6b/v3-idle.ps1`. No account is counted twice in the same 5h window.

| Time (UTC+7) | Account | Expected | Why expected | Two-read verdict |
|---|---|---|---|---|
| about 08:52 | acc1 | idle | Owner; 100%, reset time 5 h after the read | Idle |
| about 08:52 | default login | idle | Owner; 100%, reset time 5 h after the read | Idle |
| about 08:52 | acc2 | active | 75%, reset 13:32 | Active |
| about 08:52 | acc3 | active | 95%, reset 12:59 | Active |
| 13:37 | acc2 | idle | its window ended 13:32; 100% in the dashboard's 13:34 read | Idle |
| 13:37 | acc3 | idle | its window ended 12:59; 100% in the dashboard's 13:34 read | Idle |
| 13:38 | default login | active | a new window since the morning: 97%, reset 14:41 | Active |

The first round was run by the Owner; the 13:37 and 13:38 runs by Claude, at the Owner's request. The script printed `V3 INCOMPLETE` each time because it counts one run only; the totals above are added by hand.

**Limits**
- Each check is one pair of reads. An active window that shows 100% (very light use) was not among the active ones; the lightest had 3% used. V4 closed this later the same day: a window at 0% used, opened by the wake, was called `Active` (`V4-result.md`).
- In round 2, that acc2 and acc3 were unused since their reset rests on the dashboard's read, not on a separate statement by the Owner.

**What this changes.** Nothing in the program yet: the shipped capability matrix is unchanged, and Codex wake stays off until V4 passes and a completion signal and wake model are recorded.
