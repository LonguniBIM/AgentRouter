# RESP-20261226-22 — Counter-review of the A11 independent design review (DR-001 … DR-007)

**Task** TP-20261226-01 · **Responds to** `TP-20261226-01-A11-Independent-Design-Review.md` revision 1 (SHA-256 `F6E5B408…F825`, "Changes required", 0 of 3 final rounds used)
**Package status** CANDIDATE, revision 2, pending Owner approval. No production code, approved document or ADR was changed.

## 0. Baseline

- **Commit:** the review's baseline `a8e61af2050923324e36e7b1c8220f4ef4461c65` was the branch HEAD with a clean tree when this work began. All its file hashes match. There is no drift.
- **Product code:** identical to the tag `v0.2.0`.

| Label | File | SHA-256 |
|---|---|---|
| S-r2 | [SPEC-AI-Quota-5.12-candidate.md](SPEC-AI-Quota-5.12-candidate.md) | see [AMD §4](AMD-20261226-21-A11-Delete-Account.md) |
| P-r2 | [PLAN-AI-Quota-5.12-candidate.md](PLAN-AI-Quota-5.12-candidate.md) | see AMD §4 |
| S-r1, P-r1, AMD-r1 | [A11-r1/](A11-r1/) | `79AB7E3F…4D6D`, `11F86E98…04B1`, `133C7CCE…28F5`: byte-identical to the reviewed files |
| Base | SPEC and PLAN 5.11 (A10, approved) | `4230EBB7…25C5`, `F2D8E6F1…E975`: unchanged |
| C13 | [evidence/C13-a11-r2-probes.md](evidence/C13-a11-r2-probes.md) | Probes P1–P12 and the folder protocol model |

**What the original decisions were**

| Class | Items |
|---|---|
| Mandatory requirements (Owner) | Delete an added Codex or Antigravity account; D68, D69, D73, D74 |
| Security and operational constraints | No provider sign-out; never touch the default login or a registered folder; one wake of unknown outcome per unit (§5.6 W1); no reset of a quarantined identity (§5.8) |
| Previously approved decisions | D70 (id never reused, no schema change), D71, D72, D75, D76; 5.11 as a whole; OD-3; D8–D12; D33 |
| Engineering defaults (mine, open to change) | The `-deleted` suffix, `.aq-adding` removed after the commit, the smallest free number as id, "most restrictive gate", 1 day |
| Assumptions that were not verified | "Windows refuses the rename whenever something is open"; "a restored card is not signed in"; "ids are not reused" after a state loss |

Evidence labels below: **[M]** measured, **[S]** read in the source, **[D]** derived, **[E]** estimated, **[U]** unverified.

---

## A. Executive assessment

**The review is right to block revision 1.** All seven problems exist. I found no finding to reject as a whole. Two were reproduced as real loss of a login: the model of revision 1 erases a committed login in 2 of 23 cases (DR-001), and a child that had not opened a file yet lost its login (DR-002).

**I did not adopt every remedy.** Four are replaced by something smaller:

| The review suggests | Revision 2 does | Why |
|---|---|---|
| A durable operation record with a commit protocol (DR-001, DR-003) | Reorders one step of Add, and uses the committed deleted row as the only proof of a deletion | A second record can disagree with the database after a recovery. The database already is the record. |
| A reservation that survives recovery, or a new namespace after a loss (DR-004) | A random part in every new id | It needs no stored state, so nothing can be lost. |
| A rollback gate (DR-006) | Protects the kept folders during rollback by giving them a name that v0.2.0 ignores | Rollback stays possible, and the schema does not change (D70). |
| Lease **or** narrower guarantee (DR-002) | Both: a lease for what the app starts; a stated limit for the rest | No mechanism detects a program that merely knows a path. |

**What changes for the user:** almost nothing in the flow of D68–D76. Manage additionally lists login folders that are not in the list, and an unfinished clean-up. Ids of new accounts get longer; labels do not.

**Cost:** M5b grows from 1 day to about 3 [E].

---

## B. Disposition matrix

