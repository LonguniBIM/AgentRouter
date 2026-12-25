# D47 · The shim in the package, and the uninstaller (with D51 in the shim)

Date: 2026-12-25. Base: `main` at `85d57e9`. SPEC/PLAN 5.10 (SPEC §5.7, §6.3, §6.7 "Shim PATH entry"; PLAN §7, M8 A7, T36). Fakes and temporary data roots only. The Owner's `%LOCALAPPDATA%\AI-Quota` and User PATH were not changed; no shim was enabled outside a temporary root; no wake, reset or other quota-consuming call was made.

## Built

- **Package** (`scripts/package.ps1`): builds `aq-shim` in the release profile with `aq` and `aq-gui`, and ships it as `codex.exe` at the top of `dist\ai-quota-<v>\`, listed in `SHA256SUMS` like every other file. The installer copies the package to `versions\<v>\`, and `bin\` is a junction to the active version (§6.7 step 7), so the shim lands as `<root>\bin\codex.exe`. A `bin\` sub-folder in the package would have landed as `bin\bin\codex.exe`. `uninstall.cmd` is in the package too.
- **Install** (`install.ps1`, `install.cmd`): `codex.exe` must be listed in `SHA256SUMS`, as `aq.exe` and `aq-gui.exe` must. The installer copies `uninstall.cmd` with the rest. It still never touches PATH. Its last lines name the shim, which stays off, and the uninstaller.
- **Uninstall** (`uninstall.cmd`, which runs `install.ps1 -Uninstall`), in this order:
  1. It refuses with exit 3, changing nothing, while any program under `bin\` or `versions\` is running: a window, `aq.exe`, or a `codex` started through the shim.
  2. It runs `aq shim disable` with the active build's `aq.exe`. If that `aq.exe` is gone, it uses the one beside the uninstaller. If the disable fails, it stops with exit 4 and deletes nothing (D47 "before it deletes anything").
  3. It removes the Start Menu shortcut, but only if the shortcut points into `bin\`.
  4. It removes the `bin\` junction itself, never what the junction points to, then `versions\`.
  5. It keeps the accounts, logins, settings and backups in the data root, and says so. It asks before it starts; `-Yes` skips the question.

  `cmd.exe` reads a batch file while it runs it, and `uninstall.cmd` lives in the folder it deletes. So it first copies itself and `install.ps1` to a new `%TEMP%\ai-quota-uninstall-*` folder and continues from there. That copy deletes its own folder when it ends, and only a folder with that name.
- **D51 in the shim** (`aq_shim::launch`): each launch applies `capability-overrides.json` from the data root before the §4.3 contract, through the same `Matrix::with_override_file` the app uses. A row can only turn `shimWraps` off, and a row the app wrote counts only for its own build. A file that cannot be read turns idle and wake off, as D51 says, and `shimWraps` too, so the launch passes through (**D65**, below). The shim still writes nothing.
- **The window's switch (D40)** needed no code change: it is enabled when `<root>\bin\codex.exe` exists, which an installed build now has. `aq shim status` from the installed `bin\` reports `shim present: yes`.

## Tests

| T-id | Test | Result |
|---|---|---|
| D51, D65 | `aq-shim/tests/d51_overrides.rs` (9 tests: no file, a row turns it off, a row without `cli`, unrelated rows, never turns on, own-build rows only, an unreadable file means pass-through (D65), read at each launch, the shim program itself passes through) | Pass |
| T36 (D47) | `aq-cli/tests/d47_install_uninstall.rs`: a package built in a temporary folder from the debug `aq.exe` and the real install scripts. The User PATH is a file (`AQ_TEST_PATH_FILE`). Install leaves the PATH unchanged and puts the shim in `bin\`. Enable from the installed `bin\` puts the entry first. `bin\uninstall.cmd` leaves the PATH byte-identical to what it was before the enable, removes `bin\` and `versions\`, and keeps `state.db` and `settings.json`. A second run has nothing to do. | Pass |
| T36 (D47) | the same file: a PATH that cannot be written means exit 4 and nothing deleted; a running program under `versions\` means exit 3 and nothing changed | Pass |
| T36 on the release package | `aq-cli/tests/m8_release.rs::t36_release_package_ships_the_shim_and_uninstall_keeps_the_user_path`, run by `scripts/m8-e2e.ps1`: `SHA256SUMS` lists `codex.exe` and `uninstall.cmd`. The installed `codex.exe` is the shim: `--version` with no real codex stored prints one `aq: ` line and exits 127. `shim present: yes`. Uninstall runs the disable ("not in the User PATH; nothing changed") and removes the programs. The real User PATH is equal before and after; it was only read and compared, never printed. | Pass |
| T48 installer | `t48_release_install_cmd_installs_and_runs_again` also expects `codex.exe` and `uninstall.cmd` under `versions\<v>\` | Pass |

`pwsh -NoProfile -File scripts/check.ps1` exits 0 (344 passed, 0 failed, 21 ignored).

`scripts/m8-e2e.ps1` rebuilt the package (`dist\ai-quota-0.1.0\`, still version 0.1.0 until M8 sets 0.2.0). `codex.exe` is 2,338,816 bytes, SHA-256 `230DF70F…5383`, listed in `SHA256SUMS` with `uninstall.cmd`. The store end-to-end tests pass (59), and 14 of the 15 release tests pass, among them the two above.

The one failure was **T25**, and it was there before this change: neither `aq-gui` nor the file named below had been changed here. Both findings are fixed in a second commit:

- **False positive:** `aq-gui.exe` holds the text `CODEX_ACCESS_TOKEN` followed by other variable names. That is the list of variables the wake child removes (M6b), and the `access_token` rule read the next name as a value. The rule now counts a value only after `:` or `=`, which is how JSON and query strings write one. `t25_rules_find_key_values_but_not_names_run_together` checks this; it is not ignored, so `check.ps1` runs it.
- **True finding:** `V6a-result.md` line 13 showed the real codex path, and that path contained the Windows user name. It is now masked as `C:\Users\<user>\…`. The name is still in the git history of the public repository (since commit `500d15b`). Removing it from there would need a history rewrite, and that is the Owner's call.

After the fix, T25 passes on the same package, and the full `scripts/m8-e2e.ps1 -SkipPackage` run exits 0: store 59 of 59, release 15 of 15. `check.ps1` exits 0 with 345 passed, 0 failed, 21 ignored.

Not tried:

- **Enabling the shim from the release build and then uninstalling.** The release `aq.exe` writes the real User PATH, so this needs the Owner's yes (**Q75**). The same code passed V6a on the real User PATH through `aq shim`, and the round trip above passed on the debug build.
- **The installed window, clicked by hand.** The switch's state comes from `shim present`, which the release test checks.

## Owner decisions

The Owner was given Q73–Q75 with a recommendation for each. On 2026-12-25 the Owner approved all three, in Vietnamese; translated: "Approve all three, do D65 and draft A10". Amendment **A10** ([AMD-20261225-20](../AMD-20261225-20-A10-Shim-Packaging.md)) carries them into SPEC/PLAN 5.11; the Owner approved it on 2026-12-25 ([approval](../AMD-20261225-20-A10-Approval.md)).

| Id | Question | Decision | State |
|---|---|---|---|
| **D65** | Q73: an unreadable `capability-overrides.json` and the shim | The shim passes through (`shimWraps` off for every version) until the file can be read again. The app keeps D51 as it is: idle and wake off. | In code: `Matrix::close_shim`, `d65_an_unreadable_file_turns_idle_wake_and_the_shim_off` |
| **D66** | Q74: what uninstall removes | `bin\`, `versions\` and the shortcut. The data root's accounts, logins, settings and backups are kept; v0.2 has no "remove everything" option. | In code (`install.ps1 -Uninstall`) |
| **D67** | Q75: a release-build round trip on the real User PATH | Once before the v0.2 release, with the Owner present. Steps: save the User PATH with `reg export`; install into a temporary data root; `aq shim enable`; `uninstall.cmd`; compare byte for byte, and restore from the saved copy if it differs. | M8 (v0.2) checklist |

For M8 (v0.2): the release notes should name `bin\uninstall.cmd`. The package has no "Apps & features" entry.
