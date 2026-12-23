# AMD-20261223-13 — Amendment A3: store decisions from M3 (SPEC/PLAN 5.4 candidate)

**Trigger:** while implementing M3, the Owner took decisions D8–D12 (recorded in [M3-owner-decisions.md](evidence/M3-owner-decisions.md)). Four of them (D8–D11) depart from the text of SPEC 5.3, and the fifth (D12) narrows a rule the text left open. The Owner asked for this draft.

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.3 (A2) stay authoritative and unchanged until then. The M3 store code already follows A3; it is uncommitted.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.4 | [SPEC-AI-Quota-5.4-candidate.md](SPEC-AI-Quota-5.4-candidate.md) | Approved 5.3 + A3 |
| P5.4 | [PLAN-AI-Quota-5.4-candidate.md](PLAN-AI-Quota-5.4-candidate.md) | Approved 5.3 + A3 |
| Base | [SPEC 5.3](SPEC-AI-Quota-5.3-candidate.md) `C8DE7466…F8C6`, [PLAN 5.3](PLAN-AI-Quota-5.3-candidate.md) `9F970D6B…2414` | Approved (A2); byte-unchanged |
| Evidence | [M3-owner-decisions.md](evidence/M3-owner-decisions.md), [M3-store-report.md](evidence/M3-store-report.md) | |

Every changed line carries **A3**. Every other line is byte-identical to 5.3.
- SPEC: 10 lines change, the header and §0 included.
- PLAN: 4 lines change, the header included.

No ADR changes.

## 1. Design in one paragraph

These are store-level refinements found while building recovery and activation. Each closes a gap in the 5.3 text, or a case where following it literally loses information or creates a window of risk:
- **D8:** hide and rename no longer stale the whole board.
- **D9:** recovery never points an account at another id's login generation.
- **D10:** incomplete history no longer erases a gate's specific suspend reason.
- **D11:** activation no longer leaves a moment with no `bin\`.
- **D12:** the `recovery_*` suspend reasons can only be set during recovery.

Codex and Antigravity reading, ranking, routing, wake, reset and the shim contract do not change.

## 2. Changes

**SPEC 5.4:**

| Clause | Decision | Change |
|---|---|---|
| §0 | — | Lists D8–D12 among the Owner decisions. |
| §5 Hide and restore (item 5) | **D8** | The hidden flag persists, but `catalog.revision` no longer increments. Every rule that excludes a hidden account already checks the flag itself: the §3.4 table, §4.1 routing-eligible, and the §4.3 shim checks and decision table row 1. |
| §6.2 Revision guard | **D8** | Display changes are not catalog changes: nickname, hide or restore, order. A result for a unit hidden since the request started is discarded by the hidden flag, and the unit is not re-queued. Re-login, add, remove and recovery still increment the revision. |
| §5.6 G9 | **D12** | G9 is allowed only while `meta.recovery_state = 'recovering'`. Normal operation can no longer set a `recovery_*` reason. |
| §6.7 activation step 7 | **D11** | `bin\` is a directory junction to `versions\<x.y.z>\`. When it already is one, its target is rewritten in place with one reparse-point write, so `bin\` never disappears. On first activation, or when `bin\` is an older plain directory, the old path is used: a temporary name, then the old `bin\` renamed aside. A restart completes either path. The 5.3 text ("rename it over the old one") is not possible on Windows: a directory cannot be renamed over another. |
| §6.7 merge, Accounts | **D9** | Generations leave the remap list. |
| §6.7 merge, Generations | **D9** | The generation rows of a remapped id are removed, and their directories stay on disk, unreferenced. `activeGeneration` is taken only from the account's own id: the highest promoted generation whose directory exists under that id, or else that id's highest promoted generation. Its missing directory makes the next read report "not signed in", so the user re-logs in. Under 5.3, re-keyed generations could select `g<N>` of the dropped id, whose directory does not exist under the kept id. |
| §6.7 Completeness | **D10** | Only gates that are not already `suspended` become `recovery_incomplete`. A gate already suspended keeps its reason (`unresolved_outcome`, `recovery_in_flight`, …). This makes T51(b) "the same NORMALIZE results as (a)" hold literally. |

**PLAN 5.4:**

| Item | Change |
|---|---|
| Header | A3 changes one M1 expectation (T38a) and two T51 expectations. M3 code already follows A3. |
| T38a | Hide: the late result is discarded by the hidden flag, the revision is unchanged, and the unit is not re-queued. The re-login expectation is unchanged. |
| T51 (a10) | Every reference is remapped except generations; `activeGeneration` comes from the kept id only. |
| T51 completeness | Only gates that are not already suspended become `recovery_incomplete`; the others keep their reason. |

**Unchanged:**
- Freshness rule 4 (§3.5): it still compares `catalogRevision`; only what increments it changes.
- The shim contract and T46.
- Every other merge and NORMALIZE rule.
- T48 and T53.
- OD-1 to OD-8, D1 to D7, and the earlier approval conditions.

## 3. Effect on merged code

- **`aq-store` (M3, uncommitted):** it already follows A3.
  - D8: `Store::set_hidden` and `set_nickname`.
  - D9: `recovery::merge` and `set_active_generations`.
  - D10: `recovery::apply_incomplete`.
  - D11: `activation::switch_bin` and `junction::retarget`.
  - D12: the `wake_gate_transition` trigger.

  `scripts/check.ps1` exits 0 with 134 tests passing.
- **`aq-core` (M1, committed `b51bce1`): must change after approval.**
  - `Coordinator::hide` still increments the in-memory revision, and `t38a_hide_or_relogin_during_in_flight_read` expects `Applied::DiscardedRevision` for a hidden unit.
  - Under A3, `hide` must leave the revision unchanged and discard a late result through the hidden flag, and the test must expect that.
  - Until this is done, the coordinator's revision drifts from `catalog.revision` after a hide. M4 wiring must not start before it is fixed. It is a small change; the golden files are not affected.
- **Existing data roots:** none in use yet.
  - The first activation under A3 still handles a plain `bin\` directory.
  - Nothing migrates in `state.db`; the schema stays 1.0.

## 4. Residual risks

- **D8:** a consumer that cached a unit while it was visible will not see a revision change when the unit is hidden. Every consumer in this design re-checks `hidden` directly (§4.1, §4.3), so this is covered. A future consumer must do the same.
- **D9:** after a merge that drops an id, the kept account may need a re-login it would not have needed under 5.3. That is the intended trade: a re-login is visible and safe; a wrong profile is neither.
- **D11:** the in-place rewrite relies on `FSCTL_SET_REPARSE_POINT` replacing the existing mount-point data of the same tag. T48 tests this on NTFS on this machine. Other file systems for `%LOCALAPPDATA%` are not covered.

## 5. Approval

Approving A3 means approving the exact S5.4 and P5.4 below by SHA-256. It also authorizes the `aq-core` change in §3.

| File | SHA-256 |
|---|---|
| S5.4 SPEC-AI-Quota-5.4-candidate.md | `D74A91C4341F5675D324C3CA57B75708166B1900BAA35001361264E5CB525897` |
| P5.4 PLAN-AI-Quota-5.4-candidate.md | `90D881030834F2166EBE01F0A549283936C0AF6D4050B1ECC41B3B52ED891F5D` |
