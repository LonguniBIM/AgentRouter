# AMD-20261228-28 — Amendment A12: following Codex Desktop (SPEC/PLAN 5.13 candidate)

**Trigger:** Q91 ([V023-patch-report.md](evidence/V023-patch-report.md)). The Owner asked for this proposal on 2026-12-28. Reading the code for it raised Q92 and Q93.

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.12 (A11) stay authoritative and unchanged until then. Nothing is built.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.13 | [SPEC-AI-Quota-5.13-candidate.md](SPEC-AI-Quota-5.13-candidate.md) | Approved 5.12 + A12 |
| P5.13 | [PLAN-AI-Quota-5.13-candidate.md](PLAN-AI-Quota-5.13-candidate.md) | Approved 5.12 + A12 |
| Base | [SPEC 5.12](SPEC-AI-Quota-5.12-candidate.md) `ED333A45…EC88`, [PLAN 5.12](PLAN-AI-Quota-5.12-candidate.md) `219108E1…2FE5` | Approved (A11); byte-unchanged |

Every changed or added line names A12. SPEC: 5 lines change, including the title and the header, and 2 are added. PLAN: 2 lines change (the title and the header) and 2 are added. No ADR changes.

## 1. The problem

The folder of a Microsoft Store package has its version in its name. When the Store updates Codex Desktop:

1. **Q91.** The path stored at shim enable is gone. Every `codex` through the shim prints one `aq: ` line and exits 127.
2. **Q92.** A running AI Quota window looked for `codex` once, when it started. It can no longer read any Codex account until it is restarted.
3. **Q93.** Turning the shim on again works only if the new version is in the matrix. `enable` refuses any other version, and a Store update is usually a new version. The only way out is then to leave the shim off until the next AI Quota release.

The classic Codex Desktop does not have this problem: it updates in place, and a new version passes through the shim unchanged. These three points come from reading the code; for point 3 there is also a test (`t41_enable_prefers_the_desktop_bundle_and_checks_the_matrix`). No real Store update was observed. On the Owner's PC AI Quota uses the classic one (0.179.0), so nothing is broken there today. It would be if the classic one were uninstalled.

## 2. Proposed decisions

| Id | Question | Proposal |
|---|---|---|
| **D80** | Q91 | If the stored path was a Codex Desktop path and is gone, use the Codex Desktop that is installed now. The shim does this itself at each launch and writes nothing. |
| **D81** | Q92 | A running window does the same before each refresh and each wake. |
| **D82** | Q93 | `enable` keeps refusing a version that is not in the matrix, and its message says that Codex works without the shim. |

**With D80, after a Store update to a version that is not in the matrix,** `codex` goes on working with your default login. It is not routed, and that version is not woken, until AI Quota has checked it. This is what the classic Codex Desktop does today.

**With a version that is in the matrix,** routing resumes after the window's next read.

## 3. Alternatives for D80

| Option | Why not |
|---|---|
| The window writes the new path to `settings.json` (as Q91 first asked) | `codex` stays broken until the window is opened. It adds a second writer of a value that belongs to shim enable. |
| Keep 5.12 | `codex` breaks at each Store update, and often cannot be repaired by the user (Q93). |
| Always use the newest bundle, even while the stored path exists | It changes the program while nothing is wrong, and costs a search at each launch. |

## 4. Changes

| Clause | Decision | Change |
|---|---|---|
| SPEC §0 | D80–D82 | Listed with the Owner decisions. |
| SPEC §4.3 | D81 | A running window finds the new binary itself; the binary does not change during an idle check or a wake. |
| SPEC §5.7 item 7 | D80 | What a desktop path is, when it is replaced and by what; the publisher and folder check. |
| SPEC §6.3 | — | The row of codex 0.180.0-alpha.5.1, as shipped in v0.2.3. |
| SPEC §6.5 | D80, D82 | What `aq shim status` and `enable` say. |
| PLAN M6c, T63 | D80–D82 | A new milestone for v0.2.4 (1 day, an estimate) and its test. |

Unchanged: the admission contract, the matrix rules, the state schema, the journal format and the PATH entry.

## 5. Residual risks

- **The shim can run a program that you did not see at enable.** It is limited to the classic path and to packages of OpenAI's publisher id. The search reads the registry of your Windows user; a program that can change it can also change `settings.json` today, so this gives it nothing new.
- **During a Store update** neither folder may exist for a moment. `codex` then exits 127, as now.
- **The publisher id is fixed in the program.** If OpenAI changes it, the Store package is no longer followed, and the behaviour is that of 5.12. The id was read from the package installed on the Owner's PC.
- **A real Store update cannot be produced on demand.** T63 uses fake packages. The first real update is to be recorded as evidence when it happens.

## 6. Not in this amendment

- **Q89** (the card text "Google asks you to verify this account") is still open. It can go into A12 or into a later amendment.
- A more tolerant check of new Codex versions. Each version still needs its gates.

## 7. Approval

Approving A12 means approving D80–D82 and the exact files below by SHA-256. It starts M6c on a branch. A push, a PR and the release of v0.2.4 each need a separate yes.

| File | SHA-256 |
|---|---|
| S5.13 SPEC-AI-Quota-5.13-candidate.md | `5FD3262B87F70A2EA23BB0C3F389DDA4416215372BD1372BD83211B1717B9C62` |
| P5.13 PLAN-AI-Quota-5.13-candidate.md | `0B942B01D976D24C102BE090E8791603FBF4C07A82D2002711288D3B29BD96F6` |