| Finding | Original decision | Reviewer's recommendation | Disposition | Technical rationale | Evidence | Expected benefit | Risk / cost | Next action |
|---|---|---|---|---|---|---|---|---|
| **DR-001** | Mark removed after the commit; `<id>-deleted` erased when the row is not live | Recoverable operation identity and proof of commit; preserve on ambiguity | **ADAPT** | Unmark **before** the commit; erase a staged folder only with a committed deleted row; else keep and list | Model: r1 2 of 23 violations, r2 0 of 22 [M]; P5, P8 [M] | No committed login is erased after a state loss | A kept folder can hold an unwanted login until the user deletes it | T40, T59 |
| **DR-002** | Rename under the admission lock; "refused if anything is open" | Lifetime lease, or an approved narrower guarantee | **ADAPT** | Lease for the shim and `aq run codex`; limit stated in SPEC and dialog for other programs | P1, P2, P3, P4 [M]; `launch.rs:252–256, 298` [S] | A running `codex` started by the app cannot lose its login | One handle per launch; external consumers stay undetected | T60 |
| **DR-003** | Rename back on failure; start-up finishes | Idempotent state table and ordering, through every writer path | **ACCEPT** | Table over (row, folder, staged folder); before any read; headless writer included | `engine.rs` start order and `aq-cli/src/main.rs:187` [S]; P7, P12 [M] | Every failure ends in a defined state | More failure tests | T58 |
| **DR-004** | Smallest free number | Reservation that survives recovery | **ADAPT** | Random 64-bit part in every new id | `inventory.rs:249–271` [S] | An old path can never lead to another login | Longer ids in `aq` output for new accounts | T59 |
| **DR-005** | Sentinel row; most restrictive old gate | One complete data contract | **ACCEPT**, with one part **ADAPTED** | Exact encoding, live predicate, full gate copy, recovery by identity. Adapted: newest deleted row instead of most restrictive | P9, P10, P11 [M]; `store.rs:363–368, 527–531` [S] | W8 and quarantine survive deletion, re-add and recovery | The live filter touches every account query | T61 |
| **DR-006** | "Shown as not signed in"; residual risk noted | Outcome per kind; rollback protection | **ADAPT** | Per-kind text; `<name>.kept` in the activation procedure | P8 [M]; `recovery.rs:1030–1036` [S] | v0.2.0 cannot erase what D75 keeps | Bypassed by starting an old exe directly | T62 |
| **DR-007** | Card named in the dialog; revision guard | Bind the confirmation; serialize; define scope | **ACCEPT**, except binding to the catalog revision | Selector compared under the lock; reads stopped first; scope per account | `coordinator.rs:222–245, 323–356` [S] | No wrong or repeated deletion | Small | T58 |

No finding is REJECT, VALIDATE or DEFER as a whole. Rejected **parts** are in section G.

---

## C. Findings in detail and alternatives compared

### DR-001 · Start-up cleanup after a state loss

- **Problem, restated.** A mark and a folder name were treated as proof. After a state loss they prove nothing.
- **Does it exist?** Yes, in both forms described [M, model]. Revision 1 improved the v0.2.0 defect but kept a narrow version of it.
- **For the finding:** the consequence is a lost login, and the trigger (a crash, then "Start empty") is exactly when people are already recovering.
- **Against it:** both windows last milliseconds and need a crash plus a state loss. That argues for a cheap fix, not for none.

| Option | Result |
|---|---|
| Original | 2 violations |
| Operation record in a file, tied to provider, id and root | Correct if done well, but it adds a second source of truth with its own corruption and recovery cases |
| **Chosen:** unmark before the commit; delete a staged folder only when the database holds its deleted row | 0 violations; no new record. The error direction is reversed: doubt means *keep* |

- **Not adopted:** binding the mark to the absolute root path. A data root that was moved or copied would then never be cleaned, and the existing check that the folder lies under the open root already prevents acting elsewhere. The mark does name provider and id.
- **Durability:** the order relies on write-through renames, as §6.7 R8 already does. Power loss was not tested [U].

### DR-002 · Programs that use the login

- **Problem, restated.** The lock covers the decision and the spawn, not the life of the child.
- **Does it exist?** Yes [M, P1]. The reviewer's F2 is also confirmed [M, P4]: my sentence that an open folder is always refused was wrong for a delete-shared handle on `<id>` itself.
- **For:** `codex` started through the app is the main supported use. **Against:** the gap between spawn and first open is short, and an idle `codex` probably keeps files open [U]. That is no basis for a guarantee.

