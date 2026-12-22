//! Test double for `codex app-server`. M2 adds scenario files; this answers `initialize` only.

use std::io::{BufRead, Write};

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        }; // notifications need no reply
        let reply = match msg["method"].as_str() {
            Some("initialize") => {
                serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "userAgent": "fake-codex" } })
            }
            _ => {
                serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "not scripted" } })
            }
        };
        let _ = writeln!(out, "{reply}");
        let _ = out.flush();
    }
}
