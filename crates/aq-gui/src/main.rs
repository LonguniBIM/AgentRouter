//! `aq-gui.exe`: takes the writer lock, starts the engine and opens the window (SPEC §6.2).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aq_app::Config;
use aq_app::engine::Engine;
use aq_gui::app::App;
use aq_gui::{shell::Desktop, theme};
use aq_store::activation::focus_event_name;
use aq_store::lock::WriterLock;
use eframe::egui;
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    // V9 measures how soon the published state is on screen, and what takes the time.
    let launched = std::time::Instant::now();
    let traced = std::env::var_os("AQ_TRACE_START").is_some();
    let trace = move |what: &str| {
        if traced {
            eprintln!("{what} {}", launched.elapsed().as_millis());
        }
    };
    let _ = aq_providers::job::contain_process();
    let cfg = match Config::from_env() {
        Ok(c) => Arc::new(c),
        Err(e) => {
            eprintln!("aq-gui: {e}");
            std::process::exit(1);
        }
    };
    let writer = match WriterLock::try_acquire(&cfg.root, aq_store::now_epoch()) {
        Ok(w) => Some(w),
        // The lock is busy: another window comes to the front and this one exits. If it is a
        // headless read or an activation instead, this window waits, read-only.
        Err(_) if aq_store::events::signal(&focus_event_name(&cfg.root)) => return Ok(()),
        Err(_) => None,
    };
    trace("lock-ms");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("AI Quota")
            .with_inner_size([958.0, 824.0])
            .with_min_inner_size([650.0, 520.0])
            // Limited to the usable height of the screen (§2 Sizes).
            .with_clamp_size_to_monitor_size(true),
        // ADR 0001. Test builds also contain wgpu, which eframe would prefer.
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "AI Quota",
        options,
        Box::new(move |cc| {
            trace("window-ms");
            theme::install(&cc.egui_ctx);
            let shell = Desktop::new(&cc.egui_ctx, &cfg.root);
            let ctx = cc.egui_ctx.clone();
            trace("shell-ms");
            let engine =
                Engine::start(cfg.clone(), writer, Arc::new(move || ctx.request_repaint()));
            let mut app = App::new(cfg, Box::new(engine), Box::new(shell), aq_store::now_epoch);
            app.on_first_cards = Some(Box::new(move || trace("first-cards-ms")));
            Ok(Box::new(app))
        }),
    )
}
