# M5b · Delete an account — Owner decisions (2026-12-26)

**Source.** The Owner asked for an option to delete an added account, for Codex and Antigravity. Questions Q76–Q84 were put to the Owner on 2026-12-26 with a recommendation for each. The Owner's words: "Duyệt cả 9" ("Approve all 9"). The proposals are restated here as decisions.

SPEC and PLAN 5.11 were not edited. Amendment A11 ([AMD-20261226-21](../AMD-20261226-21-A11-Delete-Account.md)) carries the decisions into SPEC/PLAN 5.12; it needs its own approval.

| Id | Question | Decision |
|---|---|---|
| **D68** | Q76: what a managed deletion removes | The whole folder `profiles\<provider>\<id>\`, older logins included, and the account's name, opt-ins, readings and learning history. It cannot be undone. The app does not sign out at OpenAI or Google, and the dialog says so. |
| **D69** | Q77: registered folders and the `Desktop` card | A registered folder (Codex or Antigravity) is only taken off the list; the folder is not touched. The `Desktop` card cannot be deleted. |
| **D70** | Q78: what stays | A "deleted" row without email, holding only a hash of the identity, and the wake and reset history. The id is never used again. Adding the same account again does not bypass a paused wake or a reset with an unknown outcome. No schema change. |
| **D71** | Q79: the shim target, or auto-switch or wake on | Allowed. The opt-ins go, and another target is chosen. With none left, `codex` uses the default login. |
| **D72** | Q80: when a deletion is refused | A wake or reset in progress; a reset with an unknown outcome; Add, Re-login or Register running; a program with a file open in the login folder. The app asks the user to close Codex and try again. No forced deletion. |
| **D73** | Q81: the interface | "Delete…" in the card menu and in Manage, hidden accounts included; "Remove from list…" for a registered folder. The dialog gives the name, the label and the masked email, and defaults to Cancel. |
| **D74** | Q82: an `aq` command | None. Only in the window. |
| **D75** | Q83: the start-up cleanup after a recovery (defect below) | Fixed in A11: start-up deletes only folders that the app itself marked as an interrupted Add or as being deleted. |
| **D76** | Q84: the release | v0.2.1, before M7. Push, PR and release each still need the Owner's yes. Confirmed on 2026-12-26 by Q85 (ship the D75 fix alone first?): "Phát hành chung" ("Release together"). |

## The defect behind D75

It is in v0.2.0. The D33 cleanup deletes every folder under `profiles\<provider>\` whose id is not in the catalog. After a state recovery that starts empty, that is every managed login, although the recovery screen says "Account folders stay on disk".

- **Reproduced** on 2026-12-26 with a temporary test on fakes in a temporary data root: one managed Codex account, a corrupt `state.db`, "Start empty". The folder was there before the choice and was gone once the window was in normal mode. The test was removed; T59 replaces it.
- **By reading the code, not run:** restoring a backup older than an Add loses that account's login in the same way.
- **Until the fix is released:** do not choose "Start empty".

## Revision 2 and the final review (2026-12-26)

- The Owner wrote "Duyệt A11 theo hai mã hash trên" ("I approve A11 by the two hashes above") for revision 2, and attached final review round 1, which rejects exactly those files. Asked which should apply, the Owner chose **"Sửa thiết kế trước"** ("Correct the design first"). No code was written on revision 2.
- **Q86–Q88 approved** on 2026-12-26: "Đồng ý cả ba" ("I agree to all three"). Details: [AMD §1a](../AMD-20261226-21-A11-Delete-Account.md). This is not the approval of the revision 3 files.

| Id | Question | Decision |
|---|---|---|
| **D77** | Q86: rollback | No activation of a build older than v0.2.1. The schema number becomes 1.1 with `min_writer_minor = 1`; tables and columns stay. Replaces "No schema change" in D70 to that extent. |
| **D78** | Q87: the limit of D70 | An id is not given again while any record or folder of it is left. If all are lost, a chance of at most `m`/2^64 for `m` lost ids is accepted. |
| **D79** | Q88: narrows D68 | A login folder is deleted only if it is proven to belong to the account. Otherwise only the card goes, and the dialog says so first. |

## Extension of the final review (2026-12-26)

Final review round 3 ended ESCALATED with DR-006 as the only open finding. The Owner wrote: **"đồng ý gia hạn thêm đúng 1 vòng, chỉ review DR-006"** ("I agree to extend by exactly 1 round, reviewing DR-006 only"). So there is a round 4, for DR-006 only. This is not an approval of any file.

**Second extension (2026-12-26).** Final review round 4 ended ESCALATED with one part of DR-006 open. The Owner wrote with it: **"đồng ý gia hạn thêm đúng 1 vòng"** ("I agree to extend by exactly 1 round"). So there is a round 5. This is not an approval of any file.
