# C17 · Missing evidence in a recovery, for A11 revision 6 (2026-12-26)

A prototype of the rules on synthetic files in temporary folders, and in memory. No CLI, account, registered folder or real data root was used, and no product code was changed or run.

## What the v0.2.0 source shows (`crates/aq-store/src/recovery.rs`)

| # | Fact | Lines |
|---|---|---|
| W1 | R5 copies every file that `manifest` lists as present and stops with an error at the first one that is missing. It does not compare hashes. So the finding is correct. | 557–574 |
| W2 | R4 checks `lost\` again before it deletes, but a failure is an error and not a `blocked` state, so no way on is offered. | `r4_clear` |
| W3 | Until R4 records its first deletion, the live files are still the original ones. | `r4_clear` |

W2 is the same gap one step earlier. The reviewer did not name it.

## Prototype

[a11_r6_takeover_files.py](scripts/a11_r6_takeover_files.py) (SHA-256 `F8538EA7…56C4`) carries out points 1 to 4 and R5 to R10 with small text files in place of the databases. It takes about 20 s.

- **1,575 scenarios:** 9 points at which v0.2.0 can have stopped; each recorded choice; K in both places, only under `backups\`, or gone; no damage, or `state.db` or `state.db-wal` missing or changed, before the click or between the set-aside and R5; the user waits, goes on without the lost state, or puts the file back.
- **Checked in each run:** every old live file is live or complete in `promoted-<k>\`, also at the stop; `lost\` (apart from the damage), the login folders and `manifest` are unchanged; the right identities for (a), (b) and (c); no merge without L, neither offered nor used; a decision always leads to `done`; the same result with and without a stop.

| Run | Runs | Result |
|---|---|---|
| Revision 5, real files | 1,575 | **504 stuck in R5** (the reviewer's case, for both files); 96 read a changed file of `lost\` |
| Revision 6, real files | 1,575 | 0 violations |
| Revision 6, in memory, also stopped before every write, copies half-way too | 28,029 | 0 violations |

## Limits

- One stop per run; a second stop after a resume is not in it.
- A recovery that v0.2.1 itself began (R4 and R5), *Start over*, and a live file that changes during the set-aside are not in it. T62 covers them.
- It checks the rules, not application code, SQLite or the content of a merge. The packaged programs and a power loss were not tested.
