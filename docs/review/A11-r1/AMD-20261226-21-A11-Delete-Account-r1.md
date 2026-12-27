# AMD-20261226-21 — Amendment A11: deleting an account (SPEC/PLAN 5.12 candidate)

**Trigger:** the Owner asked for an option to delete an added account, for Codex and Antigravity. On 2026-12-26 the Owner approved all nine proposals Q76–Q84 ("Duyệt cả 9"). They are decisions **D68–D76** ([M5b-owner-decisions.md](evidence/M5b-owner-decisions.md)).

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
- **Ids and labels are not reused.** After `acc3` is deleted, the next Codex account is `acc4` or higher, even when it is the same login.
- **A failed deletion leaves the account as it was.** The login folder is first renamed, then the catalog changes, then the folder is deleted. A crash in between is either undone or finished at the next start.
- **"In use" means a program has something open in the login folder.** Checked on this machine in a temporary folder: Windows refuses the rename for an open file, an open folder and a working directory inside. A program that only has `CODEX_HOME` set, with nothing open, is not detected and loses its login.
- **An unlisted login folder without the app's mark now stays on disk (D75).** This includes the leftovers of an Add interrupted under v0.2.0. The window does not list these folders.

## 2. Changes

| Clause | Decision | Change |
|---|---|---|
| SPEC §0, Phases, F10, F16, Out of scope | D68, D69 | Deleting an account is in scope from v0.2.1; hiding still deletes nothing. |
| SPEC §2 Menu | D73 | `Delete…` or `Remove from list…`, in the card menu and Manage. |
| SPEC §5.4 | D75 | Start-up deletes only marked folders: `.aq-adding` (interrupted Add) and `<id>-deleted` (deletion). |
| SPEC §5.9, §5.10 (new) | D68–D74 | The whole flow: what goes, what stays, refusals, steps, dialog. |
| SPEC §6.2 | D72 | A deletion takes the exclusive admission lock, so it cannot meet a launch, wake or reset halfway. |
| SPEC §6.5 `pick` | D68 | A returned `codexHome` stays usable **until the account is deleted**. |
| SPEC §6.7 Merge rules | D70 | A deleted row wins over an older live one, so recovery does not bring the account back. |
| PLAN M5b (new), M8 | D76 | One day of work, released as v0.2.1 before M7. |
| PLAN T40, T47, T58 (new), T59 (new) | D68–D75 | The tests. |

Unchanged: hide and restore, re-login, the JSON contract and exit codes, the wake and reset rules, and D66 (uninstall keeps the data).

## 3. Residual risks

- **A deletion cannot be undone.** Only a new sign-in brings the account back.
- **The provider session stays valid** until it expires or the user signs out at the provider.
- **Restoring only an old backup** shows a deleted card again, as not signed in. It can be deleted again.
- **Rolling back to v0.2.0** shows deleted accounts as hidden ones named by their label. Restoring one there gives a card that is not signed in. v0.2.0 also still has the D75 defect.
- **History that stays** (wake and reset rows) contains the provider's account ids, as today. It contains no email and no token.

## 4. Approval

Approving A11 means approving the exact files below by SHA-256. The build starts after that. It does not cover deleting any real account, a push, a PR or the release.

| File | SHA-256 |
|---|---|
| S5.12 SPEC-AI-Quota-5.12-candidate.md | `79AB7E3FD5F2C285682BD0A9697B917CED14E1DC58E2D603E892EF6347EF4D6D` |
| P5.12 PLAN-AI-Quota-5.12-candidate.md | `11F86E988AF344654F859EAEC19EF877B30473D925963E891FAA4568309804B1` |
