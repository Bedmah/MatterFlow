#![cfg_attr(windows, windows_subsystem = "windows")]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
mod ui;
fn main() -> eframe::Result {
    if std::env::var_os("MATTERFLOW_DIAGNOSTICS").is_some() {
        use tracing_subscriber::{Layer, prelude::*};
        let layer = tracing_subscriber::fmt::layer()
            .with_writer(std::io::stderr)
            .with_filter(tracing_subscriber::filter::filter_fn(|m| {
                m.target().starts_with("matterflow::")
            }));
        let _ = tracing_subscriber::registry().with(layer).try_init();
    }
    let icon = eframe::egui::IconData {
        rgba: mark::rgba(64),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        centered: true,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1040., 710.])
            .with_min_inner_size([700., 510.])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        concat!("MatterFlow ", env!("CARGO_PKG_VERSION"), " Beta"),
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx, true)))),
    )
}
