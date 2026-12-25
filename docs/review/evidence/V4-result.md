# V4 · Codex wake (codex 0.179.0, 2026-12-25): PASS

PLAN 5.9 §3, V4. Run by Claude with `scripts/m6b/wake-gate.ps1`, after the Owner chose the model and said yes to these two requests in the session. Exactly two requests were sent, one per account; nothing was retried.

Request: `gpt-6.2-sol`, effort `low`, prompt `Reply OK`, the arguments of SPEC §5.6 W6. Both accounts were confirmed idle by two reads right before the send.

| | Completed run (acc2) | Killed run (acc3) |
|---|---|---|
| Requests | 1 | 1 |
| Exit code | 0 | none (killed at 1 s) |
| Final message | `OK` (2 characters) | none |
| Request / classified after | 6.1 s / 39.7 s (limit 60 s) | 1.1 s / 33.5 s |
| 5h used, before → after | 0% → 0% (limit 1 point) | 0% → 0% |
| Window active | yes, ends 5 h 0 min 4 s after the send | no, on the reads about 30 s later |
| Outcome | `Done` | `Unknown` |

**To record in the matrix row of codex 0.179.0** (not done; needs the Owner): `wakeCompletionSignal: { "exitCode": 0, "finalMessagePrefix": "OK" }`, `wakeModel: "gpt-6.2-sol"`.

**Notes**
- "The unit is paused, no further request" after a killed run is a rule of the application, covered on fakes by `t34_03_11_*` and `t34_15_*`. The gate tool sends once and stops.
- The wake left acc2 at 0% used with a window running. The two-read rule called it `Active` a minute later. This closes the limit noted in `V3-result.md`: an active window that still shows 100% is not taken for idle.
- **acc3 again, 32 minutes after the kill (14:19 UTC+7, read-only):** two reads said `Idle`, with 100% left. The request killed after 1 s started no window in this one case. That does not prove it never can, so the outcome stays `Unknown` and the unit stays paused.
