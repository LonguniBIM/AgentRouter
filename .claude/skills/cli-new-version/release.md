# Release a new AI Quota version

Worked example: v0.2.6, PR #23 and `docs/review/evidence/V026-release-report.md`. A new CLI version is a patch release.

## Prepare

1. Raise `version` in `Cargo.toml`, and let a `cargo check` update `Cargo.lock`.
2. In `docs/release/RELEASE-NOTES-<major.minor>.md`, change the title and the install paths, and add a "New in v<x>" section: which CLI version, and what works with it.
3. In `docs/guide/`, change the version numbers of the package. Search for the old one.
4. Run `scripts/check.ps1`, `cargo deny check` and `cargo audit`. RUSTSEC-2026-0724 in `zbus` is known and not in the Windows programs; anything else is new.

## Test the package

```powershell
pwsh -NoProfile -File scripts/m8-e2e.ps1 -PreviousRelease <v0.2.0 folder> -PreviousDriver <v0.2.0 aq-e2e-driver.exe> -PatchRelease <folder of the previous release>
```

- The v0.2.0 files are needed for T62, and a release needs T62. Look for `target\previous-0.2.0` in the main checkout and in `.claude\worktrees\*`. If they are gone, extract the zip of the v0.2.0 GitHub release and build the driver from the tag `v0.2.0`.
- The previous release is in `dist\` of the main checkout, or on GitHub.
- The tests open windows: ask the Owner to keep the mouse away from them. Run nothing heavy at the same time, because some tests have time limits.

- The script runs its three parts one after another. To save time, build with `scripts/package.ps1 -WithDriver`, set the `AQ_*` variables as `m8-e2e.ps1` does, and run the three `cargo test` calls (`aq-store`, `m8_release`, `m5b_release`) as three parallel processes, about 3 minutes in all. Keep the flags that each call has in the script. More than 4 groups at once makes waits time out.

This builds `dist\ai-quota-<x>\` and its zip. **From here on the zip is frozen:** what was tested is what gets installed and published. After any change to the source, build and test again.

Write `docs/review/evidence/V<xyz>-release-report.md` with the results, the SHA-256 of the zip and a "Not verified" section. Commit.

## Install

Pre-approved under `SKILL.md` (do not pause to ask):

1. Note which accounts currently have auto-switch and wake on (e.g. from `state.db` `optin` table) so you can remind the Owner afterwards.
2. Ensure the window and tray icon are closed, then run:

   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File dist\ai-quota-<x>\install.ps1
   ```

3. Check with `%LOCALAPPDATA%\AI-Quota\bin\aq.exe read` after a refresh: every card on the new CLI version has `cliSupported: true`, `attemptStatus: ok` and `fresh: true`, and each agy card has its own values.
4. For a codex version that AI Quota uses here: the Owner turns auto-switch on again, waits for a refresh, and starts `codex`. It must open as the account with the AUTO TARGET mark.

If a check fails, go back with `%LOCALAPPDATA%\AI-Quota\versions\<previous>\aq.exe activate <previous>`, and do not publish.

## Publish

Pre-approved under `SKILL.md` once the install and `aq read` verification pass (do not pause to ask):

1. Push the branch and open the PR. The body names the CLI version, the gate results and what was not run.
2. Merge with a merge commit, and update `main`.
3. Tag the merge commit `v<x>` (lightweight, like the earlier tags) and push the tag.
4. Create the release from the tested zip:

   ```powershell
   gh release create v<x> dist\ai-quota-<x>-windows-x64.zip --verify-tag --title "AI Quota <x>" --notes-file docs/release/RELEASE-NOTES-<major.minor>.md
   ```

5. Download the zip from GitHub into an empty folder and compare its SHA-256 with the report.
6. Record the release in `docs/PROGRESS.md`: PR, merge commit, tag and SHA-256. This goes in as a small PR of its own, covered by the same yes if you listed it.

Done when the hashes are equal and `gh release view v<x>` shows the release as published.
