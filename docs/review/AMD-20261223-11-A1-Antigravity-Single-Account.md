# AMD-20261223-11 — Amendment A1: Antigravity single-account (SPEC/PLAN 5.2 candidate)

**Task** TP-20261222-02 follow-up · **Trigger** M2 evidence C11 and Owner decisions D3, D6 and D7 (23 Dec 2026)
**Status** CANDIDATE, pending Owner approval. The approved SPEC/PLAN 5.1 stay authoritative and unchanged until then. No production code was changed for this amendment.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.2 | [SPEC-AI-Quota-5.2-candidate.md](SPEC-AI-Quota-5.2-candidate.md) | Approved 5.1 plus the A1 changes |
| P5.2 | [PLAN-AI-Quota-5.2-candidate.md](PLAN-AI-Quota-5.2-candidate.md) | Approved 5.1 plus the A1 changes |
| ADR | [0007-antigravity-single-account.md](../adr/0007-antigravity-single-account.md) | Proposed; amends ADR 0005 |
| Base | [SPEC 5.1](SPEC-AI-Quota-5.1-candidate.md) `A47813AF…36DD`, [PLAN 5.1](PLAN-AI-Quota-5.1-candidate.md) `0C36DA7D…F150` | Approved in round 7; byte-unchanged |
| Evidence | [C11](evidence/C11-agy-profile-isolation.md), [M2-owner-decisions.md](evidence/M2-owner-decisions.md) | |

Every changed line carries **A1**. A diff against the base shows only these lines: 26 SPEC lines (one of them the blank line before a new paragraph) and 13 PLAN lines, including the two headers. All other text is byte-identical to 5.1. Every test ID is defined, and no email appears.

## 1. Why

C11: `agy` 1.6.2 keeps its OAuth token in Windows Credential Manager (`gemini:antigravity-unified`). That store is per Windows user, so a separate `USERPROFILE` cannot isolate a login. SPEC 5.1 relied on that isolation in three places:
- §3.2 Source;
- §5 Register, Add and Re-login;
- §6.4 `profiles\agy`.

Under 5.1, several Antigravity accounts cannot coexist on one Windows user. Every managed read would return whichever account signed in last.

## 2. Changes

**SPEC 5.2**

| Clause | Change |
|---|---|
| §0 | Gates: Antigravity wake is withheld (V5 kept for later), and new gate V10 is added. D3, D6 and D7 are listed as Owner decisions. "Withheld" now includes all Antigravity wake and Antigravity Add, Register and Re-login. |
| Goal, F02, tab row | One Antigravity card, for the default login. The Antigravity tab shows only Refresh. |
| Out of scope | No writes to Credential Manager. No managed or registered Antigravity profiles. `agy` is never run with any `USERPROFILE` other than the real one. |
| §3.2 Source | `agy` is always read with the real `USERPROFILE`. The C11 mechanism is stated. AI Quota never runs `agy login`. |
| §3.2 Identity | The card follows the current read's key. On a key change, the old card leaves the board, its rows are kept, and no decision combines reads of two keys. |
| §3.2 Idle | "Same generation" means the same key on both reads. **D7:** a disabled bucket is shown with a note and is never idle. |
| §4.1 | No managed Antigravity profile exists, so no Antigravity unit is routing-eligible and Antigravity wake cannot be offered. |
| §5.1–§5.4 | The Antigravity Desktop card is the only Antigravity card. Register, Add and Re-login are Codex only. |
| §5.6 | The Antigravity wake command is marked withheld. |
| §6.3 | The `agy` 1.6.1 row is removed (D3). `agy` 1.6.2: wake is withheld. New field `loginIsolation`: `not_isolated` by default, settable to `verified` only by V10, and unused in 5.2. |
| §6.4 | No `profiles\agy\`. |

**PLAN 5.2**

| Item | Change |
|---|---|
| M4b | Register is Codex only. The exit adds T54. |
| M5 | Codex only. |
| M6b | V5 and T35 are deferred. D7 is implemented here: the adapter keeps the flag, the card shows the note, and T27 checks it. |
| V1 | Notes that `agy` 1.6.1 was dropped (V1 already passed under 5.1). |
| V5 | Deferred. |
| **V10 (new)** | An Owner-run login-isolation check, per new `agy` version, using the C11 procedure. It is the only way to set `loginIsolation = verified`. |
| T12 | Kept as an adapter-logic test. |
| T27 | Two cases added: a disabled bucket (never idle) and a key change between reads (no decision). |
| T35 | Deferred. |
| T44 | No `agy` folders are registered. |
| **T54 (new)** | Account switch A → B; Antigravity tab controls; every `agy` child runs with the real `USERPROFILE`; the app never runs `agy login`. |

**Not changed:**
- Codex, in every clause.
- Storage, recovery and DR-010 (T48, T51, T53).
- Freshness, ranking and routing rules, which apply unchanged to the one Antigravity source.
- OD-1 to OD-6, D1, D2, D4, D5, Q1–Q11 (Q9 is tightened by D7) and the approval conditions.
- V9 keeps its 8-profile Antigravity load. That is now a stricter-than-needed stress setting, so no change is required.

## 3. Effect on code already merged (M1, M2)

These are implementation notes, not part of this design change:
- `aq-core`'s Antigravity grouping and dedupe stay correct for one source. T01, T02 and T12 remain valid logic tests. No removal is needed.
- `aq-providers` still accepts a `USERPROFILE` per read. M4b must pass only the real one (T54).
- `tools/aq-capture agy --profile <dir>` is a dev tool that sets another `USERPROFILE`. That is exactly what replaced the default login in C11. In M4b, either make it refuse `--profile` for `agy`, or have it print a warning and require `--i-understand-this-replaces-the-default-login`.
- D7 (keep the `disabled` flag; never idle) lands in M6b, as stated in P5.2.

## 4. Owner decision requested with this amendment

**OD-7 — Antigravity wake under single-account.** S5.2 withholds it, following D6's "read-only".

The alternative is to allow opt-in wake on the default-login Antigravity unit, under these conditions:
- the identity is checked immediately before and after the send;
- the request is aborted if the key changed;
- the Gemini group only;
- V5 is still required.

The alternative would bring back a wake feature for the one account. In exchange, it adds a quota-using request on the user's main Antigravity login, which the user may be using in the app at that moment.

**Recommendation:** keep wake withheld, as drafted. Revisit after the Codex wake (V4) has proven the gate in practice.

## 5. Approval

Approving A1 means approving the exact S5.2/P5.2 by SHA-256, with ADR 0007 changing from proposed to accepted. The Owner may ask for an external bounded review first. Until approval, M3 and M4 (Codex parts) proceed under 5.1, which A1 does not change. M5 and the Antigravity parts of M4b wait.

| File | SHA-256 |
|---|---|
| S5.2 SPEC-AI-Quota-5.2-candidate.md | `B8B1976F7816C862E61044EE6968C4EE3F37AFDC29CBB8636BDE41DD01399A27` |
| P5.2 PLAN-AI-Quota-5.2-candidate.md | `676D9F2369F83998A1EDCC0D59DC5ABBE00AF2682C8A3FE31FE8F30E4F216C99` |
| ADR 0007 | `14451865055624BE961D3146FDC47082F400862C93A13567E70DCE310EF564E7` |
