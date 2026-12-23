# M3 · Store — test report (2026-12-23)

**Scope.** PLAN 5.3 §2 M3 row, against SPEC 5.3 §3.5, §5.6 W3–W4, §5.8, §6.2, §6.4, §6.6, §6.7.
- SPEC 5.3 SHA-256 `C8DE7466…F8C6` and PLAN 5.3 SHA-256 `9F970D6B…2414` were checked at the start and at the end, and both were unchanged.
- Toolchain: `rustc 1.100.1`. Dependencies: `rusqlite 0.37` (bundled SQLite), `windows 0.62`.

**Result.** `scripts/check.ps1` exits 0: fmt, clippy `-D warnings`, and `cargo test --workspace` with 134 tests passed and 0 failed (after Owner decisions D8–D12; see `M3-owner-decisions.md`). The M1 and M2 tests stay green. All results below come from that run.

## How the tests run

- **Data root.** Every test uses its own temporary data root from `tempfile`. No test calls `default_root()` or touches `%LOCALAPPDATA%\AI-Quota`, `~/.codex` or `USERPROFILE`.
- **Crash injection.** Crashes go through the `aq_store::hooks::Hooks` seam. The runners call `at(point)` at every numbered point. A test returns an error there, and the runner stops at once and drops its handles. This is what the OS does to a dead process: `state.lock`, `activation.lock` and the `LockFileEx` range are all released. A `StorageFull` error models a full disk. No test uses sleeps for crash injection.
- **Test-only flag.** The `test-hooks` cargo feature, enabled only as a dev-dependency, lets a test skip one pre-load check and tamper with `stage.db` (T53).
- **Two processes.** Two processes are modelled by separate file handles in one process. `share_mode = 0` and `LockFileEx` work per handle, so the lock semantics are the real ones.

## Results

