# M6b · Wake (v0.2) — test report (2026-12-25)

**Scope.** PLAN 5.8 §2, row M6b (gates V3–V5, §3; tests T34, T35, T27), against SPEC 5.8 §5.6 item 6 (W1–W9), §6.2 (admission, cadence), §6.3 (`wakeCompletionSignal`), §4.1; decisions D7 (disabled bucket) and D46 (read cadence). SPEC 5.8 (`326392CE…6435`) and PLAN 5.8 (`F7F236B5…EF97`) were not edited.

**Result.** On fakes, in temporary data roots, all 19 cases of T34, T35, T27, the cadence tests and V3 on fakes pass. `scripts/check.ps1`: exit 0 (fmt, clippy `-D warnings`, 316 passed, 0 failed, 19 ignored).

**Wake is off in this build for every version.** The shipped matrix has `idle: false`, `wake: false`, no completion signal and no wake model for every row, and a test asserts that it never wakes. **V3 on real accounts, V4 and V5 were not run.** They are prepared ([V4-V5-checklist.md](V4-V5-checklist.md)) and wait for the Owner. M6b's exit criteria are therefore met on fakes only.

## What was built

- **Flow** (`aq-app/src/wake.rs`). At the start of the window, inside working hours, the opted-in managed units are listed. Two published reads at least 10 s apart, by the same binary, login and generation, confirm idle; the claim (G1) and the `action` row are one transaction. While the row is `claimed`, a read-only check reads version, login and (Codex) the listed models. W6 step 3 is then checked again, with the CLI file as it is on disk. `dispatched` is committed inside the admission before the child is spawned. One request is under way at a time, so a version that starts no window costs one account, not all.
- **Classification** (W5). The child has a Job Object of its own and a 120 s limit. Without the recorded signal, or with another login afterwards, the outcome is `unknown`. With it, up to two reads 30 s apart give `done` or `ineffective`. Reads that cannot tell are `unknown`: an inconclusive follow-up pauses the unit.
- **Reopening.** Only a two-read idle report reopens a `blocked` gate (G6); within the same boot it must be 290 minutes after the send, otherwise the unit is suspended (G7). No timer leaves `in_flight` or `suspended`.
- **Request** (`aq-providers/src/wake.rs`). Codex: `codex exec` in a new empty temp folder, read-only sandbox, the recorded model at its lowest listed effort, user config ignored, message read from `--output-last-message`. Antigravity: `agy -p "OK" --sandbox --mode plan --model <recorded>` as a profile run, Gemini group only, with the identity bracket. API-key variables are removed from the child's environment. The reply's text is never logged.
- **Local override** (`capability-overrides.json` in the data root). `ineffective` writes `wake: false` for that CLI version and this build, before the row is finished. An unreadable file turns idle and wake off.
- **Window.** "Wake paused: <reason>" on the card; "Turn wake on / off" and "Resume wake…" in the card menu, shown only where the version can wake (turning off is always possible); the W8 dialog, with No as the default for Enter, Escape and closing. The text and the choice are logged.
- **D7.** The adapter keeps `disabled`, the card shows the value with a "disabled" note, and a disabled bucket is never idle. Two golden files gained `"disabled": true` in `fiveHourRaw`; nothing else in them changed.
- **D46 cadence** (`aq-core/src/coordinator.rs`). With any auto-switch opt-in: the target every 1 min below 25 % 5h, else 5 min; other units every 15 min plus 1 s after their own reset. The TTL follows each unit's own cadence.
- **Clock.** Wall time, tick, boot id and local hour come from one injected clock, so the tests move them separately.
- **`tools/aq-wake-gate`** and `scripts/m6b/*.ps1`: the V3–V5 tools. `aq-wake-gate` uses the application's own request code, reads only unless `--owner-approved` is given, and sends at most one request.

## Tests

| T-id | Test(s) | Result |
|---|---|---|
| T34 (1), (8) | `t34_01_08_*` | PASS |
| T34 (2) | `t34_02_*` (a second idle account is not woken either) | PASS |
| T34 (3), (11) | `t34_03_11_*` (starts 1 h, 6 h and 7 days later) | PASS |
| T34 (4), (5) | `t34_04_05_*` | PASS |
| T34 (6) / (7) | `t34_06_*` / `t34_07_*` | PASS |
| T34 (9) / (10) | `t34_09_*` / `t34_10_*` | PASS |
| T34 (12) | `t34_12_only_the_user_*`; in the window `t34_12_the_dialog_defaults_to_no` | PASS |
| T34 (13) / (14) | `t34_13_*` / `t34_14_*` | PASS |
| T34 (15) | `t34_15_*` | PASS |
| T34 (16) | `t34_16_*` | PASS |
| T34 (17), T52 (wake part) | `t34_17_*` (binary, login, generation) | PASS |
| T34 (18) | `t34_18_*` | PASS |
| T34 (19) | `t34_19_*` (also: never with the shipped matrix) | PASS |
| T35 | `t35_*` (Gemini only; an unverified version; another login after the request) | PASS on fakes |
| T27 (D7) | `m1_rotation`, `t27_a_disabled_bucket_*`, `t27_the_disabled_bucket_keeps_its_value_and_gets_a_note` | PASS |
| D46 | `aq-core` and `aq-app` `m6b_cadence` (fake clock) | PASS |
| Trigger, dialogs, engine | `m6b_the_trigger_*`, `m6b_wake_waits_*`, `m6b_the_engine_*`, `m6b_gui` | PASS |
| Gate tool | `aq-wake-gate/tests/gate.rs` (4 tests) | PASS on fakes |

