# RESP-20261226-26 — Response to A11 final design review round 4

**Task** TP-20261226-01 · **Responds to** `TP-20261226-01-A11-Final-Design-Review-Round-4.md` (SHA-256 `B54B8FB0…6826`, REVISION_REQUIRED, ESCALATED, 4 of 4 rounds used)
**Package** revision 6, CANDIDATE. No production code, approved document or ADR was changed.

## 1. Extension

On 2026-12-26 the Owner wrote with this review: **"đồng ý gia hạn thêm đúng 1 vòng"** ("I agree to extend by exactly 1 round"). This is round 5 of 5 ([record](evidence/M5b-owner-decisions.md)). The Owner named no scope this time; revision 6 keeps to the one the review proposes: the missing-evidence transition of DR-006 and its T62 fixture.

## 2. Baseline and size of the change

The review's HEAD `699c47b` was the branch HEAD with a clean tree when this work began. The reviewed SPEC, PLAN and AMD are kept byte-identical in [A11-r5/](A11-r5/). Exact hashes of revision 6: [AMD §4](AMD-20261226-21-A11-Delete-Account.md). Evidence: [C17](evidence/C17-a11-r6-missing-evidence.md).

Changed against revision 5: in SPEC §6.7, points 1, 2 and 4 of *Taking over an old recovery*, one new paragraph after them, and one addition each in the rows R4, R5 and R6; in the PLAN, T62.

## 3. DR-006 · ACCEPT

The finding is correct. Revision 5 promised a way on that R5 could not take, after live files had already been set aside. The way stays and is now defined completely. Removing it would leave a user with a damaged file in `lost\` blocked for good.

| Closure condition | Revision 6 |
|---|---|
| Persist the decision | `excludeL` with the files and the reason, in one journal write in format 2, before anything is set aside. It holds until `done`, also after a restart, Try again, or the return of the file. |
| Invalidate a merge choice that needs L | The same write removes a recorded (a). A recorded (b) or (c) stands. |
| An explicit branch in R5 | With `excludeL`, R5 deletes only `work\` and records *unreadable*. Nothing in `lost\` is copied, opened or checked. |
| Keep the original manifest | It is never changed. `lost\` is kept as well. |
| The default leaves the live trio intact | The check comes before the set-aside; `blocked` has changed no live file. |
| Only valid choices | R6 offers (b) only with usable backups, and (c). (a) is neither offered nor accepted. |
| T62 | `state.db` and, separately, a listed `state.db-wal`, each missing and with another hash; with every answer and choice; stopped after every write. |
| Result per branch | (a): A and B both have a card. (b): exactly the identities of K. (c): an empty list. All: login folders unchanged, format 2 until a checked `done`. |

## 4. Two more gaps found and closed

- **Evidence that goes missing after the check.** Revision 5 checked `lost\` only once. A file that was changed afterwards was still read (96 cases in the prototype). R5 now compares each copy with `manifest` and blocks with the same choices.
- **R4 has the same gap as R5.** If a file of `lost\` is missing while R4 is half done, v0.2.0 stops with an error and no way on. An old recovery stopped at R3 is therefore also taken over by points 2 to 4, and R4 and R5 of v0.2.1's own recoveries use the same rule. As long as no live file has been deleted, *Start over* is offered too, because the original files are then still there.

So there is one rule for missing evidence, wherever it is found.

## 5. Evidence

This time the rules were run as a prototype, on real files and with a stop before every write, not only as a model of states ([C17](evidence/C17-a11-r6-missing-evidence.md)). Revision 5 gets stuck in 504 of 1,575 scenarios, which is your case. Revision 6 has no violation in 1,575 runs on files and 28,029 runs with stops.

**Not verified:** a second stop after a resume, v0.2.1's own recoveries, *Start over*, the packaged programs (all T62), and a power loss. No code of revision 6 exists.

## 6. Request

**Reviewer:** round 5, on the missing-evidence transition of DR-006. **Owner:** no new question; approval by hash waits for that round.

**Verdict of this response: READY_FOR_FINAL_REVIEW, round 5 (extension).**
