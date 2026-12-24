# AI Quota 0.1.0 — release notes

AI Quota shows the Codex and Antigravity quota of many accounts on one Windows dashboard, and answers `aq read`, `aq pick codex` and `aq plan` for scripts. Design: SPEC and PLAN 5.5 (amendments A1–A4).

## In this release (v0.1)

- Dashboard (`aq-gui.exe`): cards, search, filter, sort, pin, nickname, rotation line, badge, tray, optional toasts.
- CLI (`aq.exe`): `read [--provider codex|antigravity] [--refresh] [--all]`, `pick codex`, `plan [--provider …]`, and the operator command `activate <version>`. Exit codes are listed in SPEC §6.5.
- Inventory: default logins are discovered; existing Codex homes can be registered, and Antigravity folders too on an isolation-verified `agy` (1.6.3). Add account (managed `g1`).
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
| `SHA256SUMS` | SHA-256 of every file above. |

The package holds no profiles, credentials, session copies or fixtures.

## Install (activation procedure, SPEC §6.7)

1. Check the files against `SHA256SUMS`.
2. Copy the package folder to `%LOCALAPPDATA%\AI-Quota\versions\0.1.0\`.
3. Run `%LOCALAPPDATA%\AI-Quota\versions\0.1.0\aq.exe activate 0.1.0`. It exits 0 when done. `%LOCALAPPDATA%\AI-Quota\bin\` then points at `versions\0.1.0\`.
   - Exit 8: blocked, or the admission lock was not obtained in 10 s. Open AI Quota, resolve what it shows, and run the same command again.
   - Exit 9: another activation or recovery is running.
   - Exit 7: this build can only read the state (it was written by a later build); run the activation with that build's `aq.exe`.
4. Start `%LOCALAPPDATA%\AI-Quota\bin\aq-gui.exe`.

A running AI Quota window is asked to close during an activation. Automation stays suspended after every activation until the user turns an opt-in back on (none exist in v0.1).

## Upgrade and rollback

Both are the same activation procedure towards another installed version: copy it under `versions\<x.y.z>\` and run `aq activate <x.y.z>`. Within schema major 1 no restore is needed and no data is lost. Towards an older major the older build opens the state read-only. State-loss recovery is a separate flow, offered by the window.

Run a rollback with the `aq.exe` of the version you are leaving. If a later minor raised the writer minor, the older build can only read the state: its own `aq activate` exits 7 and changes nothing, and the message says to use the later build's `aq.exe`.

## Where the data is

`%LOCALAPPDATA%\AI-Quota`: `state.db`, `settings.json`, `backups\`, `recovery\<id>\` (evidence of a recovery, never deleted automatically), `profiles\` (managed logins; only your Windows user can open it), `versions\`, `bin\`.

## Release checks (M8)

On the release package, with fake CLIs and temporary data roots: T23–T25, T48, T51, T53 (end to end, with real process kills) and T57 pass; V2 holds on the release build; V8 stands as accepted (ADR 0003); V9 is open on the final build (see the report). `cargo audit` reports no vulnerability and `cargo deny check` passes. Details: `docs/review/evidence/M8-release-report.md` in the source repository.
