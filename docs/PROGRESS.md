# AI Quota 5.15 — Progress

This file tracks progress against the approved **PLAN 5.15** (`docs/review/PLAN-AI-Quota-5.15-candidate.md`, SHA-256 `AC279484…522D`) and **SPEC 5.15** (`2A6470F1…16ED`). Approved amendments, A1–A4 on 2026-12-23, A5–A6 on 2026-12-24, A7–A10 on 2026-12-25, A11 (recorded on 2026-12-27), A12 and A13 on 2026-12-28, and A14 on 2026-12-29:
- A1, Antigravity single-account: `docs/review/AMD-20261223-11-A1-Approval.md`.
- A2, Antigravity multi-account on isolation-verified `agy` versions, with OD-8: `docs/review/AMD-20261223-12-A2-Approval.md`.
- A3, store decisions D8–D12 from M3: `docs/review/AMD-20261223-13-A3-Approval.md`.
- A4, decisions D13–D22 from M4: `docs/review/AMD-20261223-14-A4-Approval.md`.
- A5, decisions D23–D32 from M8: `docs/review/AMD-20261224-15-A5-Approval.md`.
- A6, decisions D33–D38 from M5: `docs/review/AMD-20261224-16-A6-Approval.md`.
- A7, decisions D39–D48 from M6a: `docs/review/AMD-20261225-17-A7-Approval.md`.
- A8, decisions D49–D59 from M6b: `docs/review/AMD-20261225-18-A8-Approval.md`.
- A9, the Antigravity idle rule D60 from V5: `docs/review/AMD-20261225-19-A9-Approval.md`.
- A10, the shim package and the uninstaller, D65–D67 from D47: `docs/review/AMD-20261225-20-A10-Approval.md`.
- A11, deleting an account, D68–D79 for M5b (v0.2.1): `docs/review/AMD-20261226-27-A11-Approval.md`.
- A12, following Codex Desktop, D80–D82 for M6c (v0.2.4): `docs/review/AMD-20261228-28-A12-Approval.md`.
- A13, the text for an account to verify, D83 (Q89): `docs/review/AMD-20261228-29-A13-Approval.md`.
- A14, a routed `codex` runs without its background server, D84 for M6d (Q94): `docs/review/AMD-20261229-30-A14-Approval.md`.

PLAN 5.1 (`0C36DA7D…F150`) is the base. M0–M2 were done under it. A1 and A2 do not change their results. A3 changes one M1 expectation, T38a (hide), and `aq-core` was updated to match. The PLAN is hash-pinned and is not edited, so its milestone table has no checkboxes. Exit criteria and gates are defined only in the PLAN.

## Milestones

- [x] **M0 · Repo** — workspace skeleton, `scripts/check.ps1`, fakes skeleton. Commit `f9e86a0`.
- [x] **M1 · Core** — `aq-core` domain rules, V8 harness, frozen §6.5 golden files. Commit `b51bce1` (2026-12-23).
  - All M1 tests pass: T01–T05, T06a, T13a, T26–T28, T33, T37, T38a, T42, T45a, T49, T50a. `scripts/check.ps1` exits 0.
  - V8: FAIL under the no-margin rule, by noise-level margins in 3 of 6 configurations. The Owner kept ADR 0003 (decision D1). T26 is a regression lock on the accepted result. See `docs/review/evidence/V8-result.md`.
  - The Owner accepted SPEC interpretations Q1–Q8 (decision D2). See `docs/review/evidence/M1-owner-decisions.md`.
  - Q7, where a catalog change stales every unit, was resolved in M3 by **D8**.
