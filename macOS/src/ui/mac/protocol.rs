use super::*;
use crate::controller::links::valid_uri;
use services::Page;
use std::{cell::RefCell, collections::VecDeque, time::Instant};

#[derive(Default)]
struct Channel {
    queue: VecDeque<(Instant, String)>,
}
thread_local! {static PIPE:RefCell<Channel>=RefCell::default();}
unsafe extern "C" {
    fn mf_urls();
    fn mf_url(buf: *mut u8, len: usize) -> bool;
}
fn enqueue(uri: String) {
    if valid_uri(&uri) {
        PIPE.with_borrow_mut(|p| {
            if p.queue.len() < 16 {
                p.queue.push_back((Instant::now(), uri))
            }
        })
    }
}
pub fn launch() -> bool {
    unsafe { mf_urls() };
    for uri in std::env::args().skip(1) {
        enqueue(uri)
    }
    true
}
pub(super) fn install_stamp() -> Option<String> {
    Some(format!("mac-{}", env!("MF_VERSION")))
}
pub(super) fn settings(ui: &mut Ui, l: Lang, account: Option<&Controller>) {
    unsafe extern "C" {
        fn mf_default() -> bool;
        fn mf_associate();
        fn mf_link(url: *const std::ffi::c_char);
    }
    if unsafe { mf_default() } {
        ui.label(l.t(
            "MatterFlow открывает ссылки mattermost://",
            "MatterFlow handles mattermost:// links",
        ));
        if let Some(api) = account.and_then(|s| s.api.as_ref())
            && let Some((uri, landing)) = crate::controller::links::handoff_urls(&api.base)
        {
            if ui.button(l.t("Проверить открытие", "Test link")).clicked()
                && let Ok(url) = std::ffi::CString::new(uri)
            {
                unsafe { mf_link(url.as_ptr()) }
            }
            ui.hyperlink_to(
                l.t(
                    "Открыть настройки сервера в браузере",
                    "Open server preferences",
                ),
                landing,
            );
        }
    } else if ui
        .button(l.t(
            "Открывать ссылки mattermost:// в MatterFlow",
            "Open mattermost:// links in MatterFlow",
        ))
        .clicked()
    {
        unsafe { mf_associate() }
    }
}
pub(super) fn confirm_startup(_ctx: &Context) {}
pub(super) fn pump(app: &mut App, ctx: &Context) {
    let mut buf = [0; 8193];
    if unsafe { mf_url(buf.as_mut_ptr(), buf.len()) }
        && let Ok(v) = std::ffi::CStr::from_bytes_until_nul(&buf)
    {
        enqueue(v.to_string_lossy().into_owned())
    }
    let Some((at, uri)) = PIPE.with_borrow(|p| p.queue.front().cloned()) else {
        return;
    };
    if !app.desktop.hwnd.is_null() && app.pending_uri.is_none() {
        app.desktop.hidden = false;
        express::platform::activate(app.desktop.hwnd);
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
