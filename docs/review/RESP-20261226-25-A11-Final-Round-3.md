# RESP-20261226-25 — Response to A11 final design review round 3

**Task** TP-20261226-01 · **Responds to** `TP-20261226-01-A11-Final-Design-Review-Round-3.md` (SHA-256 `FC637AB9…CE40`, REVISION_REQUIRED, ESCALATED, 3 of 3 rounds used)
**Package** revision 5, CANDIDATE. No production code, approved document or ADR was changed.

## 1. Extension

On 2026-12-26 the Owner extended the cycle: **"đồng ý gia hạn thêm đúng 1 vòng, chỉ review DR-006"** ("I agree to extend by exactly 1 round, reviewing DR-006 only"). This is round 4 of 4, limited to DR-006 ([record](evidence/M5b-owner-decisions.md)).

## 2. Baseline and size of the change

The review's HEAD `fa45189` was the branch HEAD with a clean tree when this work began. The reviewed SPEC, PLAN and AMD are kept byte-identical in [A11-r4/](A11-r4/). Exact hashes of revision 5: [AMD §4](AMD-20261226-21-A11-Delete-Account.md). Evidence: [C16](evidence/C16-a11-r5-takeover.md).

Only these parts differ from revision 4: SPEC §6.7 (takeover of an old recovery, R7b, R9, R10, check 8, the new check 9, one line of *Try again*), one path in §6.6, and PLAN T62. The deletion, the ids and the wake rules are unchanged.

## 3. DR-006 · ACCEPT

The finding is correct, and so are both boundaries: the rename before the record of R8, and the skipped R9 ([C16](evidence/C16-a11-r5-takeover.md) U1–U3). Revision 4 raised two numbers on data that its rules had never checked.

**New rule:** a database that an older build made is never finished, converted or trusted. It is set aside, and the state is built again from `lost\` and K. The conversion in R9 is removed.

| Closure condition | Revision 5 |
|---|---|
| `done` only with data checked by this version's rules | R8 and R10 accept only `transformed` and `built` written in format 2; the takeover removes the old ones. R10 runs the checks once more on the live database. |
| Rebuild from preserved K and L | v0.2.0 never deletes `lost\`; the journal has the hashes of `lost\` and K. Both are verified before any live file is touched. |
| Handle only a live artifact that can be verified, or block | **Recognised:** `state.db` alone, with the hash that the old journal recorded. **Not recognised:** anything else, for example after R9. In both cases the user confirms, after a text that says which case it is. The files are copied, verified and kept in `promoted-<k>\` before the live ones are deleted. |
| Missing evidence | `blocked`, with the file named and the live files untouched. Two ways out: put the file back, or go on without it and choose a backup or an empty state. |
| Fence through the handoff | The first write is the journal in format 2. Until the user's click nothing is written at all. |
| Boundary (i): renamed, R8 not recorded | The live hash equals the recorded one: recognised, set aside, rebuilt. |
| Boundary (iii): R9 recorded | The takeover goes back to R4, so R5 to R10 all run, R9 included. |
| Check 8 | Split. The `meta` row is checked before and after the load. `user_version` is the new check 9, only on `new.db` and in R10. |
| T62 case | Added with (i), (ii), (iii), and (iv) between the two writes of R10. |

**Result for the fixture.** A and B both get a card. No folder has an owner mark at that time, so neither card is bound to one: both get a new id and show "not signed in". Every login folder stays byte-identical and is listed.

**Why a click and not an automatic start.** After R9 the file cannot be recognised by its hash. A comparison that leaves out what R9 changed would be a guess about what else may differ. The case is rare, so the user decides, and nothing is lost either way.

## 4. One limit to judge

If the user lets **v0.2.0 itself finish** its pending recovery and upgrades afterwards, v0.2.1 finds an ordinary `done` state. What the old merge has then lost or mixed up cannot be seen in it. This is damage done by v0.2.0 before the upgrade, not a takeover.

- `aq activate` refuses while an old recovery is pending and names the v0.2.1 window that can take it over, whatever `bin\` points to. So the user is led to the safe way.
- After such a recovery, a folder with several generations gets no owner mark, a card whose read returns another identity is not used, and nothing is deleted on a guess (SPEC §5.4, closed earlier).
- The release notes say to finish a pending recovery with v0.2.1.

## 5. Request

**Reviewer:** round 4, DR-006 only. **Owner:** no new question; approval by hash waits for that round.

**Not verified:** the packaged programs (T62) and power loss; no code of revision 5 exists.

**Verdict of this response: READY_FOR_FINAL_REVIEW, round 4 (extension, DR-006 only).**
