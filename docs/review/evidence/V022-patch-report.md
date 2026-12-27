# v0.2.2 patch report (2026-12-27)

Two fixes on top of v0.2.1, asked for by the Owner on 2026-12-27. SPEC and PLAN 5.12 are unchanged. The state schema (1.1) and the journal format (2) are unchanged, so 0.2.1 and 0.2.2 can replace each other.

## 1. "Google asks you to verify this account"

**Cause, seen on a real registered Antigravity login.** The login was valid, but `agy usage --json` failed from 2026-12-26 22:51 on. The CLI's own log holds the answer of Google: 403 `PERMISSION_DENIED`, reason `VALIDATION_REQUIRED`, "Verify your account to continue." The card only said "Read failed: CLI error". The Owner verified the account in the browser, and the next read (2026-12-27 09:33) was good.

**Change.** A failed `usage --json` whose stdout or stderr asks for a verification is `ReadError::VerificationRequired`. The card, Manage and the empty tab say "Not read: Google asks you to verify this account"; the log reason is `verification_required`. The rule uses the phrases that the login flow already had, plus "verification is required" and "validation_required". It is only looked at when the read has failed.

**What stays.** The published `attemptStatus` is `error`: §3.5 and §6.5 have no value for this case, and the contract is frozen. The reason is known only to the window that made the read, until its next read.

**Not verified.** What the real `agy` prints on stdout and stderr in this case was not captured: the text above is from its log file, and the account is verified now, so the case cannot be repeated. If `agy` prints none of the phrases, the card still says "Read failed: CLI error", as before.

## 2. The journal and the settings wait for a file that is open elsewhere

**Cause.** `MoveFileExW` over a file that another program has open fails with "Access is denied" (M5b report, follow-up). An activation or recovery then stopped, without data loss, and had to be started again.

**Change.** `atomic_write` tries the rename again every 20 ms for up to 500 ms on `ERROR_ACCESS_DENIED` and `ERROR_SHARING_VIOLATION`. Until it succeeds the live file keeps its old content; after that the error is returned as before. 500 ms is below the 2 s that others wait for the admission lock, which is held during a journal write.

## Question for the Owner

- **Q89.** SPEC 5.12 does not list the card text of fix 1. Proposed for the next amendment: add the text to the SPEC, and decide whether `attemptStatus` gets a value `verification_required` in a later contract version. Until then the text is display only.

## Results

On fakes and temporary data roots only; no real CLI was run.

- `scripts/check.ps1`: exit 0, 430 passed, 0 failed, 32 ignored (the packaged tests). `cargo audit` and `cargo deny check`: exit 0.
- Package tests (`scripts/m8-e2e.ps1` with the v0.2.0 package and driver, and the released v0.2.1 package): 109 pass, packaged T62 included. The full run had one failure, in the new upgrade test: it expected the signed-out default login of the lab to be fresh. The expectation was corrected and that test alone was run again on the same package: PASS.
- New tests: `m2_agy_faults_and_shapes` (both streams, with and without JSON), `a_card_says_that_google_wants_the_account_verified`, `atomic_write_waits_for_a_file_that_is_open_elsewhere`, `t48_release_v0_2_1_and_this_version_both_ways` (0.2.1 to 0.2.2, back, and on again).
- `t59_older_folders_are_marked_after_a_verified_read` failed in one run: the test closed the engine on the `ok` of an earlier read, before the new read. It now waits for the owner mark; its assertions are unchanged. 8 of 8 repeats pass.
- Package: `dist/ai-quota-0.2.2-windows-x64.zip`, SHA-256 `5232b0fda3c4f811ee5fab38d5daf4cfd3654a86fb5d58e4fda60c5e6568cc2c`.
- Not run for this patch: V2, V9 and the PLAN §7.4 read-only check with the real CLIs.
