# AMD-20261223-12 — Amendment A2: Antigravity multi-account with verified isolation (SPEC/PLAN 5.3 candidate)

**Trigger** Evidence C12 (4.1 sets `AGY_CLI_FORCE_FILE_TOKEN_STORAGE`) and V10 (PASS on `agy` 1.6.3, 23 Dec 2026). The Owner asked for this draft.
**Status** CANDIDATE, pending Owner approval. The approved SPEC/PLAN 5.2 (A1) stay authoritative and unchanged until then. No production code was changed.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.3 | [SPEC-AI-Quota-5.3-candidate.md](SPEC-AI-Quota-5.3-candidate.md) | Approved 5.2 + A2 |
| P5.3 | [PLAN-AI-Quota-5.3-candidate.md](PLAN-AI-Quota-5.3-candidate.md) | Approved 5.2 + A2 |
| ADR | [0008-antigravity-file-token-isolation.md](../adr/0008-antigravity-file-token-isolation.md) | Proposed; amends ADR 0007 and 0005 |
| Base | [SPEC 5.2](SPEC-AI-Quota-5.2-candidate.md) `B8B1976F…9A27`, [PLAN 5.2](PLAN-AI-Quota-5.2-candidate.md) `676D9F23…6C99` | Approved (A1); byte-unchanged |
| Evidence | [C11](evidence/C11-agy-profile-isolation.md), [C12](evidence/C12-agy-file-token-storage.md), [V10](evidence/V10-result.md) | |

Every changed line carries **A2**; the five sub-bullets of §3.2 Source sit under the marked A2 bullet. Most A2 lines replace an A1 line in place, so A1's single-account behaviour stays, as the rule for every version that is not isolation-verified.

## 1. Design in one paragraph

