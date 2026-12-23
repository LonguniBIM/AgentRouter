# M4 · GUI + CLI and M4b · Inventory — test report (2026-12-23)

**Scope.** PLAN 5.4 §2, rows M4 and M4b, against SPEC 5.4 (`D74A91C4…5897`) and PLAN 5.4 (`90D88103…1F5D`). Both hashes were checked at the start and at the end and are unchanged. Amendment A4 (SPEC/PLAN 5.5) was approved afterwards; its one new behaviour, D20, is included here as T57. The work stops before M5.

**Result.** `scripts/check.ps1` exits 0: fmt, clippy `-D warnings` and `cargo test --workspace`, with 189 passed, 0 failed, 4 ignored (T57 included). The ignored tests are the four that open a real window. The M1–M3 tests stay green. Before T57 was added, the window tests were also repeated: `m4_gui` 6 of 6 and `t06b_layout` 2 of 2.

- Every exit test of M4b passes, and both V1 shapes exist for `agy` 1.6.3. M4b's exit criteria are met.
- The M4 exit tests pass on fakes, and gates V2 and V9 are PASS, so M4 is ticked. V2 was finished by hand by the Owner on 2026-12-24 (see `V2-result.md`).
- Two more were open and were settled by the Owner ([M4-owner-decisions.md](M4-owner-decisions.md)):
  - V9 failed as PLAN 5.4 words it, on the working set only. It is PASS on committed memory (D22, see `V9-result.md`).
  - T45b: the test between two processes is accepted in place of a second Windows session (D19).

## How the tests run

- **Data.** Each test has its own temporary data root, CLI homes and copies of the fake CLIs (`aq_app::testkit::Lab`). No test touches `%LOCALAPPDATA%\AI-Quota`, `~/.codex` or the real `USERPROFILE`. Accounts are invented (`example.invalid`).
- **Window tests.** `egui_kittest` drives the real `App` without a desktop: real layout, real input events, real pixels. The four tests in `real_window.rs` open the shipped `aq-gui.exe`; they are `#[ignore]`d because they take over part of the desktop.
- **CLI tests.** They start the real `aq.exe` as a separate process.

## M4

| T-id | Test(s) | Result |
|---|---|---|
| T06b | `t06b_650_px_at_three_scales`, `t06b_958_px_at_three_scales`, `t06b_1250_px_at_three_scales` (both tabs, 100/125/150%, every card scrolled into view) | PASS |
| T07 | `t07_search_tabs_and_shortcuts`, `t07_filters` | PASS |
| T08 | `t08_pins_nickname_and_options_survive_a_restart` | PASS |
| T09 | `t09_sort_missing_last_past_resets_ignored_ties_by_id` | PASS |
| T10 | `t10_scroll_survives_refresh_and_resize` | PASS |
| T13c | `t13c_mixed_outcomes_show_stale_labels_and_failure_count` (engine), `t13c_stale_labels_and_footer_count` (window) | PASS |
| T14 | `t14_rapid_refresh_never_overlaps_reads_of_one_unit`, `t14_timer_pauses_during_manage`, `t14_close_during_a_read_leaves_no_orphans`, `t14_rapid_refresh_clicks`, `t14_manage_pauses_and_restores_hidden` | PASS |
| T19 | `t19_menu_cycles_never_act_on_the_previous_card` (120 rounds) | PASS |
| T29 (window start) | `t29_published_state_is_shown_before_any_read`, `t29_failed_reads_keep_values_stale_without_badge` | PASS |
| T30a | `t30a_read_with_and_without_refresh`, `t30a_t45b_refresh_while_the_writer_runs_exits_6`, `t30a_under_recovery_read_succeeds_stale_and_refresh_exits_7` | PASS |
| T30b | `t30b_pick_precedence_and_exit_codes`, `t30b_missing_cli_on_refresh_exits_5` | PASS |
| T30c | `t30c_plan_confident_unconfident_and_weekly_only` | PASS |
| T38b | `t38b_hidden_account_never_reappears` | PASS |
| T45b | `t30a_t45b_refresh_while_the_writer_runs_exits_6`, `t45b_after_the_lock_holder_is_killed_refresh_succeeds` | PASS between processes, accepted by D19; not run between Windows sessions |
| T50b | `t50b_pick_from_another_process` | PASS |
| `aq activate` | `activate_exit_codes_0_8_9` | PASS |
| Blocked mode, recovery, R6, quiesce | `blocked_activation_acknowledge_then_resume`, `recovery_asks_r6_and_survives_a_close`, `quiesce_event_reaches_the_listener`, `blocked_recovery_and_r6_screens`, `empty_states_and_account_flows` | PASS |

## A4 · leaving a blocked recovery (D20)

| T-id | Test(s) | Result |
|---|---|---|
| T57 (store) | `t57_r3_try_again_and_start_over`, `t57_r4_start_over_only_before_a_deletion`, `t57_r6_damaged_backup_asks_again`, `t57_r7_the_choice_is_asked_again`, `t57_r8_foreign_live_file_or_missing_new_db`, `t57_crash_before_and_after_the_journal_write`, `t57_second_process_gets_exit_9_and_nothing_else_can_be_left` | PASS |
| T57 (engine, window) | `t57_blocked_recovery_is_left_only_by_a_command`, `t57_blocked_recovery_offers_try_again_and_start_over` | PASS |

There is no screenshot of this screen in `M4-screens/`, because it shows the full path of the data folder.

## M4b

