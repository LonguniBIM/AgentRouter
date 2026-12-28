//! `aq shim enable | status | disable` on fakes, with a file standing for the User PATH (debug
//! builds only). The same code is behind the window's switch (SPEC §6.5, D40).

use aq_app::testkit::Lab;
use std::process::Command;

#[test]
fn t36_d40_aq_shim_and_the_window_share_one_enable() {
    let lab = Lab::new();
    let bin = lab.cfg.root.bin_dir();
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex.exe"), b"the shim").unwrap();
    let path = lab.dir.join("user-path.txt");
    std::fs::write(&path, r"C:\Tools").unwrap();
    let aq = |verb: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_aq"))
            .args(["shim", verb])
            .envs(lab.env())
            // No desktop bundle of this PC.
            .env("LOCALAPPDATA", &lab.dir)
            .env("AQ_TEST_PATH_FILE", &path)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{verb}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(aq("status").contains("first in PATH: no"));
    assert!(aq("enable").starts_with("Shim enabled: "));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        format!(r"{};C:\Tools", bin.display())
    );
    assert!(aq("status").contains("first in PATH: yes"));
    assert!(!aq("status").contains("is gone"));
    assert!(aq("disable").starts_with("Shim disabled: "));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r"C:\Tools");
}

/// T63 (D80, D82): what `aq shim` says after an update of Codex Desktop from the Microsoft Store.
#[test]
fn t63_aq_shim_status_and_enable_after_a_store_update() {
    let lab = Lab::new();
    let bin = lab.cfg.root.bin_dir();
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex.exe"), b"the shim").unwrap();
    let path = lab.dir.join("user-path.txt");
    std::fs::write(&path, r"C:\Tools").unwrap();
    let store = |v: &str| {
        lab.dir
            .join(format!(r"WindowsApps\OpenAI.Codex_{v}_x64__2p2nqsd0c76g0"))
            .join(r"app\resources\codex.exe")
    };
    let install = |v: &str, version: &str| {
        std::fs::create_dir_all(store(v).parent().unwrap()).unwrap();
        std::fs::copy(lab.cfg.codex.as_ref().unwrap(), store(v)).unwrap();
        std::fs::write(store(v).with_extension("version"), version).unwrap();
    };
    let aq = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_aq"))
            .args(args)
            .envs(lab.env())
            .env_remove("AQ_CODEX_BIN")
            .env("PATH", r"C:\Windows\System32")
            .env("LOCALAPPDATA", &lab.dir)
            .env("AQ_TEST_PATH_FILE", &path)
            .output()
            .unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (
            out.status.code().unwrap(),
            text(&out.stdout),
            text(&out.stderr),
        )
    };
    install("9.0.0.0", "codex-cli 0.179.0");
    assert_eq!(aq(&["shim", "enable"]).0, 0);
    let settings = std::fs::read(lab.cfg.root.settings_json()).unwrap();

    // The Store replaces it by a version that AI Quota does not know.
    std::fs::remove_dir_all(store("9.0.0.0").ancestors().nth(3).unwrap()).unwrap();
    install("26.0.0.0", "codex-cli 0.999.0");
    let (code, out, _) = aq(&["shim", "status"]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("real codex:   {}", store("26.0.0.0").display())),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "the stored path is gone: {}",
            store("9.0.0.0").display()
        )),
        "{out}"
    );
    let (code, out, _) = aq(&["run", "codex", "--", "--version"]);
    assert_eq!((code, out.trim()), (0, "codex-cli 0.999.0"));
    assert_eq!(
        std::fs::read(lab.cfg.root.settings_json()).unwrap(),
        settings
    );

    // Off and on: refused, and the message says that Codex works without the shim.
    assert_eq!(aq(&["shim", "disable"]).0, 0);
    let (code, _, err) = aq(&["shim", "enable"]);
    assert_ne!(code, 0);
    assert!(
        err.contains("0.999.0") && err.contains("Codex works without the shim"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r"C:\Tools");
}
