# Gates of agy 1.6.5 (2026-12-30): V10, V1 and V5 PASS

`agy` updated itself to 1.6.5 on 2026-12-29. The gates were run on the Owner's PC, at the Owner's request, with the tools of 1.6.4's gates: `agyiso.py`, `aq-capture` and `aq-wake-gate`. Accounts are shown only as `<acct:sha8>`; token files were never read, only their names and sizes were listed.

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
| 2 | Before the sign-in, the default login | `<acct:a149eab2>` |
| 3 | The three managed folders with a token written by the older version | each signed in as its own account: `<acct:a149eab2>`, `<acct:06d40575>`, `<acct:ec3907a7>` |
| 4 | Profile run after the Owner's sign-in | `<acct:06d40575>` |
| 5 | Default login after the sign-in, and again after the concurrent reads | `<acct:a149eab2>`, unchanged |
| 6 | Test folder without the variable (no fallback to the default) | exit 1, "not signed in" |
| 7 | Files | `antigravity-oauth-token-unified` (637 B) and the `-session` file (0 B) |
| 8 | Credential targets, names only | the same 4 before and after |
| 9 | `usage --json`, test folder against default | both `SUCCESS`; Gemini weekly 0.933 against 0.642, with different reset times |
| 10 | 3 rounds of 5 overlapping reads: default, test folder, three managed folders | 15 of 15 reads show their own account's weekly reset time |

Notes:

- **The first sign-in went to the default account** (the known trap: the tab in the normal browser). That folder was not used for the gate. The Owner signed in again with `--no-browser` in a second new folder, which had passed checks 1 and 2 as well.
- **The first try of check 10 showed mixed values. The cause was the test script, not `agy`:** it set the folder with `$env:` inside `ForEach-Object -Parallel`, and the threads share one process environment, so they overwrote each other's folder. One-at-a-time reads were all correct. The counted run gives each child process its own environment.
- The default account's Gemini weekly value alternates between 0.642 and 0.647 from read to read, with the same reset time, also when read one at a time.
- Two more managed folders have no token file. They belong to hidden accounts without a login generation, and were created before 1.6.5 was installed. They were left out.

## V1

- Real fixtures, sanitized: `agy/1.6.5/5h-weekly/default-login` and `agy/1.6.5/weekly-only/second-login` (the older test login `<acct:3d2c0607>`, whose token was written by 1.6.3).
- `cargo test -p aq-providers --test m2_v1_fixtures`: 6 passed.
- The values equal those of the direct reads. The installed app cannot show cards for the managed accounts on this version until the release.

## V5

Read-only check with `gemini-4-neon-low`, which 1.6.5 still lists: `<acct:06d40575>` and `<acct:ec3907a7>` are both idle on two reads.

### The completed run (05:34 UTC+7)

With the Owner's yes, exactly one request was sent on `<acct:06d40575>`: `gemini-4-neon-low`, prompt `OK`. **PASS.**

| | Before | After |
|---|---|---|
| Gemini 5h | 100%, reset time moving | 98.99%, resets 5 h 0 min 5 s after the send |
| Gemini weekly | 93.31% | 92.31% |
| `Claude and GPT models` 5h | 100%, no reset time | the same |

- Exit code 0 after 7.7 s; classified `Done` after 12.8 s (limit 60 s); same login before and after.
- The reply is free text, 55 characters starting "I'm ready to plan.", so the signal stays exit code 0 with an empty prefix (D61).
- No `agy` process was left after the run (list sampled every 0.4 s during it and read again after it), as D57 expects.

### The killed run (05:41 UTC+7)

With the Owner's yes, exactly one request was sent on `<acct:ec3907a7>`, and its process was ended after 1.1 s. **PASS:** `killed: true`, outcome `Unknown`, classified after 36.9 s; same login before and after. Right after it Gemini was still at 100% with no started window, `Claude and GPT models` was unchanged, and no `agy` process was left.

31 minutes later (06:12, read-only) the account was still idle on two reads: Gemini 5h at 100% with a moving reset time, weekly unchanged at 99.96%, `Claude and GPT models` unchanged. The killed request opened no window and used no visible quota.

In all, two requests were sent for this gate; nothing was retried.

## Result

The matrix row has `loginIsolation: verified`, `idle` and `wake` on, `wakeModel` `gemini-4-neon-low`, and the signal exit code 0 with an empty prefix. T34 case 19 lists this version. `reset` stays off (V7 was not run).
