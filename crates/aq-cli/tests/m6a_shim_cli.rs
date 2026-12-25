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
    assert!(aq("disable").starts_with("Shim disabled: "));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r"C:\Tools");
}