| Option | Covers the gap | Cost |
|---|---|---|
| Original | no | — |
| Hold the admission lock for the life of the child | yes | Blocks activation, recovery and deletion of **every** account while any `codex` runs. Unacceptable. |
| Search running processes | partly | Cannot read another process's environment reliably; needs elevated access; races |
| **Chosen:** a handle on `g<N>`, held by the shim | yes [M, P2] | One handle; the shim waits for the child anyway [S] |

- **Remaining limit, stated in SPEC §5.10:** paths from `aq pick`, manual `CODEX_HOME`, a killed shim, a v0.2.0 shim still running. D72 promised a refusal for a program *with a file open*, so this does not narrow what the Owner approved. The dialog now also asks the user to close such sessions.

### DR-003 · Undefined results

- **Does it exist?** Yes. Revision 1 did not say what happens when the rename back fails or the commit result is unknown. `aq read --refresh` opens the writer without the window's start sequence [S], so it could report a staged login as missing.
- **Against:** the missing folder already fails safe for routing, since the shim checks that the generation folder exists (`shim.rs:129–133` [S]). Only the card would mislead.
- **Chosen:** the reviewer's state table. The database decides; the folder name never does alone. `aq` only renames back and never deletes, which keeps D74.

### DR-004 · Reuse of ids

- **Does it exist?** Yes [S]. The example is valid: the folder check does not help, because a deletion removes the folder.
- **Against:** it needs a restored backup and a consumer that kept a path for that long. But the result would be work done on the wrong account, silently.

| Option | Survives total state loss | Notes |
|---|---|---|
| Smallest free number (original) | no | |
| High-water mark in the database | no | Lost with it |
| High-water mark in a file | mostly | A second state to back up, validate and recover |
| New namespace after each loss | yes | Needs to detect every loss, including a manual file restore |
| **Random part (chosen)** | yes | 64 bits; collision is negligible [D]. The label stays `acc4` |

- **Compatibility:** ids are opaque in the JSON contract, the grammar already allows them [M], and no code parses them [S]. The PLAN rule against changing ids together with a schema major is respected: existing ids and the schema stay.
- **Same id, different identity:** possible only among old ids. Revision 2 defines the winner and never mixes generations.

### DR-005 · Deleted rows and wake history

- **Does it exist?** Yes. Three separate holes are measured: the list still shows the row (P9), a new gate starts `open` (P10), and the recovery check misses the live gate (P11).
- **Chosen:** the full contract in SPEC §5.10 and §6.7.
- **Adapted:** revision 1's "most restrictive of all deleted rows" would ask for W8 again after **every** deletion, even when the user had already answered. The newest deleted row carries the current answer.
- **"Fail closed for identities added after recovery":** adopted while `reset_withheld = 1`. After the user has acknowledged the state loss, a new gate may be `open`. The user must still turn wake on, and nothing remains that could show whether that identity had a pending wake.
- **Alternative, a separate `deletion` table:** clearer, but it is a schema change against D70 with no safety gain found. Not proposed.

### DR-006 · Restore and rollback

- **Does it exist?** Yes. The text was wrong for registered folders. P8 confirms that v0.2.0 erases folders that A11 keeps.
- **Restore:** the card comes back as it was in the backup. That is what restoring an old backup means. A separate deletion record that overrides a backup the user chose would be a second source of truth; not adopted.

| Rollback option | Protects | Cost |
|---|---|---|
| Release note only | no | A user who does not read it loses logins |
| Raise `min_writer_minor` | yes | v0.2.0 becomes read-only, so rollback is of little use; schema change against D70 |
| Always keep such folders under a dotted name | yes | Breaks a path that a running program may still use, for everyone, always |
| **Dotted name during `aq activate` to < 0.2.1 (chosen)** | yes [M for the name rule; U end to end] | Not applied if the old exe is started directly |

### DR-007 · Confirmation and runtime

