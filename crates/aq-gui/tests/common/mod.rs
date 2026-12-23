//! The window without a desktop: `egui_kittest` drives the real `App` over the fixture of PLAN §4.
#![allow(dead_code)]

use aq_app::engine::{Cmd, Engine, Mode, Snapshot};
use aq_app::testkit::*;
use aq_gui::app::{App, Backend, NoShell};
use aq_gui::theme;
use aq_store::lock::WriterLock;
use eframe::egui::{Context, FullOutput, Rect, TexturesDelta, Vec2, vec2};
use egui_kittest::{Harness, LazyRenderer, TestRenderer};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// Records commands; applies settings like the engine does.
#[derive(Clone)]
pub struct Fixed(pub Arc<FixedState>);

pub struct FixedState {
    pub snap: Mutex<Arc<Snapshot>>,
    pub sent: Mutex<Vec<Cmd>>,
}

impl Fixed {
    pub fn new(s: Snapshot) -> Fixed {
        Fixed(Arc::new(FixedState {
            snap: Mutex::new(Arc::new(s)),
            sent: Mutex::new(vec![]),
        }))
    }
    pub fn edit(&self, f: impl FnOnce(&mut Snapshot)) {
        let mut g = self.0.snap.lock().unwrap();
        let mut s = (**g).clone();
        f(&mut s);
        *g = Arc::new(s);
    }
    /// Takes the commands sent so far, as text.
    pub fn sent(&self) -> Vec<String> {
        let v: Vec<Cmd> = std::mem::take(&mut *self.0.sent.lock().unwrap());
        v.iter().map(|c| format!("{c:?}")).collect()
    }
}

impl Backend for Fixed {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.0.snap.lock().unwrap().clone()
    }
    fn send(&self, c: Cmd) {
        if let Cmd::Settings(s) = &c {
            let s = (**s).clone();
            self.edit(|x| x.settings = s);
        }
        self.0.sent.lock().unwrap().push(c);
    }
}

pub fn engine(lab: &Lab) -> Engine {
    let w = WriterLock::try_acquire(&lab.cfg.root, aq_store::now_epoch()).ok();
    Engine::start(Arc::new(lab.cfg.clone()), w, Arc::new(|| {}))
}

pub fn settled(s: &Snapshot) -> bool {
    s.mode == Mode::Normal
        && s.in_flight.is_empty()
        && !s.model.units.is_empty()
        && s.model
            .units
            .iter()
            .all(|u| u.row.is_some() || u.account.as_ref().is_some_and(|a| a.hidden))
}

/// The fixture dashboard after one complete read on the fakes (once per test process).
pub fn dashboard() -> &'static (Lab, Snapshot) {
    static D: OnceLock<(Lab, Snapshot)> = OnceLock::new();
    D.get_or_init(|| {
        let lab = Lab::new();
        lab.seed_dashboard();
        lab.save_settings(|s| s.pins = vec!["codex-ext1".into(), "agy-ext5".into()]);
        let mut e = engine(&lab);
        wait_for("the first read", 60, || settled(&e.snapshot()));
        for (id, name) in [
            ("codex-acc1", "Studio chính"),
            ("codex-ext1", "Nguyễn Thị Phương Uyên · dự án Bến Nghé"),
            ("agy-ext3", "Tên có dấu"),
        ] {
            e.send(Cmd::Rename(id.into(), Some(name.into())));
        }
        wait_for("the names", 10, || {
            let s = e.snapshot();
            s.model.units.iter().any(|u| {
                u.unit == "agy-ext3" && u.account.as_ref().is_some_and(|a| a.nickname.is_some())
            }) && settled(&s)
        });
        let s = (*e.snapshot()).clone();
        e.stop();
        (lab, s)
    })
}

/// The software renderer of Windows crashed once (`d3d10warp.dll`) while several tests drew at the
/// same time. It is now created only for a screenshot, and used by one test at a time.
struct OneAtATime(Option<LazyRenderer>);

static DRAWING: Mutex<()> = Mutex::new(());

fn drawing() -> MutexGuard<'static, ()> {
    DRAWING.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TestRenderer for OneAtATime {
    fn handle_delta(&mut self, delta: &mut TexturesDelta) {
        let _one = drawing();
        self.0.as_mut().unwrap().handle_delta(delta);
    }

    fn render(&mut self, ctx: &Context, output: &FullOutput) -> Result<image::RgbaImage, String> {
        let _one = drawing();
        self.0.as_mut().unwrap().render(ctx, output)
    }
}

impl Drop for OneAtATime {
    fn drop(&mut self) {
        let _one = drawing();
        self.0.take();
    }
}

pub type H = Harness<'static, App>;

pub fn window(cfg: aq_app::Config, b: Box<dyn Backend>, size: Vec2, scale: f32) -> H {
    let mut h = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(scale)
        .with_max_steps(12)
        .with_os(eframe::egui::os::OperatingSystem::Windows)
        .with_render_cursor(false)
        .renderer(OneAtATime(Some(LazyRenderer::default())))
        .build_eframe(move |cc| {
            theme::install(&cc.egui_ctx);
            App::new(Arc::new(cfg), b, Box::new(NoShell), aq_store::now_epoch)
        });
    h.run();
    h
}

/// The fixture window and its command log.
pub fn fixture(size: Vec2, scale: f32) -> (H, Fixed) {
    fixture_with(size, scale, |_| {})
}

pub fn fixture_with(size: Vec2, scale: f32, f: impl FnOnce(&mut Snapshot)) -> (H, Fixed) {
    let (lab, snap) = dashboard();
    let b = Fixed::new(snap.clone());
    b.edit(f);
    let h = window(lab.cfg.clone(), Box::new(b.clone()), size, scale);
    b.sent();
    (h, b)
}

pub fn normal() -> Vec2 {
    vec2(958.0, 824.0)
}

/// Every id of the cards on the board, in order.
pub fn ids(h: &H) -> Vec<String> {
    h.state()
        .board()
        .unwrap()
        .cards
        .iter()
        .map(|c| c.id.clone())
        .collect()
}

pub fn card_rect(h: &H, id: &str) -> Option<Rect> {
    let p = &h.state().probe;
    p.iter()
        .find(|(o, w, _)| o == "grid" && w == id)
        .map(|(_, _, r)| *r)
}

/// `AQ_SHOTS=<folder>` keeps screenshots there; otherwise they go under `target`.
pub fn shot(h: &mut H, name: &str) {
    let dir = std::env::var_os("AQ_SHOTS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/shots"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    let img = h.render().expect("render");
    img.save(dir.join(format!("{name}.png"))).unwrap();
}

pub fn wait_app(h: &mut H, what: &str, secs: u64, mut f: impl FnMut(&mut H) -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(secs);
    loop {
        h.run_ok();
        if f(h) {
            return;
        }
        assert!(std::time::Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}
