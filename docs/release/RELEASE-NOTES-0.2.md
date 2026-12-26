# AI Quota 0.2.0 — release notes

AI Quota shows the Codex and Antigravity quota of many accounts on one Windows dashboard, and answers `aq read`, `aq pick codex` and `aq plan` for scripts. From v0.2 it can also route `codex` to the account with the most quota left, and start an idle quota window early (wake). Design: SPEC and PLAN 5.11 (amendments A1–A10).

## New in v0.2

- **Accounts.** Add account for Antigravity too, on an isolation-verified `agy` (1.6.3 or 1.6.4). Re-login for both providers: a new login is kept only if it is the same account. Hide (with a confirmation) and restore, and a full Manage window from the tab row.
- **The `codex` shim.** The package ships `codex.exe`, installed as `bin\codex.exe`. It is **off** after install. Turn it on with the **Route `codex` through AI Quota** switch in Settings, or `aq shim enable`; this adds `%LOCALAPPDATA%\AI-Quota\bin` to your User PATH, and touches no other entry. Every `codex` you start then runs with the account AI Quota picked, or as itself when there is no pick. `aq shim disable` takes the entry out again; `aq shim status` says where things stand.
  - Only the Codex desktop bundle 0.179.0 is wrapped. The npm `codex` and any other version pass through unchanged.
  - `aq run codex -- <args>` does the same without the PATH entry.
  - If the real `codex` cannot be started, the shim prints one line starting `aq: ` and exits 127.
- **Auto-switch.** "Auto-switch" in the card menu of a managed Codex account lets AI Quota pick that account for `codex`. It needs auto-refresh on (the window says so). With an opt-in, the target is read every minute while its 5-hour window is under 25 %, otherwise every 5 minutes; other accounts every 15 minutes. The picked account has an accent on its card.
- **Wake.** For a managed account you opt in, AI Quota sends one small request when its quota window is idle, so the window starts early. It is on for Codex 0.179.0 (`gpt-6.2-sol`) and `agy` 1.6.4 (Gemini group, `gemini-4-neon-low`), and off for every other version. The `Desktop` card and registered folders are never woken.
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

## Install and upgrade from v0.1

Extract the zip, then double-click **`install.cmd`** in the extracted folder. It:
1. checks every file against `SHA256SUMS`;
2. copies the package to `%LOCALAPPDATA%\AI-Quota\versions\0.2.0\`;
3. runs that copy's `aq.exe activate 0.2.0` (the activation procedure, SPEC §6.7);
4. adds an **AI Quota** shortcut to the Start Menu, pointing at `%LOCALAPPDATA%\AI-Quota\bin\aq-gui.exe`, and opens the window.

The same steps upgrade a v0.1.0 install: your accounts, logins and settings are kept. After the activation automation stays suspended until you turn an opt-in on (auto-switch or wake).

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

Rollback is the same activation procedure towards an older version. To go back to v0.1.0, **first turn the shim off** (the Settings switch, or `aq shim disable`), then run `%LOCALAPPDATA%\AI-Quota\versions\0.2.0\aq.exe activate 0.1.0`. Within schema major 1 no restore is needed and no data is lost; v0.1.0 has no shim, so `bin\` then holds no `codex.exe`. Towards an older major the older build opens the state read-only. State-loss recovery is a separate flow, offered by the window.

Run a rollback with the `aq.exe` of the version you are leaving. If a later minor raised the writer minor, the older build can only read the state: its own `aq activate` exits 7 and changes nothing.

## Where the data is

`%LOCALAPPDATA%\AI-Quota`: `state.db`, `settings.json`, `capability-overrides.json` (local rows that can only turn capabilities off), `backups\`, `recovery\<id>\` (evidence of a recovery, never deleted automatically), `profiles\` (managed logins; only your Windows user can open it), `versions\`, `bin\`.

## Release checks (M8)

On the release package, with fake CLIs and temporary data roots: T15, T23–T25, T36, T44, T48 (including an upgrade from the v0.1.0 package and back), T51, T53 (end to end, with real process kills) and T57 pass. V3, V4, V5, V6a (on the real User PATH) and V6b passed on 25 Dec 2026. Details: `docs/review/evidence/M8-v0.2-release-report.md` in the source repository.
