# agy gates: V10 and V1

V10 comes first: on a version that ignores the isolation variable, a run in a managed folder could read or replace the default login. Until step 3 of "Before the sign-in" has passed, run the new version only in the empty test folder and as the default login.

Use `$H = ".claude/skills/cli-new-version/scripts/agyiso.py"` for every `agy` call in V10. It masks emails, and takes its folder from `AGY_FOLDER`. Worked example: `docs/review/evidence/V10-result-agy-1.6.4.md`.

## V10 · Login isolation

### Before the sign-in

Set `AGY_FOLDER` to a new, empty folder: `D:\aq-test\v10-<ver>`.

1. `python -I $H default login --status`: note the default tag.
2. `python -I $H creds`: note the credential targets.
3. `python -I $H iso login --status` and `python -I $H iso-novar login --status`: both must say "not signed in". If either shows an account, V10 has failed; stop here.
4. With `AGY_FOLDER` set to each managed folder (`%LOCALAPPDATA%\AI-Quota\profiles\agy\<accountRef>\g<generation>`), `iso login --status` must show that folder's own account. This proves that the token files of the older version still work.

### The Owner signs in

1. Set `AGY_FOLDER` back to the test folder and run `python -I $H login` in the background. It ends with the sign-in, or after 10 minutes.
2. Give the Owner the URL from `scripts/login.log`, next to `agyiso.py`. The account must not be the default one.
3. **A known trap:** `agy` also opens a tab in the normal browser, and that tab may finish the sign-in with the Google account that is open there. If the result is the default account, give the Owner this for their own PowerShell window. The code is pasted there, not to you:

   ```powershell
   $env:USERPROFILE='<test folder>'; $env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE='true'; Set-Location '<test folder>'; & "$env:LOCALAPPDATA\agy\bin\agy.exe" login --no-browser
   ```

   The Owner opens the URL in an incognito window, and closes the PowerShell window afterwards.

### After the sign-in

| # | Check | Pass when |
|---|---|---|
| 1 | `iso login --status` | the new account's tag |
| 2 | `default login --status` | the same tag as before |
| 3 | `iso-novar login --status` | "not signed in" (no fallback to the default) |
| 4 | `files` | `.gemini\antigravity-cli\antigravity-oauth-token-unified` exists |
| 5 | `creds` | the same targets as before |
| 6 | `iso usage --json` and `default usage --json` | both `SUCCESS`, with different values |
| 7 | 3 rounds; each reads the default, the test folder and every managed folder at the same time | every read shows its own account's values |
| 8 | `default login --status` again | unchanged |

PASS: every row holds. Then set `"loginIsolation": "verified"`.

**On FAIL** `agy` stays single-account on this version. Leave `loginIsolation` at `not_isolated`, skip V5, and ask the Owner whether to ship a row that only confirms the default login.

## V1 · Reads

`aq-capture --profile` refuses a version whose row is not `verified`, so this comes after V10.

```powershell
$agy = "$env:LOCALAPPDATA\agy\bin\agy.exe"
cargo run -q -p aq-capture -- agy --binary $agy --profile <folder> --fixtures tests/fixtures/protocol --name second-login
cargo run -q -p aq-capture -- agy --binary $agy --default-login --fixtures tests/fixtures/protocol --name default-login
```

The response decides the shape, `weekly-only` or `5h-weekly`, and the V1 test needs both for a verified version. If the two captures have the same shape, try the other managed folders. If no account gives the missing shape, tell the Owner; a fixture is always a real recording.

PASS: `cargo test -p aq-providers --test m2_v1_fixtures` passes, and the values match the cards.

The test folder now holds a valid login. Tell the Owner that they may delete it.
