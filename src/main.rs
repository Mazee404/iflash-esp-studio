// Avoids the extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod esp;
mod flash;
mod history;
mod job;
mod path_picker;
mod ports;
mod theme;
mod updater;
mod util;

use eframe::egui;

/// Window/taskbar icon (64×64 RGBA), generated from the same artwork used for
/// the in-app logo and the AppImage/desktop icon (`packaging/iflash-esp-studio.png`).
const ICON_SIZE: u32 = 64;
const ICON_RGBA: &[u8] = include_bytes!("icon.rgba");

fn main() -> eframe::Result<()> {
    let icon = egui::IconData {
        rgba: ICON_RGBA.to_vec(),
        width: ICON_SIZE,
        height: ICON_SIZE,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(util::APP_NAME)
            .with_app_id(util::APP_ID)
            .with_icon(std::sync::Arc::new(icon))
            .with_inner_size([1040.0, 760.0])
            .with_min_inner_size([820.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        util::APP_ID,
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
