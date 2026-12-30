use super::*;
use crate::controller::links::valid_uri;
use services::Page;
use std::{
    cell::RefCell, collections::VecDeque, fs::File, os::unix::net::UnixDatagram, time::Instant,
};
#[derive(Default)]
struct Channel {
    lock: Option<File>,
    socket: Option<UnixDatagram>,
    queue: VecDeque<(Instant, String)>,
}
thread_local! {static PIPE:RefCell<Channel>=RefCell::default();}
fn socket_path(dir: &std::path::Path, handle: &File) -> std::path::PathBuf {
    use std::os::fd::AsRawFd;
    let path = dir.join("session.sock");
    if path.as_os_str().len() < 108 { path } else {
        format!("/proc/self/fd/{}/session.sock", handle.as_raw_fd()).into()
    }
}
#[test]
fn long_profile_socket_roundtrip() {
    let dir = std::env::temp_dir().join(format!("mf-{}-{}",rand::random::<u64>(),"я".repeat(60)));
    std::fs::create_dir(&dir).unwrap();
    let first=File::open(&dir).unwrap();
    let second=File::open(&dir).unwrap();
    let rx=UnixDatagram::bind(socket_path(&dir,&first)).unwrap();
    rx.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    UnixDatagram::unbound().unwrap().send_to(b"ok",socket_path(&dir,&second)).unwrap();
    let mut buffer=[0;2];
    assert_eq!(rx.recv(&mut buffer).unwrap(),2);
    assert_eq!(&buffer,b"ok");
    std::fs::remove_file(dir.join("session.sock")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
pub fn launch() -> std::io::Result<bool> {
    let mut args = std::env::args().skip(1);
    let uri = match args.next().as_deref() {
        Some("--open-uri") => args
            .next()
            .filter(|s| valid_uri(s))
            .ok_or(std::io::ErrorKind::InvalidInput)?,
        Some(s) if valid_uri(s) => s.to_owned(),
        None | Some("--autostart") => String::new(),
        _ => return Err(std::io::ErrorKind::InvalidInput.into()),
    };
    let dir = matterflow::updates::local()?;
    // Resolve through a directory fd when the UTF-8 path exceeds sockaddr_un.
    // The fd stays open through bind/send_to. The socket is still inside the
    // private profile, so older clients and different sessions share the lock.
    let directory = File::open(&dir)?;
    let path = socket_path(&dir, &directory);
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("session.lock"))?;
    if let Err(e) = fs2::FileExt::try_lock_exclusive(&lock) {
        if e.kind() != std::io::ErrorKind::WouldBlock {
            return Err(e);
        }
        let socket = UnixDatagram::unbound()?;
        socket.set_write_timeout(Some(Duration::from_secs(1)))?;
        for _ in 0..10 {
            if socket.send_to(uri.as_bytes(), &path).is_ok() {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(50))
        }
        return Err(std::io::ErrorKind::TimedOut.into());
    }
    let _ = std::fs::remove_file(&path);
    let socket = UnixDatagram::bind(path)?;
    socket.set_nonblocking(true)?;
    PIPE.with_borrow_mut(|p| {
        p.lock = Some(lock);
        p.socket = Some(socket);
        if !uri.is_empty() {
            p.queue.push_back((Instant::now(), uri))
        }
    });
    Ok(true)
}
pub(super) fn restore(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}
pub(super) fn install_stamp() -> Option<String> {
    Some(format!("update-{}", env!("CARGO_PKG_VERSION")))
}
pub(super) fn settings(ui: &mut Ui, l: Lang, _: Option<&Controller>) {
    if ui
        .button(l.t(
            "Открывать ссылки mattermost:// в MatterFlow",
            "Use MatterFlow for mattermost://",
        ))
        .clicked()
    {
        let ok = std::process::Command::new("xdg-mime")
            .args([
                "default",
                "matterflow.desktop",
                "x-scheme-handler/mattermost",
            ])
            .status()
            .is_ok_and(|s| s.success());
        ui.data_mut(|d| d.insert_temp(Id::new("protocol"), ok));
    }
    if let Some(ok) = ui.data(|d| d.get_temp::<bool>(Id::new("protocol"))) {
        ui.label(if ok {
            l.t("Готово", "Done")
        } else {
            l.t(
                "Не удалось зарегистрировать обработчик",
                "Registration failed",
            )
        });
    }
}
pub(super) fn pump(app: &mut App, ctx: &Context) {
    PIPE.with_borrow_mut(|p| {
        if let Some(socket) = &p.socket {
            ctx.request_repaint_after(Duration::from_millis(500));
            let mut b = [0; 8193];
            if p.queue.len() < 16
                && let Ok(n) = socket.recv(&mut b)
                && n < b.len()
                && let Ok(s) = std::str::from_utf8(&b[..n])
                && (s.is_empty() || valid_uri(s))
            {
                p.queue.push_back((Instant::now(), s.into()))
            }
        }
    });
    let Some((at, uri)) = PIPE.with_borrow(|p| p.queue.front().cloned()) else {
        return;
    };
    if app.pending_uri.is_none() {
        app.desktop.hidden = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        app.pending_uri = Some(at);
    }
    let all = std::iter::once(Page::Mattermost)
        .chain(app.dock.natives.keys().copied())
        .collect::<Vec<_>>();
    let mut matches = Vec::new();
    let mut busy = false;
    for page in all {
        if let Some(s) = app.dock.controller(&app.state, page) {
            // A background-disabled account can be paused while another tab is open.
            // select() resumes it. Never re-enable an explicitly disabled account.
            if !match page {
                Page::Mattermost => app.dock.cfg.mm,
                Page::Native(i) => app.dock.cfg.native.get(&i).is_some_and(|v| v.enabled),
                _ => false,
            } {
                continue;
            }
            busy |= !s.paused
                && (s.form.busy || s.api.is_some() && (s.chat.teams.is_empty() || s.chat.listing));
            if s.accepts_uri(&uri) {
                matches.push(page)
            }
        }
    }
    if busy && !uri.is_empty() && at.elapsed() < Duration::from_secs(14) {
        ctx.request_repaint_after(Duration::from_millis(100));
        return;
    }
    let mut selected = None;
    if !uri.is_empty() {
        if matches.len() == 1 {
            selected = matches.first().copied();
        } else {
            if app.dock.page.web() {
                app.dock.select(ctx, &mut app.state, Page::Settings);
            }
            let l = app.lang;
            let mut cancel = false;
            let modal = kit::modal("uri-account").show(ctx, |ui| {
                ui.set_width(325.);
                if matches.is_empty() {
                    ui.label(l.t(
                        "Нет подключённого аккаунта для этой ссылки. Проверьте адрес и команду.",
                        "No connected account matches this link. Check the server and team.",
                    ));
                } else {
                    ui.label(title(l.t("Открыть в аккаунте", "Open with account"), 17.));
                    for p in &matches {
                        if let Some(s) = app.dock.controller(&app.state, *p)
                            && ui
                                .button(format!("{} · @{}", app.dock.label(*p), s.chat.me.username))
                                .clicked()
                        {
                            selected = Some(*p);
                        }
                    }
                }
                cancel = ui.button(l.t("Закрыть", "Close")).clicked();
            });
            if selected.is_none() && !cancel && !modal.should_close() {
                return;
            }
        }
    }
    if let Some(page) = selected {
        app.dock.select(ctx, &mut app.state, page);
        if let Some(s) = app.dock.controller_mut(&mut app.state, page) {
            s.dispatch_uri(&uri);
        }
    }
    app.pending_uri = None;
    PIPE.with_borrow_mut(|p| {
        p.queue.pop_front();
    });
    ctx.request_repaint();
}
