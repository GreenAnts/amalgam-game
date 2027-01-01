//! Amalgam desktop client: a visual front end over the engine client API.
//! It owns no rules; see AGENTS.md "GUI constraints".

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod board;
mod config;
mod game;
mod icons;
mod keys;
mod lab;
mod nav;
mod openings;
mod replay;
mod shell;
mod terminal;
mod theme;
mod ui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Amalgam")
            // Start maximized so the board takes the full height of whatever
            // screen this is; the size is only the fallback where a window
            // cannot be maximized.
            .with_maximized(true)
            .with_inner_size([1600.0, 900.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Amalgam",
        options,
        Box::new(|cc| Ok(Box::new(app::AmalgamApp::new(cc)))),
    )
}
