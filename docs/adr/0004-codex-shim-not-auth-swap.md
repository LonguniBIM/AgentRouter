# ADR 0004 — Switch Codex CLI accounts with a PATH shim, not by overwriting auth.json

Date: 2026-12-22 · Status: accepted

## Context
The user runs Codex CLI, mostly for reviews. Switching by overwriting `~/.codex/auth.json` risks a race with token refresh and changes the default login for every tool.

## Decision
Ship a small `codex.exe` shim first on the user PATH. It sets `CODEX_HOME` to the opted-in target profile and execs the real `codex`. It passes through untouched when `CODEX_HOME` is already set, when `AQ_BYPASS=1`, when no account is opted in, or when the store cannot be read. Before launch it copies `config.toml` and `AGENTS.md` from `~/.codex`; `skills/` and `rules/` are junctions. Interrupted runs are not resumed under the new account.

## Evidence
A test `CODEX_HOME` with junctioned `skills/` and `rules/` worked with `codex app-server`. File symlinks need admin rights; hardlinks would silently diverge if Codex replaces the file, hence copying.

## Consequences
- The default login is never written.
- The review harness sets `CODEX_HOME` itself, so the shim leaves it alone; the harness gets accounts through `aq pick codex --json` (follow-up change in the Lightchart repo).
- Each profile keeps its own databases (memories, state); acceptable for review use.
