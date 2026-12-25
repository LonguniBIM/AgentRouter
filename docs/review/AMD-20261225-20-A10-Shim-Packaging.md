# AMD-20261225-20 — Amendment A10: the shim package and the uninstaller (SPEC/PLAN 5.11 candidate)

**Trigger:** building D47 raised three questions: Q73, Q74 and Q75 ([D47-shim-packaging.md](evidence/D47-shim-packaging.md)). On 2026-12-25 the Owner approved all three proposals. The Owner's words, translated from Vietnamese: "Approve all three, do D65 and draft A10". They are now decisions **D65–D67**.

**Status:** CANDIDATE, pending Owner approval. The approved SPEC and PLAN 5.10 (A9) stay authoritative and unchanged until then.

## 0. Package

| Label | File | Role |
|---|---|---|
| S5.11 | [SPEC-AI-Quota-5.11-candidate.md](SPEC-AI-Quota-5.11-candidate.md) | Approved 5.10 + A10 |
| P5.11 | [PLAN-AI-Quota-5.11-candidate.md](PLAN-AI-Quota-5.11-candidate.md) | Approved 5.10 + A10 |
| Base | [SPEC 5.10](SPEC-AI-Quota-5.10-candidate.md) `904CBDFD…EEBA`, [PLAN 5.10](PLAN-AI-Quota-5.10-candidate.md) `4633C643…3EC8` | Approved (A9); byte-unchanged |

Every changed line carries **A10**. SPEC: 6 lines, including the title, the header and §0. PLAN: 5 lines, including the title and the header. No ADR changes.

## 1. What needs your attention

- **The shim fails closed on a broken override file (D65).** The shim cannot tell whether `capability-overrides.json` turns it off. While the file cannot be read, every `codex` launch through the shim runs the real `codex` with the default login, without routing. Idle and wake still turn off as D51 says, and the app itself is unchanged.
- **Uninstall keeps your data (D66).** It removes the programs (`bin\`, `versions\`) and the Start Menu shortcut. It keeps the accounts, managed logins, settings and backups. v0.2 has no "remove everything" option.
- **One more check before the v0.2 release (D67).** You are present for one run of the release build on the real User PATH: enable the shim, uninstall, compare the PATH.

## 2. Changes

| Clause | Decision | Change |
|---|---|---|
| SPEC §0 | D65–D67 | Listed with the Owner decisions. |
| SPEC §5.7 item 7 | D66 | The package ships the shim as `codex.exe` (installed as `bin\codex.exe`); uninstall keeps the data root's data. |
| SPEC §6.3 | D65 | The shim reads the override file at each launch; for the shim, an unreadable file also turns `Shim wraps` off. |
| SPEC §6.7 Shim PATH entry | D66 | What uninstall does, in order: it changes nothing while a program of the build runs; it deletes nothing if `aq shim disable` fails; it removes the shortcut, the `bin\` junction (never its target) and `versions\`; it keeps the rest. |
| PLAN M8 | D67 | Before the v0.2 release: one release-build round trip on the real User PATH, with the Owner present. The PATH is saved first and restored if it differs. |
| PLAN T36 | D66 | The uninstall cases above. |
| PLAN §7 item 1 | D66 | The package ships `uninstall.cmd`, and the release notes name `bin\uninstall.cmd`. |

Unchanged: D47 itself (install never adds the PATH entry; uninstall disables first), D51 for the app, and the rows of the capability matrix.

## 3. Effect on code

- **D65** is built with this change note:
  - `aq_shim::launch::Context::effective_matrix` calls the new `Matrix::close_shim` when the file cannot be read.
  - Test: `d65_an_unreadable_file_turns_idle_wake_and_the_shim_off` (`aq-shim/tests/d51_overrides.rs`). The file broken means pass-through; the file readable again means routed.
- **D66** is what `install.ps1 -Uninstall` already does (commit `fae8fd9`). Tests: `t36_d47_*` and `t36_release_*`.
- **D67** is an Owner-run step of M8. There is no code.

## 4. Residual risks

- **D65:** a damaged override file now stops routing for every account until the file is repaired. The app logs it (`wake.overrides`), but `codex` itself prints nothing. On this side, the risk is that the shim quietly uses the default login.
- **D66:** the data root stays on disk after uninstall, including the managed logins. Only the user can remove it, and the uninstaller's last line says where it is.
- **D67:** the run writes the real User PATH twice (enable, then disable). The entry is a temporary folder, and the PATH is saved first.

## 5. Approval

Approving A10 means two things: approving the exact files below by SHA-256, and accepting the code of the commit that carries this note as the approved behaviour for D65.

| File | SHA-256 |
|---|---|
| S5.11 SPEC-AI-Quota-5.11-candidate.md | `4230EBB76930357B2006E602EFE9AB4A0300ECC8B9B2DF9985EFA5CAAB9B25C5` |
| P5.11 PLAN-AI-Quota-5.11-candidate.md | `F2D8E6F1CE9EF7624CF4AB968DB5899E1D617B97014E9C2783EDA82A44B3E975` |
