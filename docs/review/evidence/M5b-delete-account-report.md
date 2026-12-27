# M5b · Delete an account (v0.2.1) — test report (2026-12-27)

**Scope.** PLAN 5.12 §2, row M5b, against SPEC 5.12 (`ED333A45…EC88`) and PLAN 5.12 (`219108E1…2FE5`). Both are unchanged by this work. Branch `claude/m5b-delete-account-0d6cf2`. Everything ran on fakes in temporary data roots, except the checks with the real CLIs at the end, which the Owner asked for. No real account, registered folder, real data root, installed app or User PATH was touched, and no quota was used.

**Result.** T58–T62, T40 and T47 pass, and T24, T25, T46, T48, T51, T53 and T57 still pass. **Packaged T62: PASS**, with the shipped v0.2.0 and v0.2.1 programs. `scripts/check.ps1` exits 0. No loss was seen other than the documented limit of SPEC §6.7 *Rollback*. The release itself is not done; each step of it waits for the Owner (D76).

## Slices

| Slice | Commit | Content |
|---|---|---|
| 1 | `83509c5` | Marks and proof of login folders, kept folders, random ids (the D75 fix) |
| 2 | `c886ef7` | Journal format 2, schema 1.1, the live predicate, one wake gate per key, recovery rules, the takeover, *Go on without the lost state* |
| 3 | `4174be7` | The lease of a running `codex` (shim and `aq run codex`) |
| 4 | `b339c95` | The deletion steps, the reconciliation, card menu, Manage, the dialog |
| 5 | this commit | T62 with the real v0.2.0 programs, version 0.2.1, release notes, this report |

## The v0.2.0 programs used

| Program | Source | SHA-256 |
|---|---|---|
| `aq.exe`, `aq-gui.exe`, `codex.exe` | the v0.2.0 package, the one whose zip is on the GitHub release (`8799DFDE…86C6`) | `F7A6B973…6B11`, `87AB09C2…B689`, `3A0D58D1…13F9`, as in the v0.2 report |
| `aq-e2e-driver.exe` | the test driver, built from the source of v0.2.0 by the same `package.ps1 -WithDriver` run | `32462654…7A24` |

The driver has the library code of v0.2.0 and stops it at each numbered point; the test then kills it. This is how the interrupted recoveries and activations of v0.2.0 are made: by its own code, not by an imitation. The clicks are real: the tests find the buttons of the shipped windows through Windows UI Automation and press them.

## Package