| T-id | Test(s) | Result |
|---|---|---|
| T15 | `t15_add_account_and_duplicates` | PASS |
| T44 | `t44_discover_default_logins`, `t44_register_existing_profiles`, `t44_corrupt_catalog_opens_recovery_and_withholds_actions` | PASS |
| T54 | `t54_shared_default_login_switch_is_never_combined`, `t54_antigravity_tab_actions_follow_the_version`, `t54_capture_refuses_a_version_that_is_not_isolated`, `t54_capture_sets_the_isolation_variable` | PASS |
| T55 | `t55_version_change_stops_profile_reads`, `t55_identity_change_discards_the_read` | PASS |
| Contract | `golden_read_attempt_statuses` → new file `read.attempt-statuses.json`; the existing golden files are byte-identical | PASS |

## Gates

- **V9: PASS** with committed memory (D22) — `V9-result.md`.
- **V2: PASS**, the manual part included — `V2-result.md`.

## Fixtures for `agy` 1.6.3

Captured with `aq-capture` after the Owner approved the exact commands: `--version`, `login --status`, `usage --json`, `login --status`, per run.

| Fixture | Run |
|---|---|
| `agy/1.6.3/weekly-only/second-login` | test profile, `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` |
| `agy/1.6.3/5h-weekly/default-login` | default login, variable removed |

Each has `login-status.txt`, `usage.json`, `meta.json` and the golden `unit.json`. Emails are placeholders. The matrix entry for 1.6.3 is now `readVerified: true`.

## Screenshots

`M4-screens/`: both tabs at 650, 958 and 1250 px, each at 100, 125 and 150%; the dialogs; the failure, blocked, recovery and empty states. `real-*.png` come from the shipped program at the screen's own 100%. `v2-by-hand-*.png` are the Owner's screenshots with Windows at 100, 125 and 150%.

## Findings during the work

1. **Orphan child.** A process killed between creating a suspended child and putting it into its job left that child alive. `aq` and `aq-gui` now put themselves into a kill-on-close job first (`job::contain_process`). T45b checks it.
2. **Measuring the wrong build.** Under `cargo test`, `egui_kittest` also switches on `wgpu` inside `aq-gui.exe`, and eframe then prefers it. The first trial runs of V9 and V2 used that build (240 MiB, up to 4.9 s to open). The renderer is now fixed to OpenGL in `main.rs` (ADR 0001), and the real-window tests build and start the shipped program. The numbers in `V9-result.md` are from the shipped program only.
3. **Three faults in the test tools**, found because `t14_rapid_refresh_clicks` failed now and then and one full run crashed. None is in the product.
   - The test looked at the drawn frame before it had caught up with the engine. It now waits for the frame.
   - The fakes wrote a log line in several pieces, so a process stopped in the middle also spoiled the next line, and a read went uncounted. A trace of a failing run showed that the engine had made the read. A line is now one write. Under load the test then passed 20 of 20 runs; before, 1 to 2 of 12 to 16 failed.
   - The software renderer of Windows (`d3d10warp.dll`) crashed once while several tests drew at the same time. The tests now draw one at a time. The crash has not come back, but one crash is too few to prove the cause.
4. **A badly damaged backup stopped the program's recovery with an error** instead of a block (from M3; found by T57). SQLite reports heavy damage as an error, not as a failed check. It is now a block, and the user can choose again.
5. **A panic while closing.** If the program was closing just as a request to Codex was being written, the code that ends the Codex session panicked inside tokio. The runtime was already ending, so no read was lost in normal use. The session no longer flushes a pipe it is about to close; 10 of 10 repeated runs were clean.
6. **A test limit that was too short.** `t14_rapid_refresh_never_overlaps_reads_of_one_unit` allowed 5 s for the first read, which took up to 4.6 s with 13 tests at once. It now allows 20 s.

## SPEC questions

All ten were answered on 2026-12-23: Q23–Q32 became D13–D22 in [M4-owner-decisions.md](M4-owner-decisions.md). The table keeps the questions as they were asked.

| Id | Question | Implemented as |
|---|---|---|
| **Q23** | The attempt statuses are named `isolation_unverified` and `identity_changed`, while the others are single words or camelCase. | As amendment A2 writes them. |
| **Q24** | Email, plan, identity, restrictions, credits and the idle flag have no column in `unit_state`. | One additional key, `info`, inside the JSON of `observed_values`. No schema change. |
| **Q25** | The golden file for `pick` shows `stableIdentity` as `user-0000/acct-0000`; the catalog key is `codex:<user>:<account>`. | The catalog key. The golden file is unchanged. |
| **Q26** | §6.5 does not list the values of `recoveryState` in `aq read`. | `ok`, `recovery_required`, `activation_pending`, `schema_unsupported`. |
| **Q27** | §2 puts "Manage all" in the v0.1 menu; §5.5 puts hide and restore in v0.2. | A small Manage list with Restore, so that a hidden duplicate can be restored (T15). No Hide command. |
| **Q28** | Toasts are optional, but no setting is named. | `toasts` in `settings.json`, off by default, switched in the tray menu. |
| **Q29** | T45b asks for a second Windows session. The lock is a file opened with no sharing, which Windows applies across sessions. | Tested between processes. Accept that, or run the session case by hand. |
| **Q30** | When recovery itself is `blocked`, §6.7 gives no way to resume. | The window says so and names the evidence folder. |
| **Q31** | The "Reset available" filter has nothing to show while no CLI version has reset enabled. | The filter exists and stays empty until M7. |
| **Q32** | V9 limits the working set to a 5% spread, but Windows probably trims it on its own. | Measured as written: FAIL. Proposal: measure committed private memory (2.3% in this run). |

## Deferred

- Antigravity Add and Re-login, Codex Re-login: M5 (T56).
- Hide, order and the Manage button: v0.2.
- Reset actions: M7. Wake: M6b.
