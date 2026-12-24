---
name: agy-new-version
description: Re-enable Antigravity multi-account in AI Quota after agy updates itself to a new version. Runs the V10 login-isolation gate, then captures V1 fixtures, adds the capability-matrix row, rebuilds and reinstalls. Use when the dashboard says "agy X is not yet verified to keep logins apart", Ext cards show isolation_unverified, or the user asks to verify or enable a new agy version.
---

# A new `agy` version

AI Quota reads extra Antigravity accounts only on an `agy` version whose login isolation is verified (SPEC 5.5 §3.2, §6.3; ADR 0008). `agy` updates itself, and a version that has not been checked gets `isolation_unverified`: the default login is still read, but Register and the Ext cards are off.

To turn the version on, follow the steps below in order. The previous run, for 1.6.4, is the worked example: `docs/review/evidence/V10-result-agy-1.6.4.md` and commit `df044d5`.

## Rules

- **The Owner signs in; you never do.** Never type, paste or read a sign-in code, token or password. Never open or read token files: list their names and sizes only.
- **Calls allowed:** `agy --version`, `agy login --status`, `agy usage --json`, and `agy login` in a test folder.
  - Never run `agy -p`, a wake, a reset, or anything that spends quota.
  - Never log in or out of the default login.
- **Masking:** run every `agy` call through `scripts/agyiso.py`, which masks emails as `<acct:sha8>` and drops URLs. The sign-in URL is the one thing you give the Owner; it is in `scripts/login.log`. Do not write emails anywhere: the repository is public.
- **Approved design files:** never edit them (`docs/review/SPEC-*`, `PLAN-*`).
- **Git:** commit, push and open PRs only when the user asks. Use a branch and a PR.
- **Language:** reply to the user in Vietnamese; write files in English.

Set `$H = ".claude/skills/agy-new-version/scripts/agyiso.py"`, and run Python with `python -I`. The script takes its folder from the `AGY_FOLDER` environment variable.

## 1. Find the version

- `python -I $H default --version` gives the new version `<ver>`.
- Look for `<ver>` in `crates/aq-providers/data/capability-matrix.json`. If it is already there with `"loginIsolation": "verified"`, the release just needs to be installed: go to step 6.
- `aq read` (`%LOCALAPPDATA%\AI-Quota\bin\aq.exe read`) shows which Ext cards exist; note their folders.

## 2. Checks before sign-in

Use a new, empty test folder: `AGY_FOLDER=D:\aq-test\v10-<ver>`.
1. `python -I $H default login --status` — note the default tag.
2. `python -I $H iso login --status` and `python -I $H iso-novar login --status` — both must say "not signed in".
3. `python -I $H creds` — note the targets.
4. Bonus: run `iso login --status` with `AGY_FOLDER` set to each registered Ext folder. If each still shows its own account, the file token format did not change.

## 3. The Owner signs in

1. Run `python -I $H login` in the background. It ends when the sign-in finishes, or times out after 10 minutes.
2. Read the URL from `scripts/login.log` and give it to the Owner. Ask the Owner to sign in with an account that is **not** the default one.
3. **A known trap.** `agy` opens a tab in the normal browser, and that tab may complete the sign-in with whichever Google account is already open. In the 1.6.4 run this happened three times. If the result is an account you already have, give the Owner this command to run in their own PowerShell window. It prints the URL, waits for the code, and the Owner pastes the code there, not to you:

   ```powershell
   $env:USERPROFILE='<folder>'; $env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE='true'; Set-Location '<folder>'; & "$env:LOCALAPPDATA\agy\bin\agy.exe" login --no-browser
   ```

   Tell the Owner to open the URL in an incognito window and to close the window afterwards.

## 4. Checks after sign-in (V10)

Every row must hold for a PASS.

| # | Check | Pass when |
|---|---|---|
| 1 | `iso login --status` | the new tag |
| 2 | `default login --status` | the same default tag as before |
| 3 | `iso-novar login --status` | "not signed in" (no fallback to the default) |
| 4 | `files` | `.gemini\antigravity-cli\antigravity-oauth-token-unified` exists |
| 5 | `creds` | the same targets as before sign-in |
| 6 | `iso usage --json` against `default usage --json` | different values, both `SUCCESS` |
| 7 | 3 rounds; each round reads `default`, the new folder and each Ext folder at the same time | every read shows its own account's values |
| 8 | `default login --status` again | unchanged |

Write `docs/review/evidence/V10-result-agy-<ver>.md`, copying the layout of the 1.6.4 file. Use tags only, never emails.

**On FAIL:** stop. That version stays single-account (A1). Report to the user which check failed. To show the "keeps one login" banner, a `not_isolated` matrix row is needed, but it needs V1 fixtures first. Ask the user before adding one.

## 5. On PASS: fixtures, matrix and release

1. **Matrix row.** Copy the latest `agy` entry in `capability-matrix.json`, then set `version`, `"loginIsolation": "verified"` and `evidence`. This must come first, because `aq-capture --profile` refuses a version that is not verified.
2. **V1 fixtures in both shapes.** `cargo build -p aq-capture --release`, then run:
   - `target\release\aq-capture.exe agy --binary <agy.exe> --profile <folder> --fixtures tests/fixtures/protocol --name second-login`;
   - `... --default-login --fixtures tests/fixtures/protocol --name default-login`.

   The shape (`weekly-only` or `5h-weekly`) comes from the response. The V1 test needs both shapes for every verified version. Use an Ext folder whose account shows only a weekly bucket for `weekly-only`, and the default login for `5h-weekly`. If no account gives the missing shape, tell the user instead of faking it.
3. **Leak scan.** Search `tests/fixtures/protocol/agy/<ver>` for emails, user paths and token prefixes (`ya29`, `eyJ`, `1//0`). Only `user-1@example.invalid` may appear.
4. **Records.**
   - Add two rows to `tests/fixtures/protocol/README.md`.
   - Add a line under M4b and in the V10 note in `docs/PROGRESS.md`.
   - Update the version list in `docs/release/RELEASE-NOTES-0.1.md` (or the current notes).
5. **Checks.**
   - `pwsh -NoProfile -File scripts/check.ps1` must exit 0. If it fails only on formatting, run `cargo fmt --all` and run it again.
   - Then run `pwsh -NoProfile -File scripts/m8-e2e.ps1`; it rebuilds the package into `dist\`.
6. **Install.**
   - Ask the user to close the AI Quota window, including the tray icon.
   - Run `powershell.exe -NoProfile -ExecutionPolicy Bypass -File dist\ai-quota-<app ver>\install.ps1`. It checks `SHA256SUMS`, activates the version and reopens the window.
7. **Verify** with `aq read`. Each Ext card on `<ver>` must show `attemptStatus = ok`, `fresh = true` and its own values.
8. **Report** to the user, and offer to commit on a branch with a PR.

## Adding another account (any verified version)

1. Make a new folder outside `D:\aq-test`, for example `D:\aq-accounts\agy-<n>`. Run steps 3 and 4.1–4.3 there.
2. Check that the new tag differs from every existing card's account. If it does not, warn about the duplicate before the user registers anything.
3. The Owner then uses **Register existing…** in the Antigravity tab. v0.1 has no CLI command for this, and Add account for Antigravity comes in M5.
4. Tell the user never to move or rename a registered folder.
