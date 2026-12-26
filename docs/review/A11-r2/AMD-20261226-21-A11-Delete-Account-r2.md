# AMD-20261226-21 — Amendment A11: deleting an account (SPEC/PLAN 5.12 candidate)

**Trigger:** the Owner asked for an option to delete an added account, for Codex and Antigravity. On 2026-12-26 the Owner approved all nine proposals Q76–Q84 ("Duyệt cả 9"). They are decisions **D68–D76** ([M5b-owner-decisions.md](evidence/M5b-owner-decisions.md)).

**Revision 2.** An independent review of revision 1 found seven problems (DR-001–DR-007). All were confirmed, DR-007 in part, and SPEC and PLAN were revised: [RESP-20261226-22](RESP-20261226-22-A11-Counter-Review.md). Revision 1 is kept in [A11-r1/](A11-r1/). D68–D76 are unchanged.

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.11 (A10) stay authoritative and unchanged until then. No code is written yet.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.12 | [SPEC-AI-Quota-5.12-candidate.md](SPEC-AI-Quota-5.12-candidate.md) | Approved 5.11 + A11 |
| P5.12 | [PLAN-AI-Quota-5.12-candidate.md](PLAN-AI-Quota-5.12-candidate.md) | Approved 5.11 + A11 |
| Base | [SPEC 5.11](SPEC-AI-Quota-5.11-candidate.md) `4230EBB7…25C5`, [PLAN 5.11](PLAN-AI-Quota-5.11-candidate.md) `F2D8E6F1…E975` | Approved (A10); byte-unchanged |

Every changed line carries **A11**. No ADR changes. The database schema does not change.

## 1. What needs your attention

These details were settled while drafting; Q76–Q84 did not spell them out.

- **After a deletion, `codex` uses the default login for a few seconds.** A deletion changes the catalog, so every account is read again, as after an Add. The new shim target is chosen from those reads.
- **Ids are never reused.** The id of a new account gets a random part (`codex-acc4-3f9a…`), so this holds even after a recovery. The label stays `acc4`. Existing ids do not change.
- **A failed deletion leaves the account as it was.** The login folder is first renamed, then the catalog changes, then the folder is deleted. A crash in between is either undone or finished at the next start. If a folder cannot be put back at once, the card says so and the next start tries again.
- **What "in use" covers.** A `codex` started through the shim or `aq run codex` always counts until it ends. Any other program counts while it has a file or folder inside the login folder open. A program that only knows the path, with nothing open, is not detected and loses its login; the dialog asks the user to close such sessions first.
- **An unlisted login folder without the app's mark now stays on disk (D75).** This includes the leftovers of an Add interrupted under v0.2.0. Manage lists these folders; the app does not delete them.

## 2. Changes

| Clause | Decision | Change |
|---|---|---|
| SPEC §0, Phases, F10, F16, Out of scope | D68, D69 | Deleting an account is in scope from v0.2.1; hiding still deletes nothing. |
| SPEC §2 Menu | D73 | `Delete…` or `Remove from list…`, in the card menu and Manage. |
| SPEC §5.4 | D75 | Start-up deletes only what is proven: an interrupted Add with its mark, and the staged folder of a committed deletion. Everything else is kept and listed. |
| SPEC §5.9, §5.10 (new) | D68–D74 | The whole flow: what goes, what stays, refusals, steps, dialog. |
| SPEC §4.3 | D72 | The lease: a `codex` started by the app keeps its login folder from being deleted. |
| SPEC §5.6, §6.7 NORMALIZE | D70 | A paused wake follows the login, not the id, also in a recovery. |
| SPEC §6.7 step 6 | D75 | A rollback to v0.2.0 first protects the kept folders. |
| SPEC §7 | — | Names the current PLAN instead of 5.1. |
| SPEC §6.2 | D72 | A deletion takes the exclusive admission lock, so it cannot meet a launch, wake or reset halfway. |
| SPEC §6.5 `pick` | D68 | A returned `codexHome` stays usable **until the account is deleted**. |
| SPEC §6.7 Merge rules | D70 | A deleted row wins over an older live one, so recovery does not bring the account back. |
| PLAN M5b (new), M8 | D76 | About 3 days (estimate; revision 1 said 1), released as v0.2.1 before M7. |
| PLAN T40, T47, T58–T62 (new) | D68–D75 | The tests. |
| PLAN §7 | D75 | How to roll back. |

Unchanged: hide and restore, re-login, the JSON contract and exit codes, the wake and reset rules, and D66 (uninstall keeps the data).

## 3. Residual risks

- **A deletion cannot be undone.** Only a new sign-in brings the account back.
- **The provider session stays valid** until it expires or the user signs out at the provider.
- **Restoring only an old backup** shows a deleted card again. A managed one is not signed in; a registered one is read again if its folder is still signed in. It can be deleted again.
- **Rolling back to v0.2.0** shows deleted accounts as hidden ones named by their label. Restoring one there gives a card that is not signed in. v0.2.0 also still has the D75 defect. `aq activate` of v0.2.1 protects the kept folders; starting the old program directly does not.
- **History that stays** (wake and reset rows) contains the provider's account ids, as today. It contains no email and no token; an Antigravity id is a hash of the email, which someone who guesses the email can check.

## 4. Approval

Approving A11 means approving the exact files below by SHA-256. The build starts after that. It does not cover deleting any real account, a push, a PR or the release.

| File | SHA-256 |
|---|---|
| S5.12 SPEC-AI-Quota-5.12-candidate.md | `F8EF8F9D2C50E6B1143A31F32652D6467AEA348799E6A86925BACE6AFEF9F301` |
| P5.12 PLAN-AI-Quota-5.12-candidate.md | `6B8391E516AE98D40D40CF8FFED574FAE6DA8DEDF00884AC009A85EC227F8FC3` |
