# Amendment A1 — Owner approval record

**Date** 2026-12-23 · **Approved by** the Owner, in the coordinator session · **Change note** [AMD-20261223-11](AMD-20261223-11-A1-Antigravity-Single-Account.md)

## Approval

The Owner's words: "Approve A1, keep OD-7".

| Approved file | SHA-256 (checked at approval) |
|---|---|
| `docs/review/SPEC-AI-Quota-5.2-candidate.md` | `B8B1976F7816C862E61044EE6968C4EE3F37AFDC29CBB8636BDE41DD01399A27` |
| `docs/review/PLAN-AI-Quota-5.2-candidate.md` | `676D9F2369F83998A1EDCC0D59DC5ABBE00AF2682C8A3FE31FE8F30E4F216C99` |
| `docs/adr/0007-antigravity-single-account.md`, as proposed | `14451865055624BE961D3146FDC47082F400862C93A13567E70DCE310EF564E7` |

**Effect:**
- SPEC/PLAN 5.2 replace 5.1 as the authoritative design.
- The 5.2 files are not edited after approval. Their "candidate pending" header stays as approved, and this record is the proof of approval.
- The 5.1 files stay as the approved base for rollback.
- ADR 0007 moves from *proposed* to *accepted*. Only its status line changes, so its hash changes; the new hash is recorded below.
- The Owner chose not to have an external review for A1.

## OD-7 — Antigravity wake

**Decision:** keep Antigravity wake withheld, as SPEC 5.2 §4.1 and §5.6 already state. Revisit only after Codex wake (V4) has proven the wake gate in practice. Any change would need a new amendment.

## Carried forward unchanged

- The 5.1 approval conditions: T48, T51 and T53 for storage and recovery; V3, V4, V6 and V7 for the capabilities they gate; V1, V2, V8 and V9 for release.
- OD-1 to OD-6, and D1 to D7.

The new gate V10 and test T54 are part of the approved 5.2 PLAN.

## ADR 0007 after the status change

| File | SHA-256 |
|---|---|
| `docs/adr/0007-antigravity-single-account.md` (accepted) | `7DE6CD151BC5D58B127055D85485C4CFAC4C9354417B278CB3920F96A28C45A4` |
