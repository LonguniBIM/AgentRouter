# codex gates: V1 and V6b

`<codex.exe>` is the program of the new version from step 1. `<home>` is the login folder of a managed account: `%LOCALAPPDATA%\AI-Quota\profiles\codex\<accountRef>\g<generation>`, with both values from `aq read`.

## V1 · Reads

1. **Schema.** Run `<codex.exe> app-server generate-json-schema --out <temp folder>`. Copy `codex_app_server_protocol.v2.schemas.json` to `tests/fixtures/protocol/codex/<ver>/schema/`.
2. **Compare** it with the newest earlier version:

   ```powershell
   python -I .claude/skills/cli-new-version/scripts/codex_schema_diff.py <old bundle> <new bundle>
   ```

   Exit 0 means that the definitions behind the read calls are identical. On exit 1, read each changed definition against the mapping in `crates/aq-providers/src/codex.rs`. A change that the mapping does not cover is a code change with its own tests, before you go on.
3. **Fixture:**

   ```powershell
   cargo run -q -p aq-capture -- codex --binary <codex.exe> --codex-home <home> --fixtures tests/fixtures/protocol --name managed-login
   ```

4. Compare the values in the new `unit.json` with the card of that account in AI Quota.
5. **Old and new on one login folder** (when both versions are installed): read `<home>` with the older `codex.exe` too, with `--fixtures` set to a temporary folder. It must still work, because both programs use the same folders.
6. Add the version and the SHA-256 that the script printed to `v1_full_codex_v2_schema_bundle_is_committed_with_the_fixtures` in `crates/aq-providers/tests/m2_v1_fixtures.rs`.

PASS: `cargo test -p aq-providers --test m2_v1_fixtures` passes, and steps 2, 4 and 5 hold.

## V6b · Shim

The test uses the matrix that ships, so set `shimWraps: true` first.

1. With the real program, in a temporary folder and without a login:

   ```powershell
   $env:AQ_REAL_CODEX='<codex.exe>'; $env:AQ_REAL_CODEX_VERSION='<ver>'; cargo test -p aq-shim --test v6_real_codex -- --ignored
   ```

2. **The interactive start**, by the Owner. The automatic test cannot see a failure of the chat screen, and that is how v0.2.6 came to be needed. AI Quota does not route the new version before the release is installed, so start the program directly with the switch that the shim adds (check `command` in `crates/aq-shim/src/launch.rs` for the current one). Give the Owner this for their own PowerShell window:

   ```powershell
   $env:CODEX_HOME='<home>'; & '<codex.exe>' --disable daemon_auto_start
   ```

   The Owner looks at the screen and quits without sending a prompt, then closes that window.

PASS: the test passes, and the chat screen opens without a sign-in screen or a socket error.

V6a tests how hosts find `codex` on PATH. It does not depend on the version, so it is not repeated.
