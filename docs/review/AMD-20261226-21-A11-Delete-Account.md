# AMD-20261226-21 — Amendment A11: deleting an account (SPEC/PLAN 5.12 candidate)

**Trigger:** the Owner asked for an option to delete an added account, for Codex and Antigravity. On 2026-12-26 the Owner approved all nine proposals Q76–Q84 ("Duyệt cả 9"). They are decisions **D68–D76** ([M5b-owner-decisions.md](evidence/M5b-owner-decisions.md)).

**Revision 6.** It answers [final review round 4](RESP-20261226-26-A11-Final-Round-4.md) of revision 5 ("Revision required": only one part of DR-006 open) and changes only what a recovery does when a saved copy is missing or damaged. Earlier answers: [round 1](RESP-20261226-23-A11-Final-Round-1.md), [round 2](RESP-20261226-24-A11-Final-Round-2.md), [round 3](RESP-20261226-25-A11-Final-Round-3.md). Earlier revisions are kept in [A11-r1/](A11-r1/), [A11-r2/](A11-r2/), [A11-r3/](A11-r3/), [A11-r4/](A11-r4/) and [A11-r5/](A11-r5/). D68–D76 stand, except as changed by D77–D79 (§1a).

**Status:** CANDIDATE, pending final review round 5 (the second extension by the Owner) and Owner approval. On 2026-12-26 the Owner approved revision 2 by hash together with the review that rejected it; asked about this, the Owner chose to correct the design first. So that approval was not used. The approved SPEC and PLAN 5.11 (A10) stay authoritative and unchanged. No code is written yet.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.12 | [SPEC-AI-Quota-5.12-candidate.md](SPEC-AI-Quota-5.12-candidate.md) | Approved 5.11 + A11 |
| P5.12 | [PLAN-AI-Quota-5.12-candidate.md](PLAN-AI-Quota-5.12-candidate.md) | Approved 5.11 + A11 |
| Base | [SPEC 5.11](SPEC-AI-Quota-5.11-candidate.md) `4230EBB7…25C5`, [PLAN 5.11](PLAN-AI-Quota-5.11-candidate.md) `F2D8E6F1…E975` | Approved (A10); byte-unchanged |

Every changed line carries **A11**. No ADR changes. The database keeps the same tables and columns; its schema **number** goes from 1.0 to 1.1 (Q86).

## 1a. Three points decided (Q86–Q88)

The Owner agreed to all three on 2026-12-26 ("Đồng ý cả ba"). They are **D77, D78 and D79** ([record](evidence/M5b-owner-decisions.md)); SPEC and PLAN already contain their content, without these three ids.

| Id | What changes | Reason |
|---|---|---|
| **Q86** | **No way back from v0.2.1 to v0.2.0.** After a state loss, v0.2.0 erases every managed login, and v0.2.1 cannot change that old program. So v0.2.1 refuses to activate it, and raises the schema number so that v0.2.0 itself opens the data read-only. A fault in v0.2.1 is fixed by a later version. This changes D70 ("no schema change") and PLAN §7 step 5. | The alternative is a separate corrected v0.2.0.x release first, which Q85 decided against. |
| **Q87** | **"The id is never used again" (D70) gets an exact limit.** It holds while any record or folder of the id is left. If all are lost, a repeat needs an equal 64-bit random number (at most `m`/2^64 for `m` lost ids). | No program can remember an id when every trace of it is gone. |
| **Q88** | **A login folder is deleted only if the app can prove whose it is** (narrows D68). For an account that was already signed out when v0.2.1 is installed, only the card goes. The dialog says so, the folder stays, and Manage lists it. | The other choice is to risk deleting another account's login. |

These answers do not approve the files of §4; that is a separate step after final review round 5.

## 1. What needs your attention

These details were settled while drafting; Q76–Q84 did not spell them out.

