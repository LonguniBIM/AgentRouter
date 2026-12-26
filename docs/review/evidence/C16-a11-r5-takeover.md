# C16 · Takeover of an old recovery, for A11 revision 5 (2026-12-26)

Source reading and an in-memory model only. No CLI, account, registered folder or real data root was used, and no product code was changed or run. The product code is that of `v0.2.0`.

## What the v0.2.0 source shows (`crates/aq-store/src/recovery.rs`)

| # | Fact | Lines |
|---|---|---|
| U1 | The journal names the **last finished** step. R8 renames `new.db` first and records R8 afterwards. | `r8_promote`; `blocked_step` |
| U2 | R9 opens the promoted file as the writer and changes `catalog`, `shim_target` and `optin`; R10 sets `recovery_state = ok` and only then writes `done`. After that the file hash no longer equals `built.sha256`. | `steps`, `store.rs:753` |
| U3 | A resume at R9 skips R9. | `steps` |
| U4 | `lost\` is written in R3 and no later step deletes it. `k.db` is deleted only by Try again of R7a or R7b. The journal keeps `manifest`, `choice` and `backupSha256`. | `r3_stage`, `try_again`, `r6_choose` |
| U5 | The scratch `stage.db` gets no `user_version`; `meta` is an ordinary table there and is part of `logicalDigest`. | `r7a_transform`, `r7b_load` |

U1–U3 confirm the reviewer's counterexample and both boundaries. U4 is the reason why a rebuild is possible. U5 is the reason why check 8 is split.

## Model

[a11_r5_model.py](scripts/a11_r5_model.py) (SHA-256 `BFD16E4B…F887`): one id stands for A in K and for B in L, and `g2` on disk is B's. The old recovery is stopped at 11 points, with each choice and with `lost\` and K present or missing. Revision 5 is also stopped after every one of its writes and resumed.

| Rule | Runs | Violations |
|---|---|---|
| Revision 4 | 126 | A database of the old rules reaches `done`, a card is bound to the other identity's generation, or an identity is lost: after R8, during and after R9, and between the two writes of R10 |
| Revision 5 | 602 | 0; 120 of the runs end `blocked` because `lost\` is missing, with the live files unchanged |

## Limits

- The model checks the rules, not application code. Changes of a file during the takeover, partly copied files and *Go on without it* are not in it; T62 covers them.
- It assumes C15 S2: v0.2.0 stops on a journal of format 2.
- The packaged v0.2.0 programs, v0.2.1 and a power loss were not tested.
