// No console window behind the GUI in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod engine;
mod input;
mod kit;
mod os;
mod shots;
mod theme;
mod views;

use eframe::egui;

fn main() -> eframe::Result {
    // `--screenshots <dir>` runs a scripted demo and saves PNGs (see shots.rs).
    let args: Vec<String> = std::env::args().collect();
    let screenshot_dir = args.iter().position(|a| a == "--screenshots").and_then(|i| args.get(i + 1)).map(Into::into);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Multi-threaded Number Processing")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1180.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "mt-number-processing",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(app::App::new(screenshot_dir)))
        }),
    )
}
