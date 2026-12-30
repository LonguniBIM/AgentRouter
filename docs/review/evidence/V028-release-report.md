# v0.2.8 release report (2026-12-31)

Classic Codex Desktop `0.180.0` and `agy` `1.6.6` are supported:

- `codex 0.180.0`: `read`, `readVerified`, `idle`, `wake` (`gpt-6.2-sol`) and `shimWraps` (with `--disable daemon_auto_start`) are on ([gates](codex-0.180.0-gates.md)).
- `agy 1.6.6`: `read`, `readVerified`, `loginIsolation: verified`, `idle` and `wake` (Gemini group, `gemini-4-neon-low`) are on ([gates](agy-1.6.6-gates.md)).

The other changes are the version (`0.2.8`), matrix tests (`m2_capabilities_idle.rs`, `m6b_wake.rs`, `m2_v1_fixtures.rs`), dummy unsupported-version fixtures in `aq-shim` tests (`0.180.0` → `0.181.0`), the release notes, the guide, and `docs/PROGRESS.md`. The state schema (1.1) and the journal format (2) are unchanged, so any two versions from 0.2.1 on can replace each other.

## Results

- `cargo fmt`, `cargo clippy -D warnings`, `cargo deny check`: pass (`advisories ok, bans ok, licenses ok, sources ok`). Workspace tests (`scripts/check.ps1` with version `0.2.8`): **444 passed, 0 failed, 34 ignored**.
- `cargo audit`: three medium vulnerabilities in Linux D-Bus crates (`RUSTSEC-2026-0724` and `RUSTSEC-2026-0740` in `zbus 5.19.0`, `RUSTSEC-2026-0741` in `zvariant 5.15.1`), plus the three unmaintained warnings (`zbus_names`, `zvariant`, `zvariant_derive`). None of these crates are compiled into the Windows binaries.
- Package tests with the shipped programs (`scripts/m8-e2e.ps1` with `v0.2.0` and `v0.2.7`): all pass (`aq-store` E2E, `m8_release`: 17 passed, `m5b_release`: 9 passed, including T58, T62 with real `v0.2.0`, and upgrade/rollback both ways with `v0.2.7`).
- Package: `dist/ai-quota-0.2.8-windows-x64.zip`, SHA-256 `39118e2ea27cffaa3b4d6262f984bf8f41572b6395a44f176269809a48aa2690`.

## Not verified

- A real update by the Store while a window is open.
- Not run for this release: V6a (no change to the PATH entry) and V9 on the package.
