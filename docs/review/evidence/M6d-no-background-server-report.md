# M6d report — a routed codex runs without its background server (2026-12-29)

Amendment A14 (D84, Q94), SPEC/PLAN 5.15. A launch with a target, through the shim or `aq run codex`, puts `--disable daemon_auto_start` before the user's arguments. The change is in `crates/aq-shim/src/launch.rs` (`command`). In no release yet (planned: v0.2.6).

## Results

- **T65 PASS**, and it failed before the change. With a target the switch comes once and first, then the user's arguments byte-identical (nine command lines, with quotes, Unicode, `-- x`, `--no-daemon` and `--enable daemon_auto_start`); with `CODEX_HOME` preset or `AQ_BYPASS=1` the arguments are exactly the user's. The copied `config.toml` is byte-identical to its source.
- **V6b with the real programs, 0.179.0 and 0.180.0-alpha.5.1** (`v6_real_codex.rs`, temporary data root, no login, no model call): PASS. `features list` shows `daemon_auto_start` as `false` when the shim routes and `true` when it passes through. The output and exit codes of the other commands stay the same as in a direct run, and `app-server` answers on stdin and stdout.
- **V6b overhead** (release build, 200 launches): p95 18.3 ms for a pass-through, 19.7 ms with a target (limit 30 ms).
- `cargo fmt`, `cargo clippy -D warnings`: pass. Workspace tests: 441 passed, 0 failed, 34 ignored; T31, T32, T46, T52 and T63 are among them.

## Open

- **V6b, the interactive start** of the real `codex` in a managed login folder (Owner): **PASS for 0.179.0** on 2026-12-29 (`target\release\aq.exe run codex`; `codex` opened as the routed account, with the switch on its command line, and the log of the background server was not touched). **PASS for 0.180.0-alpha.5.1** on the same day: the Owner started the `codex.exe` of the Store package directly, with `CODEX_HOME` set to the same managed login folder and the same switch, because the shim on this computer routes to 0.179.0. The chat screen opened without a sign-in or a socket error, and no file of the background server changed. It showed "2 warnings", which were not read. A first try with 0.179.0 showed the sign-in screen instead: AI Quota was closed, so its last read was too old, and `codex` passed through to `~/.codex`, which has no login. This is the behaviour of SPEC §4.3; the guide now says to keep AI Quota running.
