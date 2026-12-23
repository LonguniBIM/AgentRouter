# ADR 0007 — Antigravity: one account, the machine's default login

Date: 2026-12-23 · Status: **accepted, amended by ADR 0008** (Owner approval of SPEC/PLAN 5.2 amendment A1, 2026-12-23; see `docs/review/AMD-20261223-11-A1-Approval.md`). Amends ADR 0005.

## Context
SPEC 5.1 assumed that each Antigravity account could live in its own `USERPROFILE` folder. M2 tested this on the Owner's machine (evidence C11), with this result:
- `agy` 1.6.2 stores its OAuth token in Windows Credential Manager, as the generic credential `gemini:antigravity-unified`.
- That store belongs to the Windows user, not to the `USERPROFILE` folder.
- Signing in with a different `USERPROFILE` therefore replaced the machine's default Antigravity login. A read under any `USERPROFILE` returns whichever account signed in last.

## Decision
- AI Quota shows a single Antigravity card: the account signed in to the default login. It reads it with the real `USERPROFILE` and never writes anything.
- There are no managed or registered Antigravity profiles, and no Antigravity Add, Register or Re-login.
- Antigravity wake is withheld, because no Antigravity unit can be routing-eligible.
- When the user switches accounts in the Antigravity app, the card follows the new account. Stored rows of the previous account are kept, and no decision mixes reads from two accounts.
- A disabled quota bucket is never treated as idle (D7).

## Rejected
- **Swapping the credential in Credential Manager.** It writes the Antigravity login store, which is out of scope. It risks breaking the user's main login, and it races with the running app.
- **One Windows user per account.** The app would have to store Windows passwords, and the setup is heavy.

## Consequences
- Rotating between Antigravity accounts remains a manual step in the Antigravity app, as ADR 0005 already says.
- The `RECOMMENDED` badge and the runway still apply to the groups of the one card.
- Multi-account support can return only through a later amendment, after gate V10 shows that a specific `agy` version isolates logins per `USERPROFILE`.
- Codex is unaffected.
