# v0.2.5 release report (2026-12-29)

The window shows its version next to the title, in Settings and in the tooltip of the tray icon (PR #21). The other changes are the version, the release notes and the guide. The state schema (1.1) and the journal format (2) are unchanged, so any two versions from 0.2.1 on can replace each other.

## Results

- `cargo fmt`, `cargo clippy -D warnings`, `cargo deny check`: pass. Workspace tests with version 0.2.5: 440 passed, 0 failed, 34 ignored. They ran as two parallel groups, then the window crate alone.
- `cargo audit`: one finding, RUSTSEC-2026-0724 in `zbus`, as in v0.2.3 and v0.2.4. It is not in the Windows programs.
- Package tests with the shipped programs (the parts of `scripts/m8-e2e.ps1`, as three parallel groups): 109 pass, T62 with the real v0.2.0 programs included. The upgrade and the way back were run with the released v0.2.1, v0.2.2, v0.2.3 and v0.2.4 packages.
- V2 (real window, rename and restart) and the D40 window test pass on the packaged `aq-gui.exe`. Their screenshots show `v0.2.5` next to the title at widths 650 and 958, and `Version: 0.2.5` in Settings.
- Package: `dist/ai-quota-0.2.5-windows-x64.zip`, SHA-256 `48f415f177b5ba3e890d931436152c39ccc1c18e87ea60c1c36a77d7bbf6273b`.

## Not verified

- The tooltip of the tray icon was not looked at on the real taskbar.
- A real update by the Store while a window is open.
- Not run for this release: V6a (no change to the PATH entry), V9 on the package, and the read-only check against the real CLIs.
