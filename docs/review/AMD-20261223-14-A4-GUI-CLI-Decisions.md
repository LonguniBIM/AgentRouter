# AMD-20261223-14 — Amendment A4: decisions from M4 (SPEC/PLAN 5.5 candidate)

**Trigger:** M4 and M4b raised SPEC questions Q23–Q32. The Owner answered them with decisions D13–D22 ([M4-owner-decisions.md](evidence/M4-owner-decisions.md)) and asked for this draft.

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.4 (A3) stay authoritative and unchanged until then.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.5 | [SPEC-AI-Quota-5.5-candidate.md](SPEC-AI-Quota-5.5-candidate.md) | Approved 5.4 + A4 |
| P5.5 | [PLAN-AI-Quota-5.5-candidate.md](PLAN-AI-Quota-5.5-candidate.md) | Approved 5.4 + A4 |
| Base | [SPEC 5.4](SPEC-AI-Quota-5.4-candidate.md) `D74A91C4…5897`, [PLAN 5.4](PLAN-AI-Quota-5.4-candidate.md) `90D88103…1F5D` | Approved (A3); byte-unchanged |
| Evidence | [M4-owner-decisions.md](evidence/M4-owner-decisions.md), [M4-gui-cli-report.md](evidence/M4-gui-cli-report.md), [V9-result.md](evidence/V9-result.md) | |

Every changed or added line carries **A4**. Every other line is byte-identical to 5.4.
- SPEC: 14 lines change (the title, the header and §0 included) and 8 are added, one of them blank.
- PLAN: 5 lines change (the title and the header included) and 1 is added.

No ADR changes.

## 1. What needs your attention

Only **D20** adds behaviour that does not exist yet. The Owner decided that a retry must exist before M8; **the rules below are this draft's proposal.** The other decisions write down what M4 already does, or how it is tested.

**D20, leaving a blocked recovery** (SPEC §6.7). Two actions, only on the user's click:

| Action | When offered | What it does |
|---|---|---|
| **Try again** | Always | Continues the same recovery at the step that blocked. After a block while building the new database (R7), it asks for the backup again, so the user can pick another one or start empty. |
| **Start over** | Only before this recovery has deleted any live file | Begins a new recovery on the files as they are now. The old folder stays as evidence. |

The rules keep three properties of 5.4:
- The app never deletes or overwrites the file that caused the block. The user moves it.
- No evidence is deleted: `lost\` and `backups\` are not touched.
- Every gate stays closed until the recovery ends.

## 2. Changes

**SPEC 5.5:**

| Clause | Decision | Change |
|---|---|---|
| §0 | — | Lists D13–D22 among the Owner decisions. |
| §2 Tab row, Menu | **D17** | v0.1 has a small Manage list with Restore, opened from the card menu, and no Hide command. |
| §2 Tray, §6.6 `settings.json` | **D18** | Toasts are off by default; the setting is `toasts`. |
| §2 Filters | **D21** | "Reset available" is present from v0.1 and stays empty until reset is enabled. |
| §3.5 | **D14** | The key `info` inside `observed_values`. |
| §6.5 `aq read`, `aq pick` | **D16**, **D15** | The four values of `recoveryState`; `stableIdentity` is the catalog key. |
| §6.7 Recovery | **D20** | Try again and Start over; `retries` in the journal; exceptions in the resume rules of R1 and R6. |

**PLAN 5.5:**

| Item | Decision | Change |
|---|---|---|
| M8 | **D20** | Try again and Start over before the v0.1 release (+0.5 d); T57 joins the exit tests. |
| V9 | **D22** | The 5% limit applies to committed private memory. The working set is recorded, with no limit. |
| T45b | **D19** | Two processes stand for two Windows sessions. |
| T57 (new) | **D20** | Leaving a blocked recovery. |

**D13** needs no change: the names are already those of A2.

## 3. Effect on code

- **M4 and M4b (uncommitted):** they already follow D13–D19, D21 and D22.
- **D20: to be written after approval,** in `aq-store` (`recovery::run` returns at once when the journal is `blocked`) and in the blocked-recovery screen of `aq-gui`. The exit codes and `state.db` do not change. The journal gains one optional field.

## 4. Residual risks

- **D19:** no test runs in two real Windows sessions. If the lock did not hold there, two writers could run at once.
- **D20:** a retry cannot help when the program itself has the fault, for example a missing pre-load check. The user can then start empty, or keep the folder and wait for a fixed build.
- **D22:** committed private memory does not include memory that the graphics driver holds outside the process. The handle limit still applies.

## 5. Approval

Approving A4 means approving the exact S5.5 and P5.5 below by SHA-256. It also authorizes the D20 code change in §3.

| File | SHA-256 |
|---|---|
| S5.5 SPEC-AI-Quota-5.5-candidate.md | `C50B0BCF35E83828620942443172CCAC759EE627EBDDDC21CB3A9CF85D4F627E` |
| P5.5 PLAN-AI-Quota-5.5-candidate.md | `1CD676EAC69E309B14AD7EC34186112A4A7F43E8A232874B55CE56B9EAA138FE` |
