# V10 — Antigravity login isolation, `agy` 1.6.4

**Date** 2026-12-24 · **Run by** the Owner (sign-in) and the coordinator session (checks) · **Result: PASS**

The procedure is the same as for 1.6.3 ([V10-result.md](V10-result.md)). A profile run sets `USERPROFILE=<folder>` and `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`; a default run removes the variable and keeps the real `USERPROFILE`.

- Test folder: `D:\aq-test\v10-164`, new and empty.
- `agy --version` printed `1.6.4`.
- Emails are shown only as `<acct:sha8>`. Token files were never read; only their names and sizes were listed.
- No quota was spent: the only commands were `login`, `login --status` and `usage --json`.

## Checks

| # | Check | Result |
|---|---|---|
| 1 | Before sign-in, the folder is not signed in, with and without the variable | Both runs: exit 1, "not signed in" |
| 2 | Before sign-in, the default login | `<acct:a149eab2>` |
| 3 | `agy login` in the folder with the variable, by the Owner in the browser | exit 0; signed in as `<acct:ec3907a7>` |
| 4 | Profile run after sign-in | `<acct:ec3907a7>` |
| 5 | The default login after sign-in | `<acct:a149eab2>`, unchanged; checked again after the concurrent reads |
| 6 | Profile folder without the variable (no fallback to the default login) | exit 1, "not signed in" |
| 7 | Files in the folder (names and sizes) | `.gemini\antigravity-cli\antigravity-oauth-token-unified` (632 B), the `-session` file (0 B), and an empty IE history file |
| 8 | Credential targets (`cmdkey /list`, names only) | The same 4 targets before and after sign-in. Nothing new for the second account. |
| 9 | `usage --json`, profile against default | Different values per account (Gemini weekly 0.514 against 0.655), and both `SUCCESS` |
| 10 | Concurrent reads, 3 rounds; each round runs 3 reads at once: the default login, the new folder, and the 1.6.3 folder | Every read returned its own account's values; none were mixed |
| 11 | File token written by 1.6.3 (`D:\aq-test\v10-iso`), read by 1.6.4 | Signed in as `<acct:3d2c0607>`, with correct usage. The file store format did not change between the two versions. |

## Conclusion

`agy` 1.6.4 isolates logins under `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` in the same way as 1.6.3.

**What this does not cover yet.** Before profiles on 1.6.4 can be read in a release, the release must have:
- V1 fixtures for 1.6.4 (both shapes);
- a 1.6.4 row in `capability-matrix.json` with `loginIsolation = verified`.

Until then, the app shows 1.6.4 as `isolation_unverified` (SPEC 5.5 §3.2, §6.3).

**Test folders.**
- `D:\aq-test\v10-164` now holds a valid login for `<acct:ec3907a7>`.
- `D:\aq-test\v10-iso` still holds the 1.6.3 test login.
- The Owner may delete either folder.
