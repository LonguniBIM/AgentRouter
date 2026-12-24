# AI Quota 0.1.0 — release notes

AI Quota shows the Codex and Antigravity quota of many accounts on one Windows dashboard, and answers `aq read`, `aq pick codex` and `aq plan` for scripts. Design: SPEC and PLAN 5.6 (amendments A1–A5).

## In this release (v0.1)

- Dashboard (`aq-gui.exe`): cards, search, filter, sort, pin, nickname, rotation line, badge, tray, optional toasts.
- CLI (`aq.exe`): `read [--provider codex|antigravity] [--refresh] [--all]`, `pick codex`, `plan [--provider …]`, and the operator command `activate <version>`. Exit codes are listed in SPEC §6.5.
- Inventory: default logins are discovered; existing Codex homes can be registered, and Antigravity folders too on an isolation-verified `agy` (1.6.3 or 1.6.4). A folder belongs to one card; if a card's login is now in another folder, registering that folder moves the card there. Any other `agy` version reads only the default login, and the tab says that version is not yet verified. Add account (managed `g1`).
- Antigravity: monitored read-only. On a version that is not isolation-verified, only the machine's default login is read.
- State in `%LOCALAPPDATA%\AI-Quota` (SQLite), with activation, backups and state-loss recovery (SPEC §6.7), including Try again and Start over for a blocked recovery.

Not in v0.1: the `codex.exe` shim and `aq run codex` (v0.2), wake (v0.2), reset (v0.3), Re-login, Hide and the full Manage window (v0.2).

## Package

| File | What it is |
|---|---|
| `aq-gui.exe` | The window. |
| `aq.exe` | The command line. |
| `capability-matrix.json` | The capability matrix in force (a copy; the programs carry the same data built in). |
| `RELEASE-NOTES.md` | This file. |
| `install.cmd`, `install.ps1` | The installer (double-click `install.cmd`). |
| `VERSION` | The version of this package. |
| `SHA256SUMS` | SHA-256 of every other file. |

The package holds no profiles, credentials, session copies or fixtures.

## Install

Extract the zip, then double-click **`install.cmd`** in the extracted folder. It:
1. checks every file against `SHA256SUMS`;
2. copies the package to `%LOCALAPPDATA%\AI-Quota\versions\0.1.0\`;
3. runs that copy's `aq.exe activate 0.1.0` (the activation procedure, SPEC §6.7);
4. adds an **AI Quota** shortcut to the Start Menu, pointing at `%LOCALAPPDATA%\AI-Quota\bin\aq-gui.exe`, and opens the window.

Running `install.cmd` again is harmless. It does not change `PATH`. If it stops, the window stays open with the reason:
- exit 2: a file does not match `SHA256SUMS`; download the package again;
- exit 3: a file is in use; close AI Quota and run it again;
- exit 7: the state was written by a later version (see Upgrade and rollback);
- exit 8: blocked, or the lock was busy; open AI Quota, resolve what it shows, and run it again (it continues where it stopped);
- exit 9: another activation or recovery is running.

By hand, without the installer: copy the package folder to `%LOCALAPPDATA%\AI-Quota\versions\0.1.0\` and run `%LOCALAPPDATA%\AI-Quota\versions\0.1.0\aq.exe activate 0.1.0`; it exits 0 when done.

A running AI Quota window is asked to close during an activation. Automation stays suspended after every activation until the user turns an opt-in back on (none exist in v0.1).

## Upgrade and rollback

Both are the same activation procedure towards another version. To upgrade, run the new package's `install.cmd`. To roll back, run `aq activate <x.y.z>` towards a version already under `versions\`. Within schema major 1 no restore is needed and no data is lost. Towards an older major the older build opens the state read-only. State-loss recovery is a separate flow, offered by the window.

Run a rollback with the `aq.exe` of the version you are leaving. If a later minor raised the writer minor, the older build can only read the state: its own `aq activate` exits 7 and changes nothing, and the message says to use the later build's `aq.exe`.

## Where the data is

`%LOCALAPPDATA%\AI-Quota`: `state.db`, `settings.json`, `backups\`, `recovery\<id>\` (evidence of a recovery, never deleted automatically), `profiles\` (managed logins; only your Windows user can open it), `versions\`, `bin\`.

## Release checks (M8)

On the release package, with fake CLIs and temporary data roots: T23–T25, T48, T51, T53 (end to end, with real process kills) and T57 pass; V2 holds on the release build; V8 stands as accepted (ADR 0003); V9 is accepted on a 120-cycle run of the final build (D30; committed memory levels off at about 58 MiB). `cargo audit` reports no vulnerability and `cargo deny check` passes. Details: `docs/review/evidence/M8-release-report.md` in the source repository.
