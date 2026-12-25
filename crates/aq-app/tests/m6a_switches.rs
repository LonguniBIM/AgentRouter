//! D40 in the engine: the Settings switch is `aq shim enable | disable`, on fakes, with a User
//! PATH kept in memory (SPEC §5.7, §6.5; PLAN T36).

use aq_app::Config;
use aq_app::engine::{Cmd, Engine, Mode, ShimView, Snapshot};
use aq_app::testkit::*;
use aq_shim::path_entry::{Memory, PathStore, Value};
use aq_store::lock::WriterLock;
use aq_store::settings::Settings;
use std::sync::Arc;

const BEFORE: &str = r"C:\Tools;%USERPROFILE%\bin;;C:\X\";

fn lab(with_shim: bool) -> (Lab, Arc<Memory>) {
    let mut lab = Lab::new();
    let path = Arc::new(Memory::default());
    path.write(&Value {
        text: BEFORE.into(),
        expand: true,
    })
    .unwrap();
    lab.cfg.user_path = path.clone();
    if with_shim {
        let bin = lab.cfg.root.bin_dir();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("codex.exe"), b"the shim").unwrap();
    }
    (lab, path)
}

fn start(lab: &Lab) -> Engine {
    let w = WriterLock::try_acquire(&lab.cfg.root, aq_store::now_epoch()).ok();
    let e = Engine::start(Arc::new(lab.cfg.clone()), w, Arc::new(|| {}));
    wait_for("start", 30, || {
        let s = e.snapshot();
        s.mode == Mode::Normal && s.shim.is_some()
    });
    e
}

fn route(e: &Engine, on: bool) -> (Arc<Snapshot>, ShimView) {
    e.send(Cmd::ShimRoute(on));
    wait_for("the answer", 30, || {
        e.snapshot()
            .shim
            .as_ref()
            .is_some_and(|v| !v.busy && v.last.is_some() && v.status.present == on)
    });
    let s = e.snapshot();
    let v = s.shim.clone().unwrap();
    (s, v)
}

fn stored_real(cfg: &Config) -> Option<String> {
    Settings::load(&cfg.root)
        .unwrap()
        .settings()
        .real_codex_path
}

#[test]
fn t36_d40_the_switch_adds_and_removes_the_entry() {
    let (lab, path) = lab(true);
    let mut e = start(&lab);
    let v = e.snapshot().shim.clone().unwrap();
    assert!(!v.status.present && v.status.shim_present);

    // The window's copy of the settings is read before enable: no real path in it.
    let older = e.snapshot().settings.clone();
    let (s, v) = route(&e, true);
    assert!(
        matches!(&v.last, Some(Ok(t)) if t.contains("0.179.0")),
        "{:?}",
        v.last
    );
    assert!(v.status.first);
    let entry = lab.cfg.root.bin_dir().to_string_lossy().into_owned();
    assert_eq!(
        path.read().unwrap().unwrap().text,
        format!("{entry};{BEFORE}")
    );
    let real = lab
        .cfg
        .codex
        .as_ref()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(stored_real(&lab.cfg), Some(real.clone()));
    assert_eq!(s.settings.real_codex_path, Some(real.clone()));

    // Saving an older copy does not erase the path the shim needs.
    let mut older = older;
    older.sort = "name".into();
    e.send(Cmd::Settings(Box::new(older)));
    wait_for("saved", 10, || {
        Settings::load(&lab.cfg.root).unwrap().settings().sort == "name"
    });
    assert_eq!(stored_real(&lab.cfg), Some(real));

    let (_, v) = route(&e, false);
    assert!(matches!(v.last, Some(Ok(_))));
    assert_eq!(path.read().unwrap().unwrap().text, BEFORE);
    e.stop();
}

#[test]
fn t41_d40_the_switch_says_why_it_did_not_turn_on() {
    // A version the matrix does not list.
    let (lab, path) = lab(true);
    lab.codex_version("codex-cli 0.999.0");
    let mut e = start(&lab);
    e.send(Cmd::ShimRoute(true));
    wait_for("the answer", 30, || {
        e.snapshot().shim.as_ref().is_some_and(|v| v.last.is_some())
    });
    let v = e.snapshot().shim.clone().unwrap();
    assert!(
        matches!(&v.last, Some(Err(why)) if why.contains("not in the capability matrix")),
        "{:?}",
        v.last
    );
    assert!(!v.status.present);
    assert_eq!(path.read().unwrap().unwrap().text, BEFORE);
    assert_eq!(stored_real(&lab.cfg), None);
    e.stop();
}

#[test]
fn t36_d40_without_the_shim_nothing_changes() {
    let (lab, path) = lab(false);
    let mut e = start(&lab);
    e.send(Cmd::ShimRoute(true));
    wait_for("the answer", 30, || {
        e.snapshot().shim.as_ref().is_some_and(|v| v.last.is_some())
    });
    let v = e.snapshot().shim.clone().unwrap();
    assert!(matches!(&v.last, Some(Err(why)) if why.contains("has no codex.exe")));
    assert_eq!(path.read().unwrap().unwrap().text, BEFORE);
    e.stop();
}
