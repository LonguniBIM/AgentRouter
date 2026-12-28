# AMD-20261228-29 — Amendment A13: the text for an account to verify (SPEC/PLAN 5.14 candidate)

**Trigger:** Q89 ([V022-patch-report.md](evidence/V022-patch-report.md)). The Owner asked on 2026-12-28 to settle it before the release of v0.2.4.

**Status:** CANDIDATE, pending Owner approval. SPEC and PLAN 5.13 (A12) stay authoritative and unchanged until then.

## 1. The problem

Since v0.2.2 a card says "Not read: Google asks you to verify this account" when Google refuses the quota for that reason. The SPEC does not list this text, and does not say whether `aq read` should name the reason too.

## 2. Proposed decision

**D83.** The SPEC takes over what the program does since v0.2.2. The text is display only; the published `attemptStatus` stays `error`.

| Alternative | Why not now |
|---|---|
| A new `attemptStatus` value `verification_required` | `aq read` could name the reason, and it would survive a restart of the window. But it changes a published contract: programs of 0.2.1 to 0.2.3, which can be used on the same state, and scripts do not know the value. Nobody has asked for it. |
| Keep 5.13 | The program shows a text that the SPEC does not have. |

## 3. Changes

SPEC: the title, the header and the row of Owner decisions change, and §3.2 gets one item. PLAN: the title and the header change, and T64 is added. No program change, and no change to the state schema, the journal format or an ADR.

## 4. Residual risk

What the real `agy` prints in this case was never captured. If it prints none of the known phrases, the card says "Read failed: CLI error", as before v0.2.2.

## 5. Approval

Approving A13 means approving D83 and these exact files by SHA-256.

| File | SHA-256 |
|---|---|
| SPEC-AI-Quota-5.14-candidate.md | `519EF91CD5771324582B5FBE6A63FF6132F31A8A2B8E0A19F97F3B649525D597` |
| PLAN-AI-Quota-5.14-candidate.md | `E9E973DC3DF073BB06393591EC602EA6107B5E0E4941ECCD38EB216E86A6E6D9` |
