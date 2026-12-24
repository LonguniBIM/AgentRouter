# Amendment A7 — Owner approval record

**Date:** 2026-12-25
**Approved by:** the Owner, in the M6a session
**Change note:** [AMD-20261225-17](AMD-20261225-17-A7-M6a-Decisions.md)

## Approval

The Owner's words: "Approve A7".

| Approved file | SHA-256 (checked at approval) |
|---|---|
| `docs/review/SPEC-AI-Quota-5.8-candidate.md` | `326392CE5FC08B3590968575D100248016B7D96CF5CD4C1ADA287F8577A56435` |
| `docs/review/PLAN-AI-Quota-5.8-candidate.md` | `F7F236B541E131C9E74899315648CFC1320AAD5421D963400563F79E1540EF97` |

**Effect:**
- SPEC and PLAN 5.8 replace 5.7 as the authoritative design.
- The 5.8 files are not edited after approval. Their "candidate pending" header stays as it was approved; this record is the proof of approval.
- The 5.7 (A6), 5.6 (A5), 5.5 (A4), 5.4 (A3), 5.3 (A2), 5.2 (A1) and 5.1 files stay as approved bases for rollback.
- Q48–Q57 are decisions **D39–D48** ([M6a-owner-decisions.md](evidence/M6a-owner-decisions.md)), now in the SPEC and PLAN text.
- The merged M6a code (PR #7, `1d3591d`) is accepted as the approved behaviour for D39, D41, D43, D44 and D48.
- Work the approval opens:
  - D45: `shimWraps: true` for `codex-cli` 0.179.0;
  - D42: the app creates `admission.lock` when it opens the writer;
  - D40: the window switches, with the v0.2 window work;
  - D46: in M6b;
  - D47: in the v0.2 release.
- No ADR changes.

## Carried forward unchanged

- The 5.1 approval conditions.
- OD-1 to OD-8, and D1 to D38.
