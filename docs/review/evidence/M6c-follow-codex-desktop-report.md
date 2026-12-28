# M6c report: following Codex Desktop (T63: PASS on fakes)

**Scope.** Amendment A12 (SPEC/PLAN 5.13, D80–D82), approved on 2026-12-28. Built on branch `claude/a12-store-codex-path`; in no release yet.

## What was built

- **One rule** (`aq_shim::resolve::Desktop`): what a desktop path is, which Codex Desktop is installed, and `follow`, which gives another path only when the old one is a desktop path that no longer exists. A Store package counts only with OpenAI's publisher id and a folder that has the package's name.
- **D80.** The shim, `aq run codex` and `aq shim status` use it at each launch. `settings.json` is not written. `status` prints the path in use and the stored one that is gone.
- **D81.** The window applies it before each start of Codex reads, before Add, Re-login and Register, and when the shim is turned on. It does not apply it from the second read of an idle check until the wake has ended: such a check or wake ends on a program that is gone, and sends nothing.
- **D82.** `enable` refuses a version as before, and its message ends with "Codex works without the shim: leave it off until AI Quota supports this version".

## Results

- **T63: PASS.** `t63_follow.rs` (shim), `m6a_shim_cli.rs` (`aq shim`, `aq run codex`), `m6b_wake.rs` (window), and the unit tests of `resolve.rs`. Two deliberate faults were tried in the window: without the pause during an idle check a wake was sent, and without following the reads failed; the tests caught both.
- Workspace: 440 passed, 0 failed, 34 ignored in one run; `cargo fmt` and `cargo clippy -D warnings` pass.
- **Overhead.** The search in the real registry of the Owner's PC (385 packages): p50 2.8 ms, p95 3.0 ms over 200 runs. It runs only when the stored path is gone. V6b passes again.
- The shim forwards to the real codex 0.179.0 and 0.180.0-alpha.5.1 as before (`v6_real_codex.rs`).

## Found on the way

`t36_d40_aq_shim_and_the_window_share_one_enable` could find the real Store package of the PC that runs it, and run its `codex.exe --version`. The tests now use an empty package folder (`AQ_TEST_STORE_PACKAGES`, test builds only).

## Not verified

- A real Store update. It cannot be produced on demand; the first one is to be recorded here.
- The packaged programs. That belongs to the release of v0.2.4.
