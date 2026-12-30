# Gates of agy 1.6.6 (2026-12-30/31): V10, V1 and V5 PASS

`agy` was installed at 1.6.6 on 2026-12-30 after 1.6.5's auto-updater failed mid-swap. The gates were run on the Owner's PC, at the Owner's request, with `agyiso.py`, `aq-capture` and `aq-wake-gate`. Accounts are shown only as `<acct:sha8>`; token files were never read, only their names and sizes were listed.

| Gate | Result |
|---|---|
| V10 login isolation | **PASS** |
| V1 fixtures | **PASS**, both shapes |
| V5 idle and wake | **PASS**: one completed and one killed run, on two accounts |

## V10

A profile run sets `USERPROFILE=<folder>` and `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`; a default run removes the variable and keeps the real `USERPROFILE`. The test folder was new and empty.

| # | Check | Result |
|---|---|---|
| 1 | Before the sign-in, the test folder with and without the variable | both exit 1, "not signed in" |
| 2 | Before the sign-in, the default login | `<acct:ec3907a7>` |
| 3 | The three managed folders with a token written by the older version | each signed in as its own account: `<acct:a149eab2>`, `<acct:06d40575>`, `<acct:ec3907a7>` |
| 4 | Profile run after the Owner's sign-in (`--no-browser`, incognito) | `<acct:3d2c0607>` |
| 5 | Default login after the sign-in, and again after the concurrent reads | `<acct:ec3907a7>`, unchanged |
| 6 | Test folder without the variable (no fallback to the default) | exit 1, "not signed in" |
| 7 | Files | `antigravity-oauth-token-unified` (644 B) and the `-session` file (0 B) |
| 8 | Credential targets, names only | the same 4 before and after |
| 9 | `usage --json`, test folder against default | both `SUCCESS`; test is weekly-only (1.0), default is 5h-weekly (weekly 0.874, 5h 0.639) |
| 10 | 3 rounds of 5 overlapping reads: default, test folder, three managed folders | 15 of 15 reads show their own account's weekly reset time and shape |

## V1

- Real fixtures, sanitized: `agy/1.6.6/5h-weekly/default-login` and `agy/1.6.6/weekly-only/second-login` (`<acct:3d2c0607>`).
- `cargo test -p aq-providers --test m2_v1_fixtures`: 6 passed.
- The values equal those of the direct reads.

## V5

Read-only check with `gemini-4-neon-low`, which 1.6.6 still lists: `<acct:a149eab2>` is idle on two reads. The other two managed accounts (`<acct:06d40575>`, `<acct:ec3907a7>`) had active 5h windows at the time of testing.

### The completed run (20:59 UTC+7)

With the Owner's yes, exactly one request was sent on `<acct:a149eab2>`: `gemini-4-neon-low`, prompt `OK`. **PASS.**

| | Before | After |
|---|---|---|
| Gemini 5h | 100%, reset time moving | 99.86%, resets 5 h 0 min 5 s after the send |
| `Claude and GPT models` 5h | 100%, no reset time | the same |

- Exit code 0 after 9.5 s; classified `Done` after 14.7 s (limit 60 s); `sameLogin: true`.
- The reply is free text, 51 characters starting `"Ready to plan. What task would you like to work on?"`, so the signal stays exit code 0 with an empty prefix (D61).
- No `agy` process was left after the run (D57).

### The killed run (04:52 UTC+7, 2026-12-31)

With the Owner's yes, exactly one request was sent on `<acct:06d40575>`, and its process was ended after 1.1 s (`1075 ms`). **PASS:** `killed: true`, outcome `Unknown`, classified after 35.1 s; `sameLogin: true`. Right after it Gemini 5h was still at 100% with no started window (`windowActive: false`), `Claude and GPT models` was unchanged, and no `agy` process was left running.

36 minutes later (05:28 UTC+7, read-only) the account was still idle on two reads: Gemini 5h at 100% with a moving reset time, weekly at 86.98%, `Claude and GPT models` unchanged (100%, no reset time). The killed request opened no window and used no visible quota.

In all, two requests were sent for this gate; nothing was retried.

## Result

The matrix row has `loginIsolation: verified`, `idle` and `wake` on, `wakeModel` `gemini-4-neon-low`, and the signal exit code 0 with an empty prefix. T34 case 19 lists this version. `reset` stays off (V7 was not run).
