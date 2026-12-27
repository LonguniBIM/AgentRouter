# RESP-20261226-23 — Response to A11 final design review round 1

**Task** TP-20261226-01 · **Responds to** `TP-20261226-01-A11-Final-Design-Review-Round-1.md` (SHA-256 `4CA91221…E31F`, REVISION_REQUIRED, 1 of 3 rounds used)
**Package** revision 3, CANDIDATE. No production code, approved document or ADR was changed.

## 1. Baseline

The review's HEAD `c2c72d0` was the branch HEAD with a clean tree when this work began, and the SPEC, PLAN and AMD hashes match. The reviewed files are kept byte-identical in [A11-r2/](A11-r2/). Exact hashes of revision 3: [AMD §4](AMD-20261226-21-A11-Delete-Account.md). Evidence: [C14](evidence/C14-a11-r3-probes.md).

**Owner input.** The Owner had approved revision 2 by hash in the same message that carried the review. Asked about the contradiction, the Owner chose to correct the design first ([record](evidence/M5b-owner-decisions.md)).

## 2. Dispositions

All five open findings are correct. None is rejected.

| ID | Disposition | What revision 3 does | Where | Test |
|---|---|---|---|---|
| **DR-001** | **ACCEPT** | An owner mark in the folder and a stage number in its name and in the deleted row. Both must match before a purge; the mark must match before a rename back. A registered deleted row has no stage number, so it permits nothing. Empty unmarked folders are now kept, as D75 says. | SPEC §5.4, §5.10 | T40, T58, T59 |
| **DR-003** | **ACCEPT** | Two names: `.deleting-<n>` (nothing deleted yet) and `.purging-<n>` (may be incomplete, never put back). Behaviour with an unreadable outcome and the kinds of failure covered are stated. | SPEC §5.10 | T58, T59 |
| **DR-004** | **ACCEPT** | Older builds can no longer write the state, so they give no ids. One id with two identities is split, and the id stays with a proven folder only. Random source, collision check, retry and residual are stated. | SPEC §5.10, §6.7 | T59, T62 |
| **DR-005** | **ACCEPT** | One guard per provider, identity and group; strictest wins; one ordered creation rule; recovery makes all gates of a key equal; new check 6. | SPEC §5.6, §5.10, §6.7 | T61 |
| **DR-006** | **ACCEPT**, by narrowing the rollback contract | No activation below v0.2.1, enforced in both directions. The `.kept` renaming is removed. Approved by the Owner (D77). | SPEC §6.7, PLAN §7 | T62 |
| DR-002, DR-007 | Closed at design stage | Unchanged, except that the confirmation also carries whether the folder will be deleted. | §4.3, §5.10 | T60, T58 |

## 3. Findings in detail

### DR-001 · Whose folder is it?

- **Cause:** revision 2 took the name and the id as proof.
- **Owner mark:** `.aq-owner` holds the provider, id and identity hash. Add writes it before the commit. A folder from an older build gets it only after a read returned the card's own identity, and only if the folder cannot also hold another login.
- **No proof:** the folder is kept. Deleting such an account removes only its card, and the dialog says so before the confirmation (Q88).
- **Effect in the model:** 61 violations in 168 cases become 0. The same model covers same-id branches, registered rows and unmarked folders; links and lookalike names are left to T58.

### DR-003 · Partial purge, then an older backup

- **Sequence of the review:** the row is deleted, the purge stops half-way, an older backup makes the row live again. Revision 2 then put the damaged folder back.
- **Now** the folder is already called `.purging-<n>` at that point. The card shows "not signed in", with the reason. The folder is listed and nothing reads it.
- **If the purge had not begun**, the name is still `.deleting-<n>` and the folder is complete. It goes back, since restoring that backup is what the user asked for.
- **Power loss** is not tested. The design relies on write-through renames on NTFS, and keeps a folder in doubt.

### DR-004 · Old ids and old paths

- **Old writer:** with `min_writer_minor = 1`, the v0.2.0 code opens the state read-only and refuses Add (C14 R2). It could give an id only after a state loss followed by a direct start of the old program (Q86 limit).
- **Same id, two identities:** revision 2 chose a winner, which said nothing about the folder. Now neither is dropped. The row with a proven folder keeps the id; every other gets a new one and has to sign in again. The new id is derived from the recovery id, so a repeated R7a gives the same digest.
- **Residual:** if every record and folder of an id is lost, a repeat needs an equal 64-bit number. D70 says "never", so the Owner was asked and accepted this limit (D78).

### DR-005 · One guard per identity

- **Order of creation:** strictest gate of the key; else an unknown wake; else open; then the incomplete-history rule, which can only make it stricter and keeps a more specific reason.
- **No dates:** an old pause is lifted in the same transaction as the live one, by W8 or by the provider's idle report (G6). So a trusted W8 is recorded as a fact, not inferred from a time.
- **Recovery:** after NORMALIZE, all gates of a key are equal, whatever id or source they came from. A `blocked` window known only under a deleted id then also guards the live card.
- **Consequence to know:** while reset is withheld, an account that is deleted and added again is paused again.

### DR-006 · Rollback

Three ways were compared.

| Way | Result |
|---|---|
| Rename the live folders too during a rollback | v0.2.0 could then read no account. Rejected. |
| A corrected v0.2.0.x as the rollback target | Works, but is a separate release first, which the Owner decided against in Q85. |
| **No rollback below v0.2.1, enforced by the state** | Chosen. The mechanism is already in v0.2.0 (D25) and was run in C14 R2. |

What remains is a direct start of the old window after a state loss (C14 R3). No change in v0.2.1 can alter that program. The release notes tell the user to delete `versions\0.2.0`; T62 records the case and stops the release on any other loss.

## 4. New weakness found while revising

**N7 · Re-login can delete a newer login after an older backup was restored.** This is in v0.2.0 today. The number of the new generation comes from the database alone. If the restored database knows only `g1` while `g2` exists on disk, Re-login takes `g2`, finds the folder, and its error path deletes it (C14 R5). In the same way, a backup that holds an unpromoted `g2` lets the start-up clean-up delete a `g2` that was promoted later (from the source, not run).

Revision 3 numbers above the folders too, never deletes a folder that Re-login did not create, and drops unpromoted rows in a recovery (SPEC §5.4, §6.7; T59). It falls under the intent of D75.

## 5. Requests to the reviewer and the Owner

- **Reviewer:** round 2 on DR-001, DR-003, DR-004, DR-005 and DR-006, and N7.
- **Owner:** Q86, Q87 and Q88 were approved on 2026-12-26 as D77, D78 and D79 ([AMD §1a](AMD-20261226-21-A11-Delete-Account.md)). Approval by hash waits for round 2.

**Verdict of this response: READY_FOR_FINAL_REVIEW, round 2.** No product test was run: `check.ps1` and T58–T62 have nothing new to test yet.
