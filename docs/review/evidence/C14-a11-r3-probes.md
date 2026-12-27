# C14 · Probes for A11 revision 3 (2026-12-26)

Synthetic data in temporary folders and in memory only. No CLI, account, registered folder or real data root was used. The Rust tests were temporary and are not in the repository. The product code is that of `v0.2.0` (`git diff v0.2.0 HEAD -- crates Cargo.toml Cargo.lock` is empty), so R1–R5 show what the released v0.2.0 store code does. The packaged v0.2.0 programs were not run.

| # | Question | Result |
|---|---|---|
| R1 | State with `user_version = 101`, `min_writer_minor = 0`: does v0.2.0 write to it? | **Yes.** Activation succeeds, an account can be added, and the clean-up erased an unlisted login. A higher number alone protects nothing. |
| R2 | The same with `min_writer_minor = 1` | `aq activate 0.2.0` → `ReadOnly`, no journal written. The state opens read-only; Add and the clean-up fail; both logins stay. In the source, the v0.2.0 window then only waits for Quit (`engine.rs:416–424`). |
| R3 | R2, then `state.db` lost and "Start empty" chosen in v0.2.0 | v0.2.0 creates a new 1.0 state and its clean-up **erases both logins**. This is the documented limit of Q86. |
| R4 | Does the existing trigger allow W8 and G6 on a deleted row's gate? | Yes, by the source: `suspended → open` and `blocked → open` are allowed for any row (`schema.rs:359–373`). Not run. |
| R5 | A state that knows only `g1`, next to a folder that already holds a promoted `g2` (an older backup was restored), then Re-login | `begin_generation` gives `g2`; `PendingGeneration::create` finds the folder and calls `discard` (`accounts.rs:211–214`), which **deletes the existing login**. The store calls were run in that order; the window was not. |

## Models

[a11_r3_model.py](scripts/a11_r3_model.py) (SHA-256 `6A85CB6E…F4D5`) checks the rules, not application code.

| Model | Revision 2 | Revision 3 |
|---|---|---|
| **Folders:** every combination of 7 catalog rows, 4 contents of `<id>` and 6 staged folders | 168 cases, **61 violations**: deletes a folder that this deletion did not stage (48), gives a card another account's login (10), puts a partly deleted folder back (3) | 168 cases, 0 |
| **Wake guard:** all sequences of up to 9 steps of add, delete, unknown, done, window end, W8, backup, merge, older backup, acknowledge | **1 kind of violation**: a new open gate while history is incomplete (`add > backup > k_only > w8 > delete > add`) | 0 |

## Limits

- The folder model starts from states, not from the way they arise; some of its 168 combinations may be unreachable. Its two violating kinds that the review names were derived there independently.
- The guard model has one key, and both sources share their ids. A guard known only under an id that the other source lacks, two identities under one id, and the reasons of a pause are not in it; T61 must cover them.
- Power loss was not tested, and no code of revision 3 exists.
