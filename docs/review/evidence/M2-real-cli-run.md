# M2 · Recorded read-only run against the real CLIs (2026-12-23)

This run is the M2 exit item "one recorded read-only run against real CLIs" (PLAN 5.1). The Owner
approved the exact command list in chat before anything ran. Only read-only calls were made. There
was no prompt, no `codex exec`, no `agy -p`, no `account/rateLimitResetCredit/consume`, no login
or logout, and no change to a profile.

| # | Command (what ran) | Profile | Result |
|---|---|---|---|
| 1 | `codex.exe --version` (desktop bundle) | — | `codex-cli 0.179.0` (matches the named version) |
| 2 | `codex app-server generate-json-schema --out <scratchpad>\schema` | — | exit 0. `codex_app_server_protocol.v2.schemas.json` SHA-256 `9d6e1292…3a67c` matches C01. Copied to `tests/fixtures/protocol/codex/0.179.0/schema/`. |
| 3 | `aq-capture codex --codex-home %USERPROFILE%\.codex --two-read`, which runs `app-server` with: `initialize`; `initialized`; `account/read {refreshToken:false}`; `account/rateLimits/read` ×2, 10 s apart | default `CODEX_HOME` | ok, 18 307 ms |
| 4 | `agy --version` | — | `1.6.2` |
| 5 | `aq-capture agy --profile %USERPROFILE% --two-read`, which runs `agy login --status` and `agy usage --json` ×2 | default `USERPROFILE` | ok, 19 901 ms |

The client refuses every JSON-RPC method that is not in `READ_ONLY_METHODS` before writing it to the
pipe. This is tested by `m2_codex_client_refuses_every_non_read_method_before_sending`.

## Codex (sanitized result)

- Identity: verified. `userId` and `workspaceRouting.chatgptAccountId` are both present.
- Account type: `chatgpt`. Plan: `team`.
- Limit source: `rateLimitsByLimitId.codex`.
- 5-hour window: remaining 65 (`usedPercent` 35), resets 2026-12-23T03:36:00Z.
- Weekly window: remaining 47, resets 2026-12-28T16:57:51Z.
- Restrictions: `ordinaryUsageAllowed` true, `spendControlReached` true, `rateLimitReachedType` null. Reset credits: 0.
- Notifications seen: `configWarning`, `remoteControl/status/changed`, `skills/changed`, `account/updated`.
- Two-read verdict: `Active`.

## agy (sanitized result)

Shape: `5h-weekly`, taken from the response.

| Group | Weekly | 5-hour |
|---|---|---|
| Gemini Models | 0, resets 2026-12-28T00:57:56Z | 95.8, no `reset_time`, bucket marked `"disabled": true` |
| Claude and GPT models | 50, resets 2026-12-29T23:42:06Z | 0, resets 2026-12-23T04:42:06Z |

Two-read verdict: `Active` for both groups.

`login --status` prints `Signed in as <email> (Google OAuth).`. The fakes and the synthetic fixtures
now use this format.

## Second run: agy weekly-only (Owner-approved, 2026-12-23T04:18Z)

The Owner signed in account B themself, with `agy --no-server login` under
`USERPROFILE=D:\aq-test\agy-weekly`. Then, with approval, these read-only commands ran:
- `agy --version`, which returned `1.6.2`;
- `aq-capture agy --profile D:\aq-test\agy-weekly --name second-login --two-read`, which ran `login --status` and `usage --json` ×2.

Result: ok, 18 766 ms. Shape `weekly-only`, with one group, Gemini Models: weekly remaining 100,
resets 2026-12-30T04:18:10Z, and no 5-hour bucket. The two-read verdict was `Active`. The fixture
is `tests/fixtures/protocol/agy/1.6.2/weekly-only/second-login/`.

Signing in changed the machine's default agy login: the token is stored in Windows Credential
Manager, not under `USERPROFILE`. See `C11-agy-profile-isolation.md`.

## Files written

All files were sanitized before they were written, then checked again. The grep for `@` and for
long hex or base64 runs is clean. The only remaining matches are:
- the placeholder `user-N@example.invalid`;
- the derived `agy_key` SHA-256 of the placeholder email.

The files are:
- `tests/fixtures/protocol/codex/0.179.0/default-login/`
- `tests/fixtures/protocol/agy/1.6.2/5h-weekly/default-login/`
