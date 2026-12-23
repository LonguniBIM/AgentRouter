# M4 · GUI + CLI and M4b · Inventory — Owner decisions (2026-12-23)

**Source.** The Owner took these ten decisions in the M4 session on 2026-12-23. They answer SPEC questions Q23–Q32 of the [M4 report](M4-gui-cli-report.md).
- Q32, the Owner's words: "đo bộ nhớ cam kết" ("measure committed memory").
- Q23–Q31, the Owner's words: "Đồng ý cả 9 đề xuất, làm ba bước đó" ("I agree with all 9 proposals, do those three steps").
- SPEC 5.4 and PLAN 5.4 were not edited; their hashes are unchanged. Amendment A4 ([AMD-20261223-14](../AMD-20261223-14-A4-GUI-CLI-Decisions.md)) carries the decisions. The Owner approved it on 2026-12-23 ([approval](../AMD-20261223-14-A4-Approval.md)), so SPEC/PLAN 5.5 are authoritative.

| Id | Question | Decision | State |
|---|---|---|---|
| **D13** | Q23: names of the new attempt statuses | Keep `isolation_unverified` and `identity_changed`, as A2 writes them. | In code; no design change |
| **D14** | Q24: observed data with no column | One additional key, `info`, inside the JSON of `observed_values`. The schema version does not change. | In code |
| **D15** | Q25: `stableIdentity` in `aq pick` | The catalog key, `codex:<userId>:<chatgptAccountId>`. The golden file stays; its value is only an example. | In code |
| **D16** | Q26: values of `recoveryState` | `ok`, `recovery_required`, `activation_pending`, `schema_unsupported`. | In code |
| **D17** | Q27: Manage in v0.1 | A small Manage list with Restore, opened from the card menu. No Hide command in v0.1. | In code |
| **D18** | Q28: toasts | `toasts` in `settings.json`, off by default, switched in the tray menu. | In code |
| **D19** | Q29: T45b with a second Windows session | The test between two processes is accepted in its place. | Tested; T45b is met |
| **D20** | Q30: a blocked recovery has no way on | The message is accepted for now. A "try recovery again" action is added before M8; SPEC says when a retry is allowed. | In code after the approval of A4; T57 passes |
| **D21** | Q31: the "Reset available" filter | It stays visible, and empty until a CLI version has reset enabled (M7). | In code |
| **D22** | Q32: memory in V9 | Committed private memory instead of the working set. The limit stays 5% over cycles 5–30. | In `real_window.rs`; V9 is PASS |

**Basis of D19.** The writer lock is a file opened with no sharing, and Windows applies that to every process of the machine. The data root belongs to one Windows user, so only two sessions of the same user could meet. This was reasoned, not tested between sessions.
