//! Windows per-user protocol registration and a session-bound, one-window handoff.
use super::*;
use crate::controller::links::valid_uri;
use services::Page;
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::{self, File},
    io::Write,
    time::Instant,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::{Foundation::*, System::Registry::*, UI::WindowsAndMessaging::*};

#[repr(C)]
struct Packet {
    magic: usize,
    len: u32,
    data: *const u8,
}
const MAGIC: usize = 0x4d464c31;
// Direct WM_COPYDATA from the per-user installer. This is deliberately not a URI
// and is never accepted through a browser or a command line.
const SETUP_EXIT: usize = 0x4d465831;
#[derive(Default)]
struct Channel {
    owner: Option<File>,
    exit_for_setup: bool,
    key: String,
    queue: VecDeque<(Instant, String)>,
}
thread_local! {static PIPE:RefCell<Channel>=RefCell::default();}

/// The lock and the random rendezvous key live under this Windows user's profile.
/// The URI is only transferred in memory. An unauthenticated message is ignored.
pub(super) fn confirm_startup(ctx: &Context) {
    use std::sync::atomic::{AtomicU8, Ordering};
    static STATE: AtomicU8 = AtomicU8::new(0);
    if STATE.load(Ordering::Relaxed) == 2 {
        return;
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [flag, pid] = args.as_slice() else {
        STATE.store(2, Ordering::Relaxed);
        return;
    };
    if flag != "--updated" {
        STATE.store(2, Ordering::Relaxed);
        return;
    }
    if STATE.swap(1, Ordering::Relaxed) == 0 {
        ctx.request_repaint_after(Duration::from_millis(100));
        return;
    }
    STATE.store(2, Ordering::Relaxed);
    let Some(pid) = pid.to_str().and_then(|v| v.parse::<u32>().ok()) else {
        return;
    };
    use windows_sys::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    let name = w(&format!(r"Local\MatterFlow.Update.{pid}"));
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !event.is_null() {
            SetEvent(event);
            CloseHandle(event);
        }
    }
}
pub fn launch() -> bool {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let uri = match args.as_slice() {
        [] => String::new(),
        [flag] if flag == "--autostart" || flag == "--update-failed" => String::new(),
        [flag, pid]
            if flag == "--updated" && pid.to_str().is_some_and(|s| s.parse::<u32>().is_ok()) =>
        {
            String::new()
        }
        [flag, text] if flag == "--open-uri" => match text.to_str().filter(|v| valid_uri(v)) {
            Some(v) => v.to_string(),
            None => return false,
        },
        _ => return false,
    };
    let Some(home) = std::env::var_os("LOCALAPPDATA") else {
        return uri.is_empty();
    };
    let dir = std::path::PathBuf::from(home).join("MatterFlow");
    if fs::create_dir_all(&dir).is_err() {
        return uri.is_empty();
    }
    let path = dir.join("instance.lock");
    // LockFileEx also denies reads by the sender on Windows. The owner
    // instead permits read-only opens while excluding a second writer.
    use std::os::windows::fs::OpenOptionsExt;
    for _ in 0..60 {
        match File::options()
            .create(true)
            .truncate(true)
            .write(true)
            .share_mode(1)
            .open(&path)
        {
            Ok(file) => {
                PIPE.with_borrow_mut(|p| {
                    p.owner = Some(file);
                    p.key = format!("{:032x}", rand::random::<u128>());
                    if !uri.is_empty() {
                        p.queue.push_back((Instant::now(), uri));
                    }
                });
                return true;
            }
            Err(e) if e.raw_os_error() == Some(32) => {}
            Err(_) => return uri.is_empty(),
        }
        if let Ok(data) = fs::read_to_string(&path) {
            let mut fields = data.split_whitespace();
            if let (Some(handle), Some(pid), Some(key)) = (
                fields.next().and_then(|v| v.parse::<usize>().ok()),
                fields.next().and_then(|v| v.parse::<u32>().ok()),
                fields.next(),
            ) && key.len() == 32
            {
                let target = handle as HWND;
                let mut owner = 0;
                // SAFETY: Windows copies the bounded COPYDATASTRUCT before returning.
                unsafe {
                    GetWindowThreadProcessId(target, &mut owner);
                    if owner != 0 && pid == owner {
                        let body = format!("{key}{uri}");
                        let packet = Packet {
                            magic: MAGIC,
                            len: body.len() as u32,
                            data: body.as_ptr(),
                        };
                        let mut reply = 0;
                        AllowSetForegroundWindow(pid);
                        SendMessageTimeoutW(
                            target,
                            WM_COPYDATA,
                            0,
                            (&packet as *const Packet) as isize,
                            SMTO_ABORTIFHUNG | SMTO_BLOCK,
                            5000,
                            &mut reply,
                        );
                        return false;
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    false
}
pub(super) fn ready(hwnd: HWND) {
    PIPE.with_borrow_mut(|p| {
        if let Some(file) = &mut p.owner {
            let _ = writeln!(file, "{} {} {}", hwnd as usize, std::process::id(), p.key);
        }
    });
}
/// Called synchronously in the WM_COPYDATA branch of the top-level window.
pub(super) unsafe fn receive(ptr: LPARAM) -> bool {
    if ptr == 0 {
        return false;
    }
    // SAFETY: WM_COPYDATA guarantees the packet is readable for the duration of this call.
    let packet = unsafe { &*(ptr as *const Packet) };
    if !matches!(packet.magic, MAGIC | SETUP_EXIT)
        || !(32..=4128).contains(&packet.len)
        || packet.data.is_null()
    {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(packet.data, packet.len as usize) };
    PIPE.with_borrow_mut(|p| {
        if p.owner.is_none() {
            return false;
        }
        accept(p, packet.magic, bytes)
    })
}
fn accept(p: &mut Channel, magic: usize, bytes: &[u8]) -> bool {
    if p.key.len() != 32 || bytes.get(..32) != Some(p.key.as_bytes()) {
        return false;
    }
    if magic == SETUP_EXIT && bytes.len() == 32 {
        p.exit_for_setup = true;
        return true;
    }
    if magic != MAGIC || p.exit_for_setup || p.queue.len() >= 8 {
        return false;
    }
    let Ok(uri) = std::str::from_utf8(&bytes[32..]) else {
        return false;
    };
    if !uri.is_empty() && !valid_uri(uri) {
        return false;
    }
    p.queue.push_back((Instant::now(), uri.to_owned()));
    true
}

#[test]
fn setup_exit_is_bound_to_the_current_instance_and_separate_from_links() {
    let key = "84135b7008eb104d99379681b2a488bc";
    let mut pipe = Channel {
        key: key.into(),
        ..Default::default()
    };
    assert!(!accept(&mut pipe, SETUP_EXIT, b""));
    assert!(!accept(&mut pipe, SETUP_EXIT, &[b'a'; 32]));
    assert!(!accept(
        &mut pipe,
        SETUP_EXIT,
        format!("{key}exit").as_bytes()
    ));
    assert!(!accept(&mut pipe, MAGIC, format!("{key}exit").as_bytes()));
    assert!(accept(&mut pipe, MAGIC, key.as_bytes()));
    assert_eq!(pipe.queue.len(), 1);
    assert!(!pipe.exit_for_setup);
    assert!(accept(&mut pipe, SETUP_EXIT, key.as_bytes()));
    assert!(pipe.exit_for_setup);
    assert_eq!(pipe.queue.len(), 1);
    assert!(!accept(&mut pipe, MAGIC, key.as_bytes()));
}
pub(super) fn pump(app: &mut App, ctx: &Context) {
    if PIPE.with_borrow(|p| p.exit_for_setup) {
        // Use the same shutdown path as the Quit tray command, including
        // normal draft persistence, WebView teardown and window settings.
        app.dock.quit = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
        return;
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

const PROG: &str = r"Software\Classes\MatterFlow.Mattermost";
const SCHEME: &str = r"Software\Classes\mattermost";
const CAP: &str = r"Software\MatterFlow\Capabilities";
const REG: &str = r"Software\RegisteredApplications";
const CMD: &str = r"shell\open\command";
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn value(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut data = [0u16; 2048];
    let mut len = (data.len() * 2) as u32;
    // SAFETY: terminated path/name, byte count matches the writable buffer.
    let res = unsafe {
        RegGetValueW(
            root,
            w(key).as_ptr(),
            w(name).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut len,
        )
    };
    match res {
        ERROR_SUCCESS => Some(String::from_utf16_lossy(
            &data[..(len as usize / 2).saturating_sub(1)],
        )),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => None,
        _ => Some(String::new()),
    }
}
pub(super) fn install_stamp() -> Option<String> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MatterFlow";
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if dir != std::path::Path::new(&value(HKEY_CURRENT_USER, key, "InstallLocation")?) {
        return None;
    }
    value(HKEY_CURRENT_USER, key, "QuickSetup").filter(|s| !s.is_empty() && s.len() < 64)
}
fn exists(root: HKEY, key: &str) -> bool {
    let mut h = std::ptr::null_mut();
    unsafe {
        match RegOpenKeyExW(root, w(key).as_ptr(), 0, KEY_READ, &mut h) {
            ERROR_SUCCESS => {
                RegCloseKey(h);
                true
            }
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => false,
            _ => true,
        }
    }
}
fn set(key: &str, name: &str, data: &str) -> bool {
    let data = w(data);
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w(key).as_ptr(),
            w(name).as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        ) == 0
    }
}
fn command(path: &str) -> String {
    format!("\"{path}\" --open-uri \"%1\"")
}
fn owned(key: &str, path: &str) -> bool {
    value(HKEY_CURRENT_USER, key, "MatterFlowOwner").is_some_and(|p| p.eq_ignore_ascii_case(path))
        && value(HKEY_CURRENT_USER, &format!(r"{key}\{CMD}"), "")
            .is_some_and(|v| v.eq_ignore_ascii_case(&command(path)))
        && value(
            HKEY_CURRENT_USER,
            &format!(r"{key}\{CMD}"),
            "DelegateExecute",
        )
        .is_none()
}
fn remove(key: &str) {
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, w(key).as_ptr());
    }
}
fn configure(path: &str, on: bool) -> bool {
    if !on {
        for key in [SCHEME, PROG] {
            if owned(key, path) {
                remove(key)
            }
        }
        if value(HKEY_CURRENT_USER, CAP, "MatterFlowOwner").as_deref() == Some(path) {
            if value(HKEY_CURRENT_USER, REG, "MatterFlow").as_deref() == Some(CAP) {
                unsafe {
                    RegDeleteKeyValueW(
                        HKEY_CURRENT_USER,
                        w(REG).as_ptr(),
                        w("MatterFlow").as_ptr(),
                    );
                }
            }
            remove(CAP);
        }
        return !owned(PROG, path);
    }
    if exists(HKEY_CURRENT_USER, PROG) && !owned(PROG, path)
        || exists(HKEY_CURRENT_USER, CAP)
            && value(HKEY_CURRENT_USER, CAP, "MatterFlowOwner").as_deref() != Some(path)
        || value(HKEY_CURRENT_USER, REG, "MatterFlow").is_some_and(|s| s != CAP)
    {
        return false;
    }
    for key in [PROG, SCHEME] {
        if key == SCHEME
            && exists(HKEY_CLASSES_ROOT, "mattermost")
            && !owned(key, path)
            && !repairable(path, effective(path))
        {
            continue;
        }
        if !set(key, "", "URL:MatterFlow")
            || !set(
                &format!(r"{key}\Application"),
                "ApplicationName",
                "MatterFlow",
            )
            || !set(key, "MatterFlowOwner", path)
            || !set(key, "URL Protocol", "")
            || !set(&format!(r"{key}\DefaultIcon"), "", &format!("\"{path}\",0"))
            || !set(&format!(r"{key}\{CMD}"), "", &command(path))
        {
            return false;
        }
    }
    set(CAP, "MatterFlowOwner", path)
        && set(CAP, "ApplicationName", "MatterFlow")
        && set(CAP, "ApplicationDescription", "Mattermost")
        && set(CAP, "ApplicationIcon", &format!("\"{path}\",0"))
        && set(
            &format!(r"{CAP}\URLAssociations"),
            "mattermost",
            "MatterFlow.Mattermost",
        )
        && set(REG, "MatterFlow", CAP)
}
const INSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MatterFlow";
// Check the command as well as the EXE. An older "%1"-only registration
// starts the right process but loses the link at argument validation.
fn association(kind: i32) -> Option<String> {
    use windows_sys::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, AssocQueryStringW};
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            kind,
            w("mattermost").as_ptr(),
            w("open").as_ptr(),
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    if hr != 0 || len < 2 || len as usize > buf.len() {
        return None;
    }
    String::from_utf16(&buf[..len as usize - 1]).ok()
}
fn effective(path: &str) -> bool {
    use windows_sys::Win32::UI::Shell::{ASSOCSTR_COMMAND, ASSOCSTR_EXECUTABLE};
    association(ASSOCSTR_EXECUTABLE).is_some_and(|s| s.eq_ignore_ascii_case(path))
        && association(ASSOCSTR_COMMAND).is_some_and(|s| s.eq_ignore_ascii_case(&command(path)))
}
fn can_repair(
    path: &str,
    chosen: bool,
    owner: Option<&str>,
    icon: Option<&str>,
    delegated: bool,
) -> bool {
    chosen
        && !delegated
        && owner.is_some_and(|v| v.eq_ignore_ascii_case(path))
        && icon.is_some_and(|v| v.eq_ignore_ascii_case(&format!("\"{path}\",0")))
}
fn repairable(path: &str, chosen: bool) -> bool {
    can_repair(
        path,
        chosen,
        value(HKEY_CURRENT_USER, SCHEME, "MatterFlowOwner").as_deref(),
        value(HKEY_CURRENT_USER, &format!(r"{SCHEME}\DefaultIcon"), "").as_deref(),
        value(
            HKEY_CURRENT_USER,
            &format!(r"{SCHEME}\{CMD}"),
            "DelegateExecute",
        )
        .is_some(),
    )
}
fn launch_url(uri: &str) -> bool {
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w("open").as_ptr(),
            w(uri).as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOW,
        ) as usize
            > 32
    }
}
fn notify() {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}
pub(super) fn settings(ui: &mut Ui, l: Lang, account: Option<&Controller>) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(path) = exe.to_str() else { return };
    let t = |ru, en| l.t(ru, en);
    let err = ui.id().with("protocol-err");
    let status = err.with("status");
    let (at, was, chosen, repair) = ui
        .ctx()
        .data(|d| d.get_temp::<(Instant, bool, bool, bool)>(status))
        .filter(|(at, ..)| at.elapsed().as_secs() < 2)
        .unwrap_or_else(|| {
            let chosen = effective(path);
            (
                Instant::now(),
                owned(PROG, path),
                chosen,
                !owned(SCHEME, path) && repairable(path, chosen),
            )
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(status, (at, was, chosen, repair)));
    let mut on = was;
    kit::toggle(
        ui,
        &mut on,
        t(
            "Открывать ссылки mattermost:// в MatterFlow",
            "Open mattermost:// links in MatterFlow",
        ),
    );
    let mut apply = on != was;
    if on && was {
        if chosen {
            ui.label(small(t(
                "В Windows выбран MatterFlow",
                "MatterFlow is the Windows default",
            )));
            if repair {
                ui.label(t("Другая программа изменила команду открытия ссылок. Восстановите её для этой копии MatterFlow.","Another program changed the protocol command for this copy of MatterFlow."));
                apply = ui
                    .button(t("Восстановить открытие ссылок", "Repair link handling"))
                    .clicked();
            }
            if let Some(s) = account
                && let Some(api) = s.api.as_ref()
                && let Some((uri, landing)) = crate::controller::links::handoff_urls(&api.base)
            {
                if ui
                    .button(t("Проверить открытие", "Test link"))
                    .on_hover_text(t(
                        "Windows откроет этот аккаунт через mattermost://",
                        "Open this account via mattermost:// in Windows",
                    ))
                    .clicked()
                {
                    let ok = effective(path) && launch_url(&uri);
                    ui.ctx().data_mut(|d| d.insert_temp(err, !ok));
                }
                let flag = &s.chat.extra.cfg["EnableDesktopLandingPage"];
                if flag == "false" || flag == false {
                    ui.label(small(t("Сервер отключил переход из браузера в приложение. Ссылки HTTPS откроются в браузере.","This server disables browser handoff. HTTPS links open in your browser.")));
                } else {
                    ui.label(small(t("Для ссылок HTTPS выберите в браузере «Открыть в приложении» и запомните выбор, если сервер это позволяет.","For HTTPS links choose Open in app and remember your choice if supported by your server.")));
                    if ui
                        .button(t(
                            "Открыть страницу выбора в браузере",
                            "Open browser preferences for this server",
                        ))
                        .clicked()
                    {
                        ui.ctx().open_url(OpenUrl::new_tab(landing));
                    }
                }
            } else {
                ui.label(small(t("Ссылки HTTPS сначала открывает браузер. Переход в приложение зависит от настроек сервера.","Your browser handles HTTPS links first. Handoff depends on server settings.")));
            }
        } else {
            ui.label(small(t(
                "В Windows выберите MatterFlow для протокола MATTERMOST.",
                "Choose MatterFlow for the MATTERMOST protocol in Windows.",
            )));
            if ui
                .button(t("Выбрать в Windows", "Choose in Windows"))
                .clicked()
            {
                let ok = launch_url("ms-settings:defaultapps?registeredAppUser=MatterFlow")
                    || launch_url("ms-settings:defaultapps");
                ui.ctx().data_mut(|d| d.insert_temp(err, !ok));
            }
        }
        if ui
            .small_button(t("Обновить статус", "Refresh status"))
            .clicked()
        {
            ui.ctx()
                .data_mut(|d| d.remove::<(Instant, bool, bool, bool)>(status));
            ui.ctx().request_repaint();
        }
    }
    if apply {
        let mut ok = configure(path, on);
        if ok
            && value(HKEY_CURRENT_USER, INSTALL, "InstallLocation")
                .is_some_and(|v| format!(r"{v}\MatterFlow.exe").eq_ignore_ascii_case(path))
        {
            ok = set(INSTALL, "MattermostLinks", if on { "1" } else { "0" });
        }
        notify();
        ui.ctx().data_mut(|d| {
            d.remove::<(Instant, bool, bool, bool)>(status);
            d.insert_temp(err, !ok);
        });
        ui.ctx().request_repaint();
    }
    if ui.ctx().data(|d| d.get_temp::<bool>(err)) == Some(true) {
        ui.colored_label(
            bad_color(),
            t(
                "Не удалось настроить открытие. Проверьте права и выбор приложения в Windows.",
                "Check permissions and your default app in Windows.",
            ),
        );
    }
}

