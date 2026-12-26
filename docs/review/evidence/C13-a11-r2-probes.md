# C13 · Probes for the A11 counter-review (2026-12-26)

Everything ran on synthetic files in temporary folders on the Owner's PC (Windows 11, build 26300, NTFS). No CLI, no account, no registered folder and no real data root was used. The two Rust tests were temporary and are not in the repository; the product code is that of `v0.2.0` (`git diff v0.2.0 HEAD -- crates` is empty).

| # | Question | Result | Source |
|---|---|---|---|
| P1 | A child was started with `CODEX_HOME`, but has opened nothing yet. Can its login folder be renamed? | **Yes.** The child then lost its login. | [a11_lease_probe.py](scripts/a11_lease_probe.py) |
| P2 | The same, while another process holds a handle on `g1` (list access, all sharing) | Refused, error 5. The child found its login. After the handle closed, the rename worked. | the same script |
| P3 | Does that handle restrict other use of the folder? | No: writing, renaming and deleting a file inside worked. | Rust test |
| P4 | A handle on the `<id>` folder itself, with delete sharing | The rename **succeeds**, as the reviewer's F2 says. The A11 revision 1 note said that an open folder is always refused; that was wrong for this case. | Rust test |
| P5 | Rename onto an existing name | `std::fs::rename` **replaces an empty folder** and refuses a full one (error 145). `MoveFileExW` without `REPLACE_EXISTING` refuses an empty one too (error 183). | Rust test; script |
| P6 | Recursive delete with a junction and a read-only file inside | Succeeds; the junction's target is intact. | Rust test |
| P7 | Recursive delete while a file inside is open without sharing | Fails, error 32. A retry after closing it succeeds. | Rust test |
| P8 | Which unlisted names does the v0.2.0 start-up cleanup erase? | `codex-acc1` and `codex-acc1-deleted` were erased. `codex-acc2.deleting` and `codex-acc3.kept` were kept. | Rust test calling `Store::cleanup_orphan_profiles` |
| P9 | Does the current schema accept the deleted row? | Yes. `accounts()` still lists it, so a live filter is needed. | Rust test |
| P10 | What gate does the same identity get today when it is added again? | `open`, whatever the old gate was. An `INSERT` of a `suspended` gate is accepted, and W8 then opens it. | Rust test |
| P11 | An `unknown` wake under the old id and an `open` gate under the new id: does pre-load check 5 see it? | **No**: 0 rows. The same check by identity finds 1. | Rust test |
| P12 | `PRAGMA synchronous` of the writer | 2 (`FULL`) | Rust test |

## Folder protocol model

[a11_folder_model.py](scripts/a11_folder_model.py) goes through every crash point of Add and Delete, combined with every database a recovery can load afterwards. It is a model of the design, not application code.

| Protocol | Cases | Violations |
|---|---|---|
| Revision 1 | 23 | **2.** A committed login is erased after (a) a crash between the Add's commit and the removal of its mark, then an empty database; (b) a crash after the deletion's rename and before its commit, then an empty database. |
| Revision 2 | 22 | 0 |

The case counts differ because the order of the steps differs.

## Limits

One PC and one file system. Power loss was not tested. The model covers one id and assumes that each step is atomic; a half-finished purge and a refused rename are left to T58. The behaviour of the real `codex` and `agy` during a deletion was not measured.
