# AMD-20261229-30 — Amendment A14: the shim and the background server of codex (SPEC/PLAN 5.15 candidate)

**Trigger:** Q94. On 2026-12-29 the Owner reported that `codex` in a terminal ends with an error when AI Quota routes it to a managed account. The Owner asked for this proposal on the same day.

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.14 (A13) stay authoritative and unchanged until then. Nothing is built.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.15 | [SPEC-AI-Quota-5.15-candidate.md](SPEC-AI-Quota-5.15-candidate.md) | Approved 5.14 + A14 |
| P5.15 | [PLAN-AI-Quota-5.15-candidate.md](PLAN-AI-Quota-5.15-candidate.md) | Approved 5.14 + A14 |
| Base | [SPEC 5.14](SPEC-AI-Quota-5.14-candidate.md) `519EF91C…D597`, [PLAN 5.14](PLAN-AI-Quota-5.14-candidate.md) `E9E973DC…E6D9` | Approved (A13); byte-unchanged |

Every changed or added line names A14. SPEC: 3 lines change, including the title and the header, and 1 is added. PLAN: 3 lines change, including the title and the header, and 2 are added. No ADR changes.

## 1. The problem

`codex` without a subcommand starts a shared background server (the app-server daemon) and connects to it through a socket file in `CODEX_HOME`. The path of that file has a length limit, `SUN_LEN`. In a managed login folder the path is too long, so `codex` prints "app server did not become ready" and exits.

Measured on the Owner's PC with the real `codex` 0.179.0:

| Folder | Length of the socket path | Result |
|---|---|---|
| Temporary folder | 107 | The server starts |
| Temporary folders | 108, 109 | "path must be shorter than SUN_LEN", exit 1 |
| `codex-acc1` to `codex-acc4`, `g1` | 109 | The Owner's error (`codex-acc4`) |
| An account with a random id (from v0.2.1), `g1` | 126 | Too long |
| `~/.codex` | 64 | Fine: your own login is not affected |

With a random id the path is too long for every Windows user name. The limit counts bytes, so a user name with accents makes it longer still.

The gates did not find this. V6b used the real `codex` only for commands that do not start the server, and the forwarding tests use `fake-codex`.

## 2. Proposed decision

| Id | Question | Proposal |
|---|---|---|
| **D84** | Q94 | When the shim or `aq run codex` routes to a managed account, it puts `--disable daemon_auto_start` before your arguments. `codex` then works in its own process. |

**What you notice:** `codex` starts as it did before the server existed. Routed `codex` windows do not share one server. `codex` with your own login (pass-through) is not changed.

**Why always, and not only when the path is too long:**
- The behaviour is then the same on every PC and for every account.
- A server that goes on running after `codex` ends can keep files of the login folder open. The lease of §4.3 does not cover it, and a deletion of the account would be refused as "in use".

**Checked with the real programs, 0.179.0 and 0.180.0-alpha.5.1,** in an empty temporary home:
- `daemon_auto_start` is a stable feature, on by default. With the switch it reads as off, also when `--enable daemon_auto_start` follows.
- The switch is accepted before `exec`, `resume`, `login`, `app-server`, `features` and `--version`.
- An unknown feature name ends `codex` with exit 1. So the switch must be checked for each version, which V6b now asks for.

**Not checked:** that the interactive `codex` starts in a managed login folder with this switch. It needs a terminal and a login. V6b makes it a condition of the release.

## 3. Alternatives

| Option | Why not |
|---|---|
| `--no-daemon` | `codex` itself suggests it, but only the interactive commands list it (`codex`, `resume`, `fork`, `agents`); `exec`, `review` and `login` do not. The shim would have to understand your arguments. |
| Write `daemon_auto_start = false` into the copied `config.toml` | The copy would no longer be your file, and the shim would have to edit TOML at each launch. |
| Tell users to change `~/.codex/config.toml` | It works without a new version, but each user must find it, and it also turns the server off for their own login. |
| Shorter login folders, or a short junction to them | It moves or renames existing logins, or adds a second path for the same login. The path still grows with the user name. |
| Pass through when the path is too long | Routing would stop for every managed account. |

## 4. Changes

| Clause | Change |
|---|---|
| SPEC §0 | D84 listed with the Owner decisions. |
| SPEC §5.7 item 7 | The switch, where it goes, and that a pass-through does not get it. |
| PLAN V6b | The arguments with a target; per version, the switch and one interactive start with the real `codex`. |
| PLAN M6d, T65 | A new milestone for v0.2.6 (0.5 day, an estimate) and its test. |

Unchanged: the admission contract, the matrix, the state schema, the journal format, the config copy and the PATH entry.

## 5. Residual risks

- **Commands that manage the server themselves** (`codex app-server daemon start`, `codex remote-control`) still fail in a managed login folder. Use them with your own login: `AQ_BYPASS=1`.
- **A program that uses the path from `aq pick codex`** and starts the interactive `codex` itself gets the same error. It must add the switch or `--no-daemon`.
- **A later `codex` may drop or rename the feature.** That version is not in the matrix until its gates pass, so it passes through and gets no switch.
- **Files of failed starts stay.** `codex` has already put a copy of itself in `packages\app-server-daemon` of two of the Owner's login folders. AI Quota does not delete them.

## 6. Until v0.2.6

Use `codex --no-daemon`, or add this to `~/.codex/config.toml` (the shim copies the file into each login folder):

```toml
[features]
daemon_auto_start = false
```

## 7. Approval

Approving A14 means approving D84 and the exact files below by SHA-256. It starts M6d on a branch. A push, a PR and the release of v0.2.6 each need a separate yes.

| File | SHA-256 |
|---|---|
| S5.15 SPEC-AI-Quota-5.15-candidate.md | `2A6470F12F092CDD98C84B5081CB5C1438BC9BDFCBDE4FD74A557C2BFB9916ED` |
| P5.15 PLAN-AI-Quota-5.15-candidate.md | `AC279484F13BF571EC7ED099D8081D95FAA6D9E20BC69EABF2E35B4EAB1B522D` |
