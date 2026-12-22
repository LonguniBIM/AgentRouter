//! Dashboard shell. M4 builds the real UI; this only proves the window, size limits and font.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

fn load_segoe(ctx: &egui::Context) {
    // egui's bundled font lacks Vietnamese glyphs (ADR 0001); nicknames may contain them.
    let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "segoe".into(),
        std::sync::Arc::new(egui::FontData::from_owned(bytes)),
    );
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.insert(0, "segoe".into());
    }
    ctx.set_fonts(fonts);
}

struct Shell;

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("AI Quota");
            ui.label(format!(
                "v{} — dashboard arrives in milestone M4",
                env!("CARGO_PKG_VERSION")
            ));
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("AI Quota")
            .with_inner_size([958.0, 824.0])
            .with_min_inner_size([650.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "AI Quota",
        options,
        Box::new(|cc| {
            load_segoe(&cc.egui_ctx);
            Ok(Box::new(Shell))
        }),
    )
}
