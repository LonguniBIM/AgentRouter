# V10 · Antigravity login isolation with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE` (2026-12-23): PASS for agy 1.6.3

Owner-run, in the coordinator session. Each account is shown as a tag: the first 8 hex digits of the SHA-256 of its lower-cased email. No email, token or token file content was printed or stored. Harness: a scratch script that runs `agy` and masks its output (not committed).

**Version.** `agy --version` reported **1.6.3**; the CLI updated itself after M2. 1.6.2 was **not** tested.

**Setup.**
- Default login: `<acct:a149eab2>`.
- Test folder: `D:\aq-test\v10-iso`, new and empty.
- The **iso** runs used `USERPROFILE` = the test folder and `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`.

| # | Run | Result |
|---|---|---|
| 1 | iso `login --status`; iso `--no-server login --status`; test folder without the variable `login --status` | all `not signed in` (exit 1) |
| 2 | iso `login`. The Owner signed in to a second account in the browser. | `Signed in as <acct:3d2c0607>` (exit 0) |
| 3 | iso `login --status`, with and without `--no-server` | `<acct:3d2c0607>` |
| 4 | **default** `login --status` | **`<acct:a149eab2>`, unchanged** |
| 5 | test folder **without** the variable, `login --status` | `not signed in`: no fall-back to the default login |
| 6 | Files in the test folder (names and sizes only) | `.gemini\antigravity-cli\antigravity-oauth-token-unified` (644 B), `…-unified-session` (0 B) |
| 7 | Credential targets (`cmdkey /list`, names only) | The same targets as before the login. Nothing new for the second account. |
| 8 | iso `usage --json` | SUCCESS; `Gemini Models` weekly only (a weekly-only shape) |
| 9 | default `usage --json` | SUCCESS; `Gemini Models` 5h + weekly, `Claude and GPT models` 5h + weekly |
| 10 | iso and default `usage --json` and `login --status`, all four at once | Each returned its own account and shape; no cross-over through a shared CLI server |
| 11 | Both `login --status` again | iso `<acct:3d2c0607>`, default `<acct:a149eab2>` |

## Result

**PASS for agy 1.6.3.** With `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`, a login under a separate `USERPROFILE`:
- is stored as a file in that folder;
- leaves the machine's default login (Credential Manager) unchanged;
- is read back only when the variable is set.

Concurrent reads of two profiles did not mix accounts. C11, which ran without the variable, stays valid as the default behaviour.

## Limits

- One run, one machine, two accounts, and agy 1.6.3 only. **1.6.2 was not tested.**
- The token is a plain file inside the profile folder. It must stay under the user-only ACLs of SPEC §6.4, and the app must never read it.
- Between two reads a few seconds apart, the default account's weekly fraction rose from 0.970 to 0.979. That is only an observation; this run cannot say why.
- The test folder still holds a valid login of `<acct:3d2c0607>`, and `D:\aq-test\agy-weekly` from C11 also remains. Removing them is the Owner's choice.
