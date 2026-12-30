# V1 protocol fixtures (PLAN 5.1 §3 V1, §4; SPEC 5.1 §6.3)

Sanitized recordings of the real CLIs, and synthetic degradations of SPEC §3.4. The test
`crates/aq-providers/tests/m2_v1_fixtures.rs` maps every fixture to its golden `unit.json` byte for
byte. After a reviewed mapping change, regenerate the goldens with `AQ_BLESS_FIXTURES=1`.

| Path | Content |
|---|---|
| `codex/0.179.0/schema/codex_app_server_protocol.v2.schemas.json` | Full v2 schema bundle from `codex app-server generate-json-schema`, SHA-256 `9d6e1292…3a67c` (C01). |
| `codex/0.179.0/<name>/` | `initialize.json`, `account-read.json`, `rate-limits-read.json`, `notifications.json`, `meta.json`, golden `unit.json`. |
| `agy/<version>/<shape>/<name>/` | `login-status.txt`, `usage.json`, `meta.json`, golden `unit.json`. `<shape>` is `weekly-only` or `5h-weekly`. It is derived from the response, never from the version. |
| `synthetic/codex/<name>/`, `synthetic/agy/<name>/` | Degradations: reversed or duplicated windows, null, out-of-range or wrong-typed values, missing ids, restrictions, malformed credits, unknown or duplicate windows, signed out, malformed documents. |

## How a real fixture is made

`aq-capture` (in `tools/aq-capture`) makes only read-only calls:
- `--version`;
- `app-server` with `initialize`, `initialized`, `account/read {refreshToken:false}` and `account/rateLimits/read`;
- `agy login --status` and `agy usage --json`.

The raw output stays in memory. Only the sanitized files are written.

**Sanitization** (`aq_providers::sanitize`) uses stable placeholders and keeps the JSON structure:
- emails become `user-N@example.invalid`;
- `userId` becomes `user-000N`, and account ids become `acct-000N`;
- workspace names become `Workspace N`;
- credit ids and other long id or token runs become `redacted-N`;
- URL query strings become `?<redacted>`;
- `summary` and `details` free text becomes `<redacted-text>`;
- profile paths become `<CODEX_HOME>`, `<USERPROFILE>` or `%USERPROFILE%`;
- the host name becomes `<host>`;
- balances become `0`.

After writing, every file is checked again. Any finding removes the fixture.

Plan types (`team`, `plus`, …) are generic enum values and are kept.

## Coverage (2026-12-23)

| CLI | Version | Shape | Fixture | Source |
|---|---|---|---|---|
| codex (desktop bundle) | 0.179.0 | — | `codex/0.179.0/default-login` | real, default login |
| codex (MSIX desktop bundle) | 0.180.0-alpha.5.1 | — | `codex/0.180.0-alpha.5.1/managed-login` | real, managed login |
| codex (desktop bundle) | 0.180.0 | — | `codex/0.180.0/managed-login` | real, managed login |
| agy | 1.6.2 | 5h-weekly | `agy/1.6.2/5h-weekly/default-login` | real, default login |
| agy | 1.6.2 | weekly-only | `agy/1.6.2/weekly-only/second-login` | real, second account |
| agy | 1.6.3 | 5h-weekly | `agy/1.6.3/5h-weekly/default-login` | real, default login, isolation variable removed |
| agy | 1.6.3 | weekly-only | `agy/1.6.3/weekly-only/second-login` | real, test profile, `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` |
| agy | 1.6.4 | 5h-weekly | `agy/1.6.4/5h-weekly/default-login` | real, default login, isolation variable removed |
| agy | 1.6.4 | weekly-only | `agy/1.6.4/weekly-only/second-login` | real, test profile, `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` |
| agy | 1.6.5 | 5h-weekly | `agy/1.6.5/5h-weekly/default-login` | real, default login, isolation variable removed |
| agy | 1.6.5 | weekly-only | `agy/1.6.5/weekly-only/second-login` | real, test profile, `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` |
| agy | 1.6.6 | 5h-weekly | `agy/1.6.6/5h-weekly/default-login` | real, default login, isolation variable removed |
| agy | 1.6.6 | weekly-only | `agy/1.6.6/weekly-only/second-login` | real, test profile, `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` |
| agy | 1.6.1 | both | — | version **dropped** from the matrix (Owner decision, 2026-12-23): the binary is no longer installed |