- **Does it exist?** Partly. Results that arrive late are already discarded by the revision guard [S]. But the slot stays, new reads can start, and nothing tied the confirmation to the account's state.
- **Not adopted:** comparing the catalog revision. It changes with every unrelated Add or re-login and would refuse valid confirmations. The selector (id, provider, kind, identity, generation or path) covers what the user saw.
- **Also adopted:** actions block only their own account; the deletion runs no CLI, and the normal refresh follows; an unrelated target stays but is stale; SPEC §7 now names the current PLAN.

### Dimensions

| Dimension | Result |
|---|---|
| Business logic | D68–D76 kept |
| Algorithms | Not applicable: no ranking, routing or estimate changes |
| Architecture | No new process, file format or table; the lease lives in `aq-shim`, the rest in `aq-store` and `aq-app` |
| Platform | Relies on NTFS rename rules, measured on one PC [M]; T60 repeats them on each test machine |
| Performance | One folder open per launch and one directory listing per provider at start; the cost was not measured [U] and is expected to be far below the 200 ms open limit [E] |
| Reliability, security | Main subject. A kept folder is a security cost and is now visible |
| Maintainability | The live filter sits in two store functions, not in each caller |

### Effects across findings

- DR-001's "keep when in doubt" **creates** the rollback problem of DR-006 and the need to show kept folders.
- DR-004's random ids make DR-001's staged name specific to one account. They also reduce DR-005's id conflicts to old ids.
- DR-002's lease makes the refusal of DR-003 reliable for the supported case.
- No two dispositions conflict.

### Weaknesses that neither side raised

| Id | Weakness | Evidence | Revision 2 |
|---|---|---|---|
| N1 | Turning wake on for a group seen for the first time creates an `open` gate, bypassing any inheritance in Add | `store.rs:527–531` [S] | The gate rule applies there too; T61 |
| N2 | `std::fs::rename` replaces an empty folder, so "no replace" needs `MoveFileExW` | P5 [M] | Required; T58 |
| N3 | Existing defect: recovery can already combine generations of two identities that share an old id | `recovery.rs:1030–1068` [S]; not run | Fixed by the merge rule; T59 |
| N4 | Kept logins would be invisible to the user | [D] | Listed in Manage |
| N5 | The hash in a deleted row does not hide the identity: the kept history holds it, and an Antigravity key is itself a hash of an email that can be guessed | SPEC §3.2 [S] | Said plainly in SPEC §5.10 |
| N6 | v0.2.0 can clear the `hidden` flag of a deleted row | `store.rs:446–457` [S] | The live predicate ignores `hidden`; T61 |

---

## D. Validation and benchmark plan

**Before implementation (mandatory): done.** The questions that could have changed the design were measured in C13: the lease, the no-replace rename, the v0.2.0 name rule, the schema fit and the folder order.

**During implementation (mandatory, exit gates of M5b):**

| Test | Hypothesis | Baseline | PASS | If FAIL | Budget [E] |
|---|---|---|---|---|---|
| T59 with T40 | No committed login is erased for any crash point and any recovery | v0.2.0 erases it (reproduced 26 Dec) | 0 erased, all kept folders listed | Stop: slice 1 does not merge | 0.5 d |
| T60 | The lease protects a real child process and does not disturb it | P1 without lease | Refused while it runs; child unaffected | Revert to a stated limit → Owner decision | 0.5 d |
| T61 | No sequence of delete, add and recover opens a paused gate | P10, P11 | All gates as specified; nothing sent | Slice 2 does not merge | 0.5 d |
| T58 | Every failure ends in a defined state | — | Every row of the table reached; idempotent | Slice 4 does not merge | 0.75 d |
| T62 | The real v0.2.0 erases nothing after `aq activate` | P8 | 0 erased, names back on return | No release; choose the schema-minor option → Owner | 0.25 d |