The capability matrix records `loginIsolation` for each `agy` version; only the Owner-run V10 can set it to `verified` (1.6.3 is verified; 1.6.2 is not). AI Quota runs `agy` in exactly two ways:
- **default login:** the real `USERPROFILE`, with the variable removed;
- **profile run:** `USERPROFILE` = the profile, with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true`, and only on a verified version.

Every read is bracketed by two `login --status` calls. If the identity differs between them, or from the profile's bound key, the usage result is discarded.

On a version that is not verified, nothing is run under a profile. Each profile publishes a failed attempt (`isolation_unverified`), so it goes stale, keeps its values and loses eligibility. The default login is still read, and nothing is deleted.

Add and Re-login use the 4.1 isolation protocol:
1. read the default key K0;
2. check that the new profile is not signed in yet (`PROFILE`);
3. run `login`;
4. read the profile's key K;
5. check that the default login still reports K0 (`MAIN_CHANGED`);
6. bind K to the profile.

Failure reasons follow 4.1's classifier. A verification link printed by the CLI is shown as text only; the app never opens it.

## 2. Changes

**SPEC 5.3:**

| Clause | Change |
|---|---|
| §0 | Gates: Antigravity wake and multi-account are gated per version (V5, V10). The A1 withholdings now apply only to versions that are not verified. OD-7 is replaced by OD-8. |
| Goal, F02, tab row | Many Antigravity cards on a verified version. Otherwise, one card plus a banner naming the version. |
| Out of scope | Adds reading `agy` token files. Running `agy` under another `USERPROFILE` is allowed only as a profile run (variable set, verified version). |
| §3.2 Source | The two run kinds, the fail-closed rule for unverified versions, and the identity bracket. |
| §3.2 Identity | Dedupe is restored. A profile's key is bound and never changes; the default login's card follows its current key (the A1 rule); a match gives `PRIMARY APP`. |
| §3.2 Idle | Adds what "same generation" means for a profile: the same generation and the bound key. |
| §4.1 | Antigravity units are routing-eligible only as managed profiles on a verified version. |
| §5.1–§5.4 | Register, Add and Re-login for Antigravity on verified versions, with the isolation protocol and the failure classifier. |
| §5.6 | Antigravity wake runs as a profile run, after V5, with the identity bracket: a mismatch before the send → `aborted`; after → `unknown`, and the unit is paused. |
| §6.3 | Adds an `agy` 1.6.3 row (`loginIsolation = verified`, V10). 1.6.2 is `not_isolated`. A version change takes effect at read time and fails closed. |
| §6.4 | `profiles\agy\` is restored, always with the variable. The token file is never read by the app. |

**PLAN 5.3:**

| Item | Change |
|---|---|
| M4b | Antigravity Register on verified versions. The runner enforces both run kinds and the bracket. `aq-capture --profile` sets the variable and refuses unverified versions. The exit adds T55. |
| M5 | Antigravity Add and Re-login with the protocol (+0.5 d). The exit adds T56 and one recorded Owner-run Add. |
| M6b | V5 and T35 run on 1.6.3 with a managed profile. D7 stays. |
| V1 | Adds `agy` 1.6.3 fixtures: both shapes, one profile run and one default-login run. |
| V5, V10 | V5 runs on a managed profile of a verified version. V10 is updated to the variable procedure; 1.6.3 PASS. |
| T12, T35, T44, T54 | T12, T35 and T44 are restored for verified versions. T54 is now scoped to unverified versions. |
| **T55, T56 (new)** | T55: the isolation guard and identity bracket. T56: the Add/Re-login protocol and failure-classifier fixtures. |
| Fakes | `fake-agy` models both login stores (per-profile file store with the variable; one shared store without it), configurable versions, and an identity switch between calls. |

**Unchanged:**
- Codex, storage and recovery (T48, T51, T53), freshness, ranking and routing.
- OD-1 to OD-6, D1 to D7, and the 5.1 approval conditions.

## 3. Effect on merged code

- `aq-providers`: the `agy` runner must set or remove the variable by run kind, and add the bracket. The capability matrix data file gains `loginIsolation` and a 1.6.3 entry. Until the 1.6.3 V1 fixtures exist, 1.6.3 is an unknown version: read-only, with a banner, which also fails closed for profiles.
- `aq-core`: new attempt statuses `isolation_unverified` and `identity_changed`. The §6.5 golden error and status codes get these two additions (additive), and the golden files are regenerated.
- `tools/aq-capture`: the variable is required for `--profile`.

## 4. Owner decision requested

**OD-8 — Antigravity wake on managed profiles.** A2 allows Antigravity wake again, on the same terms as approved in 5.1:
- opt-in per unit;
- the Gemini group only;
- after V5 on that version.

It adds the identity bracket around the send. This replaces OD-7, which was decided for the single-account design.

**Recommendation:** accept OD-8 as drafted. The wake stays off until V5 passes on 1.6.3.

The alternative is to keep Antigravity wake withheld (OD-7) and delete the A2 text in §5.6 and M6b. Everything else in A2 stays.

## 5. Residual risks

- The variable is undocumented. V10 is one run on one machine, for 1.6.3 only. A later `agy` version may change it, so each version must pass V10 again; until it does, it falls back to single-account.
- `agy` updates itself. After an update, profiles stop being read until the Owner runs V10. The banner names the reason.
- The token is a plain file inside a profile folder. User-only ACLs (§6.4) are the only protection.

## 6. Approval

Approving A2 means:
- approving the exact S5.3 and P5.3 by SHA-256;
- moving ADR 0008 to accepted;
- deciding OD-8.

| File | SHA-256 |
|---|---|
| S5.3 SPEC-AI-Quota-5.3-candidate.md | `C8DE746658CBEC111FE84B161A0B70E21A7C4C5D458C9C9FAF37DE5E5EDAF8C6` |
| P5.3 PLAN-AI-Quota-5.3-candidate.md | `9F970D6B1A68943276278116A58F7A5E6C5F16A7DB3D988A6CA32CCDD5342414` |
| ADR 0008 | `90239DE453023655AC17F85CDB825D658CE4F4A0FB02487D96782CE10CB36EB4` |
