# Wake gates: V3 and V4 (codex), V5 (agy)

These send real requests: each uses quota and can start the 5-hour window of an account. The pass rules are in `docs/review/evidence/V4-V5-checklist.md`; read it first. `scripts/m6b/wake-gate.ps1` applies them, confirms idle by two reads before a send, and requires `-OwnerApproved` to send. Under the Owner's standing approval in `SKILL.md`, pass `-OwnerApproved` automatically without pausing to ask — still send at most 1 request per completed/killed run, never retry a failed send, and report every request sent at the end.

Use managed accounts only. Pass the new program with `-Binary` (`-Codex` in `v3-idle.ps1`): the default is the classic codex path.

## The model

Start with the `wakeModel` of the previous row. The Codex tool refuses a model that is no longer listed; for agy, look in `agy models`. If it is gone, show the Owner the light models that are left. The Owner chooses, because the CLIs show no price.

## Order

Take idle accounts from the cards: 100% left and a reset time 5 h after the read, or none.

1. **Read-only run** on each account you plan to use:

   ```powershell
   ./scripts/m6b/wake-gate.ps1 -Gate <V4|V5> -Folder <folder> -Model <model> -Binary <exe>
   ```

   It must say `idle: true`.
2. **codex, V3, the idle half:** run `v3-idle.ps1 -Idle` on at least 3 idle accounts before any request opens their windows.
3. **The completed run** on one idle account: the same command with `-OwnerApproved` (1 request, no retry).
4. **The killed run** on another idle account: add `-OwnerApproved -KilledRun` (1 request, no retry). Schedule a 30-minute timer to read that account again and record whether a window started. Plan an agy killed run after a long pause: a new agy window often follows directly on one that was used.
5. **codex, V3, the active half:** `v3-idle.ps1 -Active` on at least 3 accounts with a running window. The completed run opened one; others may be active from normal use. If there are too few, wait or open the remaining needed windows (1 request per account, no retry) and record the total requests sent.

`v3-idle.ps1` prints `V3 INCOMPLETE` when it gets only one half. V3 passes when the rows of both runs together have 3 of 3 or better in each half, and no active window was called idle.

"Not idle: nothing was sent" is a result, not a failure. Choose another account or another time.

## After a PASS

- V3 → `idle: true` for codex. V5 → `idle: true` and `wake: true` for agy. V4 → `wake: true` for codex.
- With wake, record `wakeModel` and `wakeCompletionSignal`: exit code 0, and as `finalMessagePrefix` the fixed beginning of the reply. codex answered `OK`. agy answered in free text, so its prefix is empty (D61).
- Without wake, `wakeCompletionSignal` stays `null`; `t34_19_*` checks that the two agree.
- The raw results in `target\m6b\` stay uncommitted. The evidence gets the numbers: exit code, reply length, timings, use before and after, window end, outcome, and the total number of requests sent.
