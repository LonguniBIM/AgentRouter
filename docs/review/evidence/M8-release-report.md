# M8 · v0.1 release — test report (2026-12-24)

**Scope.** PLAN 5.5 §2, row M8, for the v0.1 release, against SPEC 5.5 (`C50B0BCF…627E`) and PLAN 5.5 (`1CD676EA…38FE`). Both hashes were checked at the start and at the end and are unchanged. Nothing was tagged or published.

**Result.** On the final package, every M8 exit test passes, along with V2, V8 (as accepted by D1), `scripts/check.ps1`, `cargo audit`, `cargo deny` and the PLAN §7.4 read-only check against the real CLIs. The Owner answered Q33–Q39 as D23–D29 ([M8-owner-decisions.md](M8-owner-decisions.md)), and D23, D25 and D26 are implemented with tests.

The v0.1 part of M8 was not ticked, for two reasons. Both are closed: V9 by D30, and A5 by its approval on 2026-12-24 ([AMD-20261224-15-A5-Approval.md](../AMD-20261224-15-A5-Approval.md)), with Q40/Q41 as D31/D32:
- **V9 is not reliably met on the final build.** It passed 1 of 4 runs; the build without D23/D25/D26 passed 3 of 3.
  - In an A/B run on an idle machine (A, B, B, A), both builds show committed memory rising by about 2 MiB over 26 cycles. Three of the B runs added a step of 2–3 MiB and crossed the 5% limit.
  - The code that differs does not run while the window is the writer, so the cause is not known.
  - A 120-cycle run on `7F75FEBB` (2026-12-24) shows the rise levels off: committed memory stops at about 58 MiB from cycle 90. Its cycles 5–30 passed (3.64%). The Owner accepted V9 on that run (D30). See `V9-result-M8.md`.
- **Amendment A5 is not approved yet.** It carries D23, D25 and D26 into the SPEC text.

## How the tests run

