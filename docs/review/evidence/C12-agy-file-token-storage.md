# C12 · agy: an environment variable that may force file token storage (2026-12-23)

This is a read-only finding. No `agy` command was run, no login happened, and no credential or token file was read.

## Source 1: the AI-Quota-Weekly 4.1 repository

`app/quota-manager-aglib.ps1`, function `Invoke-Agy`. Whenever 4.1 runs `agy` for one of its own profiles (`login`, `login --status`, `usage --json`), it sets two variables:
- `USERPROFILE` = the profile folder (`%LOCALAPPDATA%\AI-Quota\Antigravity\profile-<32 hex>`);
- `AGY_CLI_FORCE_FILE_TOKEN_STORAGE` = `true`.

For the Desktop card (the default login), 4.1 sets neither variable.

The 4.1 Add and Re-login flow also checks, in this order:
1. Read the default identity (`before`).
2. Check that the new folder is **not** signed in (isolation check; reason `PROFILE`).
3. Run `login` with a 300 s timeout.
4. Read the folder's identity.
5. Check that the default identity still equals `before` (reason `MAIN_CHANGED`).
6. Bind the identity to the folder by writing `identity.sha256`. Every later read checks the binding, and `usage --json` is followed by a second `login --status`.

## Source 2: the installed `agy` 1.6.2 binary

`%LOCALAPPDATA%\agy\bin\agy.exe` (333,421,112 bytes, modified 23 Dec 2026), searched as bytes:
- It contains the string `AGY_CLI_FORCE_FILE_TOKEN_STORAGE`. It sits next to messages about a **shared CLI server** ("shared CLI server already active", "acquiring shared server lock").
- It contains `antigravity-unified`.

## What this changes

C11 ran `agy --no-server login` with a separate `USERPROFILE` but **without** this variable. C11's conclusion holds for the default behaviour. It does not show that isolation is impossible.

That the variable exists does not prove it works. These points are **not verified**:
- whether 1.6.2 honours the variable for `login`, `login --status` and `usage --json`;
- where the token file is written;
- whether a read **without** the variable falls back to Credential Manager;
- whether a shared CLI server started for one profile serves another.

Only an Owner-run check can settle this. That check is V10, run with the variable set.

No 4.1 profile folders exist on this machine (`%LOCALAPPDATA%\AI-Quota\Antigravity` is absent), so there is no local evidence that the 4.1 method worked.