`dist\ai-quota-0.2.1\`, built by `scripts/package.ps1 -WithDriver`. It is not published. The sources of the shipped programs did not change after it was built.

| File | Bytes | SHA-256 |
|---|---:|---|
| `aq.exe` | 3,932,160 | `1AAFB78A…640E` |
| `aq-gui.exe` | 12,051,968 | `D1FD8D22…480B` |
| `codex.exe` (the shim) | 2,385,408 | `83A40339…907C` |
| `RELEASE-NOTES.md` | 9,585 | `95B8C062…B8D8` |
| `ai-quota-0.2.1-windows-x64.zip` | 8,737,222 | `8850082C…6B88` |

## Tests

`scripts/m8-e2e.ps1 -SkipPackage -PreviousRelease <v0.2.0 package> -PreviousDriver <v0.2.0 driver>` on that package, PowerShell 7: exit 0.

```text
m3_t48_activation        14 passed; 0 failed
m3_t51_recovery_content  23 passed; 0 failed
m3_t53_recovery_files    13 passed; 0 failed
m5b_recovery              9 passed; 0 failed
m5b_takeover             15 passed; 0 failed   (v0.2.0 steps by the v0.2.0 driver)
t57_blocked_recovery      9 passed; 0 failed
m8_release               16 passed; 0 failed   (T23, T24, T25, T36, T48, T53, T57)
m5b_release               9 passed; 0 failed   (T62, and T58 in the shipped window)
```

`scripts/check.ps1`: exit 0, 428 passed, 0 failed, 31 ignored (the package and real-window tests); `cargo fmt --check` and `cargo clippy -D warnings` are clean. V9 start-up and V2 pass on the packaged window (first cards after 127–159 ms).

| T-id | Where |
|---|---|
| T40, T59, T61, T62 (fakes) | `aq-store`: `m5b_recovery`, `m5b_takeover`, `m5b_delete` and the slice 1 and 2 tests; `aq-app`: `m5b_delete`, `m5b_folders` |
| T47 | `aq-app`: `m5_accounts` (the inventory of what writes and deletes) |
| T58 | `aq-store`, `aq-app`, `aq-cli`: `m5b_delete`; `aq-gui`: `m5b_gui`; the shipped window: `m5b_release` |
| T60 | `aq-shim` and `aq-cli`: `m5b_lease` |
| T24, T25, T46, T48, T51, T53, T57 | still pass; T46 in `check.ps1`, the others on the package too |

The first runs of `m5b_release` failed on mistakes of the test itself: an empty WAL counted as a change, a read of the journal without the lock, a menu that opens only for the pointer, and a fixture that the wake triggers refuse. The driver also had no word for a refused activation. The shipped programs were not changed for them.

### T62 on the package

| Case (PLAN T62) | Where | What was seen |
|---|---|---|
| Upgrade killed at each of its points, then the v0.2.0 window, `aq activate`, `aq read --refresh`, `aq pick`, shim; then v0.2.1, twice | `t62_release_upgrade_stopped_at_each_point` | v0.2.0 changes no byte of the journal, the state, the backups, the logins or `bin\`; its window says "could not start". v0.2.1 finishes with the same rows, schema 1.1, writer minor 1, format 2 |
| `aq activate 0.2.1` by v0.2.0 code, killed at each point and finished | same test; `t62_release_false_completion_and_blocked_upgrade` | v0.2.1 refuses the state (exit 7) until it has repaired the activation; the window from `bin\` repairs it before its first read |
| Blocked upgrade | `t62_release_false_completion_and_blocked_upgrade` | Exit 8; v0.2.0 changes nothing; *Resume activation* in the v0.2.1 window finishes |
| A recovery of v0.2.0 left at R7b, after the R8 rename and before its record, after R8, after R9, and between the two writes of R10, with each choice; the v0.2.1 window from `versions\` and from `bin\` | `t62_release_takeover_in_the_shipped_window` (15 cases) | Nothing is written before the click. After *Rebuild from the saved copies*: A and B under different ids, no card on an unproven folder, every old live file kept in `promoted-<k>\`, logins unchanged |
| The takeover stopped after every write, v0.2.0 started, stopped again at the next write, v0.2.0 again, finished | `t62_release_takeover_stopped_and_v0_2_0_started` (46 stops) | The same result each time |
| `state.db` and `state.db-wal` of `lost\`, missing and changed, in the takeover and in a recovery of v0.2.1 at R4 and at R5; with the file put back, and with *Go on without the lost state*; the file back after the decision and the window killed | `t62_release_missing_evidence_in_the_shipped_window` (24 cases) | The window names the file. Without a decision nothing is lost: the live files stay or are set aside byte for byte. After it, the merge cannot be pressed, also when the file is back, and the result is K only |
| Every step of v0.2.0's recovery; `logicalDigest` equal to a recovery by v0.2.1 alone; the decision stopped after every write; choices (a), (b), (c); with and without a usable backup; `k.db` missing with and without K; a live file that no build made; a live file changed during the takeover | `m5b_takeover` with both drivers (15 tests) | Pass, end to end with real kills |
| A recovery of v0.2.1 killed at each step, with each choice, from a 1.0 backup; then v0.2.0; then finished | `t62_release_own_recovery_interrupted_then_v0_2_0` (36 cases) | v0.2.0 changes nothing; every login folder stays |
| After the upgrade, with a kept folder and deleted rows of both kinds: v0.2.0 as it is, without `activation.json`, without `state.db`; a pending journal towards 0.2.0; `aq activate 0.2.0` by both builds | `t62_release_v0_2_0_after_the_upgrade` | Exit 7 by both; "could not start", or a read-only board without *Add…* and *Register existing…*; nothing changed |
| A state loss after the upgrade, restored by v0.2.1 with each choice, then v0.2.0 with and without `activation.json` | `t62_release_state_loss_after_the_upgrade_then_v0_2_0` | v0.2.0 changes nothing; every login folder stays |
| **The documented limit:** `activation.json` and `state.db` both lost, then *Start empty* in the v0.2.0 window | `t62_release_v0_2_0_after_the_upgrade` | **Login folders are deleted by v0.2.0.** In the test, all three login files of the live account and of the kept folder were gone; only the two in the staged `.deleting-<n>` folder were left. The release notes in the package warn of it; the test checks that they do |

## Seen on the way

1. **A read-only start of v0.2.0 is not quite without a trace.** `aq read` of v0.2.0 does not understand the new journal and opens a live `state.db`. SQLite then leaves an empty `state.db-wal` and writes `state.db-shm`, its index. No data changes. But v0.2.1 is strict, and a recovery that was interrupted at that moment then stops:
   - before R4 it says that a source changed; *Start over* goes on;
   - in a takeover it says that a live file changed; *Try again* goes on;
   - directly after the R8 rename it names the two files; the user moves them and tries again.

   This is what SPEC §6.7 prescribes, and nothing is lost.
2. **A journal write can fail while another program reads the journal without the lock** ("Access is denied"). The window then says that it could not start, and goes on at its next start. v0.2.0 writes in the same way. Follow-up, not changed here: try the rename again for a moment.

## Readings of the SPEC

No SPEC text was changed. Where it leaves room, the careful reading was taken:

- *Exactly one proven `.deleting-<n>`* is read as exactly one candidate that is proven, in step 3 and in the reconciliation.
- The journal has one more field, `transformed.givenIds`, which check 7 needs after a restart.
- `setAside` names files as `promoted-<k>/<name>`.
- A target version that cannot be read as a version, or a pre-release, is refused by `aq activate`.
- `pick`, `plan` and the shim do not use a state of schema 1.0 that is not activated.
- If the missing files are back when *Go on without the lost state* is clicked, it acts as *Try again*.
- If the outcome of the database commit of a deletion cannot be read back, the window becomes read-only until it is closed.
- Windows errors 5, 32 and 33 on the first rename all count as "in use".
- The dialog shows the nickname, the workspace or the label, and the masked address; it never shows a name made from the address.
- A second confirmation that arrives after the deletion is answered with "the account has changed".

## Checks before the release (2026-12-27, asked for by the Owner)

| Check | Result |
|---|---|
| V9, thirty cycles, on the packaged window (`d1fd8d22…480b`), with fakes | **PASS**, first run (1,760 s). First unit at most 2.24 s (limit 4.3 s); Codex makespan at most 9.81 s (limit 15.2 s); Antigravity makespan 14.3–18.6 s (limit 20.8 s). Committed memory over cycles 5–30 spread 3.05% (55.7–57.4 MiB, limit 5%); handles varied by 1; no live child after a cycle. Published state on screen after 132–144 ms |
| `cargo audit` | No vulnerability. The same three "unmaintained" warnings as for v0.2.0 (`zbus_names`, `zvariant`, `zvariant_derive`; not built on Windows) |
| `cargo deny check` | advisories, bans, licenses and sources ok |
| PLAN §7.4, read-only, packaged `aq.exe` in a new empty data root, default logins only | PASS. `codex-cli 0.179.0` and `agy 1.6.4`: `read --refresh` exit 0 in 7.9 s, three units, all fresh, `cliSupported` true. `pick codex` exit 3 (a default login is not a candidate), `plan` exit 0. Schema 1.1, no account row, no login folder, no action; no e-mail or token in the log. No prompt, wake, reset, login or logout |

### A real managed Codex account (Owner, 2026-12-27)

In a new temporary data root, with the packaged window and `codex-cli 0.179.0`, the Owner signed in to a Codex account with *Add…* and then deleted it with *Delete…*. Checked from the Owner's two screenshots and, read-only, on the disk:

- The card was read (5h and weekly values) before the deletion. The dialog named the account by name and label with the masked address, said what goes and stays, and had the focus on **Cancel**.
- "Account deleted"; the card is gone. `profiles\codex\` is empty: no login folder, no `.deleting-` or `.purging-` folder.
- The row is `deleted:<id>:<h>:<n>`, hidden, with only the label left. No generation, opt-in, published state or sample of the account; its wake gate stays (SPEC §5.10). One log row, `account.delete` / `deleted`, without an address. `integrity_check` ok, schema 1.1.
- Afterwards the default Codex login and both Antigravity groups are read again: fresh, attempt ok.

**PASS.** One observation: right after the window was closed, the old bytes of the address were still in `state.db-wal`, as SQLite leaves them. They were gone from both files after the next `aq read --refresh`. The SPEC does not promise that deleted text is overwritten on the disk; no login was in it.

## Not verified

- **Power loss.** Every stop is a killed process. That what Windows reports as written survives a power loss was not tested.
- A managed Antigravity account and a registered folder with the real CLIs. "In use" was tested with fakes and with files held open by the test.
- A program that only remembers the path of a login folder is not seen; the dialog and the release notes say so.