#[test]
fn links22_repair_only_the_selected_installation() {
    let path = r"C:\Example Folder\MatterFlow.exe";
    let icon = format!("\"{path}\",0");
    assert!(can_repair(path, true, Some(path), Some(&icon), false));
    for (chosen, owner, ico, delegate) in [
        (false, Some(path), Some(icon.as_str()), false),
        (true, None, Some(&icon), false),
        (true, Some("Other.exe"), Some(&icon), false),
        (true, Some(path), Some("Other.exe"), false),
        (true, Some(path), Some(&icon), true),
    ] {
        assert!(!can_repair(path, chosen, owner, ico, delegate))
    }
}

#[test]
fn links22_portal_packet() {
    let key = "a".repeat(32);
    let mut pipe = Channel {
        key: key.clone(),
        ..Default::default()
    };
    for link in [
        "mattermost://chat.test/",
        "mattermost://chat.test/team/messages/@test.user",
        "mattermost://chat.test/_redirect/user/test.user",
    ] {
        assert!(accept(&mut pipe, MAGIC, format!("{key}{link}").as_bytes()));
        assert_eq!(pipe.queue.pop_front().unwrap().1, link);
    }
    assert!(!accept(
        &mut pipe,
        MAGIC,
        format!("{key}https://chat.test/").as_bytes()
    ));
    assert!(!accept(
        &mut pipe,
        MAGIC,
        format!("{key}mattermost://chat.test/?token=bad").as_bytes()
    ));
    assert!(pipe.queue.is_empty());
}
