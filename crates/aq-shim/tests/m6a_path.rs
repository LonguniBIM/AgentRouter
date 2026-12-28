//! M6a · T36 (PATH entry owned by the app, matched by exact path; install then uninstall leaves
//! every other entry as it was) and T41 on fakes (the host matrix's resolution part: the npm
//! `codex` is never wrapped, the shim never wraps itself, the desktop bundle is preferred, a
//! version outside the matrix is refused). The real User PATH is never touched: an in-memory
//! value only (the registry store is exercised by V6a, with the Owner's yes).

mod common;

use aq_shim::capabilities::{Cli, Matrix};
use aq_shim::path_entry::{self, Change, Memory, PathStore, Value};
use aq_shim::resolve::{self, Desktop};
use aq_shim::setup;
use aq_store::DataRoot;
use aq_store::settings::Settings;
use std::path::{Path, PathBuf};

fn mem(text: &str, expand: bool) -> Memory {
    Memory(std::sync::Mutex::new(Some(Value {
        text: text.into(),
        expand,
    })))
}

fn text(s: &dyn PathStore) -> String {
    s.read().unwrap().unwrap().text
}

/// The `--version` check of `aq shim enable`, against the built-in matrix: reads verified only.
fn version_of<'a>(
    versions: &'a [(&'a Path, &'a str)],
) -> impl Fn(&Path) -> Result<String, String> + 'a {
    move |p| {
        let v = versions
            .iter()
            .find(|(q, _)| *q == p)
            .map(|(_, v)| (*v).to_string())
            .ok_or("could not run --version")?;
        match Matrix::builtin().entry(Cli::Codex, &v) {
            Some(e) if e.read_verified => Ok(v),
            Some(_) => Err(format!("version {v} is never wrapped")),
            None => Err(format!("version {v} is not in the capability matrix")),
        }
    }
}

/// The stored real `codex`, with no Codex Desktop to follow it to.
fn stored(root: &DataRoot) -> Option<PathBuf> {
    resolve::real_codex(root.path(), &Desktop::default()).map(|r| r.path)
}

struct Root {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    root: DataRoot,
}

fn root_with_shim() -> Root {
    let tmp = tempfile::Builder::new()
        .prefix("aq-m6a-path-")
        .tempdir()
        .unwrap();
    let dir = tmp.path().to_path_buf();
    let root = DataRoot::new(dir.join("AI-Quota")).unwrap();
    std::fs::create_dir_all(root.bin_dir()).unwrap();
    std::fs::write(root.bin_dir().join("codex.exe"), b"shim").unwrap();
    Root {
        _tmp: tmp,
        dir,
        root,
    }
}

fn file(p: &Path) -> PathBuf {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"exe").unwrap();
    p.to_path_buf()
}

#[test]
fn t36_install_puts_the_entry_first_and_uninstall_restores_the_rest() {
    let r = root_with_shim();
    let entry = setup::entry(&r.root);
    let e = entry.to_string_lossy().into_owned();
    let before = r"%USERPROFILE%\bin;C:\Tools;;C:\Program Files\Git\cmd";
    let s = mem(before, true);

    assert_eq!(path_entry::install(&s, &entry).unwrap(), Change::Added);
    assert_eq!(text(&s), format!("{e};{before}"));
    assert!(s.read().unwrap().unwrap().expand, "REG_EXPAND_SZ kept");
    assert!(path_entry::is_first(&s, &entry).unwrap());
    // Idempotent.
    assert_eq!(path_entry::install(&s, &entry).unwrap(), Change::Unchanged);

    assert_eq!(path_entry::uninstall(&s, &entry).unwrap(), Change::Removed);
    assert_eq!(
        text(&s),
        before,
        "byte-identical rest, empty entry included"
    );
    assert_eq!(path_entry::uninstall(&s, &entry).unwrap(), Change::Absent);
}

#[test]
fn t36_only_the_exact_entry_is_owned() {
    let r = root_with_shim();
    let entry = setup::entry(&r.root);
    let e = entry.to_string_lossy().into_owned();
    // Lookalikes that are not the app's entry: a trailing slash, a sub-folder, a prefix.
    let others = [
        format!("{e}\\"),
        format!("{e}\\sub"),
        format!("{e}2"),
        r"C:\Tools".to_string(),
    ];
    let before = others.join(";");
    let s = mem(&format!("{before};{}", e.to_uppercase()), false);
    // A later copy (any case) is moved to the front, not duplicated.
    assert_eq!(path_entry::install(&s, &entry).unwrap(), Change::Moved);
    assert_eq!(text(&s), format!("{e};{before}"));
    assert!(!s.read().unwrap().unwrap().expand, "REG_SZ kept");
    assert_eq!(path_entry::uninstall(&s, &entry).unwrap(), Change::Removed);
    assert_eq!(text(&s), before, "lookalikes untouched");
}

