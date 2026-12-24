//! Echo mode for the shim's forwarding gate (V6b), selected by `FAKE_CODEX_ECHO`:
//! - `1`: print a JSON line `{argv, rawTail, codexHome, envDigest}`, then every byte of stdin, on
//!   stdout; write fixed bytes (not UTF-8) to stderr; exit with `FAKE_CODEX_EXIT` (default 0).
//! - `args`: the same without reading stdin (for shells where stdin is a console, V6a).
//! - `ctrl`: print `ready`, then wait up to 30 s for Ctrl+C or Ctrl+Break and exit 130.
//!
//! Comparing a direct run with a run through the shim proves byte-identical arguments, stdin,
//! stdout, stderr and exit code, and an unchanged environment (pass-through).

use serde_json::json;
use std::io::{Read, Write};
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::Win32::System::Environment::GetCommandLineW;

/// Bytes on stderr: a non-UTF-8 byte, a NUL and a CRLF, so any re-encoding shows.
pub const STDERR_BYTES: &[u8] = b"fake-codex stderr \xff\x00 end\r\n";

fn raw_tail() -> String {
    // SAFETY: NUL-terminated string owned by the process.
    let units: Vec<u16> = unsafe {
        let p = GetCommandLineW();
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        std::slice::from_raw_parts(p, n).to_vec()
    };
    // Program name: up to the first blank outside quotes, then blanks.
    let mut i = 0;
    let mut quoted = false;
    while i < units.len() {
        let c = units[i];
        if c == b'"' as u16 {
            quoted = !quoted;
        } else if (c == b' ' as u16 || c == b'\t' as u16) && !quoted {
            break;
        }
        i += 1;
    }
    while i < units.len() && (units[i] == b' ' as u16 || units[i] == b'\t' as u16) {
        i += 1;
    }
    String::from_utf16_lossy(&units[i..])
}

/// FNV-1a over the sorted environment, so two runs can be compared without printing it.
fn env_digest() -> String {
    let mut vars: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os().collect();
    vars.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (k, v) in vars {
        for b in k
            .to_string_lossy()
            .bytes()
            .chain(*b"=")
            .chain(v.to_string_lossy().bytes())
            .chain([0])
        {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

unsafe extern "system" fn on_ctrl(_t: u32) -> i32 {
    std::process::exit(130);
}

pub fn run(mode: &str) -> ! {
    if mode == "ctrl" {
        // SAFETY: a valid handler for the life of the process.
        unsafe { SetConsoleCtrlHandler(Some(on_ctrl), 1) };
        println!("ready");
        let _ = std::io::stdout().flush();
        std::thread::sleep(std::time::Duration::from_secs(30));
        std::process::exit(3);
    }
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let head = json!({
        "fakeCodexEcho": true,
        "argv": argv,
        "rawTail": raw_tail(),
        "codexHome": std::env::var_os("CODEX_HOME").map(|v| v.to_string_lossy().into_owned()),
        "envDigest": env_digest(),
    });
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{head}");
    if mode != "args" {
        let mut input = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut input);
        let _ = out.write_all(&input);
    }
    let _ = out.flush();
    let _ = std::io::stderr().write_all(STDERR_BYTES);
    let code = std::env::var("FAKE_CODEX_EXIT")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    std::process::exit(code);
}