- **After a deletion, `codex` uses the default login for a few seconds.** A deletion changes the catalog, so every account is read again, as after an Add. The new shim target is chosen from those reads.
- **Ids are not given again.** The id of a new account gets a random part (`codex-acc4-3f9a…`). The label stays `acc4`. Existing ids change in one case only: a recovery finds the same id for two different accounts. Then both keep a card, and the one whose folder cannot be proven has to sign in again.
- **A failed deletion leaves the account as it was, or finishes later.** The login folder is first renamed, then the catalog changes, then the folder is moved into a marked purge folder and deleted there. A login in a purge folder may be incomplete and is never put back into use. If something else is in the way, nothing is deleted and Manage shows "cleanup pending".
- **What "in use" covers.** A `codex` started through the shim or `aq run codex` always counts until it ends. Any other program counts while it has a file or folder inside the login folder open. A program that only knows the path, with nothing open, is not detected and loses its login; the dialog asks the user to close such sessions first.
- **After a recovery, wake can ask once more.** If two sources contradict each other about when the last wake was sent, the unit is paused until the user confirms.
- **The v0.2.0 window shows an error after the upgrade**, not the board. This is what keeps it from continuing an unfinished upgrade.
- **A recovery that v0.2.0 began is built again by v0.2.1.** The window offers "Rebuild from the saved copies". The database that v0.2.0 made is kept in the recovery folder, not used. Do not let v0.2.0 finish such a recovery first. If a saved copy is missing or damaged, the recovery stops and names it. You can put it back, or go on without the lost state; then only a backup or an empty list is offered.
- **An older defect is fixed with it.** In v0.2.0, after an older backup is restored, *Re-login* can delete a newer login folder of the same account ([C14](evidence/C14-a11-r3-probes.md), R5). Until v0.2.1: do not use Re-login after restoring an older backup.
- **An unlisted login folder without the app's mark now stays on disk (D75).** This includes the leftovers of an Add interrupted under v0.2.0. Manage lists these folders; the app does not delete them.

## 2. Changes

| Clause | Decision | Change |
|---|---|---|
| SPEC §0, Phases, F10, F16, Out of scope | D68, D69 | Deleting an account is in scope from v0.2.1; hiding still deletes nothing. |
| SPEC §2 Menu | D73 | `Delete…` or `Remove from list…`, in the card menu and Manage. |
| SPEC §5.4 | D75, D68 | Two marks: "being added" and "whose login this is". Start-up deletes only what is proven. Re-login never uses an existing folder. |
| SPEC §5.9, §5.10 (new) | D68–D74 | The whole flow: what goes, what stays, refusals, steps, dialog. |
| SPEC §4.3 | D72 | The lease: a `codex` started by the app keeps its login folder from being deleted. |
| SPEC §5.6, §5.10, §6.7 NORMALIZE | D70 | The wake guard belongs to provider, identity and group. There is one gate per key; it moves to the new id when the account is added again. Only W8 or the provider's report opens it. |
| SPEC §6.7 schema policy, *Journal format 2*, steps 4, 6 and 8, R6–R10, Rollback | D75, Q86 | Schema number 1.1; no activation of a build older than v0.2.1; a journal that older builds refuse to read, so that they cannot continue an upgrade or a recovery of v0.2.1. A recovery of an older build is built again, never converted. |
| SPEC §7 | — | Names the current PLAN instead of 5.1. |
| SPEC §6.2 | D72 | A deletion takes the exclusive admission lock, so it cannot meet a launch, wake or reset halfway. |
| SPEC §6.5 `pick` | D68 | A returned `codexHome` stays usable **until the account is deleted**. |
| SPEC §6.7 Merge rules | D70 | A deleted row wins over an older live one of the same identity. One id with two identities is split. Unpromoted generation rows are dropped. |
| PLAN M5b (new), M8 | D76 | About 4.5 days (estimate; revision 3 said 4), released as v0.2.1 before M7. |
| PLAN T40, T47, T58–T62 (new) | D68–D75 | The tests. |
| PLAN §7 | Q86 | No rollback below v0.2.1; T62 is a release condition. |

Unchanged: hide and restore, re-login, the JSON contract and exit codes, the wake and reset rules, and D66 (uninstall keeps the data).

## 3. Residual risks

- **A deletion cannot be undone.** Only a new sign-in brings the account back.
- **The provider session stays valid** until it expires or the user signs out at the provider.
- **Restoring only an old backup** shows a deleted card again. A managed one has its login again only if nothing in its folder had been deleted yet; otherwise it is not signed in. A registered one is read again if its folder is still signed in. It can be deleted again.
- **Starting the old v0.2.0 window directly** shows an error. Only if both `state.db` and `activation.json` are lost, and the user chooses "Start empty" there, v0.2.0 still erases the managed logins. The release notes will say to delete `versions\0.2.0`.
- **Power loss** was not tested. The design then keeps a folder in doubt.
- **History that stays** (wake and reset rows) contains the provider's account ids, as today. It contains no email and no token; an Antigravity id is a hash of the email, which someone who guesses the email can check.

## 4. Approval

Approving A11 means approving the exact files below by SHA-256. The build starts after that. It does not cover deleting any real account, a push, a PR or the release.

| File | SHA-256 |
|---|---|
| S5.12 SPEC-AI-Quota-5.12-candidate.md | `ED333A4565F6AEACC388BE5C3DEB91FCD2B4F6A82EBEA1B512BED4DE822EEC88` |
| P5.12 PLAN-AI-Quota-5.12-candidate.md | `219108E17AAA394ABC8D76E943812CDD6F321EE4F5CF1467548BCC99B62F2FE5` |
