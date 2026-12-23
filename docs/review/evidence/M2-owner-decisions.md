# M2 · Owner decisions (2026-12-23)

The Owner made these decisions in the M2 session. They bind the M2 adapters. The SPEC and PLAN are
not edited.

| # | Decision |
|---|---|
| D3 | **agy 1.6.1 is dropped** from the capability matrix. It is now an unknown version: read-only, with the banner. |
| D4 | **The real fixture for agy 1.6.2 weekly-only** was captured from a second account that the Owner signed in under a separate `USERPROFILE`. V1 is PASS. Signing in moved the machine's default Antigravity login (C11). |
| D5 | **Fixture redaction.** In Codex notifications, the free text in `summary` and `details` is redacted to `<redacted-text>`. |

## Q9–Q11: SPEC interpretations accepted as proposed

| # | Question | Accepted interpretation (current behaviour) |
|---|---|---|
| Q9 | An `agy` bucket carries `"disabled": true`. SPEC §3.2 does not mention this field. | The field is ignored. The bucket maps like any other: `remaining_fraction` × 100 and `reset_time`. Fixture `synthetic/agy/five-hour-disabled-weekly-exhausted` locks this behaviour. If a disabled 5-hour bucket with fraction 1 turns out to cause false idle verdicts, review this in M6b (V5). |
| Q10 | A Codex account has no `userId` or no `workspaceRouting.chatgptAccountId`, for example an apiKey account. | The identity is **Unverified**, listing the missing fields. The account is never primary, and never matched by email alone. |
| Q11 | What is the Antigravity refresh unit? | One unit is one (profile, group) pair. All groups of one profile share a single `agy usage --json` read. A group that is missing from the response becomes absent/absent. |
