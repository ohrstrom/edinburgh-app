// no console window on Windows
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod ui;

/// Of the directories for settings and cache, and of the window for the system.
const NAME: &str = "edinburgh-gui";

fn main() -> eframe::Result {
    let mut startup = edinburgh_app_core::cli::init(env!("CARGO_PKG_NAME"));
    startup.config.cache = edinburgh_app_core::cache::directory(NAME);

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"));
    let mut viewport = egui::ViewportBuilder::default()
        .with_icon(icon.expect("valid icon"))
        .with_app_id(NAME)
        .with_inner_size([1280.0, 840.0])
        .with_min_inner_size([880.0, 520.0]);
    if cfg!(target_os = "macos") {
        // the top bar is the title bar
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "EDInburgh",
        options,
        Box::new(move |cc| Ok(Box::new(app::GuiApp::new(cc, startup)?))),
    )
}
