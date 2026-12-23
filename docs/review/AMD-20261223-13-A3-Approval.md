# Amendment A3 — Owner approval record

**Date:** 2026-12-23
**Approved by:** the Owner, in the M3 session
**Change note:** [AMD-20261223-13](AMD-20261223-13-A3-Store-Decisions.md)

## Approval

The Owner's words: "Duyệt A3" (Vietnamese for "Approve A3").

| Approved file | SHA-256 (checked at approval) |
|---|---|
| `docs/review/SPEC-AI-Quota-5.4-candidate.md` | `D74A91C4341F5675D324C3CA57B75708166B1900BAA35001361264E5CB525897` |
| `docs/review/PLAN-AI-Quota-5.4-candidate.md` | `90D881030834F2166EBE01F0A549283936C0AF6D4050B1ECC41B3B52ED891F5D` |

**Effect:**
- SPEC and PLAN 5.4 replace 5.3 as the authoritative design.
- The 5.4 files are not edited after approval. Their "candidate pending" header stays as approved, and this record is the proof of approval.
- The 5.3 (A2), 5.2 (A1) and 5.1 files stay as approved bases for rollback.
- Decisions D8–D12 ([M3-owner-decisions.md](evidence/M3-owner-decisions.md)) are now part of the design.
- The `aq-core` change in the change note §3 is authorized: `Coordinator::hide` no longer increments the revision, and T38a follows A3.
- No ADR changes.
- The Owner chose not to have an external review for A3.

## Carried forward unchanged

- The 5.1 approval conditions.
- OD-1 to OD-8, and D1 to D7.