**Optional:** the time that the lease adds to a launch (drop it if below 1 ms); which files an idle real `codex` keeps open (read-only observation, with the Owner's yes); a power-loss test in a virtual machine.

---

## E and F. Revised SPEC and PLAN

Complete files: S-r2 and P-r2. They are candidates, rebuilt from the approved 5.11 bytes; every changed text line carries **A11**.

| Finding | Section | Revision 1 | Revision 2 | Modules | Tests | Compatibility and rollback |
|---|---|---|---|---|---|---|
| DR-001 | SPEC §5.4, §5.10 | Mark removed after commit; `-deleted` | `.aq-adding` → `.aq-added` before commit; `.deleting`; keep and list | `aq-store`, `aq-app` inventory, `aq-gui` Manage | T40, T59 | Leftovers of v0.2.0 are kept |
| DR-002 | SPEC §4.3, §5.10, §6.2 | Lock only | Lease; what "in use" covers | `aq-shim`, `aq-cli` | T60, T46 | Older shims have no lease |
| DR-003 | SPEC §5.10 | Two sentences | Failure rules and state table | `aq-store`, `aq-app` engine, `aq-cli` | T58 | v0.2.0 ignores the staged name |
| DR-004 | SPEC §5.10, §6.5, §6.7 | "Not reused" | Random part; same-id rule | `aq-app` inventory, `aq-store` recovery | T59, T51 | Existing ids unchanged |
| DR-005 | SPEC §5.6 W3, §5.10, §6.7 NORMALIZE and check 5 | Row sketched | Encoding, predicate, gate rule, recovery by identity | `aq-store` | T61, T51 | No schema change |
| DR-006 | SPEC §6.7 step 6 and merge rules; PLAN §7 | One outcome | Outcome per kind; `.kept` | `aq-store` activation | T62, T48 | Defined for ≥ 0.2.1 ↔ older |
| DR-007 | SPEC §5.10, §7 | Name in the dialog | Selector, order of steps, scope | `aq-core`, `aq-app`, `aq-gui` | T58 | — |

**Order of work (PLAN M5b):** (1) the D75 fix, (2) store and recovery rules, (3) lease, (4) deletion and its interface, (5) rollback and release. The code that deletes a login comes only after everything that protects logins has passed.

---

## G. Decision log

| Result | Items |
|---|---|
| **Accepted** | DR-003; DR-005 except one part; DR-007 except one part |
| **Adapted** | DR-001, DR-002, DR-004, DR-006 |
| **Rejected parts** | See the table below |
| **Pending validation** | None before implementation; T58–T62 are exit gates |
| **Deferred** | Deleting kept folders from the window. Reopen when the Owner asks, or when kept folders are seen in normal use |
| **Newly identified** | N1–N6 |
| **Approved decisions to reconsider** | None must change. D76 has one optional question (section H) |

| Rejected part | What would reopen it |
|---|---|
| Separate durable operation record (DR-001, DR-003) | A failure sequence in which the database and the folder names cannot decide safely |
| Mark bound to the absolute root (DR-001) | A case in which a folder of another root passes the root check |
| Deletion record that overrides a restored backup (DR-006) | The Owner wants a deleted card to stay away even then |
| Comparing the catalog revision (DR-007) | A change of the account that the selector does not show |

**Traceability**

| Finding | Decisions | SPEC | PLAN |
|---|---|---|---|
| DR-001 | D75, D68 | §5.4, §5.10 | T40, T59, slice 1 |
| DR-002 | D72 | §4.3, §5.10, §6.2 | T60, slice 3 |
| DR-003 | D68, D72 | §5.10 | T58, slice 4 |
| DR-004 | D70 | §5.10, §6.5, §6.7 | T59, slice 1 |
| DR-005 | D70, D71 | §5.6, §5.10, §6.7 | T61, slice 2 |
| DR-006 | D69, D75, D76 | §6.7 | T59, T62, slice 5 |
| DR-007 | D69, D71–D74 | §5.10, §7 | T58, slice 4 |

---

## H. Final readiness: READY_FOR_FINAL_REVIEW

**Remaining actions, in order**
1. The independent reviewer checks S-r2 and P-r2 (final round 1 of 3).
2. The Owner approves A11 by the exact hashes in [AMD §4](AMD-20261226-21-A11-Delete-Account.md). This counter-review does not replace that approval.
3. Only then does the implementation start, with slice 1.

**Q85, answered by the Owner on 2026-12-26:** v0.2.0 still erases managed logins after "Start empty". Slice 1 fixes that and could have been released alone, before the delete feature. The Owner chose "Phát hành chung" ("Release together"): D76 stands and everything ships together as v0.2.1.

**Not verified:** no product test was run for this response, because no product code exists yet. The limits of the probes are listed in C13.
