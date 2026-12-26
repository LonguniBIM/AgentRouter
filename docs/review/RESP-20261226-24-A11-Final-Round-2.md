# RESP-20261226-24 — Response to A11 final design review round 2

**Task** TP-20261226-01 · **Responds to** `TP-20261226-01-A11-Final-Design-Review-Round-2.md` (SHA-256 `060FEFFF…5658`, REVISION_REQUIRED, 2 of 3 rounds used)
**Package** revision 4, CANDIDATE. No production code, approved document or ADR was changed.

## 1. Baseline

The review's HEAD `36dd515` was the branch HEAD with a clean tree when this work began. The reviewed SPEC, PLAN and AMD are kept byte-identical in [A11-r3/](A11-r3/). Exact hashes of revision 4: [AMD §4](AMD-20261226-21-A11-Delete-Account.md). Evidence: [C15](evidence/C15-a11-r4-probes.md).

Revision 4 changes only what the four findings need. The closures of DR-002, DR-003 and DR-007, the decisions D68–D79 and N7 stand.

## 2. Dispositions

All four findings are correct. None is rejected.

| ID | Disposition | What revision 4 does | Where | Test |
|---|---|---|---|---|
| **DR-001** | **ACCEPT** | The proof lies in the purge folder next to the login, not inside it, and stays until the login is gone. A matching suffix alone permits nothing. | SPEC §5.10 *Purge*, *When a purge may act*, reconciliation table | T58 |
| **DR-004** | **ACCEPT** | One rule for every new id. Derived ids get a counter. R6 records the folder list on which R7a depends. | SPEC §5.10 *New ids*, §6.7 R6, *Merge rules*, checks 7 | T59 |
| **DR-005** | **ACCEPT** | One gate row per key instead of equal copies. In a recovery all gates of a key are combined at once; contradicting dispatch data pause the unit. | SPEC §5.10 *The wake guard* to *Combining*, §6.7 | T61 |
| **DR-006** | **ACCEPT** | Every journal of v0.2.1 has a kind that the older builds refuse to read, from the first publication on. `done` needs schema 1.1, the floor and the right `bin\`. | SPEC §6.7 *Journal format 2* and the two paragraphs after it, steps 4, 6, 8, R7b, R9, R10 | T62 |

## 3. How each closure condition is met

### DR-001 · Proof through the final purge

- **First entry:** create `<id>.purging-<n>\` with the mark `.aq-purge` (provider, id, `<h>`, `<n>`), check the owner mark once more, then rename the staged folder to `<id>.purging-<n>\login` without replacing.
- **Until the end:** only `login` is deleted recursively. Then the mark goes, then the empty folder, with a call that fails if it is not empty.
- **After the mark is gone:** the folder is empty, so removing it can destroy nothing. This is the only step without a mark.
- **Foreign or ambiguous:** another or no valid mark with content, a further entry, a link, or both stages at once stop the purge. Both folders stay byte-identical and are listed.
- **Difference to the option you named:** the destination is checked as free when `<n>` is drawn, but created only after the commit. A reservation before the commit would leave a marked folder behind for a live account after each refusal or crash. An occupied destination now only delays the cleanup.

### DR-004 · Reservation

- **Taken** means: used by any row or id of K or L, given earlier in this run, or the start of any name under `profiles\`, compared without case.
- **Retry:** SHA-256 over `recoveryId`, the old id, `<h>` and a counter; rows in a fixed order; blocked after 100.
- **Evidence:** R6 records the folder list in the journal. It is compared again at each start of R7a and directly before R8. A difference blocks the recovery; *Try again* goes back to R6. So the same recorded inputs give the same digest, and nothing is promoted on changed folders.
- **Foreign folder:** pre-load check 7 refuses such a row, live or deleted.

### DR-005 · One effective gate

- **At run time** the row moves to the new id when the identity is added again. No older copy exists, so G1–G8 and W8 need no change. This replaces the lifting rule of revision 3, which was the source of the difference you found.
- **What W8 supersedes:** the one row, including the blocked attempt that G7 had turned into a pause. In your sequence the gate is `open` after W8 and stays so after a deletion and a new Add.
- **Equal or close `windowEnd` with different boot or tick:** `suspended` (`recovery_reconfirm`). The user confirms once.
- **A clearly later attempt** (at least 290 min, the limit of W7) wins with all its columns, unless its tick contradicts that.
- **Not in pairs:** same-id gates are no longer reduced first, because that made the result depend on the order.

### DR-006 · Fence before the migration

- **Your window is real:** C15 S1 reproduces it with the v0.2.0 code, also with an additional field in the journal.
- **The fence** is one that the older builds already have: they stop on a journal kind that they do not know. C15 S2 ran this for all five entry points, three journal states, with and without `state.db`.
- **More than was asked:** a recovery had the same window. Between R4 and R8 there is no `state.db`, so no floor either, and v0.2.0 would have resumed the recovery. The same fence closes it. It also narrows the limit of D77: a later state loss is now safe while `activation.json` exists.
- **False completion by the old `aq.exe`:** `aq activate 0.2.1` run by v0.2.0 still ends `done` on schema 1.0, and v0.2.1 cannot prevent that. It repairs it: the installed window first runs its own activation; until then v0.2.1 writes nothing to that state.
- **1.0 backup:** R7b always writes both numbers, and check 8 and R10 verify them.
- **Consequence to know:** after the upgrade the v0.2.0 window shows an error instead of a read-only board.

## 4. Requests to the reviewer and the Owner

- **Reviewer:** round 3 on DR-001, DR-004, DR-005 and DR-006.
- **Owner:** no new question. Approval by hash waits for round 3.

**Not verified:** the packaged programs (T62), power loss, and T58–T61, since no code exists. `check.ps1` has nothing new to test.

**Verdict of this response: READY_FOR_FINAL_REVIEW, round 3.**
