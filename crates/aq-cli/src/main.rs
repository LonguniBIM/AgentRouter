//! `aq` CLI. Subcommands `read`, `pick`, `plan` arrive in M4.

fn main() {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("--version") | Some("-V") => {
            println!(
                "aq {} (schema {})",
                env!("CARGO_PKG_VERSION"),
                aq_core::SCHEMA_VERSION
            );
        }
        _ => {
            eprintln!(
                "{}",
                serde_json::json!({ "code": "notImplemented", "message": "usage: aq --version (read/pick/plan arrive in v0.1)" })
            );
            std::process::exit(2);
        }
    }
}
