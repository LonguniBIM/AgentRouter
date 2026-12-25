# M6a · D40 window switches

Date: 2026-12-25. Base: `main` at `0608208`. SPEC/PLAN 5.10 (§2 card menu, §6.5, §6.2 D56). Fakes and temporary data roots only. The Owner's User PATH was not changed, and no wake, reset or other quota-consuming call was made.

## Built

- **Card menu:** an "Auto-switch" checkbox on managed Codex cards only. It sends `Cmd::SetAutoSwitch`, and is disabled while the store is read-only.
- **Settings:** the window had no settings surface, so a "Settings…" button joins the tab row. Its dialog holds the "Route `codex` through AI Quota" switch and the four lines of `aq shim status`, then what the last change said. It does not pause scheduling (§6.2 lists the dialogs that do).
  - The switch is on when the app's entry is anywhere in the User PATH. If another entry comes first, the dialog says so.
  - It is disabled, with the reason, when `<root>\bin\codex.exe` is missing (D47 has not shipped it yet).
- **D56:** with auto-refresh off and an account opted in, a banner says that auto-switch needs auto-refresh.
- **One code path:** `aq_app::shim::{enable, disable, status}`, used by the engine and by `aq shim`. Enable runs on its own thread, and `codex --version` opens no console window.
- **Fix found on the way:** saving the window's settings could erase `realCodexPath`, which shim enable (in the window or in `aq`) had just stored. The engine now keeps the value on disk.
- **Test seam:** in debug builds only, `AQ_TEST_PATH_FILE` names a file that stands for the User PATH. Release builds ignore it.

## Tests

| T-id | Test | Result |
|---|---|---|
| T36 | `aq-app/tests/m6a_switches.rs` (`t36_d40_*`), `aq-cli/tests/m6a_shim_cli.rs` | Pass |
| T41 | `t41_d40_the_switch_says_why_it_did_not_turn_on` | Pass |
| D40, D56 in the window | `aq-gui/tests/m6a_gui.rs` (6 tests, one on the real engine) | Pass |
| T06b | existing layout tests, with the new button, at 650/958/1250 px | Pass |

`pwsh -NoProfile -File scripts/check.ps1` exits 0.

## Real window

`cargo test -p aq-gui --test real_window -- --ignored d40_real` drives the debug `aq-gui.exe` on fakes with mouse messages: opt in from the menu, open Settings, switch on, switch off. It passed: the opt-in is in `state.db`, and the PATH file gains the entry first and then returns to its earlier text. Screenshots: [menu](D40-screens/real-d40-1-menu.png), [Settings](D40-screens/real-d40-2-settings.png), [on](D40-screens/real-d40-3-on.png), [off](D40-screens/real-d40-4-off.png), [D56 banner](D40-screens/banner-auto-refresh.png).

Not tried: the release build, and the real User PATH from the window (the code behind it passed V6a through `aq shim`).

## Questions for the Owner

- **Q71.** Is the "Settings…" button on the tab row, with a dialog that holds only this switch, the right place? **Recommend:** yes; later settings join the same dialog.
- **Q72.** SPEC §2 asks for a separate card accent for the shim target (v0.2). It is not built and no decision covers it. **Recommend:** build it before the v0.2 release, so the user can see which account `codex` will use.

No amendment is needed: D40 and D56 already cover the behaviour.