#[test]
fn t41_npm_codex_and_the_shim_itself_are_never_the_real_binary() {
    let r = root_with_shim();
    let npm_tree = file(&r.dir.join(r"node\node_modules\@openai\codex\bin\codex.exe"));
    let npm_cmd = file(&r.dir.join(r"AppData\Roaming\npm\codex.cmd"));
    let npm_exe = file(&r.dir.join(r"AppData\Roaming\npm\codex.exe"));
    let ps1 = file(&r.dir.join(r"tools\codex.ps1"));
    let shim = r.root.bin_dir().join("codex.exe");
    let missing = r.dir.join(r"nowhere\codex.exe");
    let rp = r.root.path();
    assert_eq!(
        resolve::acceptable(&npm_tree, rp),
        Err(resolve::Rejected::Npm)
    );
    assert_eq!(
        resolve::acceptable(&npm_cmd, rp),
        Err(resolve::Rejected::Npm)
    );
    assert_eq!(
        resolve::acceptable(&npm_exe, rp),
        Err(resolve::Rejected::Npm)
    );
    assert_eq!(
        resolve::acceptable(&ps1, rp),
        Err(resolve::Rejected::NotExe)
    );
    assert_eq!(
        resolve::acceptable(&shim, rp),
        Err(resolve::Rejected::InsideDataRoot)
    );
    assert_eq!(
        resolve::acceptable(&missing, rp),
        Err(resolve::Rejected::Missing)
    );

    // A settings.json naming one of them is ignored by the shim.
    for bad in [&npm_exe, &shim] {
        let mut s = Settings::load(&r.root).unwrap().settings();
        s.real_codex_path = Some(bad.to_string_lossy().into_owned());
        s.save(&r.root).unwrap();
        assert_eq!(resolve::real_codex(rp, &Desktop::default()), None);
    }
}

#[test]
fn t41_enable_prefers_the_desktop_bundle_and_checks_the_matrix() {
    let r = root_with_shim();
    let desktop = file(&r.dir.join(r"Programs\OpenAI\Codex\bin\codex.exe"));
    let other = file(&r.dir.join(r"other\codex.exe"));
    let npm = file(&r.dir.join(r"x\node_modules\@openai\codex\codex.exe"));
    let s = mem(r"C:\Tools", true);

    // npm first in the list: skipped; the desktop bundle (0.179.0, read verified) wins.
    let versions = [
        (desktop.as_path(), "0.179.0"),
        (other.as_path(), "0.179.0"),
        (npm.as_path(), "0.170.0"),
    ];
    let en = setup::enable(
        &r.root,
        &[npm.clone(), desktop.clone(), other.clone()],
        version_of(&versions),
        &s,
    )
    .unwrap();
    assert_eq!(
        (en.real.as_path(), en.version.as_str()),
        (desktop.as_path(), "0.179.0")
    );
    assert_eq!(en.change, Change::Added);
    assert_eq!(stored(&r.root), Some(desktop.clone()));
    let st = setup::status(&r.root, &s, &Desktop::default());
    assert!(st.first && st.shim_present);

    // A version the matrix does not list, or lists without a verified read: refused, and
    // nothing else changes.
    for v in ["0.180.0", "0.170.0"] {
        let s2 = mem(r"C:\Tools", true);
        let versions = [(other.as_path(), v)];
        let err = setup::enable(
            &r.root,
            std::slice::from_ref(&other),
            version_of(&versions),
            &s2,
        )
        .unwrap_err();
        assert!(err.contains(v), "{err}");
        assert_eq!(text(&s2), r"C:\Tools");
    }
    assert_eq!(stored(&r.root), Some(desktop));

    assert_eq!(setup::disable(&r.root, &s).unwrap(), Change::Removed);
    assert_eq!(text(&s), r"C:\Tools");
}

#[test]
fn t41_enable_without_the_shim_binary_changes_nothing() {
    let r = root_with_shim();
    std::fs::remove_file(r.root.bin_dir().join("codex.exe")).unwrap();
    let real = file(&r.dir.join(r"other\codex.exe"));
    let s = mem(r"C:\Tools", true);
    let versions = [(real.as_path(), "0.179.0")];
    assert!(
        setup::enable(
            &r.root,
            std::slice::from_ref(&real),
            version_of(&versions),
            &s
        )
        .is_err()
    );
    assert_eq!(text(&s), r"C:\Tools");
    assert_eq!(stored(&r.root), None);
}
