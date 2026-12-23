# Amendment A2 — Owner approval record

**Date** 2026-12-23 · **Approved by** the Owner, in the coordinator session · **Change note** [AMD-20261223-12](AMD-20261223-12-A2-Antigravity-Verified-Isolation.md)

## Approval

The Owner's words: "Approve A2 + OD-8".

| Approved file | SHA-256 (checked at approval) |
|---|---|
| `docs/review/SPEC-AI-Quota-5.3-candidate.md` | `C8DE746658CBEC111FE84B161A0B70E21A7C4C5D458C9C9FAF37DE5E5EDAF8C6` |
| `docs/review/PLAN-AI-Quota-5.3-candidate.md` | `9F970D6B1A68943276278116A58F7A5E6C5F16A7DB3D988A6CA32CCDD5342414` |
| `docs/adr/0008-antigravity-file-token-isolation.md`, as proposed | `90239DE453023655AC17F85CDB825D658CE4F4A0FB02487D96782CE10CB36EB4` |

**Effect:**
- SPEC/PLAN 5.3 replace 5.2 as the authoritative design.
- The 5.3 files are not edited after approval; this record is the proof of approval.
- The 5.2 (A1) and 5.1 files stay as approved bases for rollback. A1's single-account behaviour remains the rule for every `agy` version that is not isolation-verified.
- ADR 0008 moves from *proposed* to *accepted*. Only its status line changes; the new hash is below.
- The Owner chose not to have an external review for A2.

## OD-8 — Antigravity wake on managed profiles

**Accepted as drafted.** Antigravity wake is allowed again under these conditions:
- opt-in per unit;
- the Gemini group only;
- managed profiles of an isolation-verified `agy` version only;
- the identity bracket around the send.

Each version stays off until V5 passes on it. OD-8 replaces OD-7.

## Carried forward unchanged

- The 5.1 approval conditions.
- OD-1 to OD-6, and D1 to D7.

V10 is PASS for `agy` 1.6.3 ([V10-result.md](evidence/V10-result.md)). Before 1.6.3 can be used with profiles, V1 fixtures for it are still required.

## ADR 0008 after the status change

| File | SHA-256 |
|---|---|
| `docs/adr/0008-antigravity-file-token-isolation.md` (accepted) | `6845C43A303E9AAB8928423838FD8F5A08262A436E32867A62DEDE693F86FEA3` |
| `docs/adr/0007-antigravity-single-account.md`. Its status line now says "accepted, amended by ADR 0008"; the hash in the A1 record was `7DE6CD15…45A4` before this change. | `CF36436D4BB6ACE188C77E614D2F759B3D07C24064DF04251238F5EE8E988D32` |
