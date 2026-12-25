//! D47 · T36 by the installer, on a package built in a temporary folder from the debug `aq.exe`
//! and the real `install.ps1`, `install.cmd` and `uninstall.cmd` (SPEC §6.7 "Shim PATH entry").
//!
//! - Install ships `codex.exe` as `bin\codex.exe` and never adds the PATH entry.
//! - Shim enable (the code behind the window's switch, D40) works from the installed `bin\`.
//! - `uninstall.cmd` runs `aq shim disable` first, so the User PATH is byte-identical to before
//!   the enable; then `bin\` and `versions\` are gone and the data is kept.
//!
//! The User PATH is a file here (`AQ_TEST_PATH_FILE`, honoured by debug builds only), the data
//! root and the package are temporary folders, and no Start Menu shortcut is made or removed. The
//! same steps on the release package are in `m8_release.rs` (`t36_release_*`).

use aq_app::testkit::Lab;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

/// A package as `package.ps1` lays it out, with the debug `aq.exe`; `codex.exe` and `aq-gui.exe`
/// stand in by content (the installer only checks that they are listed and match).
fn package(dir: &Path) -> PathBuf {
    let pkg = dir.join("package");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_aq"), pkg.join("aq.exe")).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_aq"), pkg.join("aq-gui.exe")).unwrap();
    std::fs::write(pkg.join("codex.exe"), b"the shim").unwrap();
    std::fs::copy(
        workspace().join("crates/aq-providers/data/capability-matrix.json"),
        pkg.join("capability-matrix.json"),
    )
    .unwrap();
    for f in ["install.ps1", "install.cmd", "uninstall.cmd"] {
        std::fs::copy(workspace().join("scripts/install").join(f), pkg.join(f)).unwrap();
    }
    std::fs::write(pkg.join("VERSION"), VERSION).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&pkg)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let sums: String = names
        .iter()
        .map(|n| {
            let h = Sha256::digest(std::fs::read(pkg.join(n)).unwrap());
            let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
            format!("{hex}  {n}\r\n")
        })
        .collect();
    std::fs::write(pkg.join("SHA256SUMS"), sums).unwrap();
    pkg
}

struct Run {
    code: i32,
    stdout: String,
}

fn out(o: Output) -> Run {
    Run {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned()
            + &String::from_utf8_lossy(&o.stderr),
    }
}

fn cmd(lab: &Lab, path_file: &Path, script: &Path, args: &[&str]) -> Run {
    out(Command::new("cmd")
        .arg("/c")
        .arg(script)
        .arg("-DataRoot")
        .arg(lab.cfg.root.path())
        .args(args)
        .envs(lab.env())
        .env("LOCALAPPDATA", &lab.dir)
        .env("AQ_TEST_PATH_FILE", path_file)
        .stdin(Stdio::null())
        .output()
        .unwrap())
}

fn aq_bin(lab: &Lab, path_file: &Path, args: &[&str]) -> Run {
    out(Command::new(lab.cfg.root.bin_dir().join("aq.exe"))
        .args(args)
        .envs(lab.env())
        // No desktop bundle of this PC.
        .env("LOCALAPPDATA", &lab.dir)
        .env("AQ_TEST_PATH_FILE", path_file)
        .output()
        .unwrap())
}

const BEFORE: &[u8] = br"C:\Tools;;%USERPROFILE%\bin;C:\Last\";

