//! `codex.exe`, the PATH shim (SPEC §5.7). Transparent: it prints nothing of its own except one
//! `aq: ` line on stderr when the real `codex` cannot be found or started (exit 127).

fn main() {
    let ctx = aq_shim::launch::Context::from_env();
    let tail = aq_shim::cmdline::tail(&aq_shim::cmdline::own());
    let code = aq_shim::launch::run(&ctx, &tail, &aq_shim::launch::NoHooks);
    std::process::exit(code);
}
