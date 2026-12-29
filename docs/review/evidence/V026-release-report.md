# v0.2.6 release report (2026-12-29)

M6d: a routed `codex` runs without its background server ([report](M6d-no-background-server-report.md), amendment A14, D84). The other changes are the version, the release notes and the guide. The state schema (1.1) and the journal format (2) are unchanged, so any two versions from 0.2.1 on can replace each other.

## Results

- `cargo fmt`, `cargo clippy -D warnings`, `cargo deny check`: pass. Workspace tests with version 0.2.6: 441 passed, 0 failed, 34 ignored.
- `cargo audit`: one finding, RUSTSEC-2026-0724 in `zbus`, as in v0.2.3 to v0.2.5. It is not in the Windows programs.
- Package tests with the shipped programs (the parts of `scripts/m8-e2e.ps1`, as three parallel groups): 109 pass, T62 with the real v0.2.0 programs included; T58 needed a second run (below). The upgrade and the way back were run with the v0.2.1, v0.2.2, v0.2.3, v0.2.4 and v0.2.5 packages.
- V2 and the D40 window test pass on the packaged `aq-gui.exe`.
- **The interactive start** with the real `codex` 0.179.0 passes (Owner, on the release build of the same source before the version change): it opened in the login folder of the account with the AUTO TARGET mark, signed in as that account, with `--disable daemon_auto_start` on its command line and no background server.
- The interactive start with the real `codex` 0.180.0-alpha.5.1 passes too (Owner, 2026-12-29): started directly, not through the shim, in the same managed login folder with the same switch.
- Package: `dist/ai-quota-0.2.6-windows-x64.zip`, SHA-256 `492ea89b82f2da2bf266a717a9dc720c3da23971f9e52be2b613d3ce8b8ef44c`.

## T58 and the mouse cursor

In the first run T58 (*Delete…* in the shipped window) failed: the card menu was not there after the test's click. It failed in each of 5 more runs on this package, and also once on the v0.2.5 package with its own test, which had passed in the morning. The mouse cursor rested where the test windows open. With the cursor in the corner of the screen T58 passes alone, and its whole group (9 tests) passes. So it is a weakness of the test, which posts its clicks as window messages, and not a change in the program. When you run the package tests, keep the cursor away from the test windows.

Fixed after the release (2026-12-29, test code only): before it clicks the card menu, T58 moves its own window beside the cursor. On the v0.2.6 package it passes with the cursor over the window at two places and in the corner of the screen. V2 and the D40 window test pass with the cursor over their windows and were not changed.

## Not verified

- A real update by the Store while a window is open.
- Not run for this release: V6a (no change to the PATH entry), V9 on the package, and the read-only check against the real CLIs.