| T-id · case | Test(s) | Result |
|---|---|---|
| T22 unknown id | `t22_unknown_id_refused_nothing_changed` | PASS |
| T22 path outside the data root | `t22_path_outside_data_root_refused` | PASS |
| T22 reparse point | `t22_reparse_point_refused` | PASS |
| T22 locked file | `t22_locked_files_handled_nothing_lost` | PASS |
| T22 non-ASCII nickname | `t22_non_ascii_nickname_kept_byte_for_byte` | PASS |
| T29 (store) state older than TTL, both CLIs failing | `t29_start_with_state_older_than_ttl_both_clis_failing_cards_shown_all_stale`, `t29_first_attempt_failing_publishes_a_stale_row_without_values` | PASS |
| T29 (store) state 3 min old | `t29_start_with_state_3_min_old_fresh_without_new_read` | PASS |
| T43 newer major | `t43_newer_major_read_only` | PASS |
| T43 newer minor, higher `min_writer_minor` | `t43_newer_minor_with_higher_min_writer_minor_read_only` | PASS |
| T43 integrity failure → recovery, not a silent new DB | `t43_integrity_failure_goes_to_recovery_not_a_silent_new_db`, `t43_clean_install_creates_empty_db_but_journal_pending_does_not_open` | PASS |
| T43 backup while the GUI runs | `t43_backup_while_gui_runs_opens_and_passes_integrity_check` | PASS |
| T48 failure after each step 1–8, restart, step 3 never skipped | `t48_failure_after_each_step_resumes_never_skipping_step_3`, `t48_activation_done_suspends_automation_and_switches_bin` | PASS |
| T48 wake and reset dispatches between steps 1 and 3 → `aborted`, nothing sent | `t48_dispatches_between_step_1_and_3_are_aborted_nothing_sent` | PASS |
| T48 non-terminal action at the gate, blocked mode, resume | `t48_non_terminal_action_blocks_resolved_in_blocked_mode_then_resumes` | PASS |
| T48 quiesce timeout → `blocked`, nothing changed | `t48_quiesce_timeout_blocked_nothing_changed` | PASS |
| T48 admission lock not obtained → exit 8, no journal | `t48_admission_lock_timeout_exit_8_no_journal` | PASS |
| T48 two initiators → exit 9 | `t48_two_initiators_second_exits_9` | PASS |
| T48 owner crash, new owner resumes | `t48_failure_after_each_step_resumes_never_skipping_step_3` | PASS |
| T48 same-major rollback without restore | `t48_activation_done_suspends_automation_and_switches_bin` | PASS |
| T48 cross-major rollback read-only | `t48_cross_major_rollback_opens_read_only` | PASS |
| T48 WAL present at backup | `t48_wal_present_at_backup_contains_committed_wal_data` | PASS |
| T48 step 6 without a migration path (extra) | `t48_step_6_without_migration_path_blocks` | PASS |
| T51 missing `state.db` after earlier use; branch (c) | `t51_missing_state_db_after_earlier_use_requires_recovery`, `t51_c_start_empty_history_incomplete` | PASS |
| T51 L readable-complete | every `t51_a*` test | PASS |
| T51 L readable-partial | `t51_l_readable_partial_merges_and_history_incomplete` | PASS |
| T51 L unreadable | `t51_l_unreadable_restores_k_only`, `t51_l_unreadable_refuses_merge_forward` | PASS |
| T51 (a1) | `t51_a1_done_reset_kept_dispatched_reset_quarantined` | PASS |
| T51 (a2) | `t51_a2_dispatched_wake_unknown_gate_recovery_in_flight` | PASS |
| T51 (a3) | `t51_a3_blocked_gate_keeps_later_window_end` | PASS |
| T51 (a4) | `t51_a4_claimed_wake_and_reset_aborted_gate_suspended` | PASS |
| T51 (a5) | `t51_a5_same_action_id_more_advanced_state_wins` | PASS |
| T51 (a6) | `t51_a6_quarantined_in_k_dispatched_in_l_both_quarantined_not_claimable` | PASS |
| T51 (a7) | `t51_a7_wal_only_actions_present_in_new_db` | PASS |
| **T51 (a8)** (binding) | `t51_a8_two_dispatched_resets_one_identity_merge_succeeds_both_quarantined` | PASS |
| T51 (a9) | `t51_a9_two_claimed_resets_one_identity_both_aborted` | PASS |
| T51 (a10) | `t51_a10_two_ids_one_identity_remapped_no_fk_or_unique_error` | PASS |
| T51 (a11) | `t51_a11_blocked_in_k_in_flight_in_l_suspended` | PASS |
| **T51 (a12)** (binding) | `t51_a12_historical_unknown_reenabled_gate_open_becomes_recovery_reconfirm` | PASS |
| **T51 (a13)** (binding) | `t51_a13_reenabled_then_later_done_gate_blocked_becomes_recovery_reconfirm` | PASS |
| **T51 (a14)** (binding) | `t51_a14_open_in_k_suspended_unresolved_in_l_both_unknown_rows_kept` | PASS |
| **T51 (a15)** (binding) | `t51_a15_only_done_and_aborted_history_gate_stays_open` | PASS |
| T51 branch (b) | `t51_b_k_only_normalized_history_incomplete` | PASS |
| T51 every case: checks, assertions, digest | `assert_every_case` and the R8 probe in every T51 test; `t51_same_inputs_same_logical_digest` | PASS |
| **T53 crash after each numbered point (R1–R10, R3/R4 per file, R6, R7a/R7b inside and after, R8 before and after)**, resumed digest equals the uninterrupted one (binding: interrupted staging and promotion) | `t53_crash_after_each_point_resumes_to_same_logical_digest` (29 points) | PASS |
| T53 R7a `stage.db` deleted on resume | `t53_r7a_stage_db_deleted_and_redone_on_resume` | PASS |
| T53 R7b `new.db` with and without the recorded hash | `t53_r7b_new_db_without_recorded_hash_is_rebuilt_with_hash_is_promoted` | PASS |
| T53 R8 promotes exactly the built file | `t53_r8_promotes_exactly_the_built_file` | PASS |
| T53 no live file deleted before all are staged | `t53_no_live_file_deleted_before_all_staged` | PASS |
| T53 live file changed between R2 and R3 | `t53_live_file_changed_between_r2_and_r3_blocks_nothing_deleted` | PASS |
| T53 other hash during R4 | `t53_live_file_with_other_hash_during_r4_blocks` | PASS |
| **T53 stale recovery folders and old `state.db.lost-*`** (binding: evidence retention) | `t53_stale_recovery_folders_and_old_lost_files_never_read_or_changed` | PASS |
| T53 only `state.db` present | `t53_only_state_db_present_records_wal_and_shm_absent` | PASS |
| T53 WAL-only committed action | `t53_wal_only_committed_action_in_new_db` | PASS |
| T53 disk full during R3, R7a, R7b | `t53_disk_full_during_r3_r7a_r7b_fails_step_and_resumes` | PASS |
| **T53 second initiator during each step → exit 9; every admission R1–R10 fails closed** (binding: admissions fail closed) | `t53_second_initiator_during_each_step_exits_9_and_admissions_fail_closed` | PASS |
| T53 missing pre-load check (test-only flag) → R7b constraint, `blocked`, nothing promoted | `t53_missing_preload_check_fails_r7b_constraint_blocked_nothing_promoted` | PASS |

Supporting tests, also PASS:
- `m3_schema_invariants.rs` (6 tests): constraints and triggers; the admission and publication boundary; the log is sanitized and has 30-day retention.
- Unit tests in `aq-store` (7 tests): the key and foreign-key lists of pre-load checks 2 and 3 are compared against `PRAGMA index_list` and `PRAGMA foreign_key_list`; the stage schema has no constraints; `user_version`; the id pattern; log redaction.

**Admissions fail closed on any recovery failure.** This is covered three ways:
- after every injected crash (T53 crash matrix);
- on every `blocked` outcome (T53 source changed, R4 other hash, missing pre-load check; T51 unreadable L with branch (a));
- at every hook point of a full run (T51 a8, a12; T53 second initiator).

## Limits of this evidence

- A crash is modelled in-process; no test kills a separate OS process. PLAN M8 repeats T48, T51 and T53 end to end on the release build.
- The `aq activate` command, the GUI blocked-mode screen and the R6 chooser UI are not built yet (M4). The tests call the store API directly.
