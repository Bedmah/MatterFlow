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
    if std::env::args_os().nth(1).is_some_and(|s| s == "--version") {
        println!("MatterFlow Linux {}", env!("CARGO_PKG_VERSION"));
        return std::process::ExitCode::SUCCESS;
    }
    if run().inspect_err(|e| eprintln!("MatterFlow: {e}")).is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
static TERMINATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn run() -> eframe::Result {
    if !ui::protocol::launch().map_err(|e| {
        use std::io::ErrorKind;
        let message = match e.kind() {
            ErrorKind::PermissionDenied => Some("Не удалось открыть личную папку MatterFlow. Проверьте владельца и права доступа к каталогу данных (0700). Запускайте приложение от своего имени."),
            ErrorKind::AlreadyExists | ErrorKind::NotADirectory => Some("Не удалось открыть папку данных MatterFlow. Проверьте, не занят ли путь файлом. Сохраните резервную копию и обратитесь к администратору."),
            _ => None,
        };
        if let Some(message) = message {
            eprintln!("{message}");
            if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
                rfd::MessageDialog::new().set_title("MatterFlow")
                    .set_description(message).set_level(rfd::MessageLevel::Error).show();
            }
        }
        eframe::Error::AppCreation(Box::new(e))
    })? {
        return Ok(());
    }
    // The signal handler only sets an atomic. The event loop handles the
    // real close, including encrypted draft flushing, outside signal context.
    unsafe {
        signal_hook_registry::register(libc::SIGTERM, || {
            TERMINATE.store(true, std::sync::atomic::Ordering::Relaxed);
        })
    }.map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    let icon = eframe::egui::IconData {
        rgba: mark::rgba(64),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        centered: true,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(ui::initial_size())
            .with_clamp_size_to_monitor_size(true)
            // Until the first frame supplies the active monitor and its scale.
            .with_min_inner_size([390., 294.])
            .with_app_id("matterflow")
            .with_icon(icon),
        ..Default::default()
    };
    tray_loop::run(
        concat!("MatterFlow ", env!("CARGO_PKG_VERSION")),
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx, true)))),
    )
}
