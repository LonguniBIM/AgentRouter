# v0.2.4 release report (2026-12-28)

M6c, following Codex Desktop ([report](M6c-follow-codex-desktop-report.md), amendment A12), and amendment A13 (Q89), which changes no program. The state schema (1.1) and the journal format (2) are unchanged, so any two versions from 0.2.1 on can replace each other.

## Results

- `cargo fmt`, `cargo clippy -D warnings`, `cargo deny check`: pass. Workspace tests with version 0.2.4: 440 passed, 0 failed, 34 ignored in one run.
- `cargo audit`: one finding, RUSTSEC-2026-0724 in `zbus`, as in v0.2.3. It is not in the Windows programs.
- Package tests with the shipped programs (the parts of `scripts/m8-e2e.ps1`): 109 pass, T62 with the real v0.2.0 programs included. The upgrade and the way back were run with the released v0.2.1, v0.2.2 and v0.2.3 packages.
- **M6c with the shipped programs and the real Store package of the Owner's PC**, in a temporary data root and home, `--version` only. A stored Store path that is gone, and a stored classic path that is gone: the shim and `aq run codex` run the `codex.exe` of the installed package (0.180.0-alpha.5.1), and `aq shim status` shows both paths. A stored path that is not a Codex Desktop: exit 127 with one `aq: ` line. `settings.json` is unchanged each time.
- The test-only switches for packages and for the matrix are not in the shipped programs.
- Package: `dist/ai-quota-0.2.4-windows-x64.zip`, SHA-256 `64ae91190b43da1f1fd220a761248951828511436593f48d3345da966fd84ca7`.

## Not verified

- A real update by the Store while a window is open.
- Not run for this release: V2, V6a (no change to the PATH entry) and V9 on the package.
