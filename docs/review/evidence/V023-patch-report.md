# v0.2.3 patch report (2026-12-28)

Codex Desktop from the Microsoft Store (PR #17), the gates of codex 0.180.0-alpha.5.1, and two fixes to the search for the Store package. SPEC and PLAN 5.12, the state schema (1.1) and the journal format (2) are unchanged, so 0.2.1, 0.2.2 and 0.2.3 can replace each other.

## Changes since v0.2.2

- `desktop_bundle()` looks in the classic folder first, then for the newest `OpenAI.Codex_*` package. The review of PR #17 found that a registry error could keep the search in a loop without end, and that versions were compared as text (9 above 26). Both are fixed, with tests. The search runs in the window and in `aq`; the shim uses the path recorded at enable and does not search.
- The matrix has codex 0.180.0-alpha.5.1 with `idle`, `wake` and `shimWraps` on: [gates](codex-0.180.0-alpha.5.1-gates.md).

## Results

- `cargo fmt`, `cargo clippy -D warnings`, `cargo deny check`: pass.
- Workspace tests: 433 tests, 33 ignored (packaged tests and tests by hand). Before the version change, one run with 433 passed and 0 failed. After it, a run with too many test groups at once had 12 failures; 11 were waits that timed out or a read that timed out. All 433 passed when run again with less load, except that `v9_search_redraws_on_30_cards` still failed in some runs next to other tests (p95 70 ms once, limit 50 ms) and passed in others. Alone it gives 2.0 to 2.7 ms in 8 of 8 runs. The window code is that of v0.2.2.
- `cargo audit`: **one finding, not in the Windows programs.** RUSTSEC-2026-0724 (2026-12-26, medium) in `zbus` 5.19.0, a D-Bus library that only the Linux build of the window toolkit uses. `cargo tree --target x86_64-pc-windows-msvc -i zbus` finds nothing. Not ignored in a configuration file; the toolkit has to move to `zbus` 6.9.
- Package tests with the shipped programs (the parts of `scripts/m8-e2e.ps1`): 109 pass, T62 with the real v0.2.0 programs included. The upgrade and the way back were run with the released v0.2.2 and v0.2.1 packages.
- The packaged `aq read` with an empty temporary data root, no classic Codex Desktop in its environment and no `codex` in PATH ran the `codex.exe` of the Store package (the answer was that the default login is signed out).
- Package: `dist/ai-quota-0.2.3-windows-x64.zip`, SHA-256 `f208886a0f55d1d8159c5e67abb83dd58c4f69a14e839b8d1fe0fff072a53bdd`.
- Not run for this patch: V2, V6a (no change to the PATH entry) and V9 on the package.

## Question for the Owner

- **Q91.** The folder of a Store package has its version in its name. After a Store update the path recorded at `aq shim enable` is gone, and `codex` exits 127 until the shim is turned on again. This follows SPEC §5.7 (the shim never searches), and the release notes say so. Should the window record the new path itself when it finds the old one gone and the new `codex.exe` is the Store package?
