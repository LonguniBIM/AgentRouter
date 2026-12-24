# AMD-20261224-16 — Amendment A6: decisions from M5 (SPEC/PLAN 5.7 candidate)

**Trigger:**
- M5 raised SPEC questions Q42–Q47 ([M5-accounts-report.md](evidence/M5-accounts-report.md)).
- The Owner ran the real Antigravity Add on `agy` 1.6.4: PASS ([M5-agy-add-owner-run.md](evidence/M5-agy-add-owner-run.md)).
- The Owner then answered Q42–Q47 as D33–D38 ([M5-owner-decisions.md](evidence/M5-owner-decisions.md)).

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.6 (A5) stay authoritative and unchanged until then.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.7 | [SPEC-AI-Quota-5.7-candidate.md](SPEC-AI-Quota-5.7-candidate.md) | Approved 5.6 + A6 |
| P5.7 | [PLAN-AI-Quota-5.7-candidate.md](PLAN-AI-Quota-5.7-candidate.md) | Approved 5.6 + A6 |
| Base | [SPEC 5.6](SPEC-AI-Quota-5.6-candidate.md) `3C15BED8…0803`, [PLAN 5.6](PLAN-AI-Quota-5.6-candidate.md) `B34DABAE…632C` | Approved (A5); byte-unchanged |
| Evidence | [M5-owner-decisions.md](evidence/M5-owner-decisions.md), [M5-accounts-report.md](evidence/M5-accounts-report.md), [M5-agy-add-owner-run.md](evidence/M5-agy-add-owner-run.md) | |

Every changed or added line carries **A6**. Every other line is byte-identical to 5.6.
- SPEC: 6 lines change, the title, the header and §0 included. 2 lines are added.
- PLAN: 7 lines change, the title and the header included.

No ADR changes.

## 1. What needs your attention

Nothing in A6 adds behaviour that is not already in code on this branch. A6 writes the decisions into the design. Approving A6 makes D33–D38 approved decisions.

**D33 is the one rule to read closely**, because it deletes folders at start-up that no catalog row names.

It deletes only a folder that meets all of these:
- it is directly under `profiles\codex\` or `profiles\agy\`;
- its name is a valid id (`^[a-z0-9-]{1,40}$`);
- that id is not in the catalog (hidden accounts are in the catalog);
- it is a real folder, not a reparse point;
- the window holds the writer lock, so no Add can be running.

Files, other names and junctions are left alone, and a junction is never followed. Without D33, an Add killed during its sign-in leaves a valid login on disk that nothing shows and nothing removes.

SPEC §5.1 says of Discover that "profile folders are never touched". That sentence stays: D33 is part of the start-up cleanup of §5.4, next to the deletion of unpromoted generations, and never touches a folder that a catalog row names.

## 2. Changes

**SPEC 5.7:**

| Clause | Decision | Change |
|---|---|---|
| §0 | — | Lists D33–D38 among the Owner decisions. |
| §5.3 Add | **D37**, **D36** | Unmatched failure text is shown as unknown with the exit code. `agy login` may open the browser itself; the dialogs warn and point to a private window; no `--no-browser`, no authorization code in the app. |
| §5.4 Re-login, new bullet | **D34** | The default login is checked at run time for Antigravity (protocol step 5), not for Codex. |
| §5.4 Re-login, start-up | **D35** | A deleted unpromoted generation's number may be given again. |
| §5.4 Re-login, new bullet | **D33** | Start-up deletion of folders left by an interrupted Add. |
| §5.5 Hide and restore | **D38** | Manage lists every catalog account with its state; default logins are not listed. |

**PLAN 5.7:**

| Item | Decision | Change |
|---|---|---|
| M5 | D33–D38 | Listed as M5 work. |
| T16 | **D34**, **D35** | `~/.codex` byte-identical on a Codex Re-login; a retry may get the same number. |
| T18 | **D38** | Manage lists every catalog account with its state. |
| T40 | **D33** | An interrupted Add's folder is deleted; a file, a name that is not an id, a junction and its target are kept. |
| T56 | **D36**, **D37** | Unknown text maps to unknown; the dialogs warn about the browser `agy` opens. |

## 3. Effect on code

None beyond this branch. Every decision is in code with these tests:

| Decision | Code | Tests |
|---|---|---|
| D33 | `Store::cleanup_orphan_profiles`, called by the engine at start-up | `t40_startup_deletes_the_unpromoted_generation`, `t47_no_other_code_path_deletes_folders` |
| D34 | `accounts::codex_relogin` | `t16_failed_relogin_keeps_the_active_generation` |
| D35 | `Store::begin_generation` | `t16_…`, `t40_…` |
| D36 | Add and Re-login dialogs in `aq-gui` | `t56_relogin_dialog_and_link_as_text`; the Owner run |
| D37 | `agy::classify_login` | `t56_agy_failure_reasons` |
| D38 | Manage window in `aq-gui` | `t18_manage_window_from_the_tab_row` |

## 4. Residual risks

- **D33:** a folder that the user put under `profiles\<provider>\` by hand, with an id-like name, is deleted at the next start. `profiles\` is owned by the app (§6.4) and user-only (D23), so this needs a deliberate act.
- **D34:** a Codex CLI that wrote outside `CODEX_HOME` during a login would not be caught at run time. The tests show the current CLI does not.
- **D36:** the user can still sign in with the wrong Google account in the tab `agy` opens. Add then binds that account (a new card, or a pointer to an existing one), and Re-login fails with "another account" and deletes `g<N+1>`. The default login is never changed (protocol step 5).
- **D37:** the failure keywords are still unseen in real `agy` output. A real failure is shown as unknown until its text becomes a fixture.

## 5. Approval

Approving A6 means approving the exact S5.7 and P5.7 below by SHA-256. It also accepts the code on this branch for D33–D38 as the approved behaviour.

| File | SHA-256 |
|---|---|
| S5.7 SPEC-AI-Quota-5.7-candidate.md | `14B1CBF30D33A5429F665FD22D40D0BACE4997FE7B68A4AC5CD83F6006488389` |
| P5.7 PLAN-AI-Quota-5.7-candidate.md | `400A2E360EB2B136F78945C33908553DE602C3B6F16124F8595F378ED49FAA42` |
