# Gates of codex 0.180.0 (2026-12-30/31): V1, V3, V4 and V6b PASS

The classic desktop `codex` updated to 0.180.0 on 2026-12-30. The gates were run on the Owner's PC, at the Owner's request, with `aq-capture`, `v3-idle.ps1`, `v6_real_codex` and `aq-wake-gate`.

| Gate | Result |
|---|---|
| V1 fixtures | **PASS** |
| V3 idle | **PASS**: 4 of 4 idle windows recognized; 5 of 5 active windows called active, none called idle |
| V4 wake | **PASS** |
| V6a placement | not repeated: it tests how each host resolves `codex` on this PC with a fake `codex`, whatever the version (`V6a-result.md`) |
| V6b forwarding | **PASS** with the real program (automated test + Owner interactive start) |

## V1

- Real fixture `codex/0.180.0/managed-login`, sanitized, and the full v2 schema bundle (SHA-256 `68b720a4…ad57`).
- Against `0.180.0-alpha.5.1`, the schema bundle is byte-for-byte identical: 0 definitions added, 0 removed, and all 18 read definitions are unchanged.
- `cargo test -p aq-providers --test m2_v1_fixtures`: 6 passed.
- Both versions can use one login folder: after a read by `0.180.0`, `0.180.0-alpha.5.1` read the same managed folder (`acc1`) and returned identical values.

## V3

Two reads each, 12 s apart, all read-only.

| Time (UTC+7) | Account | Expected | Why expected | Verdict |
|---|---|---|---|---|
| 20:31 | acc1 | active | 95% left, active 5h window | Active |
| 20:31 | acc3 | active | 94% left, active 5h window | Active |
| 20:31 | acc2, acc4, acc5 | active | 100% left (0% used), active 5h window from earlier wake | Active, Active, Active |
| 01:01 (12-31) | acc1, acc3, acc4, acc5 | idle | 100% left, 5h window reset after 00:36 | Idle, Idle, Idle, Idle |

Note: `acc2` remained Active at 01:01 (used more recently) and was called Active. Together the two runs give 4 of 4 Idle and 5 of 5 Active (0 active windows called idle).

## V4

Request: `gpt-6.2-sol`, effort `low`, prompt `Reply OK`. Exactly two requests were sent for this gate, one per account; nothing was retried. (`acc4` was checked first for the killed run at 04:53 but was Active, so nothing was sent; `acc3` was used instead with the Owner's approval.)

| | Completed run (acc1, 04:53 UTC+7) | Killed run (acc3, 04:56 UTC+7) |
|---|---|---|
| Exit code | 0 | none (killed at 1.1 s) |
| Final message | `OK` (2 characters) | none |
| Request / classified after | 6.9 s / 39.6 s (limit 60 s) | 1.1 s / 32.9 s |
| 5h used, before → after | 0% → 0% (limit 1 point) | 0% → 0% |
| Window active | yes, ends 5 h 0 min 6 s after the send | no, on the reads about 30 s later |
| Outcome | `Done` | `Unknown` |

32 minutes later, at 05:28 UTC+7, `acc3` was still idle (`fiveHourUsedPercent: 0`, `idle: true`): the killed request opened no window.

Signal and model are those of 0.179.0 and 0.180.0-alpha.5.1: exit code 0, message prefix `OK`, `gpt-6.2-sol`.

## Result

The matrix row has `idle`, `wake` and `shimWraps` on, `wakeModel` `gpt-6.2-sol`, and the signal exit code 0 with prefix `OK`. T34 case 19 lists this version. `reset` stays off (V7 was not run).

## V6b with the real program

- `crates/aq-shim/tests/v6_real_codex.rs` (run by hand with `AQ_REAL_CODEX_VERSION=0.180.0`): **PASS** (1 passed, 8.95 s).
- Interactive start by the Owner with `CODEX_HOME=<acc1>` and `--disable daemon_auto_start`: the chat screen (`OpenAI Codex (v0.180.0)`, `GPT-6.2 Sol medium`) opened cleanly with no sign-in prompt and no socket error, and was exited without sending a prompt.
