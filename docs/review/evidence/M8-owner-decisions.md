# M8 · v0.1 release — Owner decisions (2026-12-24)

**Source.** The decisions below answer SPEC questions Q33–Q39 of the [M8 report](M8-release-report.md). The Owner gave them in the M8 session on 2026-12-24. The Owner's words: "Chạy kiểm tra CLI sau đó hãy thực hiện theo các đề xuất best solution của bạn" ("Run the CLI check, then carry out your best-solution proposals"). The same message approved the read-only real-CLI check of PLAN §7.4.

Each decision takes the solution proposed in the report, except D26. For D26 a better solution was found while implementing it, and it is recorded here.

SPEC 5.5 and PLAN 5.5 were not edited, and their hashes are unchanged. D25 and D26 add rules to SPEC §6.7, and D23 says when §6.8 applies. An amendment (A5) carries them into the SPEC text; it awaits the Owner's approval, as A3 and A4 did.

| Id | Question | Decision | State |
|---|---|---|---|
| **D23** | Q33: profile ACLs in v0.1 | `profiles\` gets a protected DACL with one inheritable entry: the current user, full control. Every managed profile folder, and every file a CLI writes there, inherits only that entry. Add account applies it before it creates `g1`. Applying it to an existing `profiles\` also fixes folders made earlier. | In code (`aq_store::acl`); T15 tests |
| **D24** | Q34: R7a and a source that fails during the merge | Keep what was implemented: R7a blocks, and Try again asks R6 again with the same recovery id. | In code; T57 tests |
| **D25** | Q35: a rollback across a `min_writer_minor` raise | A build that would open the state read-only (a later writer minor, or another major) refuses `aq activate` before step 1. It exits 7, publishes no journal, and changes nothing. The message says to run the activation with the later build's `aq.exe`. If such a window finds an unfinished journal, it waits and does not fail. The release notes say who runs such a rollback. | In code; T48 and T24 tests |
| **D26** | Q36: readers during an open recovery | While a recovery journal is not done, a reader (`aq read`/`pick`/`plan`, or the window's read-only view) opens `state.db` with SQLite `immutable=1`. It reads the main file only and never creates or changes `-wal` or `-shm`, so R4 cannot block on a file it made. The values stay visible and stale, as T30a requires. | In code; T57 tests |
| **D27** | Q37: log content | Keep one `read.failed` row per failed attempt, with the error kind only. Every row has a correlation id and a stage. | In code; T25 tests |
| **D28** | Q38: scope of "end to end on the release build" | Accepted as run:<br>• activation and recovery in a release-built test driver, with real process kills;<br>• resume, quiesce, second initiator and gates in the shipped `aq.exe` and `aq-gui.exe`;<br>• three tamper cases in-process. | Tested |
| **D29** | Q39: license policy | The `deny.toml` allow list is accepted: MIT, Apache-2.0, Zlib, Unlicense, 0BSD, BSD-2/3-Clause, ISC, BSL-1.0, Unicode-3.0, MPL-2.0, OFL-1.1, Ubuntu-font-1.0. A new license needs the Owner's approval. **Not decided:** which license, if any, the workspace itself carries. That is a legal choice left to the Owner, and it does not block v0.1. | `deny.toml`; `cargo deny check` ok |
| **D30** | V9 on the final build (2026-12-24) | V9 is accepted on the 120-cycle run of build `7F75FEBB`. Committed memory levels off at about 58 MiB from cycle 90 (0 KiB per cycle over cycles 91–120), so the rise is heap warm-up, not a leak. That run passed cycles 5–30 (3.64%) and every other V9 criterion. The earlier failing runs are kept as recorded. V9's definition and limits are not changed. | Accepted; `V9-result-M8.md` |
| **D31** | Q40: one folder, one card | Register refuses a folder already registered for a card, before any read. Approved with A5 (SPEC 5.6 §5.2). | In code; T44 tests |
| **D32** | Q41: moving a card | Register moves a card whose old folder no longer holds its login; the card keeps its id, name and opt-ins. Approved with A5 (SPEC 5.6 §5.2). | In code; T44 tests |

## How D26 differs from the report's proposal

The report proposed that readers do not open the live files at all while a recovery is open. That would show no cards during a recovery, and PLAN T30a expects `read` to succeed with every unit `fresh: false` under recovery.

An immutable read meets both requirements:
- it creates nothing beside `state.db`;
- the cards stay visible.

It does not see changes that are still in `-wal`, which does not matter, because every value is stale during a recovery anyway.

The regression test `t57_d26_reader_during_recovery_creates_no_live_file` was checked to fail without the change.
