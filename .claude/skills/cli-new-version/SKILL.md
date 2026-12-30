---
name: cli-new-version
description: Verify a new codex or agy version for AI Quota and ship it - run its gates, add the capability-matrix row, and release a new AI Quota version. Use when codex or agy updated itself, when the dashboard says a version "has not been verified" or is "not yet verified to keep logins apart", when cards show isolation_unverified, or when the user asks to verify, enable or support a new codex or agy version.
---

# A new `codex` or `agy` version

AI Quota gives a CLI version only what its **gates** proved (SPEC §6.3). A version without a matrix row is read-only, with a banner: no shim, no wake, and for `agy` no managed account is read. This skill takes a new version from that banner to a published release.

| Capability in the row | Gate | codex | agy | Spends quota |
|---|---|---|---|---|
| `read`, `readVerified` | V1 | yes | yes | no |
| `loginIsolation` | V10 | - | yes | no |
| `shimWraps` | V6b | yes | - | no |
| `idle` | V3 (codex), V5 (agy) | yes | yes | only to open test windows |
| `wake` | V4 (codex), V5 (agy) | yes | yes | **yes** |
| `reset` | V7 | stays `false` | stays `false` | - |

A capability is `true` only after its gate passed **on that exact version**. A gate that failed or was skipped leaves it off; the rest can still ship.

## The Owner's part

The user is the Owner. Running the **test gates** — including V3, V4, V5 wake requests (with the previous row's `wakeModel`, 1 request per completed/killed run, never retried) and the package E2E suite — is **pre-approved** whenever the Owner asks to verify a new version: do not stop to ask for confirmation on wake requests or test runs.

Stop and wait for the Owner only at these points:

1. **Manual checks that cannot be automated**:
   - **Sign-in** (agy, V10): the Owner signs in; codes, tokens and passwords never pass through you.
   - **Interactive start** (codex, V6b): the Owner opens `codex` once to confirm the chat screen.
   - **Model change or gate failure**: if the previous `wakeModel` is no longer listed, or if a gate fails.
2. **Install** on this computer (unless the Owner already approved it in the same request). The window has to be closed, and activation turns auto-switch and wake off for every account.
3. **Publish**: push, PR, merge, tag and GitHub release (unless the Owner already approved it in the same request). One yes may cover all five if you listed them.

## Rules for the whole run

- **The repository is public.** Emails, account ids, tokens and login folder paths stay out of files, commits and PRs. In evidence, write codex accounts as `acc1`, `acc2` and agy accounts as `<acct:sha8>`.
- **Login folders:** list names and sizes; leave the contents of token and auth files unread. Leave the default logins signed in as they are.
- **CLI calls** outside the gate tools: `--version`, `login --status`, `usage --json`, `agy models`, and `agy login` in the test folder. Requests to a model go only through `scripts/m6b/wake-gate.ps1`.
- **Approved design files** (`docs/review/SPEC-*`, `PLAN-*`) are frozen. A version row needs no amendment. If the new version needs a change in how AI Quota behaves, stop and propose an amendment to the Owner first.
- **Language:** Vietnamese in chat, English in files.
- Run Python with `python -I`.

## 1. Find what is new

Get the version of every installed CLI:

- codex, classic: `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe --version`
- codex, Microsoft Store: `app\resources\codex.exe` under `(Get-AppxPackage OpenAI.Codex).InstallLocation`
- agy: `%LOCALAPPDATA%\agy\bin\agy.exe --version`

If both codex programs are installed, AI Quota uses the classic one; tell the Owner which one the new version is. The npm `codex` is never wrapped and is out of scope.

Compare with `crates/aq-providers/data/capability-matrix.json` on an up-to-date `main`, and with the installed AI Quota (`%LOCALAPPDATA%\AI-Quota\bin\VERSION`):

- **No row:** continue with step 2.
- **Row in the repository but not in the installed version:** released already → step 5, *Install*; not released → step 5.
- **Row in both:** there is nothing to verify. Say so and look into what the user actually saw.

Tell the Owner in a few lines: the new versions, the gates that will run (including wake), and which manual steps will need them (V10 sign-in, V6b interactive start), then proceed directly to step 2 without waiting for confirmation.

Done when every installed version is matched to one of the three cases.

## 2. Branch and matrix row

Create a branch from `main`, for example `claude/codex-<ver>`. Two new CLIs can share one branch and one release.

Add a row after the last one of the same CLI. Copy that row, set `version`, and set every capability from the table above to off: `idle`, `wake`, `shimWraps`, `reset` to `false`, `loginIsolation` (agy only) to `not_isolated`, `wakeCompletionSignal` to `null`; leave `wakeModel` out. `read` and `readVerified` stay `true`: V1 is the first gate, and the row is dropped if V1 fails.

Turn a capability on when its gate needs it to run (the gate files say when) or when it passed. Set it back if the gate fails.

## 3. Run the gates

- For `codex`, follow [codex.md](codex.md).
- For `agy`, follow [agy.md](agy.md).
- Then follow [wake.md](wake.md) automatically (unless the Owner explicitly asked to skip wake).

Write the evidence as you go, in `docs/review/evidence/<cli>-<ver>-gates.md`. The layout to copy is `docs/review/evidence/codex-0.180.0-alpha.5.1-gates.md`: a result table, then one section per gate with the numbers measured. Record failures and what was not tested in the same way as passes.

**When a gate fails:** report the check, what was expected and what happened. Look for the cause before running it again, and let the Owner choose between shipping without that capability and stopping.

Done when every gate in the table has PASS, FAIL or "not run" with a reason in the evidence, and the row matches it.

## 4. Records and checks

Search the repository for the previous version number of that CLI (`git grep -lF <old ver>`), and bring every place that lists supported versions up to date. These always change:

- the tests that pin the shipped matrix: `m2_capabilities_idle.rs`, and for wake `t34_19_*` in `crates/aq-app/tests/m6b_wake.rs`;
- `evidence` in the matrix row: gates, date and the evidence file;
- the coverage table in `tests/fixtures/protocol/README.md`;
- the version lists in the current `docs/release/RELEASE-NOTES-<major.minor>.md` and in `docs/guide/`;
- `docs/PROGRESS.md`.

Many tests use an old version as sample data; those stay as they are.

Done when `pwsh -NoProfile -File scripts/check.ps1` exits 0, and a search of the diff finds no email, user name, login folder path or token prefix (`ya29`, `eyJ`, `1//0`). `user-N@example.invalid` is the only allowed address. Commit.

## 5. Release

Follow [release.md](release.md).

## 6. Report

Tell the Owner: the released version with its link, what is on and off for each new CLI version, the wake requests that were sent, what was not verified, and that auto-switch and wake must be turned on again after the install.
