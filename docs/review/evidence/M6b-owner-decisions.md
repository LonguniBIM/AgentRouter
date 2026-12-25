# M6b · Wake — Owner decisions (2026-12-25)

**Source.** The decisions below answer SPEC questions Q58–Q68 of the [M6b report](M6b-wake-report.md). The Owner gave them in the M6b session on 2026-12-25, after the code was committed (`f516f82`). The Owner's words were "Accept all", in answer to "Accept the recommended answers to Q58–Q68?". Those recommendations are restated here.

SPEC 5.8 and PLAN 5.8 were not edited. Amendment A8 ([AMD-20261225-18](../AMD-20261225-18-A8-M6b-Decisions.md)) carries D49–D59 into SPEC/PLAN 5.9. The Owner approved it on 2026-12-25 ([approval record](../AMD-20261225-18-A8-Approval.md)), so SPEC/PLAN 5.9 are authoritative. Neither answer is the yes that V4 and V5 need.

| Id | Question | Decision | State |
|---|---|---|---|
| **D49** | Q58: does a wake opt-in lift the automation suspension? | Yes. Turning wake on clears `automation_suspended` in the same transaction, as D41 does for auto-switch. It never changes a wake gate. | In code (`Store::set_wake`) |
| **D50** | Q59: where `bootId` comes from | The `BootId` counter in the Windows registry. When it cannot be read, nothing is sent and no gate reopens. | In code (`aq_providers::clock::boot_id`); a real reboot is not tested |
| **D51** | Q60: the local capability override | `capability-overrides.json` in the data root. Rows only turn capabilities off; a row the application wrote counts only for the build that wrote it; an unreadable file turns idle and wake off. | In code; `t34_02_*`. The shim does not read the file yet |
| **D52** | Q61: "cheapest listed model" | The Owner chooses the model in V4 and V5, and the matrix records it as `wakeModel`. Codex must still list it at run time, otherwise the wake is aborted. | In code; no model recorded until V4/V5 |
| **D53** | Q62: the trigger | Application start stays the only trigger in v0.2. An opt-in or a Yes in the dialog takes effect at the next start. | In code; `t34_12_*` |
| **D54** | Q63: idle detection as a condition | Wake also needs `idle: true` for the version (V3). | In code (`aq_app::wake::offered`) |
| **D55** | Q64: quitting during a request | The child ends with the application, and the next start makes the row `unknown` and pauses the unit. The v0.2 release notes say so. | In code; `t34_06_*`. Release notes in M8 (v0.2) |
| **D56** | Q65: the cadence and the user's settings | With an opt-in the §6.2 cadence replaces the user's interval. With auto-refresh off nothing is read on schedule and the target lapses. A slower cadence never lets the published row expire first. Hidden accounts do not count as opted in. The window says that auto-switch needs auto-refresh. | Cadence in code; the window text comes with the D40 switch |
| **D57** | Q66: `agy --no-server` | Checked in V5. The flag is added if a shared server outlives the child. | Closed: V5 found none, so no flag ([V5-status.md](V5-status.md)) |
| **D58** | Q67: inconclusive reads after a completed request | `unknown`; the unit pauses. | In code; `t35_another_login_*`, `m1_state_machines` |
| **D59** | Q68: "Wake paused" for a unit that is opted out | Shown only while the unit is opted in. Opting out and in again does not lift the pause; only the dialog does. | In code; `t34_12_*` |
| **D60** | Q69 ([V5-status.md](V5-status.md)): an Antigravity 5h bucket at fraction 1 with a moving reset time | Idle by the Codex two-read rule: the reset time moves with the clock. Standing still is active. The same test decides after a wake. The Owner's words: "Adopt Q69". | In code; `m1_rotation`, `t35_d60_*`. SPEC/PLAN text: amendment A9 ([AMD-20261225-19](../AMD-20261225-19-A9-Antigravity-Idle.md)), approved 2026-12-25 |
| **D61** | Q70 ([V5-status.md](V5-status.md)): the completion signal of agy 1.6.4, whose reply is free text | Exit code 0 and any non-empty message: `{ "exitCode": 0, "finalMessagePrefix": "" }`. `done` still needs the reads to show a started window. The Owner's words: "Accept Q70". | The code already works this way (`CompletionSignal::present_in` rejects an empty message). SPEC §5.6 W2 already allows it, so no amendment. Goes into the matrix after a V5 PASS |
