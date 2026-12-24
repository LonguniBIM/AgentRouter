# AMD-20261224-15 — Amendment A5: decisions from M8 (SPEC/PLAN 5.6 candidate)

**Trigger:**
- M8 raised SPEC questions Q33–Q39. The Owner answered them as D23–D29 ([M8-owner-decisions.md](evidence/M8-owner-decisions.md)).
- In use on 24 Dec 2026, Register let two cards share one folder. That raised Q40 and Q41 ([M8-release-report.md](evidence/M8-release-report.md)). The Owner asked for the fix ("Fix in PR #3"), and it is in code (`780ba63`).
- The Owner accepted V9 on the 120-cycle run as D30 ([V9-result-M8.md](evidence/V9-result-M8.md)).
- The Owner then asked for this draft.

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.5 (A4) stay authoritative and unchanged until then.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.6 | [SPEC-AI-Quota-5.6-candidate.md](SPEC-AI-Quota-5.6-candidate.md) | Approved 5.5 + A5 |
| P5.6 | [PLAN-AI-Quota-5.6-candidate.md](PLAN-AI-Quota-5.6-candidate.md) | Approved 5.5 + A5 |
| Base | [SPEC 5.5](SPEC-AI-Quota-5.5-candidate.md) `C50B0BCF…627E`, [PLAN 5.5](PLAN-AI-Quota-5.5-candidate.md) `1CD676EA…38FE` | Approved (A4); byte-unchanged |
| Evidence | [M8-owner-decisions.md](evidence/M8-owner-decisions.md), [M8-release-report.md](evidence/M8-release-report.md), [V9-result-M8.md](evidence/V9-result-M8.md) | |

Every changed or added line carries **A5**. Every other line is byte-identical to 5.5.
- SPEC: 9 lines change, the title, the header and §0 included. 3 lines are added, one of them blank.
- PLAN: 7 lines change, the title and the header included.

No ADR changes.

## 1. What needs your attention

Nothing in A5 adds behaviour that is not already in code. Every rule below is implemented and tested on PR #3. A5 writes them into the design.

Two numbers are new:
- **D31:** the one-folder rule (Q40).
- **D32:** moving a card (Q41).

Approving A5 makes them decisions.

**D32 is the one rule to read closely**, because it changes a stored path without asking. It moves a card only when the card's old folder no longer holds that card's login:
- the old folder is gone;
- it holds no login;
- it holds another account.

The card keeps its id and name. The app never writes into either folder. In any other case, Register reports "already registered", as 5.5 did. That includes an old folder that cannot be read.

## 2. Changes

**SPEC 5.6:**

| Clause | Decision | Change |
|---|---|---|
| §0 | — | Lists D23–D30, D31 and D32 among the Owner decisions. |
| §5.2 Register, Verification | **D31** | Before any read, the folder must not already be registered for a card. Paths are compared without case, `/` is read as `\`, and a trailing separator is ignored. The identity rule gains the exception for D32. |
| §5.2 Register, Failure reasons | **D31** | "Folder already registered", naming the card. |
| §5.2 Register, new bullet | **D32** | Moving a card: when, what changes (path, `catalog.revision`), what stays (id, name, opt-ins, wake gates). Managed cards are never moved. |
| §6.4 Managed | **D23** | `profiles\` has a protected DACL with one inheritable entry: the current user, full control. Add applies it before `g1`. |
| §6.5 Exit 7 | **D25** | Also `aq activate` run by a build that would open the state read-only. |
| §6.7 Schema policy | **D25** | Such a build refuses `aq activate` before step 1: no journal, nothing changed. Its window waits on an unfinished journal. |
| §6.7 Recovery, new paragraph | **D26** | Readers during a recovery open `state.db` with `immutable=1` and never create `-wal` or `-shm`. |
| §6.8 Security | **D23** | User-only profile ACLs apply from v0.1. External folders are never changed. |

**PLAN 5.6:**

| Item | Decision | Change |
|---|---|---|
| M8 | D23, D25, D26, D31, D32 | Listed as v0.1 work. T15 (ACL part) and T44 (Register part) join the exit tests. |
| T15 | **D23** | `profiles\` carries the DACL; `g1` inherits only the user entry. |
| T44 | **D31**, **D32** | A folder already registered is refused. A card moves to the folder that now holds its login. |
| T48 | **D25** | `aq activate` by a read-only build → exit 7, no journal. |
| T57 | **D26** | A reader during the recovery creates no `-wal` or `-shm`. |

**No text change:**
- **D24** (R7a on a failed source) applies the A4 rule for Try again after an R7a block.
- **D27** (one `read.failed` row per failed attempt) is within §6.8 and the PLAN's log-redaction check.
- **D28** (scope of the end-to-end run) and **D29** (license allow list) concern how M8 is tested and checked, not the design.
- **D30** accepts V9 on the 120-cycle run and keeps V9's definition and limits.

## 3. Effect on code

None. Every change is already in code on PR #3, with these tests:

| Decision | Code | Tests |
|---|---|---|
| D23 | `aq_store::acl`, Add in `aq-app` | `t15_d23_profile_acl` |
| D25 | `aq-store` activation pre-check, exit 7; GUI wait in `aq-app` engine | `m3_t48_activation` (D25 case), `m8_release` (shipped `aq.exe`) |
| D26 | `aq-store` immutable reader | `t57_d26_reader_during_recovery_creates_no_live_file` |
| D31, D32 | `aq-app` inventory and engine; `Store::set_external_path` | `t44_register_existing_profiles`, `t44_register_moves_a_card_whose_folder_changed_login` |

After approval, merging PR #3 ships them as approved behaviour.

## 4. Residual risks

- **D23:** the DACL has no SYSTEM entry. Backup or antivirus tools that run as SYSTEM without backup privilege cannot read profile folders. An administrator can still take ownership.
- **D26:** an immutable read does not see changes still in `-wal`. This is harmless only while every value is stale, which holds during a recovery.
- **D32:**
  - A card is moved on one read of its old folder. If that folder shows another account only for a moment (the user is signing in again there), the card moves.
  - The user can register the old folder again, and that folder then becomes a new card.
  - No data is lost: values are keyed by the card's id.
- **D31:** two paths to one folder through a junction or a mapped drive are not detected. Register refuses reparse points, but not another drive letter for the same folder.

## 5. Approval

Approving A5 means approving the exact S5.6 and P5.6 below by SHA-256. It also accepts the code on PR #3 for D23, D25, D26, D31 and D32 as the approved behaviour.

| File | SHA-256 |
|---|---|
| S5.6 SPEC-AI-Quota-5.6-candidate.md | `3C15BED8F4DA35797DE6E2CE2D56B406353F417D11A3369991A0EB066BA90803` |
| P5.6 PLAN-AI-Quota-5.6-candidate.md | `B34DABAE1AE425DBB7F567105C21E6472DFCAA192A0F3010BA93F1F92DD6632C` |
