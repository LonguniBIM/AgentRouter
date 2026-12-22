# ADR 0005 — Antigravity: recommend and notify, never write the app's login

Date: 2026-12-22 · Status: accepted

## Context
The user uses the Antigravity app, not the `agy` CLI. The app keeps its login in `%APPDATA%\Antigravity\User\globalStorage\state.vscdb` (`antigravityUnifiedStateSync.oauthToken`), a database the running app holds open. An `agy` shim would have to change `USERPROFILE`, which every command the agent runs would inherit.

## Decision
For Antigravity the app shows the `RECOMMENDED` badge per model group, raises a toast when the recommendation changes, and links to sign-out/sign-in guidance. It never writes the app's state database and ships no `agy` shim. `agy` is only used to read quota and to send wake-up requests.

## Consequences
Switching Antigravity accounts stays a manual step. Revisit only if a safe, verifiable method appears (app closed, backup, read-back).
