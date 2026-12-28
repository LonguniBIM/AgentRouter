//! T63 (SPEC §5.7, D80): the shim follows Codex Desktop when an update moved it. The packages are
//! folders in a temporary directory; `fake-codex` is every `codex.exe`.

mod common;

use aq_shim::launch::{Context, Why};
use aq_shim::path_entry::Memory;
use aq_shim::resolve::{Desktop, Packages};
use aq_shim::setup;
use aq_store::settings::Settings;
use common::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Pc {
    lab: Lab,
}

impl Pc {
    /// `acc1` is routed. The stored path is `at`, where nothing is installed.
    fn new(at: impl Fn(&Pc) -> PathBuf) -> Pc {
        let mut pc = Pc { lab: Lab::routed() };
        pc.lab.real = at(&pc);
        let s = Settings {
            real_codex_path: Some(pc.lab.real.to_string_lossy().into_owned()),
            ..Settings::default()
        };
        s.save(&pc.lab.root).unwrap();
        pc
    }

    fn classic(&self) -> PathBuf {
        self.lab
            .dir
            .join(r"local\Programs\OpenAI\Codex\bin\codex.exe")
    }

    fn package(&self, full_name: &str) -> PathBuf {
        self.lab
            .dir
            .join("WindowsApps")
            .join(full_name)
            .join(r"app\resources\codex.exe")
    }

    fn store(&self, version: &str) -> PathBuf {
        self.package(&format!("OpenAI.Codex_{version}_x64__2p2nqsd0c76g0"))
    }

    fn desktop(&self) -> Desktop {
        Desktop {
            classic: Some(self.classic()),
            packages: Packages::Folder(self.lab.dir.join("WindowsApps")),
        }
    }

    /// Where the shim ends, and why; `None` = no real `codex`.
    fn plan(&self) -> Option<(PathBuf, Why)> {
        let ctx = Context {
            desktop: self.desktop(),
            ..self.lab.ctx()
        };
        aq_shim::launch::decide_and_spawn(&ctx, now(), &aq_shim::launch::NoHooks, |p| p.clone())
            .ok()
            .map(|(p, _, _)| (p.real, p.why))
    }

    fn shim(&self) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_aq-shim"));
        self.lab.child_env(&mut c);
        c.env("FAKE_CODEX_ECHO", "1").arg("a b").output().unwrap()
    }

    /// The window read `acc1` with the program at `exe`.
    fn read_with(&self, exe: &Path, version: &str) {
        let id = aq_shim::launch::binary_id(exe);
        self.lab.publish_as(ID1, IDENT1, 60.0, now(), version, id);
        self.lab.set_target(ID1, IDENT1, 1, now());
    }

    fn settings(&self) -> Vec<u8> {
        std::fs::read(self.lab.root.settings_json()).unwrap()
    }
}

fn install(exe: &Path) {
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::copy(fake_codex(), exe).unwrap();
}

fn head(o: &Output) -> Value {
    let line = o.stdout.split(|&b| b == b'\n').next().unwrap();
    serde_json::from_slice(line).unwrap_or(Value::Null)
}

#[test]
fn t63_after_a_store_update_codex_runs_and_is_routed_again_after_the_next_read() {
    let pc = Pc::new(|p| p.store("9.0.0.0"));
    let settings = pc.settings();
    let new = pc.store("26.0.0.0");
    install(&new);

    // Not read yet: the new program, with the default login.
    let (real, why) = pc.plan().unwrap();
    assert_eq!(real, new);
    assert!(matches!(why, Why::Contract(_)), "{why:?}");
    let o = pc.shim();
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(!o.stderr.starts_with(b"aq: "), "{o:?}");
    assert_eq!(head(&o)["codexHome"], Value::Null);

    // Read, a version that the shim is not for: the same.
    pc.read_with(&new, "0.999.0");
    let (real, why) = pc.plan().unwrap();
    assert_eq!(real, new);
    assert!(matches!(why, Why::Contract(_)), "{why:?}");

    // Read, a version with `shimWraps`: routed.
    pc.read_with(&new, "0.179.0");
    assert_eq!(pc.plan(), Some((new.clone(), Why::Target)));
    let home = head(&pc.shim())["codexHome"].as_str().unwrap().to_string();
    assert_eq!(PathBuf::from(home), pc.lab.gen_dir(ID1, 1));

    let st = setup::status(&pc.lab.root, &Memory::default(), &pc.desktop());
    assert_eq!((st.real, st.gone), (Some(new), Some(pc.store("9.0.0.0"))));
    assert_eq!(pc.settings(), settings, "nothing is written");
}

#[test]
fn t63_which_codex_desktop_is_followed() {
    let real = |pc: &Pc| pc.plan().map(|p| p.0);

    // Two packages: the higher number.
    let pc = Pc::new(|p| p.store("8.0.0.0"));
    install(&pc.store("9.0.0.0"));
    install(&pc.store("26.0.0.0"));
    assert_eq!(real(&pc), Some(pc.store("26.0.0.0")));
    // The classic one goes first.
    install(&pc.classic());
    assert_eq!(real(&pc), Some(pc.classic()));
    // The stored one is there again: it is used.
    install(&pc.store("8.0.0.0"));
    assert_eq!(real(&pc), Some(pc.store("8.0.0.0")));

    // The classic one was replaced by the Store's.
    let pc = Pc::new(Pc::classic);
    install(&pc.store("9.0.0.0"));
    assert_eq!(real(&pc), Some(pc.store("9.0.0.0")));
}

#[test]
fn t63_what_is_never_followed_ends_with_127() {
    let gone = |pc: &Pc| {
        let settings = pc.settings();
        assert_eq!(pc.plan(), None);
        let o = pc.shim();
        assert_eq!((o.status.code(), o.stdout.len()), (Some(127), 0), "{o:?}");
        let err = String::from_utf8(o.stderr).unwrap();
        assert!(err.starts_with("aq: ") && err.lines().count() == 1, "{err}");
        let st = setup::status(&pc.lab.root, &Memory::default(), &pc.desktop());
        assert_eq!((st.real, st.gone), (None, None));
        assert_eq!(pc.settings(), settings);
    };
    // Nothing installed.
    let pc = Pc::new(|p| p.store("9.0.0.0"));
    gone(&pc);
    // Another publisher, another package.
    install(&pc.package("OpenAI.Codex_26.0.0.0_x64__aaaaaaaaaaaaa"));
    install(&pc.package("OpenAI.CodexTools_26.0.0.0_x64__2p2nqsd0c76g0"));
    gone(&pc);
    // A stored path that is not a Codex Desktop.
    let pc = Pc::new(|p| p.lab.dir.join(r"tools\codex.exe"));
    install(&pc.store("26.0.0.0"));
    install(&pc.classic());
    gone(&pc);
}
