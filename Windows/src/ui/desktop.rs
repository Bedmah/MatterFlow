use crate::controller::alerts;
#[path="shell_badges.rs"] mod shell_badges;
thread_local!{static BUTTON:std::cell::Cell<u32>=const{std::cell::Cell::new(0)};}
const RESET_BUTTON:u32=WM_APP+9001;
use super::services::{Page, Prefs, Services};
use super::*;
use std::collections::VecDeque;
use std::time::Instant;
use windows_sys::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
thread_local! {static SUBSCRIBED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
thread_local! {static LOCKED:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};}
enum Target {
    Jira(u64,usize,usize),
    Native(Page, u64, String, crate::controller::Alert),
    Test,
    Web(Page, u64, express::Notice),
}
impl Target {
    fn web(&self) -> bool {
        matches!(self, Self::Web(..))
    }
    fn valid(&self) -> bool {
        match self {
            Self::Native(..) | Self::Jira(..) | Self::Test => true,
            Self::Web(_, _, n) => !n.cancelled(),
        }
    }
}
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::PathBuf;
use windows_sys::Win32::{
    Foundation::*,
    Media::Audio::*,
    System::{LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};
thread_local! {
 static TASKBAR:std::cell::Cell<u32>=const{std::cell::Cell::new(0)};
 static POLICY:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
pub(super) fn policy_changed() -> bool {
    POLICY.replace(false)
}
const RESET_ICON: u32 = WM_APP + 9000;
const CALLBACK: u32 = WM_APP + 47;
type Events = (Option<Context>, VecDeque<(u32, u32)>);
thread_local! {static CLICK:RefCell<Events>=const{RefCell::new((None,VecDeque::new()))};}
unsafe extern "system" fn window(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_COPYDATA && unsafe { super::protocol::receive(l) } {
        // A hidden viewport may not run an egui frame even after a repaint
        // request. Wake it asynchronously after validating the handoff.
        unsafe {
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            }
        }
        CLICK.with_borrow(|v| {
            if let Some(ctx) = &v.0 {
                ctx.request_repaint()
            }
        });
        return 1;
    }
    if msg == WM_POWERBROADCAST && matches!(w, 4 | 7 | 18) {
        matterflow::activity::block(2, w == 4);
        if w == 4 {
            apply_lock(true)
        } else {
            refresh_lock()
        }
    }
    if msg == WM_WTSSESSION_CHANGE && matches!(w, 1..=4) {
        matterflow::activity::block(4, matches!(w, 2 | 4));
        if matches!(w, 2 | 4) {
            apply_lock(true)
        } else {
            refresh_lock()
        }
    }
    if msg == WM_SETTINGCHANGE
        || msg == WM_TIMECHANGE
        || msg == WM_POWERBROADCAST
        || msg != 0 && (msg == TASKBAR.get() || msg==BUTTON.get())
    {
        POLICY.set(true);
        CLICK.with_borrow_mut(|pair| {
            if msg==BUTTON.get(){pair.1.push_back((RESET_BUTTON,0));}
            if msg == TASKBAR.get() {
                pair.1.push_back((RESET_ICON, 0));
            }
            if let Some(ctx) = &pair.0 {
                ctx.request_repaint();
            }
        });
    }
    if msg == WM_WTSSESSION_CHANGE && matches!(w, 7 | 8) {
        apply_lock(w == 7 || !SUBSCRIBED.get());
        CLICK.with_borrow(|pair| {
            if let Some(ctx) = &pair.0 {
                ctx.request_repaint()
            }
        });
    }
    if msg == CALLBACK
        && matches!(
            l as u32,
            WM_LBUTTONUP
                | WM_RBUTTONUP
                | NIN_BALLOONUSERCLICK
                | NIN_BALLOONSHOW
                | NIN_BALLOONHIDE
                | NIN_BALLOONTIMEOUT
        )
    {
        let mut action = l as u32;
        if action == WM_RBUTTONUP {
            let cmd = tray::show(hwnd);
            if cmd == 0 {
                return 0;
            }
            action = WM_APP + cmd;
        }
        let exiting = action == WM_APP + tray::QUIT;
        let ctx = CLICK.with_borrow_mut(|pair| {
            if exiting {
                // A user-requested shutdown must not be lost behind queued balloons.
                pair.1.clear();
            }
            if pair.1.len() < 32 {
                pair.1.push_back((action, w as u32));
            }
            pair.0.clone()
        });
        // A hidden, minimized Win32 viewport can stop producing redraws.
        // Wake it for a user action so the normal eframe close path can flush
        // drafts and account state. Never show a conversation when quitting.
        let open = matches!(action, WM_LBUTTONUP | NIN_BALLOONUSERCLICK)
            || action > WM_APP
                && matches!(
                    action - WM_APP,
                    tray::RESTORE | tray::SETTINGS | tray::ADD | tray::CHECK | tray::SERVICE..
                );
        if exiting || open {
            // SAFETY: this is our own subclassed HWND, on its UI thread.
            unsafe {
                if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                    if exiting {
                        use windows_sys::Win32::Graphics::Dwm::{
                            DWMWA_CLOAK, DwmSetWindowAttribute,
                        };
                        let cloak = 1i32;
                        if DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_CLOAK as u32,
                            (&raw const cloak).cast(),
                            4,
                        ) >= 0
                        {
                            ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
                        } else {
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                    } else {
                        ShowWindowAsync(hwnd, SW_RESTORE);
                    }
                }
            }
        }
        if let Some(ctx) = ctx {
            ctx.request_repaint()
        }
        return 0;
    }
    // SAFETY: unhandled window messages are forwarded without changing their arguments.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}
pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn fill(out: &mut [u16], s: &str) {
    out.fill(0);
    let n = out.len() - 1;
    let mut i = 0;
    for ch in s.chars().filter(|ch| *ch != '\0') {
        if i + ch.len_utf16() > n {
            break;
        }
        i += ch.encode_utf16(&mut out[i..]).len()
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Options {
    alert_schema:u8,
    silent_chats: std::collections::HashSet<String>,
    light: bool,
    en: bool,
    tray: bool,
    quiet: bool,
    paused_until: i64,
    tray_hint: bool,
    sound: usize,
    auto: bool,
    size: Option<[f32; 2]>,
    position: Option<[f32; 2]>,
    slot: u8,
    services: Prefs,
    folders: super::nav::Folders,
    native_rect: Option<[i32; 4]>,
    maximized: bool,
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("MatterFlow")
            .join("window.json"),
    )
}
impl Options{
 fn defaults_for(&mut self,cfg:&mut Prefs){
 self.alert_schema=1;
 self.quiet=false;
 self.paused_until=0;
 self.sound=0;
 self.silent_chats.clear();
 for f in self.folders.values_mut(){f.skip_new.clear();f.styles.clear();f.no_inbox_badge=false;}
 cfg.signals=Default::default();
 cfg.mm_notify=true;cfg.mute_jira=false;cfg.x_notify=true;cfg.x_sound=2;
 for v in cfg.native.values_mut(){v.notify=true}
 for v in &mut cfg.accounts{v.notify=true;v.sound=2}
 }
 fn migrate(mut self)->Self{
 if self.alert_schema<1{
 let mut cfg=std::mem::take(&mut self.services);
 self.defaults_for(&mut cfg);self.services=cfg;
 }
 self
 }
}
fn read() -> Options {
 path().and_then(|p|std::fs::read(p).ok()).and_then(|v|serde_json::from_slice::<Options>(&v).ok()).unwrap_or_default().migrate()
}
fn presenting()->bool{
 use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState,QUNS_PRESENTATION_MODE};
 let mut state=0;
 unsafe{SHQueryUserNotificationState(&mut state)>=0&&state==QUNS_PRESENTATION_MODE}
}
// Only the latest sender is cached, in memory, scoped to a native session.
// No remote image paths are passed to Windows, even for webhook posts.
struct NotificationFace {
    key: (Page, u64, String, String, i64),
    rx: std::sync::mpsc::Receiver<Option<ColorImage>>,
    photo: Option<ColorImage>,
    pending: bool,
    job: tokio::task::JoinHandle<()>,
}
impl Drop for NotificationFace {
    fn drop(&mut self) {
        self.job.abort();
    }
}
fn sender_allowed(level: u8, locked: bool) -> bool {
    level < 2 && !locked
}

struct BalloonIcon(HICON);
impl Drop for BalloonIcon {
    fn drop(&mut self) {
        // SAFETY: this is only ever an owned CreateIcon result, never the tray icon.
        unsafe {
            DestroyIcon(self.0);
        }
    }
}
fn portrait_pixels(img:&ColorImage)->Option<([u8;288],[u8;9216])> {
    const N: usize = 48;
    let [w, h] = img.size;
    if w == 0 || h == 0 {
        return None;
    }
    let mut mask = [0u8; N * N / 8];
    let mut bits = [0u8; N * N * 4];
    let side = w.min(h);
    for y in 0..N {
        for x in 0..N {
            // CreateIcon takes scan lines top first for both masks (unlike bottom-up DIBs).
            let at = y * N + x;
            let dx = 2 * x as i32 + 1 - N as i32;
            let dy = 2 * y as i32 + 1 - N as i32;
            if dx * dx + dy * dy > (N * N) as i32 {
                mask[at / 8] |= 128 >> (at % 8);
                continue;
            }
            let [r, g, b, a] =
                img[((w - side) / 2 + x * side / N, (h - side) / 2 + y * side / N)].to_array();
            if a==0{mask[at/8]|=128>>(at%8);continue;}
            bits[at * 4..at * 4 + 4].copy_from_slice(&[b, g, r, a]);
        }
    }
    Some((mask,bits))
}
fn balloon_icon(img:&ColorImage)->Option<BalloonIcon>{
    const N:usize=48;
    let (mask,bits)=portrait_pixels(img)?;
    // SAFETY: the AND stride is 6 bytes (WORD aligned), BGRA stride is 192 bytes.
    let h = unsafe {
        CreateIcon(
            GetModuleHandleW(std::ptr::null()),
            N as i32,
            N as i32,
            1,
            32,
            mask.as_ptr(),
            bits.as_ptr(),
        )
    };
    if h.is_null() {
        None
    } else {
        Some(BalloonIcon(h))
    }
}

pub(super) struct Desktop {
    face: Option<NotificationFace>,
    balloon: Option<BalloonIcon>,
    enabled: bool,
    ready: bool,
    opts: Options,
    checkpoint: Instant,
    previous: Vec<u8>,
    pub hwnd: HWND,
    registered: bool,
    pub switch: Option<Page>,
    pub count: i64,
    shell:shell_badges::Badges,
    queue: VecDeque<Target>,
    since: Instant,
    icon: NOTIFYICONDATAW,
    badge: Option<String>,
    target: Option<Target>,
    pub hidden: bool,
    error: bool,
    level: u8,
    testing: bool,
    accepted: Option<bool>,
    shown: bool,
    attempt: u32,
    last_float: Option<Page>,
    retry_icon: Option<Instant>,
}
impl Desktop {
    pub(super) fn enqueue_web(&mut self, dock: &mut super::services::Services, quiet: bool) {
        for p in &dock.cfg.order {
            let Some(w) = dock.webs.get_mut(p) else {
                continue;
            };
            for n in w.notices.drain(..) {
                if quiet || !w.allow_notifications {
                    continue;
                }
                if !n.tag.is_empty() {
                    let same = |t: &Target| matches!(t,Target::Web(k,_,a) if k==p&&a.tag==n.tag);
                    self.queue.retain(|t| !same(t));
                    if self.target.as_ref().is_some_and(same) {
                        self.dismiss_balloon()
                    }
                }
                w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 1));
                w.queued += 1;
                self.queue.push_back(Target::Web(*p, w.revision, n))
            }
        }

    }
    #[cfg(test)]
    pub(super) fn web_pending(&self, page:Page)->usize {
        self.queue.iter().filter(|t| matches!(t,Target::Web(p,..) if *p==page) && t.valid()).count()
    }
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            registered: false,
            face: None,
            balloon: None,
            switch: None,
            count: 0,
            shell:Default::default(),
            queue: VecDeque::new(),
            since: Instant::now(),
            ready: false,
            checkpoint: Instant::now(),
            previous: vec![],
            opts: if enabled { read() } else { Options::default() },
            hwnd: std::ptr::null_mut(),
            icon: Default::default(),
            badge: None,
            target: None,
            hidden: false,

            error: false,
            level: 2,
            testing: false,
            accepted: None,
            shown: false,
            attempt: 1,
            last_float: None,
            retry_icon: None,
        }
    }
    pub(super) fn folders(&mut self) -> &mut super::nav::Folders {
        &mut self.opts.folders
    }
    pub fn prefs(&self) -> Prefs {
        let mut cfg = self.opts.services.clone();
        cfg.original_wall_light.get_or_insert(self.opts.light && !cfg.graphite);
        cfg
    }
    // Save the theme and the matching wallpaper together, even on immediate exit.
    pub(super) fn persist_appearance(&mut self,cfg:&Prefs,light:bool) {
        let old=&self.opts.services;
        if self.enabled && (self.opts.light!=light || old.graphite!=cfg.graphite ||
            old.original_wall_light!=cfg.original_wall_light || old.graphite_tone!=cfg.graphite_tone || old.wallpapers!=cfg.wallpapers ||
            old.local_overlays!=cfg.local_overlays){
            self.opts.light=light;
            self.opts.services.clone_from(cfg);
            self.save_options();
        }
    }
    pub fn persist(&mut self, cfg: &Prefs) {
        if !self.enabled {
            return;
        }
        let old = &self.opts.services;
        let flush = old.setup_stamp != cfg.setup_stamp || old.skip_update_guide != cfg.skip_update_guide || old.signals!=cfg.signals||old.ad!=cfg.ad || old.ad_seen!=cfg.ad_seen || old.jira != cfg.jira || old.animations != cfg.animations
            || old.interface_zoom != cfg.interface_zoom
            || old.channel_notice != cfg.channel_notice
            || old.wallpapers != cfg.wallpapers
            || old.local_overlays != cfg.local_overlays
            || old
                .accounts
                .iter()
                .zip(&cfg.accounts)
                .any(|(a, b)| a.id == b.id && a.zoom != b.zoom);
        self.opts.services.clone_from(cfg);
        if flush || self.checkpoint.elapsed().as_secs() >= 3 {
            self.checkpoint = Instant::now();
            self.save_options()
        }
    }
    pub(super) fn chat_sound(&self, scope: &str, ch: &str) -> bool {
        !self
            .opts
            .silent_chats
            .contains(&crate::controller::conversation::scope(scope, ch))
    }
    fn allow_native_sound(&self, chat: &crate::controller::Chat, ch: &str) -> bool {
        self.chat_sound(&chat.dm_scope, ch)
            && chat.me.notify_props["desktop_sound"] != "false"
            && chat.me.notify_props["desktop_sound"] != "off"
            && chat.members.get(ch).is_none_or(|m| {
                !matches!(
                    m.notify_props["desktop_sound"].as_str(),
                    Some("off" | "false")
                )
            })
    }
    pub(super) fn set_chat_sound(&mut self, scope: &str, ch: &str, on: bool) {
        let key = crate::controller::conversation::scope(scope, ch);
        if on {
            self.opts.silent_chats.remove(&key);
        } else {
            self.opts.silent_chats.insert(key);
        }
        self.save_options();
    }
    pub(super) fn setup_audio(&self) -> bool {
        self.opts.sound < 2
    }
    pub(super) fn finish_setup(&mut self, cfg: &Prefs, light: bool, sound: bool, lang:Lang) {
        self.opts.en=lang.0;
        if sound != self.setup_audio() {
            self.opts.sound = if sound { 0 } else { 2 }
        }
        self.opts.services.clone_from(cfg);
        self.opts.light = light;
        self.save_options()
    }
    fn save_options(&mut self) {
        if self.enabled
            && let Some(path) = path()
            && let Some(dir) = path.parent()
            && let Ok(data) = serde_json::to_vec(&self.opts)
            && data != self.previous
            && std::fs::create_dir_all(dir).is_ok()
        {
            let temp = path.with_extension(format!("{}.tmp", std::process::id()));
            if std::fs::write(&temp, &data).is_ok() && std::fs::rename(&temp, &path).is_ok() {
                self.previous = data
            } else {
                let _ = std::fs::remove_file(temp);
            }
        }
    }
    pub fn system_menu(&self) {
        if self.registered {
            // Defer the nested menu loop until egui has released its frame state.
            unsafe {
                PostMessageW(
                    self.hwnd,
                    CALLBACK,
                    self.icon.uID as usize,
                    WM_RBUTTONUP as isize,
                );
            }
        }
    }
    pub fn minimize(&self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
    }
    pub fn slot(&self) -> u8 {
        self.opts.slot.min(7)
    }
    pub fn attach(&mut self, frame: &eframe::Frame, ctx: &Context) {
        if !self.hwnd.is_null() {
            return;
        }
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win) = handle.as_raw() else {
            return;
        };
        let hwnd = win.hwnd.get() as HWND;
        self.hwnd = hwnd;
        // SAFETY: called on the window thread, the subclass stores no borrowed pointers.
        unsafe {
            if SetWindowSubclass(hwnd, Some(window), 1, 0) == 0 {
                return;
            }
            super::protocol::ready(hwnd);
            CLICK.with_borrow_mut(|v| v.0 = Some(ctx.clone()));
            TASKBAR.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
            BUTTON.set(RegisterWindowMessageW(wide("TaskbarButtonCreated").as_ptr()));
            self.icon.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            self.icon.hWnd = hwnd;
            self.icon.uID = 1;
            self.icon.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
            self.icon.uCallbackMessage = CALLBACK;
            self.icon.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1usize as _);
            if self.icon.hIcon.is_null() {
                self.icon.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
            }
            fill(&mut self.icon.szTip, "MatterFlow");
            if Shell_NotifyIconW(NIM_ADD, &self.icon) == 0 {
                // Keep the per-user protocol receiver even when no tray is available.
                self.error = true;
                return;
            }
        }
        self.registered = true;
        SUBSCRIBED.set(unsafe { WTSRegisterSessionNotification(hwnd, 0) } != 0);
        refresh_lock();
        CLICK.with_borrow_mut(|v| v.0 = Some(ctx.clone()));
    }
    pub fn tick(
        &mut self,
        ctx: &Context,
        s: &mut Controller,
        light: &mut bool,
        lang: &mut Lang,
        dock: &mut Services,
        updates: &mut upgrade::Manager,
    ) {
        if !self.ready {
            if self.enabled {
                *light = self.opts.light;
                lang.0 = self.opts.en;
                if let Some(rect) = self
                    .opts
                    .native_rect
                    .filter(|r| express::platform::valid(*r))
                    && !self.hwnd.is_null()
                {
                    unsafe {
                        SetWindowPos(
                            self.hwnd,
                            std::ptr::null_mut(),
                            rect[0],
                            rect[1],
                            rect[2],
                            rect[3],
                            SWP_NOACTIVATE | SWP_NOZORDER,
                        );
                    }
                } else if let Some([w, h]) = self.opts.size {
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                        w.clamp(700., 5000.),
                        h.clamp(510., 3000.),
                    )))
                }
                if self.opts.maximized {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(true))
                }
                if self.opts.native_rect.is_none()
                    && let Some([x, y]) = self.opts.position
                    && let Some(screen) = ctx.input(|i| i.viewport().monitor_size)
                    && x >= 0.
                    && y >= 0.
                    && x < screen.x - 90.
                    && y < screen.y - 60.
                {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(x, y)))
                }
            }
            self.ready = true;
        }
        let v = ctx.input(|i| i.viewport().clone());
        self.opts.light = *light;
        self.opts.en = lang.0;
        self.opts.slot = s.slot;
        if v.focused == Some(true) {
            self.last_float = None
        } else if let Some((&p, _)) = dock
            .natives
            .iter()
            .find(|(p, n)| n.focused && dock.detached.contains(p))
        {
            self.last_float = Some(p)
        } else if dock.mm_focused && dock.detached.contains(&Page::Mattermost) {
            self.last_float = Some(Page::Mattermost)
        } else if let Some(p) = dock.webs.iter().find_map(|(p, w)| {
            (w.host()
                .is_some_and(|h| h == unsafe { GetForegroundWindow() }))
            .then_some(*p)
        }) {
            self.last_float = Some(p)
        }
        let revoked = |t: &Target| matches!(t,Target::Jira(id,..) if !dock.jira.valid(*id)) || matches!(t,Target::Web(p,rev,_) if dock.webs.get(p).is_none_or(|w|w.revision!=*rev||!w.allow_notifications));
        self.queue.retain(|t| !revoked(t));
        if self.target.as_ref().is_some_and(revoked) {
            self.dismiss_balloon()
        }
        if !self.hidden && v.minimized != Some(true) && !self.hwnd.is_null() {
            self.opts.maximized = v.maximized == Some(true);
            if let Some(rect) = express::platform::geometry(self.hwnd) {
                self.opts.native_rect = Some(rect)
            }
        }
        if !self.hidden && v.minimized != Some(true) && v.maximized != Some(true) {
            if let Some(r) = v.inner_rect {
                self.opts.size = Some([r.width(), r.height()])
            }
            if let Some(r) = v.outer_rect {
                self.opts.position = Some([r.min.x, r.min.y])
            }
        }
        let stale = |t: &Target| {
            let Target::Native(p, rev, id, a) = t else {
                return false;
            };
            !dock.notify(*p)
                || dock.controller(s, *p).is_none_or(|v| {
                    v.paused
                        || v.serial_session != *rev
                    || dock.cfg.signals.thread_quiet(&v.chat.dm_scope, &a.root)
                        || v.api.is_none()
                        || v.chat.retired_alerts.iter().any(|(channel, post)| {
                            channel == &a.channel && post.as_ref().is_none_or(|q| q == id)
                        })
                        || v.chat
                            .members
                            .get(&a.channel)
                            .is_some_and(|m| m.last_viewed_at >= a.at)
                })
        };
        self.queue.retain(|t| !stale(t));
        if self.target.as_ref().is_some_and(stale) {
            self.dismiss_balloon()
        }
        s.chat.retired_alerts.clear();
        for n in dock.natives.values_mut() {
            n.state.chat.retired_alerts.clear()
        }
        for state in std::iter::once(&mut *s).chain(dock.natives.values_mut().map(|n|&mut n.state)){
 if state.chat.signals!=dock.cfg.signals{state.chat.signals.clone_from(&dock.cfg.signals);}
 }
 if !self.registered {
            return;
        }
        if self.opts.tray && v.close_requested() && !dock.quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.minimize(ctx)
        }
        let mut restored = false;
        let level = dock.cfg.level(LOCKED.get());
        if !sender_allowed(level, LOCKED.get())
            || self.face.as_ref().is_some_and(|f| {
                dock.controller(s, f.key.0).is_none_or(|v| {
                    v.serial_session != f.key.1 || v.chat.dm_scope != f.key.2 || v.api.is_none()
                })
            })
        {
            self.face = None;
            if self.balloon.is_some() {
                self.dismiss_balloon();
                self.balloon = None;
                self.icon.hBalloonIcon = std::ptr::null_mut();
            }
        }
        if level > self.level {
            self.dismiss_balloon();
        }
        self.level = level;
        while let Some((event, token)) = CLICK.with_borrow_mut(|v| v.1.pop_front()) {
            if event==RESET_BUTTON{self.shell.invalidate();continue;}
            if event == RESET_ICON {
                self.shell.invalidate();
                self.target = None;
                self.retry_icon = Some(Instant::now());
                continue;
            }
            if event == WM_LBUTTONUP
                && let Some(p) = self.last_float.filter(|p| dock.detached.contains(p))
            {
                self.switch = Some(p);
                ctx.request_repaint();
                continue;
            }
            if event > WM_APP {
                let cmd = event - WM_APP;
                match cmd {
                    tray::QUIT => {
                        dock.quit = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                        continue;
                    }
                    tray::SETTINGS => self.switch = Some(Page::Settings),
                    tray::ADD => {
                        dock.welcome = true;
                        dock.setup_web = false
                    }
                    tray::CHECK => {
                        if let Some(v) = tray::SELECTED.with_borrow(|s| s.offer.clone()) {
                            if !updates.visit(&v) {
                                continue;
                            }
                        } else {
                            updates.check(s, ctx)
                        }
                        self.switch = Some(Page::Settings);
                        dock.settings_section = 2;
                    }
                    tray::UNHIDE => dock.cfg.strip = 0,
                    tray::RESUME..=tray::TOMORROW => {
                        self.opts.paused_until = tray::deadline(cmd, &jiff::Zoned::now());
                        if cmd == tray::RESUME {
                            self.opts.quiet = false;
                        }
                        self.save_options();
                        ctx.request_repaint();
                        continue;
                    }
                    tray::RESTORE => {}
                    n if n >= tray::SERVICE => {
                        self.switch = tray::SELECTED
                            .with_borrow(|v| {
                                v.tabs.get((cmd - tray::SERVICE) as usize).map(|a| a.0)
                            })
                            .filter(|p| dock.cfg.order.contains(p));
                        if self.switch.is_none_or(|p| dock.detached.contains(&p)) {
                            ctx.request_repaint();
                            continue;
                        }
                    }
                    _ => continue,
                }
            }

            if matches!(
                event,
                NIN_BALLOONSHOW | NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT | NIN_BALLOONUSERCLICK
            ) && (token != self.icon.uID || self.target.is_none())
            {
                continue;
            }
            if event == NIN_BALLOONSHOW {
                if matches!(self.target, Some(Target::Test)) {
                    self.shown = true;
                }
                if let Some(Target::Web(p, _, n)) = &self.target {
                    if let Some(w) = dock.webs.get_mut(p) {
                        w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 3));
                        w.displayed += 1
                    }
                    n.shown()
                }
                continue;
            }
            if matches!(event, NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT) {
                self.target = None;
                continue;
            }
            let detached_target = event == NIN_BALLOONUSERCLICK
                && self.target.as_ref().is_some_and(|t| {
                    dock.detached.contains(&match t {
                        Target::Web(p, ..) | Target::Native(p, ..) => *p,
                        Target::Jira(..) => Page::Jira,
                        _ => Page::Mattermost,
                    })
                });
            if !detached_target {
                express::platform::activate(self.hwnd);
                self.hidden = false;
                restored = true;
                ctx.request_repaint();
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            if event == NIN_BALLOONUSERCLICK
                && let Some(t) = self.target.take()
            {
                self.switch = Some(match &t {
                    Target::Web(p, ..) | Target::Native(p, ..) => *p,
                        Target::Jira(..) => Page::Jira,
                    _ => Page::Mattermost,
                });
                match t {
                    Target::Native(p, rev, post, _) => {
                        if let Some(dest) = dock
                            .controller_mut(s, p)
                            .filter(|v| v.serial_session == rev && !v.paused)
                        {
                            dest.chat.parked_chat = false;
                            dest.jump(post)
                        } else {
                            self.switch = None;
                        }
                    }
                    Target::Jira(id,..) => {if dock.jira.valid(id){self.switch=Some(Page::Jira)}}
                    Target::Test => {}
                    Target::Web(p, _, n) => {
                        if let Some(w) = dock.webs.get_mut(&p) {
                            w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 4));
                            w.clicked += 1
                        }
                        n.click()
                    }
                }
            }
        }
        if self.opts.tray
            && v.minimized == Some(true)
            && !self.hidden
            && !restored
            && self.switch.is_none()
        {
            self.hidden = true;
            if !self.opts.tray_hint
                && self.target.is_none()
                && !self.opts.quiet
                && self.opts.paused_until <= jiff::Timestamp::now().as_millisecond()
                && level < 3
            {
                let mut tip = self.icon;
                tip.uFlags = NIF_INFO;
                tip.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
                fill(&mut tip.szInfoTitle, "MatterFlow");
                fill(&mut tip.szInfo,lang.t("Работаю в фоне. Для выхода нажмите правой кнопкой на значок и выберите «Выход».","Running in the background. Right-click the tray icon and choose Quit to exit."));
                self.opts.tray_hint = unsafe { Shell_NotifyIconW(NIM_MODIFY, &tip) } != 0;
            }
            ctx.send_viewport_cmd(ViewportCommand::Visible(false))
        }
        let mut totals=[0i64;6];
        for account in std::iter::once(&*s).chain(dock.natives.values().map(|n|&n.state)).filter(|n|n.api.is_some()&&!n.paused){
            let c=&account.chat;
            let key=format!("{}-{}-{}",account.slot,c.dm_scope,c.team);
            let skip=self.opts.folders.get(&key).map(|p|&p.skip_new);
            let counts=c.shell_totals(skip,true);
            for (n,k) in totals.iter_mut().zip(counts){*n=n.saturating_add(k);}
        }
        let cfg=&dock.cfg.signals;
        self.count=totals[cfg.tray.min(5) as usize];
        let web_count=if cfg.shell_web{dock.webs.values().filter(|w|w.active()).map(|w|i64::from(w.unread.unwrap_or_default())).sum::<i64>()}else{0};
        let count=|mode:u8|{
            let k=totals[mode.min(5) as usize];
            match mode{4 if k>0||web_count>0=>-1,0|1=>k.saturating_add(web_count),_=>k}
        };
        if self.registered{
            self.shell.update(ctx,&mut self.icon,count(cfg.tray),count(cfg.taskbar));
        }
        if self.retry_icon.is_some_and(|t| t <= Instant::now()) {
            self.icon.uFlags = NIF_TIP | NIF_MESSAGE | NIF_ICON;
            self.retry_icon = if unsafe {
                Shell_NotifyIconW(NIM_ADD, &self.icon) != 0
                    || Shell_NotifyIconW(NIM_MODIFY, &self.icon) != 0
            } {
                None
            } else {
                Some(Instant::now() + Duration::from_secs(2))
            };
        }
        if self.retry_icon.is_some() {
            ctx.request_repaint_after(Duration::from_secs(2))
        }
        let remaining = self
            .opts
            .paused_until
            .saturating_sub(jiff::Timestamp::now().as_millisecond());
        if remaining > 0 {
            ctx.request_repaint_after(Duration::from_millis(remaining as u64))
        }
        let scheduled=dock.cfg.signals.quiet_now();
 let current_time=alerts::now();
 let pending=!self.queue.is_empty()||dock.jira.notice.is_some()||!s.chat.extra.alerts.is_empty()||dock.natives.values().any(|v|!v.state.chat.extra.alerts.is_empty())||dock.webs.values().any(|w|!w.notices.is_empty());
 let quiet = self.opts.quiet || remaining > 0 || pending&&dock.cfg.signals.meeting&&presenting();
 if let Some(until)=dock.cfg.signals.chats.values().flat_map(|m|m.values()).map(|r|r.until).filter(|v|*v!=i64::MAX&&*v>current_time).min(){ctx.request_repaint_after(Duration::from_millis((until-current_time).max(1) as u64));}
        let tabs = dock
            .cfg
            .order
            .iter()
            .filter_map(|&p| {
                let n = if let Some(v) = dock.controller(s, p) {
                    if v.api.is_none()
                        || (p == Page::Mattermost && !dock.cfg.mm)
                        || (matches!(p,Page::Native(i) if !dock.cfg.native[&i].enabled))
                    {
                        return None;
                    }
                    Services::count(v)
                } else {
                    let w = dock.webs.get(&p)?;
                    if !w.active() && !dock.cfg.accounts.iter().any(|a| a.id == p && a.enabled) {
                        return None;
                    }
                    w.unread.unwrap_or_default() as i64
                };
                let mut label = tray::profile_label(dock, p);
                if n > 0 {
                    label += &format!("   ({n})")
                }
                Some((p, label))
            })
            .collect();
        tray::MENU.set(tray::Snapshot {
            lang: lang.0,
            tabs,
            until: self.opts.paused_until,
            permitted: updates.permitted(),
            offer: updates.available().map(str::to_owned),
            hidden: dock.cfg.strip != 0,
        });
        let native = if self.count>0 && dock.cfg.signals.tray==4{"   M  •".into()}else if self.count > 0 {
            format!("   M  {}", self.count)
        } else {
            String::new()
        };
        let mut web = String::new();
        for p in &dock.cfg.order {
            if let Some(w) = dock.webs.get(p) {
                if let Some(n) = w.unread.filter(|n| *n > 0) {
                    web += &format!("   {} {n}", tray::profile_label(dock, *p))
                } else if w.activity {
                    web += &format!("   {} •", tray::profile_label(dock, *p))
                }
            }
        }
        let label = format!("MatterFlow{native}{web}");
        if self.badge.as_ref() != Some(&label) {
            self.badge = Some(label.clone());
            ctx.send_viewport_cmd(ViewportCommand::Title(label.clone()));
            fill(&mut self.icon.szTip, &label);
            self.icon.uFlags = NIF_TIP;
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &self.icon);
            }
        }
        if quiet || level >= 3 {
            self.testing = false;
            self.discard(false);
            self.discard(true)
        }
        if let Some((id,n,c))=dock.jira.notice.take() && dock.cfg.signals.rules[alerts::JIRA]>0 && !dock.cfg.mute_jira && !scheduled && !quiet && level<3 {
            self.queue.push_back(Target::Jira(id,n,c));
        }
        if self.testing && !self.queue.iter().any(|a| matches!(a, Target::Test)) {
            self.queue.push_front(Target::Test)
        }
        for p in dock.cfg.order.clone() {
            let allow = !quiet && level < 3 && dock.notify(p);
            if let Some(v) = dock.controller_mut(s, p) {
                let rules=&v.chat.signals;
                for (_, id, mut payload) in v.chat.extra.alerts.drain(..) {
                    if rules.thread_quiet(&v.chat.dm_scope, &payload.root) {continue}
                    let local=rules.get(&v.chat.dm_scope,&payload.channel);
                    let delivery=rules.delivery(payload.event,payload.explicit,&local,scheduled,alerts::now());
                    if delivery==0||!allow||v.paused{continue}
                    payload.audible=delivery==2;
                    if rules.burst{
                        self.queue.retain(|t|!matches!(t,Target::Native(k,rev,_,a) if *k==p&&*rev==v.serial_session&&a.channel==payload.channel&&a.enqueued.elapsed()<Duration::from_secs(3)&&(!a.explicit||payload.explicit)));
                    }
                    
                    if allow && !v.paused && !self.queue.iter().chain(self.target.iter()).any(|t| matches!(t,Target::Native(k,rev,post,_) if *k==p&&*rev==v.serial_session&&post==&id)){
                        self.queue.push_back(Target::Native(p,v.serial_session,id,payload));
                    }
                }
            }
        }
        self.enqueue_web(dock, quiet || scheduled || level >= 3);
        let unread = |t: &Target| {
            t.valid()
                && match t {
                    Target::Web(p,..)=>!scheduled&&dock.webs.get(p).is_some_and(|w|w.allow_notifications),
 Target::Jira(id,..) => !scheduled&&!dock.cfg.mute_jira&&dock.cfg.signals.rules[alerts::JIRA]>0&&dock.jira.valid(*id),
                    Target::Native(p, rev, _, a) => dock.controller(s, *p).is_some_and(|v| {
                        v.serial_session == *rev && !v.chat.signals.thread_quiet(&v.chat.dm_scope, &a.root) && dock.notify(*p) && v.chat.signals.delivery(a.event,a.explicit,&v.chat.policy(&a.channel),scheduled,alerts::now())>0 && (v.chat.signals.active||!v.foreground||v.chat.current!=a.channel||v.chat.parked_chat||a.reply) && v.chat.extra.presence.get(&v.chat.me.id).is_none_or(|v|v!="dnd")
                        && v.chat.members.get(&a.channel).is_none_or(|m| {
                                m.last_viewed_at < a.at
                                    && m.notify_props["mark_unread"] != "mention"
                                    && m.notify_props["desktop"] != "none"
                            })
                    }),
                    _ => true,
                }
        };
        self.queue.retain(unread);
        while self.queue.len() > 20 {
            self.queue.pop_front();
        }
        if self
            .target
            .as_ref()
            .is_some_and(|t| !unread(t) || self.since.elapsed() > Duration::from_secs(30))
        {
            self.dismiss_balloon()
        }
        if self.target.is_none()
            && level < 2
            && let Some(Target::Native(p, _, _, alert)) = self.queue.front()
            && let Some(v) = dock.controller(s, *p)
            && v.running("profiles")
            && !v.chat.users.contains_key(&alert.user)
            && alert.enqueued.elapsed() < Duration::from_millis(650)
        {
            ctx.request_repaint_after(Duration::from_millis(650));
            return;
        }
        let mut portrait = None;
        if self.target.is_none()
            && dock.cfg.signals.portraits && sender_allowed(level, LOCKED.get())
            && let Some(Target::Native(p, rev, _, a)) = self.queue.front()
            && let Some(owner) = dock.controller(s, *p)
            && let Some(api) = owner.api.clone()
            && let Some(user) = owner.chat.users.get(&a.user)
            && !user.id.is_empty()
            && !owner.chat.dm_scope.is_empty()
        {
            let key = (
                *p,
                *rev,
                owner.chat.dm_scope.clone(),
                user.id.clone(),
                user.last_picture_update,
            );
            if self.face.as_ref().is_none_or(|f| f.key != key) {
                let media_key = MediaKey::Avatar(user.id.clone(), user.last_picture_update);
                let (tx, rx) = std::sync::mpsc::channel();
                let repaint = ctx.clone();
                let job = owner.rt.handle().spawn(async move {
                    let result =
                        tokio::time::timeout(Duration::from_secs(3), api.media(&media_key)).await;
                    let image = match result {
                        Ok(Ok(bytes)) => tokio::task::spawn_blocking(move || {
                            media::decode(&media_key, &bytes)?
                                .into_iter()
                                .next()
                                .map(|(img, _)| img)
                        })
                        .await
                        .ok()
                        .flatten(),
                        _ => None,
                    };
                    if tx.send(image).is_ok() {
                        repaint.request_repaint();
                    }
                });
                self.face = Some(NotificationFace {
                    key,
                    rx,
                    photo: None,
                    pending: true,
                    job,
                });
            }
            if let Some(f) = &mut self.face {
                if f.pending {
                    match f.rx.try_recv() {
                        Ok(img) => {
                            f.photo = img;
                            f.pending = false;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => f.pending = false,
                        Err(_) => {
                            if let Some(delay) =
                                Duration::from_millis(320).checked_sub(a.enqueued.elapsed())
                            {
                                ctx.request_repaint_after(delay);
                                return;
                            }
                        }
                    }
                }
                portrait = f.photo.as_ref().and_then(balloon_icon);
            }
        }
        if self.target.is_none()
            && let Some(t) = self.queue.pop_front()
        {
            // The Shell echoes uID in each callback. Retire the previous id before
            // dispatching the next request, so delayed clicks cannot open another chat.
            let mut active = self.icon;
            self.attempt = self.attempt.wrapping_add(1).max(2);
            active.uID = self.attempt;
            active.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
            unsafe {
                if Shell_NotifyIconW(NIM_ADD, &active) == 0 {
                    self.error = true;
                    self.testing = false;
                    self.accepted = Some(false);
                    return;
                }
                Shell_NotifyIconW(NIM_DELETE, &self.icon);
            }
            self.icon = active;
            self.icon.uFlags = NIF_INFO;
            self.balloon = portrait;
            self.icon.hBalloonIcon = self
                .balloon
                .as_ref()
                .map_or(std::ptr::null_mut(), |icon| icon.0);
            let mode = if self.balloon.is_some() {
                NIIF_USER | NIIF_LARGE_ICON
            } else {
                NIIF_INFO
            };
            self.icon.dwInfoFlags = mode | NIIF_RESPECT_QUIET_TIME | NIIF_NOSOUND;
            fill(&mut self.icon.szInfoTitle, notice_source(&t));
                let owner = match &t {
                Target::Native(p, ..) => dock.controller(s, *p).unwrap_or(s),
                _ => s,
            };
            let ex=&owner.chat.extra;
        let policy=super::name_policy(&ex.cfg,ex.pref("display_settings","name_format"),dock.cfg.names,dock.cfg.transliterate);
        let body = matterflow::model::with_name_rules(policy,dock.cfg.rules_for_display(),||notice_body(&t,&owner.chat,*lang,level));
            fill(&mut self.icon.szInfo, &body);
            let sound = match &t {
                Target::Jira(..) if dock.cfg.signals.rules[alerts::JIRA]==2 => self.opts.sound,
 Target::Native(_, _, _, a) if !a.audible || !self.allow_native_sound(&owner.chat, &a.channel) => {
                    2
                }
                Target::Native(..) | Target::Test
                    if owner.chat.me.notify_props["desktop_sound"] != "false" =>
                {
                    self.opts.sound
                }
                Target::Web(p, _, n) if !n.silent => dock
                    .cfg
                    .accounts
                    .iter()
                    .find(|a| a.id == *p)
                    .map_or(2, |a| a.sound),
                _ => 2,
            };
            unsafe {
                let delivered = Shell_NotifyIconW(NIM_MODIFY, &self.icon) != 0;
                if matches!(t, Target::Test) {
                    self.accepted = Some(delivered);
                    self.testing = false;
                }
                if delivered {
                    if let Target::Web(p, ..) = &t
                        && let Some(w) = dock.webs.get_mut(p)
                    {
                        w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 2));
                        w.accepted += 1
                    }
                    self.target = Some(t);
                    self.since = Instant::now();
                    ctx.request_repaint_after(Duration::from_secs(31));
                    let mut status=0;
 if self.enabled && sound < 2 && SHQueryUserNotificationState(&mut status)>=0 && status==QUNS_ACCEPTS_NOTIFICATIONS {
                        PlaySoundW(
                            wide(if sound == 0 {
                                "SystemNotification"
                            } else {
                                "SystemAsterisk"
                            })
                            .as_ptr(),
                            std::ptr::null_mut(),
                            SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
                        );
                    }
                }
            }
            if !v.focused.unwrap_or(false) {
                ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                    UserAttentionType::Informational,
                ))
            }
        }
    }
    pub fn diagnostics(&self, l: Lang, private: &bool, locked: u8, preview: Option<u8>) -> String {
        let mut level = preview.unwrap_or(u8::from(*private) * 2).min(3);
        if LOCKED.get() {
            level = level.max(locked.min(3));
        }
        let mut status = 0;
        let ready = self.registered
            && unsafe { SHQueryUserNotificationState(&mut status) } >= 0
            && status == QUNS_ACCEPTS_NOTIFICATIONS;
        format!(
            "Windows · {}   {} · {}   {} · {}",
            if ready {
                l.t("сейчас готова", "ready now")
            } else {
                l.t(
                    "готовность сейчас неизвестна",
                    "readiness currently unknown",
                )
            },
            l.t("Не беспокоить", "Quiet mode"),
            if self.opts.quiet { "+" } else { "−" },
            l.t("Конфиденциальность", "Privacy"),
            [
                l.t("текст и автор", "text and sender"),
                l.t("только автор", "sender only"),
                l.t("без содержимого", "hidden content"),
                l.t("без баннеров", "blocked")
            ][level as usize]
        )
    }
    fn dismiss_balloon(&mut self) {
        if self.target.take().is_some() && self.registered {
            self.icon.uFlags = NIF_INFO;
            self.icon.szInfo.fill(0);
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &self.icon);
            }
        }
    }
    fn discard(&mut self, web: bool) {
        self.queue.retain(|t| t.web() != web);
        if self.target.as_ref().is_some_and(|t| t.web() == web) {
            self.dismiss_balloon()
        }
    }
    pub fn sound(&mut self, ui: &mut Ui, l: Lang) {
        let t = |a, b| l.t(a, b);
        kit::toggle(
            ui,
            &mut self.opts.quiet,
            t(
                "Не беспокоить · оба сервиса",
                "Do not disturb · both services",
            ),
        );
        ui.horizontal_wrapped(|ui| {
            for (i, v) in [
                t("Обычный", "Default"),
                t("Сигнал", "Chime"),
                t("Без звука", "Silent"),
            ]
            .iter()
            .enumerate()
            {
                ui.selectable_value(&mut self.opts.sound, i, *v);
            }
        });
    }
    pub fn general(&mut self, ui: &mut Ui, l: Lang, isolated: bool) {
        let t = |a, b| l.t(a, b);
        kit::toggle(
            ui,
            &mut self.opts.tray,
            t(
                "Сворачивать и закрывать в трей",
                "Minimize and close to tray",
            ),
        );
        if kit::toggle(
            ui,
            &mut self.opts.auto,
            t("Запускать с Windows", "Start with Windows"),
        )
        .changed()
            && !isolated
            && !autorun(self.opts.auto)
        {
            self.opts.auto = !self.opts.auto;
            self.error = true
        }
        if self.error {
            ui.colored_label(
                bad_color(),
                t("Windows отклонила операцию", "Windows operation failed"),
            );
        }
    }
}
fn autorun(enable: bool) -> bool {
    let Ok(path) = std::env::current_exe() else {
        return false;
    };
    let value = wide(&format!("\"{}\" --autostart", path.display()));
    let run = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("MatterFlow");
    // SAFETY: UTF-16 buffers are NUL terminated, registry value size includes the terminator.
    unsafe {
        if enable {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                run.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            ) == 0
        } else {
            matches!(
                RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr()),
                0 | ERROR_FILE_NOT_FOUND
            )
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        if self.registered {
            // SAFETY: detach our callback and remove only our icon.
            unsafe {
                WTSUnRegisterSessionNotification(self.hwnd);
                Shell_NotifyIconW(NIM_DELETE, &self.icon);
                RemoveWindowSubclass(self.hwnd, Some(window), 1);
            }
            CLICK.with_borrow_mut(|v| *v = (None, VecDeque::new()));
        }
        if !self.registered && !self.hwnd.is_null() {
            unsafe {
                RemoveWindowSubclass(self.hwnd, Some(window), 1);
            }
        }
        self.save_options();
    }
}
#[cfg(feature = "lab")]
#[allow(dead_code)]
impl super::App {
    // The Windows lab observes routing without exposing any native API to WebView2.
    pub fn lab_token(&self) -> usize {
        self.desktop.icon.uID as usize
    }
    pub fn lab_quiet(&mut self, value: bool) {
        assert!(self.state.isolated && !self.desktop.enabled);
        self.desktop.opts.quiet = value;
    }
    pub fn lab_notifications(&self) -> (Option<bool>, usize) {
        assert!(self.state.isolated && !self.desktop.enabled);
        (
            self.desktop.target.as_ref().map(Target::web),
            self.desktop.queue.len(),
        )
    }
}
impl Prefs {
    pub(super) fn level(&self, locked: bool) -> u8 {
        let level = self
            .preview_mode
            .unwrap_or(if self.private { 2 } else { 0 })
            .min(3);
        if locked {
            level.max(self.locked_mode.min(3))
        } else {
            level
        }
    }
}
fn plain(raw: &str) -> String {
    let trimmed = raw.trim();
    if (trimmed.starts_with('{') || trimmed.starts_with('['))
        && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
    {
        return String::new();
    }
    let mut line = String::new();
    for event in pulldown_cmark::Parser::new(trimmed) {
        use pulldown_cmark::Event::*;
        match event {
            Text(s) | Code(s) => line.push_str(&s),
            SoftBreak
            | HardBreak
            | End(
                pulldown_cmark::TagEnd::Paragraph
                | pulldown_cmark::TagEnd::Item
                | pulldown_cmark::TagEnd::CodeBlock,
            ) => line.push(' '),
            _ => {}
        }
    }
    line.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|ch| !ch.is_control())
        .take(176)
        .collect()
}
fn notice_source(t:&Target)->&'static str {
    match t {
        Target::Web(..)=>"eXpress",
        Target::Native(..)|Target::Test=>"Mattermost",
        Target::Jira(..)=>"Jira",
    }
}
fn notice_body(t: &Target, c: &crate::controller::Chat, l: Lang, level: u8) -> String {
    let generic = l.t("Новое сообщение", "New message");
    if level >= 2 {
        return generic.to_owned();
    }
    match t {
        Target::Jira(_,n,c) => format!("{} · {n}    {} · {c}",l.t("Назначения","Assignments"),l.t("Заявки с комментариями","Issues with comments")),
        Target::Test => l
            .t(
                "Проверка уведомлений",
                "Notification test",
            )
            .to_owned(),
        Target::Web(_, _, n) => {
            if level == 0 {
                let body = format!("{}  {}", n.title, n.text);
                if body.trim().is_empty() {
                    generic.into()
                } else {
                    body
                }
            } else {
                generic.into()
            }
        }
        Target::Native(_, _, _, a) => {
            let sender = c
                .users
                .get(&a.user)
                .map(|u|u.title())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| l.t("Сотрудник", "Teammate").into());
            if level == 1 {
                return sender;
            }
            let mut header = sender;
            if let Some(ch) = c
                .channels
                .iter()
                .find(|ch| ch.id == a.channel && ch.kind != "D")
            {
                let title = ch.title(&c.me.id, &c.users);
                if !title.is_empty() && title != header {
                    header.push_str("  ·  ");
                    header.push_str(&title)
                }
            }
            let mut body = if a.event==alerts::REACTION{l.t("Реакция на ваше сообщение","Reaction to your message").into()}else{plain(&a.body)};
            if let Some(kind) = a.attachment {
                let tag = match kind {
                    crate::controller::AttachmentType::Photo => l.t("Фотография", "Photo"),
                    crate::controller::AttachmentType::Video => l.t("Видео", "Video"),
                    crate::controller::AttachmentType::File => l.t("Файл", "File"),
                };
                body = if body.is_empty() {
                    tag.into()
                } else {
                    format!("{tag} · {body}")
                };
            }
            if body.is_empty() {
                body = generic.into()
            }
            if a.reply {
                body = format!("{} · {body}", l.t("Ответ", "Reply"))
            }
            format!("{}\n{body}", header.chars().take(78).collect::<String>())
        }
    }
}
impl Desktop {
    pub fn alert_reset(&mut self,ui:&mut Ui,l:Lang,cfg:&mut Prefs){
        if super::notify::reset_rules(ui,l){
            self.opts.defaults_for(cfg);
            self.opts.services.clone_from(cfg);
            self.save_options();
        }
    }
    pub fn alert_settings(
        &mut self,
        ui: &mut Ui,
        l: Lang,
        cfg: &mut Prefs,
        web: &std::collections::HashMap<Page, express::Express>,
        online: bool,
        privacy: bool,
    ) {
        let t = |a, b| l.t(a, b);
        if !privacy {
            kit::setting(
                ui,
                "bell-off",
                t("Не беспокоить", "Do not disturb"),
                "",
                &mut self.opts.quiet,
            );
            if self.opts.paused_until > jiff::Timestamp::now().as_millisecond() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(small(format!(
                        "{} {}",
                        t("Пауза до", "Paused until"),
                        planner::local_time(self.opts.paused_until).strftime("%d.%m %H:%M")
                    )));
                    if ui.button(t("Возобновить", "Resume")).clicked() {
                        self.opts.paused_until = 0
                    }
                });
            }
            super::notify::settings(ui,l,&mut cfg.signals);
            super::notify::group(ui,"services","users-round",t("Сервисы и аккаунты","Services and accounts"),"",|ui|{
            kit::setting(
                ui,
                "bell",
                t("Уведомления Mattermost", "Mattermost notifications"),
                "",
                &mut cfg.mm_notify,
            );
            for v in cfg.native.values_mut() {
                kit::setting(ui, "bell", &v.name, "", &mut v.notify);
            }
            let mut audio = self.opts.sound < 2;
            if kit::setting(
                ui,
                "volume-2",
                t("Звуки Mattermost", "Mattermost sounds"),
                "",
                &mut audio,
            )
            .changed()
            {
                self.opts.sound = if audio { 0 } else { 2 }
            }
            for a in &mut cfg.accounts {
                let label = format!("{} · {}", t("Уведомления", "Notifications"), a.name);
                kit::setting(ui, "bell", &label, "", &mut a.notify);
            }

            });
        }
        let mut level = cfg.level(false);
        let labels = [
            t("Отправитель и сообщение", "Sender and message"),
            t("Только отправитель", "Sender only"),
            t("Скрывать содержимое", "New message only"),
            t("Отключить уведомления", "Turn off notifications"),
        ];
        if !privacy {
            let current=labels[level.min(3) as usize];
            super::notify::group(ui,"content","eye",t("Содержимое и проверка","Preview and test"),current,|ui|{
            for (i, label) in labels.iter().enumerate() {
                if kit::choice(ui, level == i as u8, label).clicked() {
                    level = i as u8;
                    cfg.preview_mode = Some(level);
                    cfg.private = level >= 2;
                }
            }
            if level == 1 {
                ui.label(small(t(
                    "eXpress передаёт общий заголовок. Скроем его целиком.",
                    "eXpress titles may contain message text and will be hidden.",
                )));
            }
             ui.add_space(6.);
            ui.label(small(t("Предпросмотр уведомления", "Notification preview")));
            Frame::NONE
                .fill(field_color())
                .corner_radius(12)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if level == 3 || !cfg.mm_notify || self.opts.quiet {
                        ui.label(small(t("Показ выключен", "Notifications are off")));
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.label(small(notice_source(&Target::Test)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(small(t("Сейчас", "Now")));
                        });
                    });
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
                        if level < 2 {
                            chats::avatar(
                                ui,
                                r.center(),
                                18.,
                                t("Алексей Иванов", "Alex Ivanov"),
                                "sample",
                            )
                        } else {
                            kit::tile(ui, r.center(), "bell")
                        }
                        ui.vertical(|ui| {
                            ui.label(title(
                                if level < 2 {
                                    t("Алексей Иванов", "Alex Ivanov")
                                } else {
                                    t("Новое сообщение", "New message")
                                },
                                15.,
                            ));
                            if level == 0 {
                                ui.label(small(t(
                                    "Посмотри, пожалуйста, заявку.",
                                    "Please review the request.",
                                )));
                            }
                        });
                    });
                });
            ui.add_space(4.);
            let test = ui.add_enabled(
                self.registered && !self.opts.quiet && cfg.mm_notify && level < 3,
                button(t("Проверить уведомления", "Test notifications")),
            );
            if test.clicked() {
                self.accepted = None;
                self.shown = false;
                self.testing = true;
                ui.ctx().request_repaint();
            }
            if self.testing {
                ui.label(small(t("Тестовое событие в очереди", "Test queued")));
            } else if let Some(sent) = self.accepted {
                ui.label(small(if self.shown {
                    t("Windows сообщила о показе", "Windows reported display")
                } else if sent {
                    t(
                        "Передано Windows, показ не подтверждён",
                        "Windows accepted, display unconfirmed",
                    )
                } else {
                    t("Windows отклонила запрос", "Windows rejected the request")
                }));
            }
            ui.collapsing(t("Диагностика","Diagnostics"),|ui|{
 let mut status=0;
 let ready=self.registered&&unsafe{SHQueryUserNotificationState(&mut status)}>=0&&status==QUNS_ACCEPTS_NOTIFICATIONS;
 for a in &cfg.accounts{if let Some(w)=web.get(&a.id){ui.label(small(format!("{}   {}",a.name,if w.hosted_notifications&&w.decisions[0]==Some(true)&&a.notify{t("Разрешены","Allowed")}else{t("См. разрешения сервиса","Check service permissions")})));}} for (name,ok) in [("Mattermost",online),("Windows Shell",ready),(t("Разрешён показ вне режима тишины","Alerts allowed outside quiet mode"),!self.opts.quiet&&level<3)]{
 ui.label(small(format!("{}    {}",name,if ok{t("Готово","Ready")}else{t("Отключено или нет подтверждения","Off or unconfirmed")})));}
 ui.label(small(t("Доступность оболочки не гарантирует показ баннера. Проверьте раздел уведомлений Windows и разрешения сайта.","Check Windows notifications and site permissions. Shell readiness does not confirm display.")));
 });
            });
        } else {
            kit::section(ui,t("На заблокированном экране","On the lock screen"));
            for (i,label) in labels.iter().enumerate().skip(level as usize) {
                if kit::choice(ui,cfg.level(true)==i as u8,label).clicked(){cfg.locked_mode=i as u8}
            }
            ui.label(small(t("Показ на экране блокировки также зависит от параметров Windows.","Windows also controls lock-screen visibility.")));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration24_keeps_existing_notifications_and_folder_exclusions() {
        let mut o=Options::default().migrate();
        o.services.signals.muted=true;
        o.services.signals.thread_new=false;
        o.services.mm_notify=false;
        o.services.mute_jira=true;
        o.services.news_seen="0.2.3".into();
        o.quiet=true;
        o.silent_chats.insert("q".into());
        o.folders.entry("team".into()).or_default().skip_new.insert("x".into());
        let mut legacy=serde_json::to_value(&o).unwrap();
        legacy["services"].as_object_mut().unwrap().remove("skip_update_guide");
        let copy=serde_json::from_value::<Options>(legacy).unwrap().migrate();
        assert_eq!(serde_json::to_value(&o).unwrap(),serde_json::to_value(&copy).unwrap());
        assert!(!copy.services.skip_update_guide);
    }
    #[test]
    fn migration23_one_shot(){
 let mut o=Options::default(); o.quiet=true;o.services.mm_notify=false;o.services.preview_mode=Some(2);o.services.graphite=true;o.services.mute_jira=true;
 o.folders.entry("team".into()).or_default().skip_new.insert("x".into());
 o.silent_chats.insert("q".into());
 let mut o=o.migrate();
 assert!(o.services.graphite && o.services.mm_notify && !o.services.mute_jira && !o.quiet);
 assert_eq!(o.services.preview_mode,Some(2));assert!(o.silent_chats.is_empty()&&o.folders["team"].skip_new.is_empty());
 o.services.signals.muted=true;o.services.mm_notify=false;o.quiet=true;
 let copy=serde_json::from_slice::<Options>(&serde_json::to_vec(&o).unwrap()).unwrap().migrate();
 assert!(copy.quiet&&!copy.services.mm_notify&&copy.services.signals.muted);
 }
 #[test]
 fn privacy_is_independent_of_active_feed() {
        let mut c = crate::controller::Chat::default();
        let payload = crate::controller::Alert { root:String::new(),event:0,explicit:false,audible:true,
            channel: "test".into(),
            at: 1,
            body: "**Сборка** готова".into(),
            attachment: Some(crate::controller::AttachmentType::File),
            reply: true,
            user: "sender".into(),
            enqueued: Instant::now(),
        };
        c.users.insert(
            "sender".into(),
            User {
                username: "ivan".into(),
                first_name: "Иван".into(),
                ..Default::default()
            },
        );
        c.channels.push(Channel {
            id: "test".into(),
            kind: "O".into(),
            display_name: "Проект".into(),
            ..Default::default()
        });
        let t = Target::Native(Page::Mattermost, 0, "unrelated-post".into(), payload);
        let sender = c.users["sender"].title();
        let full = notice_body(&t, &c, Lang(false), 0);
        assert!(
            full.contains("Проект")
                && full.contains("Сборка готова")
                && full.contains("Ответ")
                && full.contains("Файл")
                && full.contains(&sender)
        );
        assert_eq!(notice_body(&t, &c, Lang(false), 1), sender);
        assert_eq!(notice_body(&t, &c, Lang(false), 2), "Новое сообщение");
        c.channels[0].kind = "D".into();
        assert!(!notice_body(&t, &c, Lang(false), 0).contains("Проект"));
        assert_eq!(notice_source(&t),"Mattermost");
 assert_eq!(notice_source(&Target::Jira(1,1,1)),"Jira");
 assert!(!notice_source(&Target::Test).contains("MatterFlow"));
 let mut buf = [0u16; 3];
        fill(&mut buf, "a🚀");
        assert_eq!(buf, [97, 0, 0]);
    }
    #[test]
    fn attachment_notification_sender_group_and_lock() {
        let mut c = crate::controller::Chat::default();
        c.users.insert(
            "s".into(),
            User {
                first_name: "Иван".into(),
                last_name: "Орлов".into(),
                ..Default::default()
            },
        );
        c.channels.push(Channel {
            id: "g".into(),
            display_name: "Команда".into(),
            kind: "O".into(),
            ..Default::default()
        });
        use crate::controller::AttachmentType::*;
        for (tag, what) in [(Photo, "Фотография"), (Video, "Видео"), (File, "Файл")]
        {
            let t = Target::Native(
                Page::Native(1),
                23,
                "post".into(),
                crate::controller::Alert { root:String::new(),event:0,explicit:false,audible:true,
                    channel: "g".into(),
                    at: 1,
                    body: "Пример".into(),
                    attachment: Some(tag),
                    reply: false,
                    user: "s".into(),
                    enqueued: Instant::now(),
                },
            );
            let full = notice_body(&t, &c, Lang(false), 0);
            for part in [what, "Команда", "Иван Орлов", "Пример"] {
                assert!(full.contains(part));
            }
            assert_eq!(notice_body(&t, &c, Lang(false), 2), "Новое сообщение");
            c.users.get_mut("s").unwrap().local=Some(std::sync::Arc::new(matterflow::directory::Person::default().identity(&Default::default(),&User::default(),"Локальное имя")));
            assert_eq!(notice_body(&t,&c,Lang(false),1),"Локальное имя");
            assert_eq!(notice_body(&t,&c,Lang(false),2),"Новое сообщение");
            c.users.get_mut("s").unwrap().local=None;
        }
    }
    #[test]
    fn notifications_upgrade_and_restart() {
        for old in [None, Some(0), Some(1), Some(2), Some(3)] {
            let cfg: Prefs = serde_json::from_value(
                serde_json::json!({"preview_mode":old,"private":true,"locked_mode":2}),
            )
            .unwrap();
            let d = Services::new(cfg, true);
            let restored: Prefs =
                serde_json::from_slice(&serde_json::to_vec(&d.cfg).unwrap()).unwrap();
            assert_eq!(restored.level(false), old.unwrap_or(0));
            assert_eq!(restored.level(true), old.unwrap_or(0).max(2));
        }
    }
    #[test]
    fn portrait_top_down_bgra_and_mask(){
        let mut photo=ColorImage::filled([48,48],Color32::BLUE);
        photo[(24,5)]=Color32::RED;photo[(24,24)]=Color32::TRANSPARENT;
        let (mask,bits)=portrait_pixels(&photo).unwrap();
        let at=|y:usize|&bits[(48*y+24)*4..(48*y+25)*4];
        assert_eq!(at(5),[0,0,255,255]);assert_eq!(at(42),[255,0,0,255]);
        assert_eq!(mask[0]&128,128);assert_eq!(mask[24*6+3]&128,128);
        assert_eq!(mask[5*6+3]&128,0);
    }
    #[test]
    fn native_portrait_is_private_and_owned() {
        for level in 0..=3 {
            assert!(!sender_allowed(level, true));
            assert_eq!(sender_allowed(level, false), level < 2);
        }
        let photo = ColorImage::filled([71, 43], Color32::RED);
        for _ in 0..64 {
            assert!(balloon_icon(&photo).is_some());
        }
    }
    #[test]
    fn private_preview_and_markup() {
        assert_eq!(
            plain("**Привет**, [план](https://example.org)\n\n`v2`"),
            "Привет, план v2"
        );
        assert!(plain(r#"{"data":"private"}"#).is_empty());
        let mut cfg = Prefs::default();
        assert_eq!(cfg.level(false), 0);
        assert_eq!(cfg.level(true), 2);
        cfg.preview_mode = Some(0);
        assert_eq!(cfg.level(true), 2);
        cfg.preview_mode = Some(3);
        assert_eq!(cfg.level(true), 3);
    }
}

#[test]
fn local_alert_sound_is_scoped_and_persists() {
    let mut a = Desktop::new(false);
    a.set_chat_sound("account-one", "studio", false);
    let mut b = Desktop::new(false);
    b.opts = serde_json::from_slice(&serde_json::to_vec(&a.opts).unwrap()).unwrap();
    assert!(!b.chat_sound("account-one", "studio"));
    assert!(b.chat_sound("account-two", "studio"));
    assert!(b.chat_sound("account-one", "other"));
    b.set_chat_sound("account-one", "studio", true);
    assert!(b.chat_sound("account-one", "studio"));
    let mut c = crate::controller::Chat::default();
    c.dm_scope = "account-one".into();
    let member = matterflow::model::Membership {
        notify_props: serde_json::json!({"desktop_sound":"off"}),
        ..Default::default()
    };
    c.members.insert("studio".into(), member);
    assert!(!b.allow_native_sound(&c, "studio"));
    assert!(b.allow_native_sound(&c, "other"));
    c.members.get_mut("studio").unwrap().notify_props["desktop_sound"] = "default".into();
    assert!(b.allow_native_sound(&c, "studio"));
    c.me.notify_props = serde_json::json!({"desktop_sound":"false"});
    assert!(!b.allow_native_sound(&c, "studio"));
}

fn private_session(subscribed: bool, state: Option<(i32, u32)>) -> bool {
    use windows_sys::Win32::System::RemoteDesktop::{WTS_SESSIONSTATE_UNLOCK, WTSActive};
    !subscribed || state != Some((WTSActive, WTS_SESSIONSTATE_UNLOCK))
}

// A successful subscription reports future transitions only. Read the initial
// state and recheck after reconnect and resume, never on a per-frame timer.
fn session_state() -> Option<(i32, u32)> {
    use windows_sys::Win32::System::RemoteDesktop::*;
    let mut buffer = std::ptr::null_mut();
    let mut size = 0;
    // SAFETY: WTS owns the variable-sized buffer. Read only the state fields
    // of level 1 after validating its size and free it on every success path.
    unsafe {
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut size,
        ) == 0
            || buffer.is_null()
        {
            return None;
        }
        let result = if size as usize >= std::mem::size_of::<WTSINFOEXW>() {
            let info = &*buffer.cast::<WTSINFOEXW>();
            (info.Level == 1).then(|| {
                let state = &info.Data.WTSInfoExLevel1;
                (state.SessionState, state.SessionFlags as u32)
            })
        } else {
            None
        };
        WTSFreeMemory(buffer.cast());
        result
    }
}
fn apply_lock(private: bool) {
    LOCKED.set(private);
    matterflow::activity::block(1, private);
}
fn refresh_lock() {
    apply_lock(private_session(SUBSCRIBED.get(), session_state()));
}

#[cfg(test)]
mod session_guard {
    use super::*;
    #[test]
    fn current_session_policy_matches_observed_lock() {
        let state = session_state();
        let private = private_session(true, state);
        println!("state available={} restricted={private}", state.is_some());
        if let Ok(expected) = std::env::var("FLOW_TEST_LOCKED") {
            assert_eq!(private, expected == "1");
        }
        let cfg = Prefs::default();
        if private {
            assert!(cfg.level(private) >= 2);
        }
    }
    #[test]
    fn registration_does_not_prove_session_unlocked() {
        use windows_sys::Win32::System::RemoteDesktop::*;
        assert!(private_session(
            true,
            Some((WTSActive, WTS_SESSIONSTATE_LOCK))
        ));
        assert!(private_session(true, None));
        assert!(private_session(
            true,
            Some((WTSActive, WTS_SESSIONSTATE_UNKNOWN))
        ));
        assert!(private_session(
            true,
            Some((WTSDisconnected, WTS_SESSIONSTATE_UNLOCK))
        ));
        assert!(private_session(
            false,
            Some((WTSActive, WTS_SESSIONSTATE_UNLOCK))
        ));
        assert!(!private_session(
            true,
            Some((WTSActive, WTS_SESSIONSTATE_UNLOCK))
        ));
    }
}
