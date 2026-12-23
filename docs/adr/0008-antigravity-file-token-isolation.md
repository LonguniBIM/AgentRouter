# ADR 0008 — Antigravity: multiple accounts through file token storage, version by version

Date: 2026-12-23 · Status: **accepted** (Owner approval of SPEC/PLAN 5.3 amendment A2, 2026-12-23; see `docs/review/AMD-20261223-12-A2-Approval.md`). Amends ADR 0007 and ADR 0005.

## Context
ADR 0007 limited Antigravity to one account. The reason was C11: `agy` 1.6.2 keeps the login in Windows Credential Manager, which every `USERPROFILE` shares.

The 4.1 tool ran `agy` with a second environment variable, `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true` (C12). V10 tested this on `agy` 1.6.3. With the variable set:
- a login under a separate `USERPROFILE` is stored as a file in that folder;
- the machine's default login stays unchanged;
- a read without the variable does not fall back to the default login;
- concurrent reads did not mix accounts.

## Decision
- Each `agy` version records `loginIsolation` in the capability matrix. Only gate V10, run by the Owner, can mark a version `verified`.
- On a verified version, managed and registered Antigravity profiles are supported again. AI Quota runs `agy` in exactly two ways:
  - **Default login:** the real `USERPROFILE`, with the variable removed.
  - **Profile run:** `USERPROFILE` = the profile, with the variable set to `true`.
- Every read is bracketed by two identity checks. A mismatch discards the result.
- Add and Re-login follow the 4.1 isolation protocol: the new profile must not be signed in yet; the default login must be unchanged afterwards; the profile's identity is bound in the catalog.
- On any version that is not verified, ADR 0007 applies unchanged: profiles are not read and lose eligibility, but nothing is deleted.
- AI Quota never reads token files and never reads or writes Credential Manager.

## Consequences
- `agy` updates itself (1.6.2 → 1.6.3 during M2). Each new version falls back to single-account behaviour until the Owner runs V10 on it.
- The token now sits as a plain file inside a user-only profile folder. Protecting it relies on the ACLs in SPEC §6.4.
- Antigravity wake on managed profiles becomes possible again after V5 on a verified version (OD-8).
- The variable is undocumented. It was found in the binary and confirmed by one Owner-run test. It may change in later `agy` versions, which is why V10 runs again for each version.
