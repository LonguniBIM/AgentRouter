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

## D6–D7: decisions after the M2 review (2026-12-23)

The Owner accepted these in the coordinator session after reviewing M2.

| # | Decision |
|---|---|
| D6 | **Antigravity is single-account (C11).** `agy` 1.6.2 keeps its OAuth token in Windows Credential Manager (`gemini:antigravity-unified`). That store is per Windows user, so `USERPROFILE` cannot isolate a login. AI Quota therefore:<br>- monitors only the account currently signed in to the machine's default Antigravity login, read-only;<br>- does not offer Antigravity Add/Register or managed `profiles\agy\` logins;<br>- never writes Credential Manager or any other Antigravity login store (the existing out-of-scope line stands).<br>Before an `agy` version can re-open multi-account, it must pass a new isolation check: a login under a separate `USERPROFILE` leaves the default login unchanged (the C11 procedure). Credential swapping and separate Windows users were rejected.<br>This narrows the approved SPEC (§3.2 Source, §5 Register and Add, §6 `profiles\agy`). It takes effect through a bounded SPEC/PLAN amendment candidate plus an ADR, which must be approved **before M5**. Codex is unaffected, and M3/M4 may proceed. |
| D7 | **Q9 is tightened: a disabled bucket is never idle.** The adapter keeps the `"disabled": true` flag on the mapped window. The display shows the value with a disabled note. The two-read idle rule (SPEC §3.2, used by §5.6 step 2 and G6; T27) treats a disabled bucket as **never idle**, so it can never trigger wake. This only makes the SPEC stricter (fail closed), so it is recorded as an interpretation, not a SPEC change. It is implemented in M6b, before V5: adapter flag, idle rule, a T27 case, and an update to fixture `synthetic/agy/five-hour-disabled-weekly-exhausted`. Until then, Antigravity wake stays disabled (V5 not run). |
