//! Before a launch with a target (SPEC §5.7 "Before launch"): copy `config.toml` and `AGENTS.md`
//! from `~/.codex` into the generation directory (temp file + rename), and link `skills\` and
//! `rules\` to `~/.codex` with junctions.
//!
//! - A copy that fails keeps the existing copy; with no copy at all the launch passes through.
//! - A file missing from `~/.codex` is not copied (the existing copy, if any, stays).
//! - Junction targets are never written; a junction that cannot be made is not an error.
//! - Nothing else is read from `~/.codex`: never `auth.json`.

use std::path::Path;

pub const COPIED: [&str; 2] = ["config.toml", "AGENTS.md"];
pub const LINKED: [&str; 2] = ["skills", "rules"];

#[derive(Debug)]
pub struct CopyFailed(pub &'static str);

fn copy_one(src: &Path, dst: &Path) -> std::io::Result<()> {
    // Unique per launch, so two shims (or two threads) never share a temp file.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = dst.with_file_name(format!(
        "{}.aq-{}-{}.tmp",
        dst.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let r = aq_store::fsutil::copy_flush(src, &tmp)
        .and_then(|_| aq_store::fsutil::move_replace(&tmp, dst));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

pub fn prepare(default_home: Option<&Path>, generation_dir: &Path) -> Result<(), CopyFailed> {
    let Some(home) = default_home else {
        return Ok(());
    };
    for name in COPIED {
        let src = home.join(name);
        if !src.is_file() {
            continue;
        }
        let dst = generation_dir.join(name);
        if copy_one(&src, &dst).is_err() && !dst.is_file() {
            return Err(CopyFailed(name));
        }
    }
    for name in LINKED {
        let target = home.join(name);
        let link = generation_dir.join(name);
        if target.is_dir() && std::fs::symlink_metadata(&link).is_err() {
            let _ = aq_store::junction::create(&link, &target);
        }
    }
    Ok(())
}
