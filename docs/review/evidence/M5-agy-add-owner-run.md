# M5 — Owner-run Antigravity Add on the real CLI

**Status: PASS (run by the Owner on 2026-12-24).** This is the procedure for the M5 exit item "one Owner-run Antigravity Add on the real CLI, recorded like V10" (PLAN 5.6 §2, row M5; SPEC 5.6 §5.3). The Owner signs in; the session only runs the checks and records them here, as for [V10-result-agy-1.6.4.md](V10-result-agy-1.6.4.md).

## Rules for the run

- The data root is a **new** test folder, `D:\aq-test\m5-add`. The installed app keeps its own data root and is not touched.
- `D:\aq-test\v10-iso`, `D:\aq-test\v10-164` and `D:\aq-accounts\agy-3` are in use by the installed app. They are not used, moved or deleted. The check script refuses them.
- Use a Google account that is **not** the default Antigravity login of this PC. Otherwise the Add is a duplicate of nothing and simply works, which proves less.
- Emails and keys are shown only as `<acct:sha8>`. Token files are never read (names and sizes only). Credential Manager is not read.
- Real CLI commands: `agy --version` and `agy login --status` by the script; `agy login`, `login --status` and `usage --json` by the app during the Add. No `agy -p`, no wake, no reset.

## Known risks this run is meant to show

1. **The app runs `agy login` with no console and stdin closed.** `agy` 1.6.4 may need a terminal (it has an interactive auth-method chooser) or print its link only when it has one. If the Add fails at once, or waits without a link, record the message shown. Neither outcome is a security problem: the folder is deleted and nothing is added.
2. **`agy login` opens the default browser by itself.** `agy login --help` (1.6.4) says so: only `--no-browser` prints the URL instead, and that mode needs the authorization code pasted back on stdin, which the app does not offer. The app never opens a link (SPEC §5.3), but `agy` itself does, and that tab may use a Google account that is already signed in there (the known V10 trap). If a tab opens, close it, and open the link the app shows in a private (incognito) window instead. If no link is shown, choose "Use another account" in that tab.
3. **The failure-reason phrases** (rate limit, verification required, and so on) are matched by keywords that have not been seen in real `agy` output yet. If a failure is shown as "ended with exit code N", record the CLI text it printed (masked) so that a fixture can be added.

## Procedure

Run each command in its own PowerShell window, from the repository root of this branch.

1. Build the app.

   ```powershell
   cargo build --release -p aq-gui -p aq-cli
   ```

2. Check the starting point. The data root must not exist yet, or be empty.

   ```powershell
   $env:AQ_DATA_ROOT = 'D:\aq-test\m5-add'; python -I scripts/m5/agy_add_check.py before
   ```

3. Start the test window on that data root.

   ```powershell
   $env:AQ_DATA_ROOT = 'D:\aq-test\m5-add'; .\target\release\aq-gui.exe
   ```

4. In the window, open the **Antigravity** tab. It must show **Add…** (only on an isolation-verified `agy`, such as 1.6.3 or 1.6.4). Click **Add…**, then **Sign in**.
5. If the window shows a link, open it in a private browser window and sign in with the test account. If `agy` opened a tab by itself, see risk 2.
6. When the window says **Account added** (or **Nothing was added**), note the text, close the dialog, and wait for the new card's first read.
7. Close the test window. Then run the checks.

   ```powershell
   $env:AQ_DATA_ROOT = 'D:\aq-test\m5-add'; python -I scripts/m5/agy_add_check.py after
   ```

8. Optional, for Re-login (SPEC §5.4): start the window again, open the card's menu, choose **Re-login…**, and sign in with the **same** test account. Then run step 7's command again. `g2` must be active and `g1` must still exist.

## Checks to record

| # | Check | Expected | Result |
|---|---|---|---|
| 1 | `agy --version` | 1.6.3 or 1.6.4 (isolation-verified) | 1.6.4 |
| 2 | The default login before the Add | `<acct:…>` (record it) | `<acct:a149eab2>` |
| 3 | What the window showed during the sign-in: a link as text, a browser tab opened by `agy`, neither | Recorded as seen | `agy login` opened a browser tab by itself (Owner's report); the Owner signed in with the test account. The login ran with stdin closed and no console (risk 1 did not happen). |
| 4 | Outcome | "Account added", label `AG 1` | Account added, `AG 1` (Owner's report; catalog below) |
| 5 | Catalog | one managed `agy-ag1` row, key `<acct:…>` of the test account, active `g1`, `g1` promoted | `agy-ag1` (AG 1), managed, key `<acct:06d40575>`, active `g1`, `g1` promoted; `catalog.revision` 1 |
| 6 | Files in `profiles\agy\agy-ag1\g1` | `.gemini\antigravity-cli\…` token and session file names only | `antigravity-oauth-token-unified` (638 B) and `-session` (0 B) under `.gemini\antigravity-cli`, plus `agy`'s own cache, logs, built-in skills and `.gemini\config`, and one empty `AppData\…\History.IE5\container.dat`: all inside `g1` |
| 7 | Profile run in `g1` (with the variable) | Signed in as the test account `<acct:…>` | exit 0, signed in as `<acct:06d40575>` |
| 8 | `g1` without the variable | Not the test account (no fallback to the profile) | exit 1, not signed in |
| 9 | The default login after the Add | Same `<acct:…>` as check 2 | `<acct:a149eab2>`, unchanged |
| 10 | Published units | `ok` for both groups of `agy-ag1` | `ok` for both groups of `agy-ag1` and of the default login (agy 1.6.4) |
| 11 | `profiles\` ACL | Protected; only `<me>` with full control, inherited by the children (D23) | one entry, `<me>:(OI)(CI)(F)`, not inherited |
| 12 | Optional Re-login | `g2` active and promoted, `g1` kept, revision + 1 | Not run (optional) |

## Result

**PASS.** The Owner added a second Google account through the window on the real `agy` 1.6.4. Its login is in `g1` only (checks 7, 8), the default login is unchanged (checks 2, 9), both of its model groups were read (check 10), and `profiles\` is user-only (check 11).

Findings:
- `agy login` ran without a console and with stdin closed, and opened the default browser by itself (risk 2 and Q45). The Owner decided to keep this (Q45 option a, D36).
- No failure was seen, so the failure-reason keywords (risk 3, Q46) are still unverified on the real CLI.
- The check script first printed the default unit's full key (a SHA-256 of the e-mail, not the e-mail) in the "published" lines. It now masks keys as `<acct:sha8>`; the output above is from the fixed script.

The test data root `D:\aq-test\m5-add` holds a valid login for the test account. The Owner may delete it.
