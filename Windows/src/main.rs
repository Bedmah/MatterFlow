#![cfg_attr(windows, windows_subsystem = "windows")]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
mod tray_loop;
mod ui;
fn main() -> std::process::ExitCode {
    // A panic payload or a platform error may contain personal data.
    // The distributed GUI has no stdout/stderr diagnostic channel.
    #[cfg(not(debug_assertions))]
    std::panic::set_hook(Box::new(|_| {}));
    if run().is_ok() {
        std::process::ExitCode::SUCCESS
    } else if std::env::args_os().nth(1).is_some_and(|s|s=="--updated"){
        std::process::ExitCode::FAILURE
    } else {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
            let text: Vec<_> =
                "Не удалось открыть окно MatterFlow. / Cannot open the MatterFlow window.\0"
                    .encode_utf16()
                    .collect();
            let title: Vec<_> = "MatterFlow\0".encode_utf16().collect();
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
        std::process::ExitCode::FAILURE
    }
}
fn run() -> eframe::Result {
    if !ui::protocol::launch() {
        return Ok(());
    }
    let icon = eframe::egui::IconData {
        rgba: mark::rgba(64),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        centered: true,
        event_loop_builder: Some(ui::paste_hook()),
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1040., 710.])
            .with_min_inner_size([700., 510.])
            .with_icon(icon),
        ..Default::default()
    };
    tray_loop::run(
        concat!("MatterFlow ", env!("CARGO_PKG_VERSION")),
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx, true)))),
    )
}