#[test]
fn t36_d47_install_ships_the_shim_and_uninstall_restores_the_user_path() {
    let lab = Lab::new();
    let root = lab.cfg.root.clone();
    let pkg = package(&lab.dir);
    let path_file = lab.dir.join("user-path.txt");
    std::fs::write(&path_file, BEFORE).unwrap();

    // Install: the shim is in bin\, the PATH is not touched.
    let r = cmd(
        &lab,
        &path_file,
        &pkg.join("install.cmd"),
        &["-NoShortcut", "-NoLaunch"],
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    assert!(
        r.stdout
            .contains(&format!("Installed: AI Quota {VERSION} is active."))
    );
    assert!(root.bin_dir().join("codex.exe").is_file());
    assert!(root.bin_dir().join("uninstall.cmd").is_file());
    assert_eq!(
        std::fs::read(&path_file).unwrap(),
        BEFORE,
        "install never adds"
    );
    let s = aq_bin(&lab, &path_file, &["shim", "status"]);
    assert!(s.stdout.contains("shim present: yes"), "{}", s.stdout);
    assert!(s.stdout.contains("first in PATH: no"), "{}", s.stdout);

    // The user turns the shim on (the window's switch runs the same code, D40).
    let e = aq_bin(&lab, &path_file, &["shim", "enable"]);
    assert_eq!(e.code, 0, "{}", e.stdout);
    let on = std::fs::read_to_string(&path_file).unwrap();
    assert!(
        on.starts_with(&format!("{};", root.bin_dir().display())),
        "{on}"
    );

    // Uninstall from the installed bin\ (as a user would): shim off first, then the programs.
    let u = cmd(
        &lab,
        &path_file,
        &root.bin_dir().join("uninstall.cmd"),
        &["-NoShortcut", "-Yes"],
    );
    assert_eq!(u.code, 0, "{}", u.stdout);
    assert!(u.stdout.contains("Shim disabled"), "{}", u.stdout);
    assert!(u.stdout.contains("Uninstalled: AI Quota."), "{}", u.stdout);
    assert_eq!(
        std::fs::read(&path_file).unwrap(),
        BEFORE,
        "byte-identical after uninstall"
    );
    assert!(!root.bin_dir().exists());
    assert!(!root.versions_dir().exists());
    assert!(root.state_db().is_file(), "the data is kept");
    assert!(root.settings_json().is_file(), "the data is kept");

    // Again: nothing to do.
    let again = cmd(&lab, &path_file, &pkg.join("uninstall.cmd"), &["-Yes"]);
    assert_eq!(again.code, 0, "{}", again.stdout);
    assert!(again.stdout.contains("nothing to do"), "{}", again.stdout);
    assert_eq!(std::fs::read(&path_file).unwrap(), BEFORE);
}

/// D47 "before it deletes anything": when the shim cannot be turned off, nothing is deleted.
#[test]
fn t36_d47_uninstall_deletes_nothing_when_disable_fails() {
    let lab = Lab::new();
    let root = lab.cfg.root.clone();
    let pkg = package(&lab.dir);
    let path_file = lab.dir.join("user-path.txt");
    std::fs::write(&path_file, BEFORE).unwrap();
    let r = cmd(
        &lab,
        &path_file,
        &pkg.join("install.cmd"),
        &["-NoShortcut", "-NoLaunch"],
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    assert_eq!(aq_bin(&lab, &path_file, &["shim", "enable"]).code, 0);
    let on = std::fs::read(&path_file).unwrap();

    // A PATH that cannot be written: the file is read-only.
    let mut perm = std::fs::metadata(&path_file).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&path_file, perm.clone()).unwrap();
    let u = cmd(
        &lab,
        &path_file,
        &pkg.join("uninstall.cmd"),
        &["-NoShortcut", "-Yes"],
    );
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(&path_file, perm).unwrap();

    assert_eq!(u.code, 4, "{}", u.stdout);
    assert!(u.stdout.contains("nothing was deleted"), "{}", u.stdout);
    assert_eq!(std::fs::read(&path_file).unwrap(), on);
    assert!(root.bin_dir().join("codex.exe").is_file());
    assert!(root.versions_dir().join(VERSION).join("aq.exe").is_file());
}

/// A running program of the installed build stops the uninstall before anything changes.
#[test]
fn t36_d47_uninstall_refuses_while_a_program_of_the_build_runs() {
    let lab = Lab::new();
    let root = lab.cfg.root.clone();
    let pkg = package(&lab.dir);
    let path_file = lab.dir.join("user-path.txt");
    std::fs::write(&path_file, BEFORE).unwrap();
    let r = cmd(
        &lab,
        &path_file,
        &pkg.join("install.cmd"),
        &["-NoShortcut", "-NoLaunch"],
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    assert_eq!(aq_bin(&lab, &path_file, &["shim", "enable"]).code, 0);
    let on = std::fs::read(&path_file).unwrap();

    // A long-running program from versions\<v>\: the installed aq.exe waiting on its stdin is not
    // available, so a copy of cmd.exe under versions\ stands for it.
    let busy = root.versions_dir().join(VERSION).join("busy.exe");
    std::fs::copy(
        Path::new(
            &std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into()),
        ),
        &busy,
    )
    .unwrap();
    let mut child = Command::new(&busy)
        .args(["/c", "ping", "-n", "30", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let u = cmd(
        &lab,
        &path_file,
        &pkg.join("uninstall.cmd"),
        &["-NoShortcut", "-Yes"],
    );
    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(u.code, 3, "{}", u.stdout);
    assert!(u.stdout.contains("Nothing changed."), "{}", u.stdout);
    assert_eq!(std::fs::read(&path_file).unwrap(), on, "the shim stays on");
    assert!(root.bin_dir().join("codex.exe").is_file());
}
