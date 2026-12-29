# v0.2.7 release report (2026-12-30)

agy 1.6.5 is supported: its row in the capability matrix has isolated logins, idle and wake on ([gates](agy-1.6.5-gates.md)). The release also carries the menu fix of PR #27, merged after v0.2.6. The other changes are the version, the release notes and the guide. The state schema (1.1) and the journal format (2) are unchanged, so any two versions from 0.2.1 on can replace each other.

## Results

- `cargo fmt`, `cargo clippy -D warnings`, `cargo deny check`: pass. Workspace tests with version 0.2.7: 443 passed, 0 failed, 34 ignored, as three parallel groups. One test was added after that run (below); its file passes with it (18 passed).
- `cargo audit`: one vulnerability, RUSTSEC-2026-0724 in `zbus`, as in v0.2.3 to v0.2.6. It is not in the Windows programs. Three crates of the same family (`zbus_names`, `zvariant`, `zvariant_derive`) are now also reported as unmaintained, as warnings.
- Package tests with the shipped programs (the parts of `scripts/m8-e2e.ps1`, as three parallel groups): all pass, T62 with the real v0.2.0 programs included; T58 needed a change in the test (below). The upgrade and the way back were run with the v0.2.1 to v0.2.6 packages.
- V2 and the D40 window test pass on the packaged `aq-gui.exe`.
- Package: `dist/ai-quota-0.2.7-windows-x64.zip`, SHA-256 `bcd7540b837ac3cf37c953705c1fa134931ce1f15fb51f23743de98b6ee45b11`.

## T58 and the second click

T58 (*Delete…* in the shipped window) failed at first, each of the 7 times it was run on this package. With the `aq-gui.exe` of v0.2.6 in the same package it passed 2 of 2 times. So the menu fix of PR #27 was examined before going on.

- The test opens the card menu, chooses *Delete…*, cancels, and opens the menu again. The second opening failed.
- In v0.2.6 the menu wrongly stayed open after the choice, so the test found *Delete…* without a second opening. The fault that PR #27 fixes had hidden a weakness of the test.
- The test posts its clicks as window messages. Its second click had the same coordinates as the first, and `winit` drops a mouse move to the position it saw last. After the pointer has left the window, egui then has no pointer position and ignores the click. A real mouse moves before it clicks.
- With the first posted move one pixel beside the target, the v0.2.7 window opens the menu at the first click. The v0.2.6 window needs two, which is the fault that was fixed.

So the program is right and the test was changed: the posted click now starts one pixel beside its target. A new test, `the_card_menu_opens_again_after_a_cancelled_dialog`, opens the menu again after every mix of mouse, screen reader, Enter and Space for the choice and the cancel. Both changes are test code only; the package was not built again, and its hash is the one above.

## Not verified

- A real update by the Store while a window is open.
- Not run for this release: V6a (no change to the PATH entry) and V9 on the package.
