# C15 · Probes for A11 revision 4 (2026-12-26)

Synthetic data in temporary folders and in memory only. No CLI, account, registered folder or real data root was used. The Rust test was temporary and is not in the repository. The product code is that of `v0.2.0` (`git diff v0.2.0 HEAD -- crates` is empty). The packaged v0.2.0 programs were not run.

| # | Question | Result |
|---|---|---|
| S1 | The reviewer's DR-006 window: schema 1.0, floor 0, an ordinary journal towards 0.2.1 at step 1, then `activate` of the v0.2.0 code | **Confirmed.** It returns `Done`; the journal is `done` towards 0.2.1; `user_version = 100`, `min_writer_minor = 0`. The journal had an additional field `format: 2`, which did not stop it. |
| S2 | The same code with a journal of kind `activation_2` or `recovery_2`; states `in_progress`, `blocked` and `done`; with and without `state.db` (12 cases) | `open_writer`, `activate`, `BlockedMode::take_over`, `recovery::run` and `Admission::enter` **all return an error** (`unknown variant`). The journal stays byte-identical, no `state.db` is created, and the login file stays. |
| S3 | v0.1.0 | Same by the source: the same two words, and the same places read the journal first. Not run. |
| S4 | Can a `wake_gate` row move to another id under the existing triggers? | Yes, by the source: no trigger or foreign key refuses the insert or the delete, and only an open action needs the gate of its unit. Not run. |

In v0.2.0 the window gets this error from `open_writer` (`store.rs:91`) and then only waits for Quit (`engine.rs:360–363`).

## Models

[a11_r4_model.py](scripts/a11_r4_model.py) (SHA-256 `84E89D94…FEF7`) checks the rules, not application code. Each model also runs the rule of revision 3.

| Model | Revision 3 | Revision 4 |
|---|---|---|
| **Purge:** 201 start states of the staged and the purge folder (marks, content, further entries, both present), with a restart after every step | 187 can destroy something that is not proven | 0; every undisturbed purge ends with nothing left |
| **Derived ids:** 3 rows, 6 kinds of occupancy each, every input order (216 cases) | 215 with a taken, repeated or order-dependent id | 0; with all 100 candidates taken it stops |
| **Combining gates:** 2,576 sets of 2 or 3 gates, every order, against G6 and W7 | 500 depend on the order; 1,442 can open too early | 0 and 0 |
| **One key at run time:** 9 steps of add, delete, done, unknown, G6, G7, W8 | the reviewer's case: `add > done > delete > add > G7 > W8` | 0 |
| **Upgrade stopped at each step, then v0.2.0** | false completion after steps 1–5 | none |

## Limits

- The counts of revision 3 include states that no known sequence reaches. They show that the model sees the defect, not how often it occurs.
- "Too early" excludes one intended case: a gate that ends at least 290 min before the chosen one belongs to an earlier attempt and is not checked again.
- The purge model leaves out a forged proof (a correct mark next to another owner's login), which SPEC §5.4 puts out of scope.
- The upgrade model takes S1 and S2 as given; it adds the enumeration of the steps only.
- Power loss was not tested, and no code of revision 4 exists.
