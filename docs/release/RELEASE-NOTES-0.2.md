# AI Quota 0.2.8 — release notes

AI Quota shows the Codex and Antigravity quota of many accounts on one Windows dashboard, and answers `aq read`, `aq pick codex` and `aq plan` for scripts. From v0.2 it can also route `codex` to the account with the most quota left, and start an idle quota window early (wake). Design: SPEC and PLAN 5.15 (amendments A1–A14).

**Read before you upgrade from 0.2.0 or older: there is no way back to them.** See [Rollback](#rollback). Between any two versions from 0.2.1 on you can go both ways.

## New in v0.2.8

- **Codex 0.180.0** (classic Codex Desktop) is supported: reading, idle detection, wake (`gpt-6.2-sol`), and the shim (with `--disable daemon_auto_start`) were checked with the real program.
- **`agy` 1.6.6** is supported: reading, more than one account, and wake for the Gemini group (`gemini-4-neon-low`) were checked with the real program.

## New in v0.2.7

- **`agy` 1.6.5** is supported: reading, more than one account, and wake for the Gemini group (`gemini-4-neon-low`) were checked with the real program. In older versions of AI Quota an `agy` that updated itself to 1.6.5 is read for the `Desktop` card only, and its accounts are not woken.
- **The card menu and the Accounts menu close after a choice** by keyboard or screen reader too. Before, they stayed open beside the dialog.

## New in v0.2.6

- **`codex` opens again when AI Quota routes it.** The interactive `codex` ended with `app server did not become ready` and `path must be shorter than SUN_LEN`, because the path of a managed login folder is too long for its shared background server. AI Quota now starts a routed `codex` without that server, by putting `--disable daemon_auto_start` before your arguments. You no longer need `--no-daemon`. With your own login nothing changes.

## New in v0.2.5

- **The window shows its version**: next to the title, in Settings, and in the tooltip of the tray icon. Nothing else changes.

## New in v0.2.4

- **A Store update of Codex Desktop no longer breaks `codex`.** If the recorded Codex Desktop is gone, the shim uses the one that is installed now, and an open AI Quota window finds it too. A Codex version that AI Quota has not checked runs with your own login, is not routed and is not woken.
- `aq shim enable` and the switch in Settings say what to do when they refuse a Codex version.

## New in v0.2.3

- **Codex Desktop from the Microsoft Store.** AI Quota looks for `codex.exe` in `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\` first, then in the installed `OpenAI.Codex_*` package. Of several installed packages it takes the newest.
- **Codex 0.180.0-alpha.5.1** is supported: reading, wake (`gpt-6.2-sol`) and the shim were checked with the real program.
- In v0.2.3 a Store update of Codex Desktop stopped `codex` through the shim until you turned the shim off. v0.2.4 follows the update by itself. If you also have the classic Codex Desktop, AI Quota uses that one.

## New in v0.2.2

- **"Not read: Google asks you to verify this account".** An Antigravity card says so when Google refuses the quota until you verify the account; before, it said "Read failed: CLI error". To fix it, start `agy` with that login, open the verification link it shows, check that the page is on `accounts.google.com`, quit `agy` without sending a prompt, then refresh. For the `Desktop` card start `agy` as usual; for another card set `USERPROFILE` to its login folder and `AGY_CLI_FORCE_FILE_TOKEN_STORAGE` to `true` in that terminal first. `aq read` still reports `attemptStatus: "error"`.
- **An update, a recovery or a change in Settings no longer fails because another program has the file open for a moment** (a virus scanner, a backup). AI Quota waits up to half a second for `activation.json` or `settings.json`.

## New in v0.2.1

- **Delete an account.** *Delete…* (an account whose login AI Quota keeps) or *Remove from list…* (a folder you registered) is last in the card menu, and in Manage for hidden accounts too. A dialog says what goes and what stays, with **Cancel** as the default. It cannot be undone.
  - *Delete…* deletes the login folder of that account with every login in it, and its name, settings and history in AI Quota. It does not sign you out at the provider.
  - *Remove from list…* never opens, changes or deletes your folder.
  - The login folder is deleted only if AI Quota can prove that it belongs to this account. If it cannot, the folder stays and Manage lists it; the dialog says so first. For an account from an older version the proof is made by its first successful read in 0.2.1.
  - **Close the `codex` and `agy` sessions of that account first.** AI Quota refuses while a program has a file or folder of the login open, and while a `codex` that it started is running. It cannot see a program that only remembers the folder; that program loses its login.
  - An account with an open or unresolved wake or reset request cannot be deleted. The `Desktop` card cannot be deleted. There is no `aq` command for it.
  - If a program or a power loss interrupts the deletion, the next start of the window finishes it or puts the folder back. What cannot be finished is listed in Manage as *Cleanup pending*.
  - Delete and add an account again, and its wake pause is still there: a deletion is not a way around it.
- **Login folders are never mixed up.** New accounts get an id with a random part, so an account never finds the folder of an earlier one. Folders that no account uses are kept and listed in Manage. Nothing deletes them for you.
- **State recovery** no longer binds a card to a login folder that it cannot prove is that account's. If a saved copy of the old database goes missing during a recovery, you can put it back, or go on without the lost state.

## New in v0.2.0

- **Accounts.** Add account for Antigravity too, on an isolation-verified `agy` (1.6.3, 1.6.4, 1.6.5 or, from v0.2.8, 1.6.6). Re-login for both providers: a new login is kept only if it is the same account. Hide (with a confirmation) and restore, and a full Manage window from the tab row.
- **The `codex` shim.** The package ships `codex.exe`, installed as `bin\codex.exe`. It is **off** after install. Turn it on with the **Route `codex` through AI Quota** switch in Settings, or `aq shim enable`; this adds `%LOCALAPPDATA%\AI-Quota\bin` to your User PATH, and touches no other entry. Every `codex` you start then runs with the account AI Quota picked, or as itself when there is no pick. `aq shim disable` takes the entry out again; `aq shim status` says where things stand.
  - Only Codex Desktop 0.179.0, 0.180.0-alpha.5.1 and, from v0.2.8, 0.180.0 are wrapped. The npm `codex` and any other version pass through unchanged.
  - `aq run codex -- <args>` does the same without the PATH entry.
  - If the real `codex` cannot be started, the shim prints one line starting `aq: ` and exits 127.
- **Auto-switch.** "Auto-switch" in the card menu of a managed Codex account lets AI Quota pick that account for `codex`. It needs auto-refresh on (the window says so). With an opt-in, the target is read every minute while its 5-hour window is under 25 %, otherwise every 5 minutes; other accounts every 15 minutes. The picked account has an accent on its card.
- **Wake.** For a managed account you opt in, AI Quota sends one small request when its quota window is idle, so the window starts early. It is on for Codex 0.179.0, 0.180.0-alpha.5.1 and, from v0.2.8, 0.180.0 (`gpt-6.2-sol`) and `agy` 1.6.4, 1.6.5 and, from v0.2.8, 1.6.6 (Gemini group, `gemini-4-neon-low`), and off for every other version. The `Desktop` card and registered folders are never woken.
  - Wake runs only when the application starts. An opt-in, or a Yes in the re-enable dialog, takes effect at the next start.
  - **If you quit AI Quota while a wake request is running**, the request ends with it. At the next start that wake is recorded as unknown and the account's wake is paused until you re-enable it in the dialog (D55).
  - If a result cannot be told apart from your own use, wake pauses for that account and asks you.
- **Uninstall.** `%LOCALAPPDATA%\AI-Quota\bin\uninstall.cmd` (see below).

Not in v0.2: reset (v0.3).

## Package

| File | What it is |
|---|---|
| `aq-gui.exe` | The window. |
| `aq.exe` | The command line. |
| `codex.exe` | The shim. Off until you turn it on. |
| `capability-matrix.json` | The capability matrix in force (a copy; the programs carry the same data built in). |
| `RELEASE-NOTES.md` | This file. |
| `install.cmd`, `install.ps1` | The installer (double-click `install.cmd`). |
| `uninstall.cmd` | The uninstaller; installed as `bin\uninstall.cmd`. |
| `VERSION` | The version of this package. |
| `SHA256SUMS` | SHA-256 of every other file. |

The package holds no profiles, credentials, session copies or fixtures.

## Install and upgrade

Extract the zip, then double-click **`install.cmd`** in the extracted folder. It:
1. checks every file against `SHA256SUMS`;
2. copies the package to `%LOCALAPPDATA%\AI-Quota\versions\0.2.8\`;
3. runs that copy's `aq.exe activate 0.2.8` (the activation procedure, SPEC §6.7);
4. adds an **AI Quota** shortcut to the Start Menu, pointing at `%LOCALAPPDATA%\AI-Quota\bin\aq-gui.exe`, and opens the window.

The same steps upgrade any older install: your accounts, logins and settings are kept. **Every activation turns auto-switch and wake off for every account**: note which ones are on before you upgrade, and turn them on again after it.

After the upgrade, **delete the older folders under `%LOCALAPPDATA%\AI-Quota\versions\`** (`0.1.0`, `0.2.0`; `0.2.1` and later can stay) and older extracted packages, so that no older window can be started by mistake.

If an older version left a **state recovery** unfinished, finish it with this version: open the window and choose *Rebuild from the saved copies*. Do not start the older version again.

Running `install.cmd` again is harmless. **It does not change `PATH`**: the shim stays off until you turn it on. If it stops, the window stays open with the reason:
- exit 2: a file does not match `SHA256SUMS`; download the package again;
- exit 3: a file is in use; close AI Quota and run it again;
- exit 7: the state was written by a later version (see Rollback);
- exit 8: blocked, or the lock was busy; open AI Quota, resolve what it shows, and run it again (it continues where it stopped);
- exit 9: another activation or recovery is running.

## Uninstall

Double-click **`%LOCALAPPDATA%\AI-Quota\bin\uninstall.cmd`** (or `uninstall.cmd` in the extracted package) and confirm. It:
1. stops if a program of AI Quota is running (exit 3) — close the window and any `codex` started through the shim first;
2. runs `aq shim disable`, so your User PATH no longer holds the AI Quota entry; every other entry stays as it was. If that fails, nothing is deleted (exit 4);
3. removes the Start Menu shortcut, `bin\` and `versions\`.

It **keeps** your data in `%LOCALAPPDATA%\AI-Quota`: `state.db`, `settings.json`, `backups\`, `recovery\` and `profiles\` (your managed logins). Delete that folder yourself if you want them gone. Running it again says there is nothing to do.

## Rollback

**There is no way back to v0.2.0 or older.** They can only read the state of 0.2.1 and later (schema 1.1), and `aq activate` of any older version exits 7 and changes nothing. A fault in 0.2.1 or later is fixed by a later version.

If you start an older `aq-gui.exe` directly, it shows an error or a read-only board, and reads, adds and deletes nothing. **One case is dangerous:** if both `activation.json` and `state.db` are lost, and you then choose *Start empty* in the old window, **that old version deletes your login folders**. This is why the older folders under `versions\` should be deleted. If you see "State recovery required", check first that the window is 0.2.1 or later (`bin\VERSION`, or start it from the Start Menu).

From 0.2.1 on, going to another version of the same major is the same activation procedure: no restore, no data loss, and 0.2.1 is the oldest target. State-loss recovery is a separate flow, offered by the window.

## Where the data is

`%LOCALAPPDATA%\AI-Quota`: `state.db`, `settings.json`, `capability-overrides.json` (local rows that can only turn capabilities off), `backups\`, `recovery\<id>\` (evidence of a recovery, never deleted automatically), `profiles\` (managed logins; only your Windows user can open it), `versions\`, `bin\`.

## Known limits

- `codex app-server daemon start` and `codex remote-control` still fail in a managed login folder. Use them with your own login: set `AQ_BYPASS` to `1` in that terminal first.
- A program that only knows the path of a login folder, and has nothing open in it, does not prevent a deletion.
- A power loss was not tested.
- A managed or registered Codex account was not part of the read-only check against the real CLIs.

## Release checks (M8)

On the release package, with fake CLIs and temporary data roots: T23–T25, T36, T48, T51, T53 (end to end, with real process kills), T57, and T62: the upgrade from the real v0.2.0 programs, what they can and cannot do afterwards, and the takeover of a recovery that they left unfinished. Details: `docs/review/evidence/M5b-delete-account-report.md` in the source repository.