- [x] **M2 · Providers** — exit criteria met. Commit `1eafdf7` (2026-12-23).
  - On fakes and fixtures, T11, T12, T13b, the T14 adapter part and the T27 adapter part pass. `scripts/check.ps1` passes, and the M1 tests stay green.
  - Read-only real-CLI runs were recorded. See `docs/review/evidence/M2-real-cli-run.md`.
  - V1 PASS. Real fixtures exist for:
    - `codex-cli 0.179.0`;
    - `agy 1.6.2 5h-weekly`;
    - `agy 1.6.2 weekly-only`.
  - `agy 1.6.1` was dropped from the capability matrix (Owner decision D3). See `docs/review/evidence/V1-result.md`.
  - C11: agy 1.6.2 keeps its token in Windows Credential Manager, so `USERPROFILE` does not isolate the login. Owner decision **D6**: Antigravity is single-account, read-only, monitoring the machine's default login. It took effect through amendment A1 (SPEC/PLAN 5.2, ADR 0007). See `docs/review/evidence/C11-agy-profile-isolation.md`. **Superseded by A2:** with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`, `agy` 1.6.3 isolates logins (C12, V10 PASS). Multi-account is allowed on isolation-verified versions; on every other version A1's single-account behaviour applies.
  - The Owner accepted SPEC interpretations Q9–Q11 as proposed. Q9 covers the `agy` `"disabled": true` bucket; **D7** tightens it so a disabled bucket is never idle. See `docs/review/evidence/M2-owner-decisions.md`.
  - Deferred: fake-codex reset outcomes (M7); the model list and wake recording (M6b); the GUI part of T14 (M4); V9.
