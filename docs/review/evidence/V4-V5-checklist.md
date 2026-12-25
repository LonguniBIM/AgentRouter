# Gates V3, V4 and V5 — checklist for the Owner

**Status: V3 PASS on 2026-12-25 (`V3-result.md`); V4 PASS on 2026-12-25 (`V4-result.md`); V5 PASS on 2026-12-25 (`V5-status.md`).** The matrix records the results (D62); this list stays for the next CLI versions. V3 is read-only. V4 and V5 send real requests: they use quota and start a 5-hour window. They run only after the Owner says yes in the session that runs them. Until they pass for a version, `idle`, `wake`, `wakeCompletionSignal` and `wakeModel` in `crates/aq-providers/data/capability-matrix.json` stay as they are for it, and no build wakes anything on it.

Run everything from the repository root. Folder paths and results stay on this machine: the tools print no e-mail, account id or token, and the raw results go to `target\m6b\`, which is not committed.

## V3 · Codex idle (read-only)

1. Pick at least 3 accounts whose 5h window is **idle** (just after a reset, or not used that day) and at least 3 that are **active** (used within the last hours). An account can count again later in the other group.
2. Run from a PowerShell 7 prompt, with the `CODEX_HOME` folders:

   ```powershell
   ./scripts/m6b/v3-idle.ps1 -Idle <dir>,<dir>,<dir> -Active <dir>,<dir>,<dir>
   ```

3. PASS: `V3 PASS`. On any other result Codex wake stays off.

## V4 · Codex wake (codex 0.179.0, Owner present)

Needs V3 PASS, and one opted-in account with an idle window for each run: one completed run and one killed run.

1. Choose the cheapest model that codex 0.179.0 lists (its model picker). The CLI lists no price, so this is the Owner's choice (D52).
2. Read-only run. It must say `idle: true` and show the request it would send:

   ```powershell
   ./scripts/m6b/wake-gate.ps1 -Gate V4 -Folder <CODEX_HOME> -Model <model>
   ```

3. **Owner's yes**, then the one request: the same command with `-OwnerApproved`.
   - PASS: outcome `Done`, window active, `classifiedMs` ≤ 60000, the 5h use up by at most 1 point, `requests: 1`.
   - Record `exitCode` and `finalMessage` (length and first characters).
4. **Owner's yes**, then the killed run on another idle account: add `-OwnerApproved -KilledRun`.
   - Antigravity: do not plan it right after a used window ends. The next window has followed directly, twice (`V5-status.md`). Choose a time after a long pause.
   - PASS: `killed: true`, outcome `Unknown`.
   - Look at that account again after 30 minutes: did the provider start a window anyway? Record it either way.
5. The "unit paused, no further request" half of the killed run is a rule of the application, not of the CLI. It is covered on fakes by `t34_03_11_*` and `t34_15_*`.

## V5 · Antigravity wake (Owner present)

Needs a **managed profile** on an isolation-verified `agy` version (installed: 1.6.4), with idle Gemini and `3p` 5h buckets. Never the default login: the tool refuses the real `USERPROFILE`.

1. Choose a light Gemini model from `agy models`.
2. The same three commands as V4 with `-Gate V5 -Folder <profile>`: read-only, then `-OwnerApproved`, then `-OwnerApproved -KilledRun` on another idle profile.
3. PASS for the completed run: outcome `Done`; the Gemini 5h bucket has a reset time; every other group's 5h bucket still has fraction 1 and no reset time; `sameLogin: true`.
4. Also record whether `agy` left a shared server running after the child exited (D57).

## After a PASS

1. Write `V3-result.md`, `V4-result.md`, `V5-result.md` next to this file (no folder paths, no e-mail).
2. In the matrix row of that exact version, set `idle: true` (V3), then `wake: true`, `wakeModel`, and `wakeCompletionSignal: { "exitCode": 0, "finalMessagePrefix": "<recorded>" }`.
3. `m2_capabilities_idle` and `t34_19_*` pin the shipped values (wake off), so update both in the same commit. Run `scripts/check.ps1`.
