# Amendment A8 — Owner approval record

**Date:** 2026-12-25
**Approved by:** the Owner, in the M6b session
**Change note:** [AMD-20261225-18](AMD-20261225-18-A8-M6b-Decisions.md)

## Approval

The Owner's words: "Approve A8".

| Approved file | SHA-256 (checked at approval) |
|---|---|
| `docs/review/SPEC-AI-Quota-5.9-candidate.md` | `A66BF15CCFED8F2D7B8DD2D8889DB466ACB120DA6F5B76D11D965373954670FE` |
| `docs/review/PLAN-AI-Quota-5.9-candidate.md` | `2D6D1A1B74C0EF98006D192E6E2ECDE2000EA7896B8C980932953AB318813A66` |

**Effect:**
- SPEC and PLAN 5.9 replace 5.8 as the authoritative design.
- The 5.9 files are not edited after approval. Their "candidate pending" header stays as it was approved; this record is the proof of approval.
- The 5.8 (A7) and earlier files stay as approved bases for rollback.
- Q58–Q68 are decisions **D49–D59** ([M6b-owner-decisions.md](evidence/M6b-owner-decisions.md)), now in the SPEC and PLAN text.
- The M6b code (`f516f82`) is accepted as the approved behaviour for D49–D56, D58 and D59.
- Work that stays open:
  - D55: the note in the v0.2 release notes;
  - D56: the auto-refresh text, with the auto-switch item of D40;
  - D57: decided by V5.
- No ADR changes.

**Not covered.** This approval does not turn wake on, and it is not the Owner's yes for V4 or V5. Those send real requests and need a separate yes in the session that runs them.

## Carried forward unchanged

- The 5.1 approval conditions.
- OD-1 to OD-8, and D1 to D48.