- [x] **M3 · Store** — exit criteria met (2026-12-23). Commit `9f7e007`.
  - On temporary data roots, these pass: T22, T29 (store part), T43, T48, T51 and T53 (store parts). They include the binding T51 (a8) and (a12)–(a15), interrupted staging and promotion, evidence retention, and fail-closed admissions on any recovery failure.
  - `scripts/check.ps1` exits 0, with 135 tests passing; the M1 and M2 tests stay green. The full table is in `docs/review/evidence/M3-store-report.md`.
  - Owner decisions **D8**–**D12** (2026-12-23) resolve Q7, Q14, Q15, Q16 and Q20, and are implemented:
    - D8: hide and rename no longer stale units;
    - D9: no generation is taken from a dropped id;
    - D10: incomplete history keeps specific suspend reasons;
    - D11: `bin\` junction retargeted in place;
    - D12: G9 only during recovery.

    See `docs/review/evidence/M3-owner-decisions.md`.
  - D8–D11 departed from the SPEC 5.3 text, and D12 narrowed it. Amendment **A3** carries them; the Owner approved it on 2026-12-23, so SPEC/PLAN 5.4 are authoritative.
  - Following A3, `aq-core` was updated: `Coordinator::hide` no longer increments the revision, a late result for a hidden unit is `Applied::DiscardedHidden`, and there is a new test `t38a_a3_hide_does_not_discard_other_units_reads`. Commit `d3bf466`.
  - Q12, Q13, Q17–Q19, Q21 and Q22 keep the implemented interpretation.
  - Deferred:
    - `aq activate` and the GUI blocked-mode, recovery and R6 chooser screens (M4);
    - the shim read snapshot (M6a);
    - the wake and reset flows on the store primitives (M6b, M7);
    - start-up deletion of unpromoted generations and profile ACLs (M5);
    - end-to-end T48, T51 and T53 on the release build, and T24 (M8).
- [x] **M4 · GUI + CLI** — exit criteria met on fakes (2026-12-24).
  - These pass: T06b, T07–T10, T13c, T14, T19, T30a–c, T38b, T50b, and T45b (between processes, accepted by D19). The full table is in `docs/review/evidence/M4-gui-cli-report.md`.
  - **V9 is PASS**, with committed private memory in place of the working set (D22). See `docs/review/evidence/V9-result.md`.
  - Also done: `aq activate` (exit codes 8 and 9), the blocked-mode, recovery and R6 screens, and quiesce through a named event.
  - **V2 is PASS**, including a real Telex keyboard and Windows at 100, 125 and 150%, done by the Owner on 2026-12-24. See `docs/review/evidence/V2-result.md`.
- [x] **M4b · Inventory** — exit criteria met (2026-12-23).
  - T15, T44, T54 and T55 pass, and there are screenshots of both tabs at three widths and at 100/125/150% (`docs/review/evidence/M4-screens/`).
  - V1 fixtures for `agy` 1.6.3 exist in both shapes: one profile run, one default-login run. The matrix entry is `readVerified`.
  - `agy` 1.6.4 (2026-12-24, after `agy` updated itself): V10 PASS (`docs/review/evidence/V10-result-agy-1.6.4.md`); V1 fixtures in both shapes; matrix row `loginIsolation = verified`. A version missing from the matrix now shows "not yet verified to keep logins apart" (test `t54_unknown_agy_version_banner_says_unverified`).
  - The attempt statuses `isolation_unverified` and `identity_changed` are in a new golden file. The existing golden files are unchanged.
  - `aq-capture agy --profile` sets the isolation variable and refuses versions that are not isolation-verified.
  - SPEC questions Q23–Q32 were answered by the Owner as D13–D22 (`docs/review/evidence/M4-owner-decisions.md`). Amendment **A4** carries them; the Owner approved it on 2026-12-23, so SPEC/PLAN 5.5 are authoritative.
- [x] **M5 · Accounts** — Codex, plus Antigravity Add/Re-login with the isolation protocol (A2). T56 is part of its exit, and one Owner-run Antigravity Add is recorded.
  - **Built and tested on fakes (2026-12-24):** T16, T17, T18, T40, T47 and T56 pass in temporary data roots; the default logins are unchanged; `scripts/check.ps1` exits 0. See `docs/review/evidence/M5-accounts-report.md`.
    - Antigravity Add with the isolation protocol of SPEC §5.3 (`PROFILE`, `MAIN_CHANGED`, duplicate, classified failure reasons, a verification link shown as text and never opened).
    - Re-login for both providers: `g<N+1>` is recorded unpromoted, promoted in one transaction only on a matching identity, and deleted otherwise.
    - Hide (with a confirmation) and restore; the full Manage window from the tab row.
    - Start-up deletion of unpromoted generations. No code path deletes a promoted generation; a test locks the list of folder deletions.
    - Start-up deletion of folders left by an interrupted Add (D33).
  - **Owner-run Antigravity Add on the real CLI (2026-12-24): PASS** on `agy` 1.6.4 (`docs/review/evidence/M5-agy-add-owner-run.md`). The new login is in `g1` only, the default login is unchanged, both model groups were read, and `profiles\` is user-only. `agy login` opened the browser by itself (D36).
  - SPEC questions Q42–Q47 were answered by the Owner as **D33–D38** (`docs/review/evidence/M5-owner-decisions.md`), all as proposed. Amendment **A6** carries them into SPEC/PLAN 5.7 (`docs/review/AMD-20261224-16-A6-M5-Decisions.md`); the Owner **approved it on 2026-12-24** (`docs/review/AMD-20261224-16-A6-Approval.md`), so SPEC/PLAN 5.7 are authoritative.
  - **Done (2026-12-24).** Exit criteria met; PR #5 merged as `f78e765`.
- [x] **M6a · Shim** — the gates are V6a and V6b.
  - **Built and tested on fakes (2026-12-25), branch `claude/m6a-shim-b44491`:** T31–T33, T36, T39, T41, T46 and T52 pass in temporary data roots; V6b passes with `fake-codex` as the real binary (byte-identical argv, stdin, stdout, stderr, exit code; p95 overhead 15.5 ms pass-through and 18.4 ms with a target over 200 launches); `scripts/check.ps1` exits 0. See `docs/review/evidence/M6a-shim-report.md`.
    - Routing writer in the GUI coordinator (§4.3); the shim's one-transaction read snapshot and contract; real-binary resolution (npm `codex` never wrapped); config copy; launch and pass-through; `aq run codex`; `aq shim enable | disable | status` for the User PATH entry.
    - The built-in matrix keeps `shimWraps: false` until V6a passes (Q54), so a shipped shim only passes through.
  - **V6a PASS (2026-12-25, with the Owner's yes):** `codex` resolved to the shim in PowerShell 7 and 5.1 (with and without profile), cmd, Git Bash and Python (`shutil.which`, `subprocess`). The User PATH was byte-identical afterwards. See `docs/review/evidence/V6a-result.md`.
  - The Owner answered Q48–Q57 as **D39–D48** on 2026-12-25 (`docs/review/evidence/M6a-owner-decisions.md`), all as proposed. Amendment **A7** carries them into SPEC/PLAN 5.8 (`docs/review/AMD-20261225-17-A7-M6a-Decisions.md`); the Owner **approved it on 2026-12-25** (`docs/review/AMD-20261225-17-A7-Approval.md`), so SPEC/PLAN 5.8 are authoritative.
  - **Done (2026-12-25).** Exit criteria met; PR #7 merged as `1d3591d`. Opened by A7, and done on 2026-12-25 (branch `claude/m6a-d45-d42`):
    - the built-in matrix has `shimWraps: true` for Codex 0.179.0 (D45);
    - the writer creates `admission.lock` when it opens (D42).

    Tests: `m2_capability_matrix_matches_spec_6_3_and_overrides_only_turn_off` and `m6a_d42_admission_lock`.
  - **Window switches (D40), built on fakes (2026-12-25):** "Auto-switch" in the card menu of managed Codex accounts, the "Route `codex` through AI Quota" switch in a new Settings dialog (the same code as `aq shim`), the D56 auto-refresh note, and the shim target accent on its card (D64). See `docs/review/evidence/M6a-D40-window-switches.md`.
  - **Shim packaging (D47), built on fakes (2026-12-25):** the package ships the shim as `codex.exe` (installed as `bin\codex.exe`, listed in `SHA256SUMS`); the installer never adds the PATH entry; the new `uninstall.cmd` runs `aq shim disable` before it deletes anything and keeps the data. The shim now reads `capability-overrides.json` (D51). The window's switch is available in an installed build. See `docs/review/evidence/D47-shim-packaging.md`; Q73–Q75 were answered as **D65–D67** (D65 is in code). Amendment **A10** carries them into SPEC/PLAN 5.11; the Owner **approved it on 2026-12-25** (`docs/review/AMD-20261225-20-A10-Approval.md`), so SPEC/PLAN 5.11 are authoritative.
  - T25 on the release package was failing before D47. Its two findings are fixed: a false positive in the rule, and the user name masked in `V6a-result.md`. `m8-e2e.ps1` now passes in full.
  - PR #12 merged as `c467bde` (2026-12-26). The release notes that name `bin\uninstall.cmd` are written (M8 v0.2, below); the D67 round trip passed with the Owner on 2026-12-26. The opt-in cadence (D46) is built with M6b, see below.
- [x] **M6b · Wake** — the gates are V3–V5. Exit criteria met (2026-12-25); PR #10 merged as `0608208`.
  - Not tested: a real reboot (the clock is injected), and V5 on two profiles (both runs used one profile in different windows).
  - **Built and tested on fakes (2026-12-25), branch `claude/sharp-haslett-a769ca`:** T34 (all 19 cases), T35, T27 with D7, V3 on fakes and the D46 cadence pass in temporary data roots; `scripts/check.ps1` exits 0 (316 passed). See `docs/review/evidence/M6b-wake-report.md`.
  - **Wake is on in the shipped matrix for codex 0.179.0** (V3 and V4 PASS) **and agy 1.6.4** (V5 PASS), by **D62** (2026-12-25), and off for every other version. Each account still has to opt in, and only managed accounts can (SPEC §4.1, A2): the `Desktop` card and registered folders are never woken.
  - **V3 PASS on real accounts (2026-12-25):** 4 of 4 idle windows recognized, 0 of 3 active windows called idle (`docs/review/evidence/V3-result.md`).
  - **V4 PASS (2026-12-25, codex 0.179.0, `gpt-6.2-sol`):** `docs/review/evidence/V4-result.md`. Recorded in the matrix (D62).
  - **V5 PASS (2026-12-25, agy 1.6.4, `gemini-4-neon-low`):** the completed run and the killed run pass, both on one profile in different windows; the completion signal is decided (**Q70** → **D61**), see `docs/review/evidence/V5-status.md`. The first attempt sent nothing, because the idle rule did not fit what agy reports; **Q69** became **D60**, amendment **A9** (SPEC/PLAN 5.10), **approved on 2026-12-25**.
  - The Owner answered Q58–Q68 as **D49–D59** on 2026-12-25 (`docs/review/evidence/M6b-owner-decisions.md`), all as proposed. Amendment **A8** carries them into SPEC/PLAN 5.9 (`docs/review/AMD-20261225-18-A8-M6b-Decisions.md`); the Owner **approved it on 2026-12-25** (`docs/review/AMD-20261225-18-A8-Approval.md`), so SPEC/PLAN 5.9 became authoritative (since replaced by 5.10, A9).
- [x] **M5b · Delete account (v0.2.1)** — exit criteria met on fakes (2026-12-27), branch `claude/m5b-delete-account-0d6cf2`, PR #14 merged as `1cc7094`; **v0.2.1 released** (2026-12-27).
  - Five slices: `83509c5` (marks, kept folders, random ids: D75), `c886ef7` (journal format 2, schema 1.1, takeover), `4174be7` (the lease), `b339c95` (the deletion), and the commit of this entry (T62 with the real v0.2.0 programs, release notes).
  - T58–T62, T40 and T47 pass, and T24, T25, T46, T48, T51, T53 and T57 still pass. **Packaged T62: PASS** with the shipped v0.2.0 and v0.2.1 programs. See `docs/review/evidence/M5b-delete-account-report.md`.
  - No way back to v0.2.0 (D77). The documented limit was reproduced: with `activation.json` and `state.db` both lost, *Start empty* in the v0.2.0 window deletes login folders. The release notes warn of it.
  - Tag `v0.2.1` on `1cc7094`; https://github.com/LonguniBIM/AgentRouter/releases/tag/v0.2.1 with `ai-quota-0.2.1-windows-x64.zip` (SHA-256 `8850082c…6b88`), the tested package. V9, `cargo audit`, `cargo deny` and the PLAN §7.4 read-only check (default logins) pass on 2026-12-27; so does adding and deleting a real managed Codex account in a temporary data root (Owner).
- [x] **v0.2.2 patch** — built and tested on fakes (2026-12-27); PR #16 merged as `ab02a91`; **v0.2.2 released**: tag `v0.2.2` on that commit, `ai-quota-0.2.2-windows-x64.zip` (SHA-256 `5232b0fd…cc2c`), the tested package. The card says when Google wants the account verified, and the journal and settings writes wait up to 500 ms for a file that another program has open. No change to the SPEC, the state schema or the journal format. **Q89** (the card text and a possible `attemptStatus` value) is closed by D83 (A13, 2026-12-28): the SPEC has the text, and `attemptStatus` stays `error`. See `docs/review/evidence/V022-patch-report.md`.
- [x] **Codex Desktop from the Microsoft Store** (2026-12-28) — PR #17 merged as `a5d9dda`, after v0.2.2; released in **v0.2.3**. `desktop_bundle()` takes the classic path first, then the `OpenAI.Codex_*` package; the matrix has a row for `0.180.0-alpha.5.1`; `package.ps1` passes the path remaps in a way that allows spaces.
  - **Gates recorded (Q90), 2026-12-28:** V1, V3, V4 and V6b PASS for `0.180.0-alpha.5.1` ([evidence](review/evidence/codex-0.180.0-alpha.5.1-gates.md)), so `idle`, `wake` and `shimWraps` stay on and T34 case 19 lists the version. Four small wake requests were sent, with the Owner's yes. The review of PR #17 also found two faults in `windowsapps_desktop_bundle()`, now fixed with tests: it could loop without end on a registry error, and it compared package versions as text (9 above 26).
- [x] **v0.2.3 patch** (2026-12-28) — Codex Desktop from the Microsoft Store, codex 0.180.0-alpha.5.1, two fixes to the search for the package. Tag `v0.2.3` on the merge commit of its PR, with `ai-quota-0.2.3-windows-x64.zip` (SHA-256 `f208886a…3bdd`), the tested package. **Q91** (the shim after a Store update), **Q92** (a running window after it) and **Q93** (enable refuses an unlisted version): amendment **A12** ([AMD-20261228-28](review/AMD-20261228-28-A12-Follow-Codex-Desktop.md), SPEC/PLAN 5.13, D80–D82), **approved on 2026-12-28**, answers them. The advice in the first v0.2.3 notes, to turn the shim off and on, was incomplete and is corrected here. See `docs/review/evidence/V023-patch-report.md`.
- [x] **M6c · Follow Codex Desktop** (2026-12-28) — T63 passes on fakes. Released in **v0.2.4**: tag `v0.2.4` on the merge commit of its PR, with `ai-quota-0.2.4-windows-x64.zip` (SHA-256 `64ae9119…4ca7`), the tested package. See `docs/review/evidence/M6c-follow-codex-desktop-report.md` and `docs/review/evidence/V024-release-report.md`.
- [x] **v0.2.5 patch** (2026-12-29) — the window shows its version (PR #21). Released in **v0.2.5**: tag `v0.2.5` on the merge commit of its PR, with `ai-quota-0.2.5-windows-x64.zip` (SHA-256 `48f415f1…273b`), the tested package. See `docs/review/evidence/V025-release-report.md`.
- [x] **M6d · No background server** (v0.2.6, 2026-12-29) — **Q94** (2026-12-29): the interactive `codex` fails in a managed login folder, because the socket path of its background server is too long. Amendment **A14** ([AMD-20261229-30](review/AMD-20261229-30-A14-Shim-Background-Server.md), SPEC/PLAN 5.15, D84) **approved on 2026-12-29**, is built: T65 and V6b pass; the interactive start passes for 0.179.0 and for 0.180.0-alpha.5.1 (the latter started directly with the same switch). **v0.2.6 is released**: PR #23, tag `v0.2.6` on the merge commit `af7b0b1`, with the tested package `ai-quota-0.2.6-windows-x64.zip` (SHA-256 `492ea89b…f44c`); the download from GitHub was compared, and the Owner's computer was updated from v0.2.5 with it. See `docs/review/evidence/M6d-no-background-server-report.md` and `docs/review/evidence/V026-release-report.md`.
- [x] **agy 1.6.5** (2026-12-30) — `agy` updated itself on 2026-12-29. **V10, V1 and V5 PASS** ([evidence](review/evidence/agy-1.6.5-gates.md)), so the matrix has a row with `loginIsolation = verified`, `idle` and `wake` on, and T34 case 19 lists the version. Two wake requests were sent, with the Owner's yes. **v0.2.7 is released**, with the menu fix of PR #27: PR #28, tag `v0.2.7` on the merge commit `a2f6405`, with the tested package `ai-quota-0.2.7-windows-x64.zip` (SHA-256 `bcd7540b…5b11`); the download from GitHub was compared, and the Owner's computer was updated from v0.2.6 with it. After the install, all three `agy` accounts were read on 1.6.5, each with its own values. See `docs/review/evidence/V027-release-report.md`.
- [x] **codex 0.180.0 and agy 1.6.6** (2026-12-31) — classic Codex Desktop updated to `0.180.0` and `agy` was installed at `1.6.6`. **V1, V3, V4 and V6b PASS** for `codex 0.180.0` ([evidence](review/evidence/codex-0.180.0-gates.md)), and **V10, V1 and V5 PASS** for `agy 1.6.6` ([evidence](review/evidence/agy-1.6.6-gates.md)). Both rows have `idle` and `wake` on (`shimWraps` on for codex; `loginIsolation = verified` for agy), and T34 case 19 lists both versions. Four wake requests were sent (two per CLI), with the Owner's yes. **v0.2.8 is released**: PR #30, tag `v0.2.8` on the merge commit `17f2674`, with the tested package `ai-quota-0.2.8-windows-x64.zip` (SHA-256 `39118e2e…2690`); the download from GitHub was compared, and the Owner's computer was updated from v0.2.7 with it. After the install, all five `codex` accounts (0.180.0) and all three `agy` accounts (1.6.6) were read fresh, each with its own values. See `docs/review/evidence/V028-release-report.md`.
- [ ] **M7 · Reset** — the gates are V6–V7.
- [ ] **M8 · Release** — the gates are V2, V8 and V9, and T51/T53 must pass on the release build. T57 (leaving a blocked recovery, D20) was built early and passes on 2026-12-23.
  - **v0.1 (2026-12-24): released.** Exit criteria met (V9 by D30, design by A5). PR #3 merged as `aba0c74`; tag `v0.1.0` on that commit; GitHub release https://github.com/LonguniBIM/AgentRouter/releases/tag/v0.1.0 with `ai-quota-0.1.0-windows-x64.zip` (SHA-256 `98661d47…f988`; `aq-gui.exe` `7F75FEBB…`, `aq.exe` `C06AE772…`). The `RELEASE-NOTES.md` inside that zip was frozen with the tested package and still names SPEC/PLAN 5.5 and V9 as open; `docs/release/RELEASE-NOTES-0.1.md` is current.
    - Passing on the final release package:
      - T15 (D23), T23–T25, T48, T51 and T53 (end to end, with real process kills) and T57;
      - V2;
      - `check.ps1`: 195 passed;
      - `cargo audit` (after `rusqlite` 0.44) and `cargo deny check`;
      - the PLAN §7.4 read-only check against the real CLIs.
    - V8 stands under D1.
    - See `docs/review/evidence/M8-release-report.md`.
  - The Owner answered Q33–Q39 as **D23–D29** (`docs/review/evidence/M8-owner-decisions.md`). These are in code:
    - D23: user-only ACL on `profiles\`;
    - D25: a read-only build refuses `activate` with exit 7;
    - D26: an immutable reader during recovery.
  - Closed before the v0.1 release:
    1. ~~V9 is not reliably met on the final build~~ **Closed by D30.** Before the long run it passed 1 of 4 runs; the build without D23/D25/D26 passed 3 of 3.
       - An A/B run on an idle machine shows committed memory rising about 2 MiB per 30 cycles in both builds, with occasional steps of 2–3 MiB in the final build.
       - The changed code does not run in a refresh cycle.
       - A 120-cycle run on `7F75FEBB` (2026-12-24) shows the rise levelling off at about 58 MiB from cycle 90 (0 KiB per cycle over cycles 91–120): heap warm-up, not a leak. Cycles 5–30 spread 3.64% in that run (PASS), so the final build now has 2 of 5 runs passing. The Owner accepted V9 on that run as **D30** (`V9-result-M8.md`, `M8-owner-decisions.md`).
    2. ~~Amendment A5 needs the Owner's approval~~ **Approved on 2026-12-24** (`docs/review/AMD-20261224-15-A5-Approval.md`). It carries D23, D25 and D26 into SPEC/PLAN 5.6, and Q40/Q41 as D31 (one folder per card) and D32 (Register moves a card whose folder now holds another login).
  - **v0.2 (2026-12-26): package built and tested on fakes**, branch `claude/m8-v0.2`. See `docs/review/evidence/M8-v0.2-release-report.md`.
    - Version 0.2.0; release notes `docs/release/RELEASE-NOTES-0.2.md`. They name `bin\uninstall.cmd` (D66) and carry the D55 note.
    - Package `ai-quota-0.2.0-windows-x64.zip` (SHA-256 `8799DFDE…86C6`) ships `codex.exe` and `uninstall.cmd`.
    - On that package these pass: T23–T25, T36 (D47), T48 (with a new upgrade from the v0.1.0 package and back), T51, T53 and T57. Store suites 59/59, `m8_release` 16/16.
    - Also passing: `check.ps1` (345 passed), `cargo audit` (no vulnerability), `cargo deny check`, and V2 on the packaged window. V9 on the packaged window passes 1 of 2 runs: run 1 missed one Antigravity makespan sample by 225 ms while other programs ran; run 2 passed (memory spread 2.69%).
    - With the Owner on 2026-12-26: the D67 round trip on the real User PATH **passed** (byte-identical, no restore needed), and the PLAN §7.4 read-only check passed for the default logins and a managed Antigravity account. A managed or registered Codex account is recorded as unverified.
    - Still to do: push, PR, merge, tag `v0.2.0` and the GitHub release, each with the Owner's yes.


**Gate V10** (Antigravity login isolation) is Owner-run, per new `agy` version, with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`. `agy` 1.6.3 is PASS (`docs/review/evidence/V10-result.md`), and so is 1.6.4 (`docs/review/evidence/V10-result-agy-1.6.4.md`) and 1.6.5 (`docs/review/evidence/agy-1.6.5-gates.md`); `agy` 1.6.2 is not tested. After `agy` updates itself, profiles stay unread until V10 passes on the new version.