The tests are in `crates/aq-app/tests/m6b_wake.rs` unless named otherwise.

## Gates

| Gate | Result |
|---|---|
| V3 | On fakes: PASS (3 idle recognized, 4 active never called idle). **Real accounts: not run.** |
| V4, V5 | **Not run.** Need the Owner's yes and the real CLIs. |
| Real CLIs used by this session | `--version` and `--help` only. No read, no `codex exec`, no `agy -p`. |

## Limits

1. The clock is injected in the tests; a real reboot was not tested. The boot id is read from the real registry in one unit test.
2. The CLI flags of the request were taken from `--help`. That the real CLIs accept them together is first shown by V4 and V5.
3. "Wake paused" uses short reasons: "outcome unknown", "no window started", "idle too soon" (`provider_contradiction`), "state recovered" (`recovery_*`).

4. **Timing of the tests.** On this machine each process start took about 0.3 s during these runs, and the standard library starts one process at a time, so many tests starting together used up their real read timeouts. The wake tests therefore run at most 4 at once. `t13c` (M4) failed the same way on the unchanged base commit (5 of 9 runs with three copies in parallel); its read timeout went from 8 s to 20 s. No assertion changed.
5. **A read that fails at the start ends that unit's turn** until the next application start: nothing is claimed or sent.

`t47_no_other_code_path_deletes_folders` (M5) now also lists the wake request's own temp folder. No profile folder is involved.

## SPEC questions for the Owner (Q58–Q68)

Each states what is implemented and a recommended answer. **Answered:** on 2026-12-25 the Owner took every recommendation, so Q58–Q68 are D49–D59 ([M6b-owner-decisions.md](M6b-owner-decisions.md)). Amendment A8 ([AMD-20261225-18](../AMD-20261225-18-A8-M6b-Decisions.md)) carries them; the Owner approved it on 2026-12-25 ([approval record](../AMD-20261225-18-A8-Approval.md)).

- **Q58. Does a wake opt-in lift the automation suspension?** D41 decided this for auto-switch only. Implemented: turning wake on clears `automation_suspended` in the same transaction, and never changes a gate. **Recommend:** adopt.
- **Q59. Where does `bootId` come from?** The SPEC does not say. Implemented: the `BootId` counter Windows keeps in the registry (`…\Memory Management\PrefetchParameters`). When it cannot be read, nothing is sent and no gate reopens. **Recommend:** adopt.
- **Q60. The local capability override.** W5 names it but gives no file. Implemented: `capability-overrides.json` in the data root; rows the application writes count only for the build that wrote them; rows can only turn things off; an unreadable file turns idle and wake off. **Recommend:** adopt. A new build then tries an `ineffective` version again only if its matrix says so.
- **Q61. "Cheapest listed model".** `model/list` has no price. Implemented: V4 and V5 record the model as `wakeModel` in the matrix; at run time Codex must still list it, otherwise the wake is aborted. **Recommend:** adopt, with the Owner choosing the model in V4 and V5.
- **Q62. Application start is the only trigger.** As W6 says, an opt-in or a "Yes" in the dialog takes effect at the next start, and an application left open for days wakes nothing after the first turn. **Recommend:** keep for v0.2; the alternative is an additional trigger when a window ends.
- **Q63. Idle detection as a condition for wake.** Implemented: wake also needs the matrix's `idle: true` (V3). **Recommend:** adopt.
- **Q64. Quitting during a request.** Implemented: the child ends with the application, and the next start makes the row `unknown` and pauses the unit. **Recommend:** adopt; warn about it in the release notes.
- **Q65. The cadence and the user's settings.** Implemented: with an opt-in, the §6.2 cadence replaces the user's 1/5/10 minutes completely. With auto-refresh off nothing is read on schedule, so the target lapses and the shim passes through. When a cadence gets slower, the next read still comes before the published row expires. Hidden accounts do not count as opted in. **Recommend:** adopt, and say in the window that auto-switch needs auto-refresh when that switch is built (D40).
- **Q66. `agy --no-server`.** `agy` can attach to or start a shared server, which could outlive the child or belong to another login. Implemented: exactly the arguments of W6. **Recommend:** check in V5; add `--no-server` if a server stays behind.
- **Q67. Inconclusive reads after a completed request.** W5 defines only "active" and "still idle". Implemented: a failed read, a `disabled` bucket or another identity is `unknown`, so the unit pauses. **Recommend:** adopt (the PLAN asks for it).
- **Q68. "Wake paused" for a unit that is opted out.** Implemented: the card shows it only while the opt-in is on; opting out and in again does not lift the pause, only the dialog does. **Recommend:** adopt.

## Follow-ups (not done here)

- The shim (`aq-shim`) uses the built-in matrix and does not read `capability-overrides.json`. A local `shimWraps: false` has no effect on it.
- The window switches of D40 ("Route codex through AI Quota", "Auto-switch"). Until they exist, the D46 cadence can be turned on only through the engine command.
