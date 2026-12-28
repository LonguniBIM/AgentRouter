//! The raw Windows command line, so arguments reach the real `codex` byte for byte (V6b).
//!
//! The shim does not re-quote parsed arguments: it hands the child the exact text that followed
//! its own program name (after the switch of D84, when it routes). `aq run codex -- <args>` skips
//! its own words with the MSVC rules and passes the rest unchanged.

/// The process's own command line, as UTF-16 (`GetCommandLineW`).
pub fn own() -> Vec<u16> {
    // SAFETY: GetCommandLineW returns a pointer to a NUL-terminated string owned by the process.
    unsafe {
        let p = windows::Win32::System::Environment::GetCommandLineW();
        let mut n = 0usize;
        while *p.0.add(n) != 0 {
            n += 1;
        }
        std::slice::from_raw_parts(p.0, n).to_vec()
    }
}

fn is_blank(c: u16) -> bool {
    c == b' ' as u16 || c == b'\t' as u16
}

fn skip_blanks(s: &[u16], mut i: usize) -> usize {
    while i < s.len() && is_blank(s[i]) {
        i += 1;
    }
    i
}

/// Index where argument 1 starts: argv[0] uses the special program-name rule (a quoted part
/// ends at the next quote, no escapes), then blanks are skipped.
pub fn after_program(s: &[u16]) -> usize {
    let q = b'"' as u16;
    let mut i = 0;
    let mut quoted = false;
    while i < s.len() {
        let c = s[i];
        if c == q {
            quoted = !quoted;
        } else if is_blank(c) && !quoted {
            break;
        }
        i += 1;
    }
    skip_blanks(s, i)
}

/// One argument by the MSVC CRT rules, starting at `i` (no leading blanks). Returns the parsed
/// text and the index just after it.
pub fn next_arg(s: &[u16], mut i: usize) -> (String, usize) {
    let (q, bs) = (b'"' as u16, b'\\' as u16);
    let mut out: Vec<u16> = Vec::new();
    let mut quoted = false;
    while i < s.len() {
        let c = s[i];
        if c == bs {
            let start = i;
            while i < s.len() && s[i] == bs {
                i += 1;
            }
            let n = i - start;
            if i < s.len() && s[i] == q {
                out.extend(std::iter::repeat_n(bs, n / 2));
                if n % 2 == 1 {
                    out.push(q);
                    i += 1;
                }
            } else {
                out.extend(std::iter::repeat_n(bs, n));
            }
            continue;
        }
        if c == q {
            if quoted && i + 1 < s.len() && s[i + 1] == q {
                out.push(q);
                i += 2;
                continue;
            }
            quoted = !quoted;
            i += 1;
            continue;
        }
        if is_blank(c) && !quoted {
            break;
        }
        out.push(c);
        i += 1;
    }
    (String::from_utf16_lossy(&out), i)
}

/// Skips `words` (each compared after MSVC parsing) after the program name; a `--` right after
/// them is skipped too. Returns the unchanged rest, or `None` when a word does not match.
pub fn tail_after(s: &[u16], words: &[&str]) -> Option<Vec<u16>> {
    let mut i = after_program(s);
    for w in words {
        let (a, end) = next_arg(s, i);
        if a != *w {
            return None;
        }
        i = skip_blanks(s, end);
    }
    let (a, end) = next_arg(s, i);
    if a == "--" && i < s.len() {
        i = skip_blanks(s, end);
    }
    Some(s[i..].to_vec())
}

/// The arguments after the program name, unchanged.
pub fn tail(s: &[u16]) -> Vec<u16> {
    s[after_program(s)..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn program_name_rules() {
        assert_eq!(
            tail(&w(r#""C:\a b\codex.exe" exec "x y""#)),
            w(r#"exec "x y""#)
        );
        assert_eq!(tail(&w(r#"codex   a\"b"#)), w(r#"a\"b"#));
        assert_eq!(tail(&w("codex")), w(""));
        assert_eq!(
            tail(&w(r#"C:\x"y z"\codex.exe  --version"#)),
            w("--version")
        );
    }

    #[test]
    fn msvc_args() {
        let s = w(r#"a\\\"b "c d" e""f "g""h" \\"#);
        let mut i = 0;
        let mut v = Vec::new();
        while i < s.len() {
            let (a, e) = next_arg(&s, i);
            v.push(a);
            i = skip_blanks(&s, e);
        }
        assert_eq!(v, ["a\\\"b", "c d", "ef", "g\"h", "\\\\"]);
    }

    #[test]
    fn run_codex_tail() {
        let cl = w(r#"aq.exe run codex -- exec "a  b" --x"#);
        assert_eq!(
            tail_after(&cl, &["run", "codex"]).unwrap(),
            w(r#"exec "a  b" --x"#)
        );
        let cl = w(r#"aq "run" codex --version"#);
        assert_eq!(tail_after(&cl, &["run", "codex"]).unwrap(), w("--version"));
        let cl = w("aq run codex");
        assert_eq!(tail_after(&cl, &["run", "codex"]).unwrap(), w(""));
        let cl = w("aq run codex -- -- x");
        assert_eq!(tail_after(&cl, &["run", "codex"]).unwrap(), w("-- x"));
        assert!(tail_after(&w("aq run agy"), &["run", "codex"]).is_none());
    }
}
