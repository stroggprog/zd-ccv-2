mod app;
// The card parser is GUI-free and lands with its tests in Stage 2;
// the viewer UI starts using it in Stage 3.
#[allow(dead_code)]
mod card;
mod files;
mod version;

use clap::Parser;
use eframe::egui;

fn main() -> eframe::Result {
    let cli = app::Cli::parse();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([700.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "zd-ccv",
        options,
        Box::new(|cc| Ok(Box::new(app::ZdCcvApp::new(cli, cc)))),
    )
}
