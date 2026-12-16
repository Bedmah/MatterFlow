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
pub fn launch() -> bool {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let uri = match args.as_slice() {
        [] => String::new(),
        [flag] if flag == "--autostart" => String::new(),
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
            if s.paused {
                continue;
            }
            busy |= s.form.busy || s.api.is_some() && (s.chat.teams.is_empty() || s.chat.listing);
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
    value(HKEY_CURRENT_USER, key, "MatterFlowOwner").as_deref() == Some(path)
        && value(HKEY_CURRENT_USER, &format!(r"{key}\{CMD}"), "").as_deref() == Some(&command(path))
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
        if key == SCHEME && exists(HKEY_CLASSES_ROOT, "mattermost") && !owned(key, path) {
            continue;
        }
        if !set(key, "", "URL:Mattermost")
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
        && set(
            &format!(r"{CAP}\URLAssociations"),
            "mattermost",
            "MatterFlow.Mattermost",
        )
        && set(REG, "MatterFlow", CAP)
}
const INSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MatterFlow";
// Query the effective executable via the Shell, including Windows user choices.
fn effective(path: &str) -> bool {
    use windows_sys::Win32::UI::Shell::{
        ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, AssocQueryStringW,
    };
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_EXECUTABLE,
            w("mattermost").as_ptr(),
            w("open").as_ptr(),
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    if hr != 0 || len < 2 || len as usize > buf.len() {
        return false;
    }
    let exe = String::from_utf16_lossy(&buf[..len as usize - 1]);
    exe.eq_ignore_ascii_case(path)
        || fs::canonicalize(&exe).is_ok_and(|v| fs::canonicalize(path).ok() == Some(v))
}
pub(super) fn settings(ui: &mut Ui, l: Lang) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(path) = exe.to_str() else { return };
    let was = owned(PROG, path);
    let mut on = was;
    kit::toggle(
        ui,
        &mut on,
        l.t(
            "Открывать ссылки Mattermost в MatterFlow",
            "Open Mattermost links in MatterFlow",
        ),
    );
    let err = ui.id().with("protocol-err");
    if was != on {
        let mut ok = configure(path, on);
        if ok {
            if value(HKEY_CURRENT_USER, INSTALL, "InstallLocation")
                .is_some_and(|v| format!(r"{v}\MatterFlow.exe").eq_ignore_ascii_case(path))
            {
                ok = set(INSTALL, "MattermostLinks", if on { "1" } else { "0" });
            }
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
        ui.ctx().data_mut(|d| d.insert_temp(err, !ok));
    }
    if ui.ctx().data(|d| d.get_temp::<bool>(err)) == Some(true) {
        ui.colored_label(
            bad_color(),
            l.t(
                "Проверьте права или регистрацию другой копии.",
                "Check permissions or registration of another copy.",
            ),
        );
    }
    if owned(PROG, path) {
        let id = err.with("effective");
        let (when, chosen) = ui
            .ctx()
            .data(|d| d.get_temp::<(Instant, bool)>(id))
            .filter(|(at, _)| was == on && at.elapsed().as_secs() < 2)
            .unwrap_or_else(|| (Instant::now(), effective(path)));
        ui.ctx().data_mut(|d| d.insert_temp(id, (when, chosen)));
        ui.label(small(if chosen {
            l.t(
                "mattermost:// · MatterFlow выбран в Windows",
                "mattermost:// · Default in Windows",
            )
        } else {
            l.t(
                "mattermost:// · Зарегистрирован, выбор Windows не подтверждён",
                "mattermost:// · Registered, Windows default not confirmed",
            )
        }));
        if chosen {
            return;
        }
        if ui
            .button(l.t(
                "Выбрать MatterFlow в Windows",
                "Select MatterFlow in Windows",
            ))
            .clicked()
        {
            unsafe {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    w("open").as_ptr(),
                    w("ms-settings:defaultapps?registeredAppUser=MatterFlow").as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOW,
                );
            }
        }
    }
}