- **Package.** `scripts/package.ps1` builds with `cargo build --release --locked` into its own target folder, `target\package`. This keeps dev-dependency features out of the shipped binaries (M4 finding 2). Paths are remapped, so the binaries carry no user name or checkout path. The script writes `dist\ai-quota-0.1.0\` and the zip.
- **End to end.** `scripts/m8-e2e.ps1` builds the package plus a test-only driver, `tools/aq-e2e-driver`. The driver is release-built, links the same `aq_store` and is never shipped. It then runs:
  - the M3/T57 store suites, with every activation and recovery in the driver process;
  - `crates/aq-cli/tests/m8_release.rs` against the shipped `aq.exe` and `aq-gui.exe`.
- **The driver protocol.** The driver pauses at every hook point (A1…A8, R1…R10 and the per-file points). The test answers each pause in one of three ways:
  - a crash point kills the driver with `TerminateProcess`;
  - a disk-full point is answered `diskfull`;
  - the quiesce and R6 choice are relayed.

  The in-process `Hooks` simulation of M3 is replaced this way. Resuming, the second initiator, quiesce and the gates use the shipped programs.
- **What stays in-process.** These tamper with files between two statements of one step, which cannot cross a process boundary (Q38):
  - `t53_missing_preload_check_fails_r7b_constraint_blocked_nothing_promoted`;
  - `t57_r7_the_choice_is_asked_again`;
  - `t57_crash_before_and_after_the_journal_write`.
- **Data.** Every test has its own temporary data root, CLI homes and fake CLIs. No test touched `%LOCALAPPDATA%\AI-Quota`, `~/.codex` or the real `USERPROFILE`. Real CLIs ran only in the Owner-approved check below.

## Exit tests

| T-id | Test(s) | Result |
|---|---|---|
| T15 (D23 part) | `t15_d23_profiles_folder_is_user_only_and_children_inherit_it`, `t15_d23_existing_profiles_folder_is_protected_again`, and ACL assertions in `t15_add_account_and_duplicates` | PASS |
| T23 | `t23_release_another_folder_missing_cli_unsupported_version` (shipped `aq.exe` run from another folder; `codex`/`agy` missing → exit 5; unsupported CLI version); `t23_missing_cli_banner_names_the_piece` (window banner) | PASS |
| T24 | `t24_release_upgrade_1_1_and_roll_back`, `t24_release_upgrade_1_2_and_roll_back`. In the 1.2 case the 1.0 build refuses with exit 7 and changes nothing (D25); the 1.2 build runs the rollback. | PASS |
| T25 | `t25_release_package_fixtures_and_logs_hold_no_secrets`. It scans 197 files on the final package: the package, every fixture, and the data root after simulated `authFailure`, `malformed` and `timeout` errors. It finds no tokens, cookies, e-mails, login URLs with codes, or user paths. Every log row has a correlation id, a version, a stage and an outcome. | PASS, after a fix (see Findings) |
| T48 (end to end) | Store suite `m3_t48_activation` through the release driver (13/13, with the new `t48_d25_read_only_build_refuses_before_step_1`), plus these tests on the shipped programs: `t48_release_activation_procedure_quiesces_the_shipped_window`, `t48_release_kill_shipped_aq_in_step_2_then_resume`, `t48_release_quiesce_and_admission_timeouts_exit_8`, `t48_release_second_initiator_exits_9_and_window_waits`, `t48_release_blocked_action_gate_and_cross_major` | PASS |
| T51 (end to end) | Store suite `m3_t51_recovery_content` through the release driver (23/23) | PASS |
| T53 (end to end) | Store suite `m3_t53_recovery_files` through the release driver (13/13, one test in-process, see above); `t53_release_killed_recovery_resumed_by_the_shipped_window` (the driver is killed at each of R1…R9, and the shipped window finishes the recovery) | PASS |
| T57 | Store suite `t57_blocked_recovery` (9/9, including the new `t57_r7a_damaged_l_blocks_and_another_choice_finishes` and `t57_d26_reader_during_recovery_creates_no_live_file`); `t57_release_try_again_and_second_process`, `t57_release_damaged_state_blocks_r7a_then_backup_only` | PASS |

Output of the last full run on the final package is in `target\m8\e2e-final2.log` (not committed). The summary lines are:

```text
m3_t48_activation        test result: ok. 13 passed; 0 failed
m3_t51_recovery_content  test result: ok. 23 passed; 0 failed
m3_t53_recovery_files    test result: ok. 13 passed; 0 failed
t57_blocked_recovery     test result: ok. 9 passed; 0 failed
m8_release               test result: ok. 12 passed; 0 failed   (78.5 s)
```

The driver was checked to be in use: with a wrong `AQ_E2E_DRIVER` path, 10 of the 12 T48 tests fail.

## Gates

| Gate | How | Result |
|---|---|---|
| V2 | `t06b_*` and `t08_*` in `check.ps1`; `v2_real_window_rename_and_restart` on the final packaged `aq-gui.exe` (`AQ_GUI_EXE`) | PASS, 2 of 3 runs. The first run on the final build lost the precomposed nickname; it ran right after a package build, while the machine was busy. The two reruns stored both forms byte for byte. The Owner's hand checks of 2026-12-24 stand (`V2-result.md`). The flaky run is a follow-up. |
| V8 | `t26_harness_reproduces_v8_sim`, `t26_rotation_not_worse_than_accepted_v8` | Unchanged: FAIL under the no-margin rule, kept by the Owner (D1). The regression lock passes. |
| V9 | `v9_start_up`, `v9_thirty_cycles` on the packaged `aq-gui.exe`; D22 criterion (committed private memory, process `aq-gui.exe` only) | **Not reliably met on the final build**: 1 of 4 PASS (memory 8.29%, 8.12%, 8.45%, 4.27%). Without D23/D25/D26 it was 3 of 3 PASS (3.47%, 3.54%, 3.41%). See the A/B section in `V9-result-M8.md`. |
| V1, V10 | not re-run; capability matrix unchanged (`capability-matrix.json` SHA-256 `96164E21…C9D3`) | PASS as recorded |
| V3–V7 | not part of v0.1 | — |
| PLAN §7.4 real-CLI check | read-only, default login plus one registered account (Owner-approved, below) | PASS |

## Read-only check against the real CLIs (PLAN §7.4)

The Owner approved it on 2026-12-24. Only read-only calls were made: no prompt, no wake, no reset, no login or logout. The data root was the temporary `D:\aq-test\m8-root`; no identity is recorded here.

| # | What ran | Result |
|---|---|---|
| 1 | `codex --version`, `agy --version` | `codex-cli 0.179.0`, `agy 1.6.3`: both in the capability matrix |
| 2 | Packaged `aq.exe read --refresh`: default logins (Codex `account/read` and `account/rateLimits/read`; `agy login --status` and `usage --json`) | exit 0 in 7.6 s, stderr empty. Three units, all `fresh`, attempt `ok`: Codex and both Antigravity groups. |
| 3 | Register the existing profile `D:\aq-test\v10-iso` (agy 1.6.3, isolation-verified). It used the same `inventory::check_folder`, `verify` and `register` calls as the window's Register, through a temporary test file that was then deleted. | verified, registered as `agy-ext1` |
| 4 | Packaged `aq.exe read --refresh` again | exit 0 in 6.5 s, stderr empty. Four units, all `fresh` and `ok`, including `agy-ext1`. |
| 5 | Packaged `aq.exe pick codex` | exit 3, `no_candidate`. Expected: a default login is not a routing candidate. |
| 6 | Scan of the data root's log | 2 rows, with no e-mail, JWT, token name, user path or URL with a code |

## Regression, dependency and ACL checks

- **`scripts/check.ps1`.** Exit 0 on the final code: fmt, clippy `-D warnings`, and `cargo test --workspace` with 195 passed, 0 failed, 16 ignored. The 12 ignored M8 release tests run through `m8-e2e.ps1`; the 4 window tests open a real window.
- **`cargo audit` 0.23.0** (advisory DB of 2026-12-24, 425 crates).
  - First run: one vulnerability. RUSTSEC-2026-0459 is CVE-2026-119375 in the bundled C SQLite of `libsqlite3-sys` 0.35.0, severity 6.8.
  - Fixed by moving `rusqlite` 0.37 → 0.44, which brings `libsqlite3-sys` 0.41.0, in `aq-store`, `aq-cli` and `aq-gui`. No code change was needed. Everything above was re-run after the change.
  - Second run: no vulnerability. Three "unmaintained" warnings remain, for `zbus_names`, `zvariant` and `zvariant_derive`. They are Linux accessibility crates, not built for Windows: `cargo tree --target x86_64-pc-windows-msvc` finds none.
- **`cargo deny` 0.22.3.** With the new `deny.toml` (Windows target), advisories, bans, licenses and sources are all ok.
  - Licenses found and allowed: MIT, Apache-2.0, Zlib, Unlicense, 0BSD, BSD-2/3-Clause, ISC, BSL-1.0, Unicode-3.0, MPL-2.0, OFL-1.1, Ubuntu-font-1.0.
  - The less common ones and their crates:
    - MPL-2.0: `colored`;
    - BSL-1.0: `clipboard-win`, `error-code`;
    - OFL-1.1 and Ubuntu-font-1.0: `epaint_default_fonts`.
  - The allow list was approved by the Owner (D29).
  - The workspace crates declare no license (`publish = false`); the repository is public.
- **ACL.** Before D23 the app set no ACL anywhere. A folder created under `%LOCALAPPDATA%`, such as `profiles\codex\<id>\g1` from Add account, inherited that folder's entries.
  - On this machine those entries are: SYSTEM, Administrators, the user, and read access for a local group created by the Codex sandbox.
  - SPEC §6.8 says "Profile folders get user-only ACLs", and v0.1 ships Add account (Q33).
  - **Since D23**, `profiles\` has a protected DACL with only the user's entry, and the profile folders and their files inherit it. The T15 tests check this.
  - The real `%LOCALAPPDATA%\AI-Quota` does not exist on this machine and was not created.

## Findings fixed in product code

1. **R7a failed instead of blocking on a damaged source.**
   - *Symptom.* A `state.db` with damaged pages is classified `readable_partial` at R5, because the classification does not read every page. The merge at R7a then hit "database disk image is malformed" and returned an error.
   - *Effect.* The journal stayed `in_progress` at R6, every gate stayed closed, and neither Try again nor Start over was offered.
   - *Fix.* In `recovery.rs` (`r7a_transform`), a corruption error from SQLite during the merge now blocks R7a, like a failed check. Try again goes back to R6 (D20).
   - *Tests.* `t57_r7a_damaged_l_blocks_and_another_choice_finishes` and `t57_release_damaged_state_blocks_r7a_then_backup_only`. See Q34.
2. **Log rows lacked a correlation id and a stage, and failed reads were not logged (T25).**
   - Each refresh cycle now has an id (`refresh-<time>-<n>`).
   - `refresh.cycle` carries it with stage `refresh`.
   - Each failed attempt writes a `read.failed` row with the unit, stage `read`, the attempt status and only the error *kind* (timeout, malformed, auth, …). The kind is used so that no path or message text from a CLI reaches the log. See Q37.
3. **Dependency.** `rusqlite` 0.44, as described above.
4. **D23 · profile ACLs.** New module `aq_store::acl`. Add account calls `create_private_dir`.
5. **D25 · read-only build refuses `activate`.**
   - `activation::activate` checks, before step 1, whether this build would open the state read-only. If so it returns `Error::ReadOnly`, so the exit is 7 and nothing is published.
   - A window that finds an unfinished journal it cannot run waits instead of failing.
6. **D26 · immutable reader during recovery.** While a recovery journal is not done, `Store::open_reader` opens `state.db` with `immutable=1`. The regression test was checked to fail without the change.

Test seams added: `activation::Env::migrations` and `activation::Env::build` let a test stand in for a later build (T24). They default to this build's values.

## Package (`dist\ai-quota-0.1.0`, built 2026-12-24)

`scripts/package.ps1`: Rust 1.100.1, `cargo build --release --locked`, version 0.1.0. The end-to-end tests, V2 and the V9 reruns ran on these executables. The last rebuild only changed `RELEASE-NOTES.md`, and T25 was re-run on it: PASS.

| File | Bytes | SHA-256 |
|---|---:|---|
| `aq-gui.exe` | 10,735,104 | `6AB252CE0987A70F677A4977883366901C45466B546BD94D0DC8546A98D8027F` |
| `aq.exe` | 3,292,160 | `8264B081A9FC3A64F8950DB8820694474D4DED981D9D34D2D649CE3FA58DFE30` |
| `capability-matrix.json` | 2,433 | `96164E217DA561DAD56F52ED378392BA3141D1A38BF833002CB0BC2A7C46C9D3` |
| `RELEASE-NOTES.md` | 3,703 | `BDC7479FE434D56AAB9402D0B7C7697B75ADF67BE8FD71BDF0561ABF479934B5` |
| `SHA256SUMS` | 326 | `D38323E4079B0AB8DE371DCFB3E1270376DBCB57E4138429138A002CC61EE374` |
| `ai-quota-0.1.0-windows-x64.zip` | 6,684,444 | `EE94D2A4005C2C5DCD806B2B109F17D1BAA8BF39731892E570BD64017C1B8184` |

`dist\` is ignored by git; the package is not published.

## SPEC questions (from Q33), answered as D23–D29

The questions are kept as asked. The Owner's answers are in [M8-owner-decisions.md](M8-owner-decisions.md).

- **Q33 · Profile ACLs in v0.1.**
  - *Problem.* SPEC §6.8: "Profile folders get user-only ACLs." PROGRESS deferred profile ACLs to M5, but v0.1 ships Add account. Add creates `profiles\<provider>\<id>\g1`, where the CLI writes its credentials. Nothing removes inherited entries.
  - *Proposal.* Before v0.1, the data root (or at least `profiles\`) gets a protected DACL: the user with full control, SYSTEM, and no inheritance. A test checks it.
  - *Alternative.* Move Add account to v0.2, which the PLAN allows if OD-6 is not confirmed.
  - **Release blocker until decided.**
- **Q34 · R7a on a source that fails during the merge.**
  - *Implemented.* It blocks R7a with reason "a source could not be read during the merge".
  - *Interpretation.* This is "a failed check", so Try again re-asks R6 and keeps the recovery id. Branch (b), K only, then finishes.
- **Q35 · Rollback across a `min_writer_minor` raise.**
  - *What happens.* The older build's own `aq activate <old>` publishes the journal (step 1), quiesces, then cannot write step 3 and exits 1. The journal stays `in_progress` at step 3, every gate stays closed, and the older build cannot finish it.
  - *What finishes it.* Only the newer build can, by running the same command; T24 shows it resumes and finishes.
  - *Proposal.* A build that would open the database read-only refuses `activate` before step 1, with exit 7 and nothing changed. The release notes say a rollback across a writer-minor raise is run with the newer build's `aq.exe`.
- **Q36 · Readers during an open recovery.**
  - *What happens.* `aq read` and `aq pick`, and the window's read-only view, open the live `state.db` even while a recovery journal is not done. A read-only SQLite open can create a `-wal` or `-shm` file after the R2 manifest. R4 then blocks on it ("changed after the manifest"), so Try again blocks again until the user moves that file away too (seen in `t57_release_try_again_and_second_process`).
  - *Proposal.* While a recovery journal is not done, readers do not open the live files: `recoveryState` is `recovery_required` and no units are shown.
- **Q37 · Log content.**
  - *Logged now.* One `read.failed` row per failed attempt, at most one per unit per cycle, with the error kind only. A correlation id and a stage are on every row.
  - *Question.* Is this the intended level? An alternative is one summary row per cycle with failure counts by kind.
- **Q38 · What "end to end on the release build" covers.**
  - *How it runs.* Activation and recovery run in a release-built test driver that links the shipped `aq_store`, with real process kills. Resuming, quiesce, the second initiator and the gates run in the shipped `aq.exe` and `aq-gui.exe`. The shipped binaries have no entry point that pauses at a hook point.
  - *In-process.* Three tamper cases stay in-process (listed above).
  - *Question.* Is this accepted as the M8 end-to-end run?
- **Q39 · License policy.** Approve the `deny.toml` allow list, and decide whether the workspace gets a license, since the repository is public.
- **Q40 · One folder, one card** (found in use on 2026-12-24).
  - *Problem.* Register checked only the identity, so a folder could be registered for two cards. In use, a folder was registered, signed in again to another account, and registered again. Both cards then pointed at one folder, and the first showed `identity_changed`.
  - *Implemented.* Register refuses a folder that is already registered for another card ("This folder is already registered as Ext N."), before any read. Paths compare without case and without a trailing separator.
- **Q41 · Moving a card to the folder that now holds its login.**
  - *Problem.* After Q40's situation, the first card's login was still in another folder, but Register reported "Already registered as Ext N". v0.1 had no way to point the card there.
  - *Implemented.* When Register finds a registered card with the same identity in another folder, it reads that old folder once more. If the old folder has no login, or another account's, the card is moved: its path changes, it keeps its id, name, opt-ins and wake gates, and `catalog.revision` is incremented as for a re-login. Any other outcome (the same account, a failed read) leaves the card in place and reports the duplicate.
  - *Tests.* `t44_register_moves_a_card_whose_folder_changed_login`; `t44_register_existing_profiles` now expects `FolderInUse`.
  - *Asked.* Carry Q40 and Q41 into the SPEC with amendment A5 (SPEC §5.2 Register).

## Files changed

- Product: `crates/aq-store/src/recovery.rs` (R7a block), `crates/aq-app/src/runtime.rs` (log rows), `crates/aq-store/src/activation.rs` (D25 pre-check; test seams `Env::migrations`, `Env::build`), `crates/aq-store/src/error.rs` (exit 7), `crates/aq-store/src/acl.rs` (new, D23), `crates/aq-store/src/store.rs` (D26), `crates/aq-store/src/lib.rs`, `crates/aq-app/src/inventory.rs` (D23), `crates/aq-app/src/engine.rs` (D25 wait), `rusqlite` 0.44 in `crates/aq-store/Cargo.toml`, `crates/aq-cli/Cargo.toml`, `crates/aq-gui/Cargo.toml`; `Cargo.toml` (version 0.1.0, new member), `Cargo.lock`.
- Tests: `crates/aq-store/tests/common/e2e.rs` (new), `common/mod.rs`, `m3_t48_activation.rs`, `m3_t51_recovery_content.rs`, `m3_t53_recovery_files.rs`, `t57_blocked_recovery.rs`, `t15_d23_profile_acl.rs` (new); `crates/aq-app/tests/m4b_inventory.rs`; `crates/aq-cli/tests/m8_release.rs` (new); `crates/aq-gui/tests/m8_t23_missing_cli.rs` (new); `crates/aq-gui/tests/real_window.rs` (`AQ_GUI_EXE`).
- Tools and scripts: `tools/aq-e2e-driver/` (new, never shipped), `scripts/package.ps1`, `scripts/m8-e2e.ps1` (new), `deny.toml` (new), `.gitignore` (`/dist/`).
- Docs: `docs/release/RELEASE-NOTES-0.1.md`, this report, `M8-owner-decisions.md`, `V9-result-M8.md`, `docs/PROGRESS.md`.
