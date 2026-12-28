# Gates of codex 0.180.0-alpha.5.1 (2026-12-28): V1, V3, V4 and V6b PASS

PR #17 added this version to the capability matrix before its gates were run (Q90). They were run on 2026-12-28 on the Owner's PC, at the Owner's request, with the `codex.exe` of the Microsoft Store package `OpenAI.Codex` 26.1218.6710.0. The tools are those of 0.179.0's gates: `aq-capture` and `aq-wake-gate`.

| Gate | Result |
|---|---|
| V1 fixtures | **PASS** |
| V3 idle | **PASS**: 4 of 4 idle windows recognized; 3 of 3 active windows called active, none called idle |
| V4 wake | **PASS** |
| V6a placement | not repeated: it tests how each host resolves `codex` on this PC with a fake `codex`, whatever the version (`V6a-result.md`) |
| V6b forwarding | **PASS** with the real program |

## V1

- Real fixture `codex/0.180.0-alpha.5.1/managed-login`, sanitized, and the full v2 schema bundle (SHA-256 `68b720a4…ad57`).
- Against 0.179.0 the bundle has 6 new definitions and none removed. The 18 definitions that the read calls use are identical.
- Both versions can use one login folder: after a read by 0.180 only logs, caches, lock and temporary files had changed, and 0.179.0 read the same folder again.

## V3

Two reads each, 12 s apart, all read-only.

| Time (UTC+7) | Account | Expected | Why expected | Verdict |
|---|---|---|---|---|
| 10:11 | acc1 | idle | 100% left, reset time 5 h after the read | Idle |
| 10:12 | acc2, acc3, acc4 | idle | the same | Idle, Idle, Idle |
| 10:14 | acc1 | active | the V4 request had just opened its window; 0% used | Active |
| 11:29 | acc3, acc4 | active | a request on each had just opened its window; 0% used | Active, Active |

The three active windows show 0% used, the hardest case: only the fixed reset time tells them from idle ones. No window with higher use was tested.

## V4

Request: `gpt-6.2-sol`, effort `low`, prompt `Reply OK`. Exactly two requests were sent for this gate, one per account; nothing was retried. The checklist puts V4 after V3. It was run before V3 was complete, because it needs two idle accounts and opens an active window that V3 needs.

At 11:28, with the Owner's yes, one more request was sent on each of acc3 and acc4 to open the other two active windows for V3. Both also meet the V4 limits: `Done`, message `OK`, 0% → 0%, classified after 38.8 s and 38.9 s. In all, four requests were sent.

| | Completed run (acc1) | Killed run (acc2) |
|---|---|---|
| Exit code | 0 | none (killed at 1 s) |
| Final message | `OK` (2 characters) | none |
| Request / classified after | 5.3 s / 37.7 s (limit 60 s) | 1.1 s / 33.3 s |
| 5h used, before → after | 0% → 0% (limit 1 point) | 0% → 0% |
| Window active | yes, ends 5 h 0 min 3 s after the send | no, on the reads about 30 s later |
| Outcome | `Done` | `Unknown` |

75 minutes later, at 11:29, acc2 was still idle: the killed request had opened no window.

Signal and model are those of 0.179.0: exit code 0, message prefix `OK`, `gpt-6.2-sol`.

## V6b with the real program

`crates/aq-shim/tests/v6_real_codex.rs` (run by hand), in a temporary data root without a real login; no command calls a model. Direct and through the shim, passed through and routed to an account: the same stdout, stderr and exit code for `--version`, `exec --help`, a wrong option with Unicode and quotes, and `login status`. Through the shim, `app-server` answers on stdin and stdout and names the expected `CODEX_HOME`. PASS for 0.180.0-alpha.5.1 and 0.179.0. Control: with a version that is not in the matrix, the shim does not route.

The overhead was not measured again; it does not depend on the version.

## Result

The matrix row keeps `idle`, `wake` and `shimWraps` on, and T34 case 19 lists this version. `reset` stays off (V7 was not run). This closes the gate part of Q90.
