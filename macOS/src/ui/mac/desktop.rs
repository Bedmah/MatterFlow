use super::services::{Page, Prefs, Services};
use super::*;
use crate::controller::alerts;
use std::collections::VecDeque;
use std::time::Instant;
#[derive(Serialize, Deserialize)]
struct Route {
    page: Page,
    scope: String,
    post: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    root: String,
    channel: String,
    at: i64,
}
impl Route {
    fn new(t: &Target, owner: &Controller) -> Option<Self> {
        let Target::Native(page, rev, post, a) = t else {
            return None;
        };
        if *rev != owner.serial_session || owner.chat.dm_scope.is_empty() {
            return None;
        }
        let scope = owner.api.as_ref()?.notice_scope(&owner.chat.dm_scope)?;
        Some(Self {
            page: *page,
            scope,
            post: post.clone(),
            root: if a.reply {
                a.root.clone()
            } else {
                String::new()
            },
            channel: a.channel.clone(),
            at: a.at,
        })
    }
    fn matches(&self, v: &Controller) -> bool {
        !v.paused
            && !v.chat.dm_scope.is_empty()
            && v.api
                .as_ref()
                .and_then(|a| a.notice_scope(&v.chat.dm_scope))
                .as_ref()
                == Some(&self.scope)
            && (self.root.is_empty()
                || self.root.len() == 26 && self.root.bytes().all(|b| b.is_ascii_alphanumeric()))
            && [&self.post, &self.channel]
                .iter()
                .all(|id| id.len() == 26 && id.bytes().all(|c| c.is_ascii_alphanumeric()))
    }
    fn retired(&self, v: &Controller) -> bool {
        v.chat.notice_seen(&self.channel, &self.root, self.at)
            || v.chat
                .members
                .get(&self.channel)
                .is_some_and(|m| m.muted() || m.notify_props["desktop"] == "none")
            || v.chat
                .retired_alerts
                .iter()
                .any(|(ch, p)| ch == &self.channel && p.as_ref().is_none_or(|id| id == &self.post))
    }
}
fn read_notice(v: &mut Controller, channel: &str, root: &str, at: i64) {
    if !root.is_empty() && v.chat.extra.crt && !v.chat.inline(channel) {
        v.read_discussion(root.to_owned(), at, false);
    } else {
        v.read_channel_notice(channel);
    }
}
enum Target {
    Jira(u64, usize, usize),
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
use std::path::PathBuf;

type NativeView = *mut std::ffi::c_void;
use std::ffi::{CString, c_char};
unsafe extern "C" {
    fn mf_attach(v: NativeView);
    fn mf_restore_window(v: NativeView, saved: *const i32, legacy: *const f32);
    fn mf_window_frame(v: NativeView, out: *mut i32) -> bool;
    fn mf_waker(wake: extern "C" fn());
    fn mf_can_autorun() -> bool;
    fn mf_poll() -> i32;
    fn mf_read_action() -> bool;
    fn mf_menu();
    fn mf_commands(json: *const c_char, english: bool);
    fn mf_badge(n: i64, menu: i64);
    fn mf_request_badges();
    fn mf_permissions() -> Permissions;
    fn mf_notification_settings();
    fn mf_locked() -> bool;
    fn mf_presenting() -> bool;
    fn mf_notify(
        title: *const c_char,
        body: *const c_char,
        sound: i32,
        id: i32,
        pixels: *const u8,
        width: usize,
        height: usize,
        group: *const c_char,
        label: *const c_char,
        color: u32,
        round: bool,
        readable: bool,
        english: bool,
        route: *const c_char,
    );
    fn mf_prior(buf: *mut c_char, size: usize) -> i32;
    fn mf_refresh_notices();
    fn mf_clear_prior();
    fn mf_retire_prior(
        cb: unsafe extern "C" fn(*const c_char, *const std::ffi::c_void) -> bool,
        context: *const std::ffi::c_void,
    );
    fn mf_dismiss(id: i32);
    fn mf_notice_state(id: i32) -> i32;
    fn mf_autorun(enable: bool) -> bool;
}
pub(super) fn policy_changed() -> bool {
    use matterflow::policy::Policy;
    thread_local! {static LAST:std::cell::RefCell<Option<Policy>>=const{std::cell::RefCell::new(None)};}
    let current = Policy::read();
    LAST.replace(Some(current.clone()))
        .is_some_and(|p| p != current)
}
fn autorun(enable: bool) -> bool {
    unsafe { mf_autorun(enable) }
}
struct NotificationFace {
    key: (Page, u64, String, String, i64),
    rx: std::sync::mpsc::Receiver<Option<ColorImage>>,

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

#[repr(C)]
#[derive(Clone, Copy)]
struct Permissions {
    authorization: i32,
    alerts: i32,
    sound: i32,
    badges: i32,
    style: i32,
    center: i32,
}
impl Permissions {
    fn authorization(self, l: Lang) -> &'static str {
        match self.authorization {
            0 => l.t("Ещё не запрошено", "Not requested"),
            1 => l.t("Запрещено", "Denied"),
            2 => l.t("Разрешено", "Allowed"),
            3 => l.t("Тихая доставка", "Quiet delivery"),
            _ => l.t("Проверяем…", "Checking…"),
        }
    }
    fn setting(value: i32, l: Lang) -> &'static str {
        match value {
            0 => l.t("Недоступно", "Unsupported"),
            1 => l.t("Выключено", "Off"),
            2 => l.t("Включено", "On"),
            _ => "—",
        }
    }
    fn style(self, l: Lang) -> &'static str {
        match self.style {
            0 => l.t("Нет", "None"),
            1 => l.t("Баннеры", "Banners"),
            2 => l.t("Предупреждения", "Alerts"),
            _ => "—",
        }
    }
    fn dock_issue(self, l: Lang) -> Option<&'static str> {
        if self.authorization == 1 {
            Some(l.t("macOS запретила уведомления MatterFlow. Разрешите их и включите значки приложения.","Allow notifications and app badges for MatterFlow in macOS."))
        } else if self.authorization >= 2 && self.badges == 0 {
            Some(l.t(
                "macOS не разрешила значки Dock для MatterFlow. Проверьте настройки уведомлений.",
                "Dock badges are unavailable for MatterFlow. Check notification settings.",
            ))
        } else if self.authorization >= 2 && self.badges == 1 {
            Some(l.t("В macOS выключены значки MatterFlow. Включите «Наклейку на значке приложения» в настройках уведомлений.","Turn on Badge application icon for MatterFlow in macOS notification settings."))
        } else {
            None
        }
    }
    fn banner_issue(self, l: Lang) -> Option<&'static str> {
        if self.authorization == 0 {
            return None;
        }
        if self.authorization == 1 {
            Some(l.t(
                "Уведомления запрещены в macOS.",
                "Notifications are denied in macOS.",
            ))
        } else if self.authorization == 3 || self.style == 0 || self.alerts == 1 {
            Some(l.t("Для всплывающих уведомлений разрешите оповещения и выберите баннеры или предупреждения.","Allow alerts and choose Banners or Alerts for pop-up notifications."))
        } else {
            None
        }
    }
}
fn open_notifications(ui: &mut Ui, l: Lang) {
    if ui
        .button(l.t("Настройки уведомлений macOS", "macOS notification settings"))
        .clicked()
    {
        unsafe { mf_notification_settings() }
    }
}
pub(super) fn dock_permissions(ui: &mut Ui, l: Lang) {
    if let Some(reason) = unsafe { mf_permissions() }.dock_issue(l) {
        ui.label(small(reason));
        open_notifications(ui, l);
    }
}
fn badge_count(totals: &[i64; 6], mode: u8, web: i64) -> i64 {
    let count = totals[mode.min(5) as usize];
    match mode {
        4 if count > 0 || web > 0 => -1,
        0 | 1 => count.saturating_add(web),
        _ => count,
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Options {
    alert_schema: u8,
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
impl Options {
    fn legacy_geometry(&self) -> [f32; 4] {
        let scale = self.services.interface_zoom.clamp(60, 200) as f32 / 100.;
        let [x, y] = self.position.unwrap_or([f32::NAN; 2]);
        let [w, h] = self.size.unwrap_or_default();
        [x * scale, y * scale, w.clamp(0., 12000.) * scale, h.clamp(0., 12000.) * scale]
    }
}
fn path() -> Option<PathBuf> {
    Some(matterflow::updates::local().ok()?.join("window.json"))
}
impl Options {
    fn defaults_for(&mut self, cfg: &mut Prefs) {
        self.alert_schema = 1;
        self.quiet = false;
        self.paused_until = 0;
        self.sound = 0;
        self.silent_chats.clear();
        for f in self.folders.values_mut() {
            f.skip_new.clear();
            f.styles.clear();
            f.no_inbox_badge = false;
        }
        cfg.signals = Default::default();
        cfg.mm_notify = true;
        cfg.mute_jira = false;
        cfg.x_notify = true;
        cfg.x_sound = 2;
        for v in cfg.native.values_mut() {
            v.notify = true
        }
        for v in &mut cfg.accounts {
            v.notify = true;
            v.sound = 2
        }
    }
    fn migrate(mut self) -> Self {
        if self.alert_schema < 1 {
            let mut cfg = std::mem::take(&mut self.services);
            self.defaults_for(&mut cfg);
            self.services = cfg;
        }
        self
    }
}

fn read_options(path: &std::path::Path) -> std::io::Result<(Options, bool)> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Options::default().migrate(), false));
        }
        Err(e) => return Err(e),
    };
    let backup = path.with_extension("before-0.0.5.json");
    if let Ok(opts) = decode_options(&data) {
        if !backup.exists() {
            preserve(path, &backup, &data)?;
        }
        return Ok((opts, false));
    }
    let damaged = path.with_extension(format!(
        "damaged-{}.json",
        jiff::Timestamp::now().as_millisecond()
    ));
    preserve(path, &damaged, &data)?;
    let saved = std::fs::read(backup)?;
    let recovered = decode_options(&saved).map_err(std::io::Error::other)?;
    Ok((recovered, true))
}
fn preserve(path: &std::path::Path, dest: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(dest)?;
    Ok(())
}
fn decode_options(data: &[u8]) -> serde_json::Result<Options> {
    let mut opts = serde_json::from_slice::<Options>(data)?;
    if opts.alert_schema == 0
        && let Ok(json) = serde_json::from_slice::<serde_json::Value>(data)
        && let Some(force) = json["services"]["force_transliteration"].as_bool()
    {
        opts.services.name_rules.force = force;
    }
    Ok(opts.migrate())
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DeliveryState {
    Waiting,
    Accepted,
    Delivered,
    Denied,
    Failed,
    Cancelled,
}
impl DeliveryState {
    fn from_native(value: i32) -> Self {
        match value {
            0 => Self::Waiting,
            1 => Self::Accepted,
            2 => Self::Delivered,
            -2 => Self::Denied,
            _ => Self::Failed,
        }
    }
    fn label(self, l: Lang) -> &'static str {
        match self {
            Self::Waiting => l.t("Ждём ответа macOS…", "Waiting for macOS…"),
            Self::Accepted => l.t(
                "macOS приняла запрос. Доставка пока не подтверждена.",
                "macOS accepted the request. Delivery is unconfirmed.",
            ),
            Self::Delivered => l.t(
                "Доставлено в Центр уведомлений. Показ баннера зависит от настроек macOS.",
                "Delivered to Notification Center. Banners depend on macOS settings.",
            ),
            Self::Denied => l.t(
                "Разрешите уведомления в системных настройках macOS → Уведомления → MatterFlow.",
                "Allow notifications in System Settings → Notifications → MatterFlow.",
            ),
            Self::Failed => l.t(
                "Не удалось отправить уведомление в macOS.",
                "Could not submit the notification to macOS.",
            ),
            Self::Cancelled => l.t("Проверка отменена.", "Test cancelled."),
        }
    }
}

pub(super) struct Desktop {
    faces: Vec<NotificationFace>,
    enabled: bool,
    ready: bool,
    opts: Options,
    storage_warning: bool,
    read_only: bool,
    checkpoint: Instant,
    previous: Vec<u8>,
    commands: Vec<(i32, String)>,
    pub hwnd: NativeView,
    registered: bool,
    read_status: (Option<Instant>, bool),
    confirmed: bool,
    pending: VecDeque<(Instant, Route, bool)>,
    refresh: Option<Instant>,
    swept: Option<Instant>,
    pub switch: Option<Page>,
    pub count: i64,
    queue: VecDeque<Target>,
    sent: std::collections::HashMap<i32, (Target, DeliveryState)>,
    pub hidden: bool,
    error: bool,
    level: u8,
    testing: bool,
    test_result: Option<DeliveryState>,
    test_token: i32,

    attempt: u32,
}
impl Desktop {
    pub fn new(enabled: bool) -> Self {
        let (opts, storage_warning, read_only) = if enabled {
            match path().and_then(|p| read_options(&p).ok()) {
                Some((v, recovered)) => (v, recovered, false),
                None => (Options::default().migrate(), true, true),
            }
        } else {
            (Options::default(), false, false)
        };
        Self {
            enabled,
            registered: false,
            read_status: (None, false),
            confirmed: false,
            pending: Default::default(),
            refresh: None,
            swept: None,
            switch: None,
            count: 0,
            queue: VecDeque::new(),

            ready: false,
            checkpoint: Instant::now(),
            previous: vec![],
            commands: vec![],
            faces: vec![],
            opts,
            storage_warning,
            read_only,
            hwnd: std::ptr::null_mut(),
            sent: Default::default(),
            hidden: false,

            error: false,
            level: 2,
            testing: false,
            test_result: None,
            test_token: 0,

            attempt: 1,
        }
    }
    pub(super) fn folders(&mut self) -> &mut super::nav::Folders {
        &mut self.opts.folders
    }
    pub fn prefs(&self) -> Prefs {
        let mut cfg = self.opts.services.clone();
        cfg.original_wall_light
            .get_or_insert(self.opts.light && !cfg.graphite);
        cfg
    }
    // Save the theme and the matching wallpaper together, even on immediate exit.
    pub(super) fn persist_appearance(&mut self, cfg: &Prefs, light: bool) {
        let old = &self.opts.services;
        if self.enabled
            && (self.opts.light != light
                || old.graphite != cfg.graphite
                || old.original_wall_light != cfg.original_wall_light
                || old.graphite_tone != cfg.graphite_tone
                || old.wallpapers != cfg.wallpapers
                || old.local_overlays != cfg.local_overlays)
        {
            self.opts.light = light;
            self.opts.services.clone_from(cfg);
            self.save_options();
        }
    }
    pub fn persist(&mut self, cfg: &Prefs) {
        if !self.enabled {
            return;
        }
        let old = &self.opts.services;
        let flush = old.setup_stamp != cfg.setup_stamp
            || old.skip_update_guide != cfg.skip_update_guide
            || old.ad != cfg.ad
            || old.ad_seen != cfg.ad_seen
            || old.names != cfg.names
            || old.transliterate != cfg.transliterate
            || old.name_rules.order != cfg.name_rules.order
            || old.name_rules.force != cfg.name_rules.force
            || old.signals != cfg.signals
            || old.jira != cfg.jira
            || old.animations != cfg.animations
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
    pub(super) fn finish_setup(&mut self, cfg: &Prefs, light: bool, sound: bool, lang: Lang) {
        self.opts.en = lang.0;
        if sound != self.setup_audio() {
            self.opts.sound = if sound { 0 } else { 2 }
        }
        self.opts.services.clone_from(cfg);
        self.opts.light = light;
        self.save_options()
    }
    fn save_options(&mut self) {
        if self.enabled
            && !self.read_only
            && let Some(path) = path()
            && let Some(dir) = path.parent()
            && let Ok(data) = serde_json::to_vec(&self.opts)
            && data != self.previous
            && std::fs::create_dir_all(dir).is_ok()
        {
            use std::io::Write;
            if let Ok(mut file) = tempfile::NamedTempFile::new_in(dir)
                && file.write_all(&data).is_ok()
                && file.as_file().sync_all().is_ok()
                && file.persist(&path).is_ok()
            {
                self.previous = data;
            } else {
                self.storage_warning = true;
            }
        }
    }

    pub fn system_menu(&self) {
        unsafe { mf_menu() }
    }
    pub fn minimize(&self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
    }
    pub fn slot(&self) -> u8 {
        self.opts.slot.min(7)
    }

    // Called after rendering the root viewport. A second frame confirms that
    // the event loop returned after creating the native window.
    pub(super) fn confirm_update(&mut self, ctx: &Context) {
        if self.confirmed || !self.registered || !self.ready || self.read_only {
            return;
        }
        if ctx.cumulative_frame_nr() < 2 {
            ctx.request_repaint();
            return;
        }
        self.confirmed = true;
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() != Some(std::ffi::OsStr::new("--updated")) {
            return;
        }
        let Some(id) = args.next().and_then(|s| s.into_string().ok()) else {
            return;
        };
        if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return;
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(parent) = exe.ancestors().nth(4)
            && let Ok(mut receipt) = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(parent.join(format!(".MatterFlow-{id}/ready")))
        {
            use std::io::Write;
            let _ = write!(receipt, "{} {}", std::process::id(), env!("MF_VERSION"));
        }
    }
    pub fn attach(&mut self, frame: &eframe::Frame, _ctx: &Context) {
        if self.hwnd.is_null()
            && self.enabled
            && let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::AppKit(win) = handle.as_raw()
        {
            self.hwnd = win.ns_view.as_ptr();
            static CONTEXT: std::sync::OnceLock<Context> = std::sync::OnceLock::new();
            extern "C" fn wake() {
                if let Some(ctx) = CONTEXT.get() {
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            }
            let _ = CONTEXT.set(_ctx.clone());
            unsafe {
                mf_waker(wake);
                mf_attach(self.hwnd)
            };
            self.registered = true;
        }
    }
    fn prior_notices(&mut self, s: &mut Controller, dock: &mut Services, ctx: &Context) {
        if !self.registered {
            return;
        }
        let now = Instant::now();
        if self
            .refresh
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
        {
            unsafe { mf_refresh_notices() };
            self.refresh = Some(now);
        }
        let mut buf = [0u8; 512];
        for _ in 0..16 {
            let action = unsafe { mf_prior(buf.as_mut_ptr().cast(), buf.len()) };
            if action == 0 {
                break;
            }
            if let Some(end) = buf.iter().position(|&b| b == 0)
                && let Ok(route) = serde_json::from_slice::<Route>(&buf[..end])
                && self.pending.len() < 16
            {
                self.pending.push_back((now, route, action == 2));
            }
        }
        // AppKit traverses the list synchronously on the main queue.
        unsafe extern "C" fn retire(raw: *const c_char, context: *const std::ffi::c_void) -> bool {
            let (s, dock) = unsafe { &*context.cast::<(&Controller, &Services)>() };
            let bytes = unsafe { std::ffi::CStr::from_ptr(raw) }.to_bytes();
            let Ok(r) = serde_json::from_slice::<Route>(bytes) else {
                return true;
            };
            dock.controller(s, r.page).is_none_or(|v| {
                !dock.notify(r.page)
                    || v.paused
                    || (v.api.is_none() && !v.form.busy && !v.form.saved)
                    || (v.api.is_some()
                        && !v.chat.dm_scope.is_empty()
                        && (!r.matches(v) || r.retired(v)))
            })
        }
        if self
            .swept
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
            || !s.chat.retired_alerts.is_empty()
            || dock
                .natives
                .values()
                .any(|n| !n.state.chat.retired_alerts.is_empty())
        {
            self.swept = Some(now);
            let context = (&*s, &*dock);
            unsafe { mf_retire_prior(retire, std::ptr::from_ref(&context).cast()) };
        }
        let Some((start, r, read)) = self.pending.pop_front() else {
            return;
        };
        if !self.pending.is_empty() {
            ctx.request_repaint();
        }
        if start.elapsed() > Duration::from_secs(120) || !dock.notify(r.page) {
            return;
        }
        let Some(v) = dock.controller_mut(s, r.page) else {
            return;
        };
        if !v.paused
            && (v.form.busy
                || v.api.is_some() && v.chat.channels.is_empty()
                || unsafe { mf_locked() })
        {
            self.pending.push_back((start, r, read));
            return;
        }
        if !r.matches(v) || !v.chat.channels.iter().any(|c| c.id == r.channel) {
            return;
        }
        if read {
            if !r.retired(v) {
                read_notice(v, &r.channel, &r.root, r.at)
            }
        } else {
            v.chat.parked_chat = false;
            v.jump_notice(r.post, r.channel);
            self.switch = Some(r.page);
        }
        ctx.request_repaint();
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
        let restoring = !self.ready;
        if restoring {
            if self.enabled {
                *light = self.opts.light;
                lang.0 = self.opts.en;
                if !self.hwnd.is_null() {
                    let saved = self.opts.native_rect.as_ref()
                        .map_or(std::ptr::null(), |r| r.as_ptr());
                    let legacy = self.opts.legacy_geometry();
                    unsafe { mf_restore_window(self.hwnd, saved, legacy.as_ptr()) };
                }
                if self.opts.maximized {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(true))
                }
            }
            self.ready = true;
        }
        let v = ctx.input(|i| i.viewport().clone());
        self.opts.light = *light;
        self.opts.en = lang.0;
        self.opts.slot = s.slot;
        let revoked = |t: &Target| {
            matches!(t,Target::Jira(id,..) if !dock.jira.valid(*id))
                || matches!(t,Target::Web(p,rev,_) if dock.webs.get(p).is_none_or(|w|w.revision!=*rev||!w.allow_notifications))
        };
        self.queue.retain(|t| !revoked(t));
        self.dismiss_if(revoked);
        if !restoring && !self.hidden && v.minimized != Some(true) && !self.hwnd.is_null() {
            self.opts.maximized = v.maximized == Some(true);
        }
        if !restoring && !self.hidden && v.minimized != Some(true) && v.maximized != Some(true) {
            let mut frame = [0; 4];
            if !self.hwnd.is_null() && unsafe { mf_window_frame(self.hwnd, frame.as_mut_ptr()) } {
                self.opts.native_rect = Some(frame);
            }
            // Keep the old fields for a downgrade, but never restore from
            // them again once we have measured a native frame.
            if let Some(r) = v.inner_rect {
                self.opts.size = Some([r.width(), r.height()])
            }
            if let Some(r) = v.outer_rect {
                self.opts.position = Some([r.min.x, r.min.y])
            }
        }
        self.read_status = s.read_diagnostics();
        self.prior_notices(s, dock, ctx);
        let stale = |t: &Target| {
            let Target::Native(p, rev, id, a) = t else {
                return false;
            };
            !dock.notify(*p)
                || dock.controller(s, *p).is_none_or(|v| {
                    v.paused
                        || dock.cfg.signals.thread_quiet(&v.chat.dm_scope, &a.root)
                        || v.serial_session != *rev
                        || v.api.is_none()
                        || v.chat.retired_alerts.iter().any(|(channel, post)| {
                            channel == &a.channel && post.as_ref().is_none_or(|q| q == id)
                        })
                        || v.chat
                            .notice_seen(&a.channel, if a.reply { &a.root } else { "" }, a.at)
                })
        };
        self.queue.retain(|t| !stale(t));
        self.dismiss_if(stale);
        s.chat.retired_alerts.clear();
        for n in dock.natives.values_mut() {
            n.state.chat.retired_alerts.clear()
        }
        if !self.registered {
            return;
        }
        if self.opts.tray && v.close_requested() && !dock.quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.minimize(ctx)
        }

        for state in std::iter::once(&mut *s).chain(dock.natives.values_mut().map(|n| &mut n.state))
        {
            if state.chat.signals != dock.cfg.signals {
                state.chat.signals.clone_from(&dock.cfg.signals);
            }
        }
        let locked = unsafe { mf_locked() };
        matterflow::activity::block(1, locked);
        let level = dock.cfg.level(locked);
        self.faces.retain(|face| {
            let Some(owner) = dock.controller(s, face.key.0) else {
                return false;
            };
            if !dock.cfg.signals.portraits
                || !sender_allowed(level, locked)
                || owner.api.is_none()
                || owner.serial_session != face.key.1
                || owner.chat.dm_scope != face.key.2
            {
                return false;
            }
            match face.rx.try_recv() {
                Ok(Some(img)) => owner.portraits.put(
                    face.key.1,
                    MediaKey::Avatar(face.key.3.clone(), face.key.4),
                    img.into(),
                ),
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                _ => {}
            }
            false
        });
        if level > self.level {
            unsafe { mf_clear_prior() };
            self.dismiss_if(|_| true);
        }
        self.level = level;
        let idle = if self.hidden || v.minimized == Some(true) {
            3
        } else {
            1
        };
        ctx.request_repaint_after(Duration::from_secs(idle));
        let t = |a, b| lang.t(a, b);

        let mut menu = vec![(0, "MatterFlow".to_owned())];
        for (index, &page) in dock.cfg.order.iter().enumerate() {
            let count = if let Some(v) = dock.controller(s, page) {
                if v.api.is_none() || v.paused {
                    continue;
                }
                Services::count(v)
            } else if let Some(web) = dock.webs.get(&page) {
                if !web.active() {
                    continue;
                }
                web.unread.unwrap_or_default() as i64
            } else {
                continue;
            };

            let mut label = dock.label(page);
            if count > 0 {
                label += &format!("  ({count})")
            }
            menu.push((-100 - index as i32, label));
        }
        menu.push((-2, t("Настройки…", "Settings…").into()));
        menu.push((-5, t("Добавить аккаунт…", "Add account…").into()));
        if dock.cfg.strip != 0 {
            menu.push((-8, t("Показать вкладки", "Show tabs").into()))
        }
        if self.opts.quiet || self.opts.paused_until > jiff::Timestamp::now().as_millisecond() {
            menu.push((
                -3,
                t("Возобновить уведомления", "Resume notifications").into(),
            ));
        } else {
            for (id, name) in [
                (-6, t("Не беспокоить 30 минут", "Mute for 30 minutes")),
                (-4, t("Не беспокоить 1 час", "Mute for an hour")),
                (-7, t("Не беспокоить до завтра", "Mute until tomorrow")),
                (-3, t("Не беспокоить", "Do not disturb")),
            ] {
                menu.push((id, name.into()))
            }
        }
        if matterflow::policy::Policy::read().updates {
            menu.push((-9, t("Проверить обновления", "Check for updates").into()))
        }
        menu.push((-1, t("Завершить MatterFlow", "Quit MatterFlow").into()));
        if self.commands != menu
            && let Ok(bytes) = serde_json::to_vec(&menu)
            && let Ok(json) = CString::new(bytes)
        {
            unsafe { mf_commands(json.as_ptr(), lang.0) }
            self.commands = menu;
        }
        if self.storage_warning {
            let message = if self.read_only {
                t(
                    "Не удалось прочитать настройки. Запись отключена, исходный файл сохранён.",
                    "Settings could not be read. Saving is disabled. Original file preserved.",
                )
            } else {
                t(
                    "Проверьте настройки и резервную копию window.before-0.0.5.json в Application Support/MatterFlow.",
                    "Check settings and window.before-0.0.5.json in Application Support/MatterFlow.",
                )
            };
            Window::new(t("Настройки MatterFlow", "MatterFlow settings"))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_width(330.);
                    ui.label(message);
                    if ui.button("OK").clicked() {
                        self.storage_warning = false;
                    }
                });
        }
        let event = unsafe { mf_poll() };
        for (&token, (target, delivery)) in &mut self.sent {
            if event == token
                || !matches!(
                    *delivery,
                    DeliveryState::Waiting | DeliveryState::Accepted | DeliveryState::Delivered
                )
            {
                continue;
            }
            let state = DeliveryState::from_native(unsafe { mf_notice_state(token) });
            if state != *delivery {
                match target {
                    Target::Test
                        if self.test_token == token
                            && !(state == DeliveryState::Failed
                                && *delivery != DeliveryState::Waiting) =>
                    {
                        self.test_result = Some(state)
                    }
                    Target::Web(p, _, _) => {
                        if let Some(w) = dock.webs.get_mut(p) {
                            if *delivery == DeliveryState::Waiting
                                && matches!(
                                    state,
                                    DeliveryState::Accepted | DeliveryState::Delivered
                                )
                            {
                                w.accepted += 1;
                                w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 2));
                            }
                            if state == DeliveryState::Delivered {
                                w.displayed += 1;
                                w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 3));
                            }
                        }
                    }
                    _ => {}
                }
                *delivery = state;
            }
        }
        self.sent.retain(|&id, (_, state)| {
            if matches!(*state, DeliveryState::Failed | DeliveryState::Denied) {
                unsafe { mf_dismiss(id) };
                false
            } else {
                true
            }
        });
        match event {
            -1 => {
                dock.quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            -2 => self.switch = Some(Page::Settings),
            -3 => {
                self.opts.quiet = !self.opts.quiet
                    && self.opts.paused_until <= jiff::Timestamp::now().as_millisecond();
                self.opts.paused_until = 0;
            }
            -4 => self.opts.paused_until = jiff::Timestamp::now().as_millisecond() + 3600000,
            -6 => self.opts.paused_until = jiff::Timestamp::now().as_millisecond() + 1800000,
            -7 => {
                let now = jiff::Zoned::now();
                self.opts.paused_until = now
                    .date()
                    .tomorrow()
                    .ok()
                    .and_then(|d| d.at(9, 0, 0, 0).to_zoned(now.time_zone().clone()).ok())
                    .map_or(0, |t| t.timestamp().as_millisecond())
            }
            -8 => dock.cfg.strip = 0,
            -9 => {
                updates.check(s, ctx);
                self.switch = Some(Page::Settings);
                dock.settings_section = 4;
            }
            n if n <= -100 => self.switch = dock.cfg.order.get((-100 - n) as usize).copied(),
            -5 => {
                dock.welcome = true;
                dock.setup_web = false;
            }
            _ => {}
        }
        if event > 0
            && let Some((t, _)) = self.sent.remove(&event)
        {
            if unsafe { mf_read_action() } {
                if !locked
                    && let Target::Native(page, rev, _, a) = t
                    && let Some(dest) = dock
                        .controller_mut(s, page)
                        .filter(|v| v.serial_session == rev && !v.paused)
                {
                    read_notice(dest, &a.channel, if a.reply { &a.root } else { "" }, a.at)
                }
                ctx.request_repaint();
                return;
            }
            self.switch = Some(match &t {
                Target::Web(p, ..) | Target::Native(p, ..) => *p,
                Target::Jira(..) => Page::Jira,
                _ => Page::Mattermost,
            });
            match t {
                Target::Native(p, rev, post, alert) => {
                    if let Some(dest) = dock
                        .controller_mut(s, p)
                        .filter(|v| v.serial_session == rev && !v.paused)
                    {
                        dest.chat.parked_chat = false;
                        dest.jump_notice(post, alert.channel)
                    } else {
                        self.switch = None;
                    }
                }
                Target::Jira(id, ..) => {
                    if dock.jira.valid(id) {
                        self.switch = Some(Page::Jira)
                    }
                }
                Target::Test => {
                    if event == self.test_token {
                        self.test_result = Some(DeliveryState::Delivered);
                    }
                    self.switch = None;
                }
                Target::Web(p, _, n) => {
                    if let Some(w) = dock.webs.get_mut(&p) {
                        w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 4));
                        w.clicked += 1
                    }
                    n.click()
                }
            }
        }
        let mut totals = [0i64; 6];
        for account in std::iter::once(&*s)
            .chain(dock.natives.values().map(|n| &n.state))
            .filter(|n| n.api.is_some() && !n.paused)
        {
            let c = &account.chat;
            let key = format!("{}-{}-{}", account.slot, c.dm_scope, c.team);
            let skip = self.opts.folders.get(&key).map(|p| &p.skip_new);
            let counts = c.shell_totals(skip, true);
            for (n, k) in totals.iter_mut().zip(counts) {
                *n = n.saturating_add(k);
            }
        }
        let cfg = &dock.cfg.signals;
        self.count = totals[cfg.tray.min(5) as usize];
        let web_count = if cfg.shell_web {
            dock.webs
                .values()
                .filter(|w| w.active())
                .map(|w| i64::from(w.unread.unwrap_or_default()))
                .sum::<i64>()
        } else {
            0
        };
        unsafe {
            if cfg.taskbar < 5 {
                mf_request_badges();
            }
            mf_badge(
                badge_count(&totals, cfg.taskbar, web_count),
                badge_count(&totals, cfg.tray, web_count),
            )
        }
        let remaining = self
            .opts
            .paused_until
            .saturating_sub(jiff::Timestamp::now().as_millisecond());
        if remaining > 0 {
            ctx.request_repaint_after(Duration::from_millis(remaining as u64))
        }
        let scheduled = dock.cfg.signals.quiet_now();
        let current_time = alerts::now();
        let pending = self.testing
            || !self.queue.is_empty()
            || dock.jira.notice.is_some()
            || !s.chat.extra.alerts.is_empty()
            || dock
                .natives
                .values()
                .any(|v| !v.state.chat.extra.alerts.is_empty())
            || dock.webs.values().any(|w| !w.notices.is_empty());
        let quiet = self.opts.quiet
            || remaining > 0
            || pending && dock.cfg.signals.meeting && unsafe { mf_presenting() };
        if let Some(until) = dock
            .cfg
            .signals
            .chats
            .values()
            .flat_map(|m| m.values())
            .map(|r| r.until)
            .filter(|v| *v != i64::MAX && *v > current_time)
            .min()
        {
            ctx.request_repaint_after(Duration::from_millis((until - current_time).max(1) as u64));
        }
        if self.testing && (quiet || scheduled || level >= 3 || !dock.cfg.mm_notify) {
            self.testing = false;
            self.test_result = Some(DeliveryState::Cancelled);
        }
        if quiet || level >= 3 {
            self.testing = false;
            self.discard(false);
            self.discard(true)
        }
        if let Some((id, n, c)) = dock.jira.notice.take()
            && dock.cfg.signals.rules[alerts::JIRA] > 0
            && !dock.cfg.mute_jira
            && !scheduled
            && !quiet
            && level < 3
        {
            self.queue.push_back(Target::Jira(id, n, c));
        }
        if self.testing && !self.queue.iter().any(|a| matches!(a, Target::Test)) {
            self.queue.push_front(Target::Test)
        }
        for p in dock.cfg.order.clone() {
            let allow = !quiet && level < 3 && dock.notify(p);
            if let Some(v) = dock.controller_mut(s, p) {
                let rules = &v.chat.signals;
                for (_, id, mut payload) in v.chat.extra.alerts.drain(..) {
                    if rules.thread_quiet(&v.chat.dm_scope, &payload.root) { continue; }
                    let local = rules.get(&v.chat.dm_scope, &payload.channel);
                    let delivery = rules.delivery(
                        payload.event,
                        payload.explicit,
                        &local,
                        scheduled,
                        alerts::now(),
                    );
                    if delivery == 0 || !allow || v.paused {
                        continue;
                    }
                    payload.audible = delivery == 2;
                    if rules.burst {
                        self.queue.retain(|t|!matches!(t,Target::Native(k,rev,_,a) if *k==p&&*rev==v.serial_session&&a.channel==payload.channel&&a.root==payload.root&&a.at<=payload.at&&a.enqueued.elapsed()<Duration::from_secs(3)&&(!a.explicit||payload.explicit)));
                    }

                    if !self.queue.iter().chain(self.sent.values().map(|(t,_)|t)).any(|t| matches!(t,Target::Native(k,rev,post,_) if *k==p&&*rev==v.serial_session&&post==&id)){
                        self.queue.push_back(Target::Native(p,v.serial_session,id,payload));
                    }
                }
            }
        }
        for p in &dock.cfg.order {
            let Some(w) = dock.webs.get_mut(p) else {
                continue;
            };
            if !w.closed_notices.is_empty() {
                let cancelled = |t: &Target| matches!(t, Target::Web(k, revision, n)
                    if k == p && *revision == w.revision && w.closed_notices.contains(&n.id));
                self.queue.retain(|t| !cancelled(t));
                self.dismiss_if(cancelled);
                w.closed_notices.clear();
            }
            for n in w.notices.drain(..) {
                if quiet || scheduled || level >= 3 || !w.allow_notifications {
                    continue;
                }
                if !n.tag.is_empty() {
                    let same = |t: &Target| matches!(t,Target::Web(k,_,a) if k==p&&a.tag==n.tag);
                    self.queue.retain(|t| !same(t));
                    self.dismiss_if(same);
                }
                w.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 1));
                w.queued += 1;
                self.queue.push_back(Target::Web(*p, w.revision, n))
            }
        }

        let unread = |t: &Target| {
            t.valid()
                && match t {
                    Target::Web(p, ..) => {
                        !scheduled && dock.webs.get(p).is_some_and(|w| w.allow_notifications)
                    }
                    Target::Jira(id, ..) => {
                        !scheduled
                            && !dock.cfg.mute_jira
                            && dock.cfg.signals.rules[alerts::JIRA] > 0
                            && dock.jira.valid(*id)
                    }
                    Target::Native(p, rev, _, a) => dock.controller(s, *p).is_some_and(|v| {
                        v.serial_session == *rev
                            && dock.notify(*p)
                            && !v.chat.signals.thread_quiet(&v.chat.dm_scope, &a.root)
                            && v.chat.signals.delivery(
                                a.event,
                                a.explicit,
                                &v.chat.policy(&a.channel),
                                scheduled,
                                alerts::now(),
                            ) > 0
                            && !v.open_chat_suppresses(&a.channel, if a.reply { &a.root } else { "" })
                            && v.chat
                                .extra
                                .presence
                                .get(&v.chat.me.id)
                                .is_none_or(|v| v != "dnd")
                            && !v.chat.notice_seen(
                                &a.channel,
                                if a.reply { &a.root } else { "" },
                                a.at,
                            )
                            && v.chat.members.get(&a.channel).is_none_or(|m| {
                                m.notify_props["mark_unread"] != "mention"
                                    && m.notify_props["desktop"] != "none"
                            })
                    }),
                    _ => true,
                }
        };
        self.queue.retain(unread);
        while self.queue.len() > 256 {
            self.queue.pop_front();
        }
        self.dismiss_if(|t| !unread(t));
        if self.queue.len() > 1 {
            ctx.request_repaint_after(Duration::from_millis(70));
        }
        let mut portrait = None;
        if !self.queue.is_empty()
            && dock.cfg.signals.portraits
            && sender_allowed(level, locked)
            && let Some(Target::Native(p, rev, _, a)) = self.queue.front()
            && let Some(owner) = dock.controller(s, *p)
            && let Some(api) = owner.api.clone()
            && let Some(user) = owner.chat.users.get(&a.user)
            && !a.reply
            && owner
                .chat
                .channels
                .iter()
                .any(|ch| ch.id == a.channel && ch.kind == "D")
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
            let media_key = MediaKey::Avatar(user.id.clone(), user.last_picture_update);
            portrait = owner.portraits.get(*rev, &media_key);
            if portrait.is_none()
                && self.faces.len() < 4
                && !self.faces.iter().any(|f| f.key == key)
            {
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
                self.faces.push(NotificationFace { key, rx, job });
            }
        }
        if let Some(t) = self.queue.pop_front() {
            let source = match &t {
                Target::Jira(..) => "Jira".to_owned(),
                Target::Web(..) => "eXpress".to_owned(),
                _ => "Mattermost".to_owned(),
            };
            let owner = match &t {
                Target::Native(p, ..) => dock.controller(s, *p).unwrap_or(s),
                _ => s,
            };
            let extra = &owner.chat.extra;
            let names = name_policy(
                &extra.cfg,
                extra.pref("display_settings", "name_format"),
                dock.cfg.names,
                dock.cfg.transliterate,
            );
            let body =
                matterflow::model::with_name_rules(names, dock.cfg.rules_for_display(), || {
                    notice_body(&t, &owner.chat, *lang, level)
                });
            let sound = match &t {
                Target::Jira(..) if dock.cfg.signals.rules[alerts::JIRA] == 2 => self.opts.sound,
                Target::Native(_, _, _, a)
                    if !a.audible || !self.allow_native_sound(&owner.chat, &a.channel) =>
                {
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

            let (group, icon, color, round) = notice_style(
                &t,
                &owner.chat,
                &body,
                level,
                locked,
                dock.cfg.signals.portraits,
            );
            let portrait = portrait.as_deref();
            self.attempt = (self.attempt % i32::MAX as u32) + 1;
            if let (Ok(title), Ok(body)) =
                (CString::new(source), CString::new(body.replace('\0', " ")))
            {
                if self.sent.len() >= 128
                    && let Some(&first) = self.sent.keys().min()
                {
                    self.sent.remove(&first);
                    unsafe { mf_dismiss(first) };
                }
                let route = Route::new(&t, owner)
                    .and_then(|r| serde_json::to_string(&r).ok())
                    .and_then(|r| CString::new(r).ok())
                    .unwrap_or_default();
                unsafe {
                    mf_notify(
                        title.as_ptr(),
                        body.as_ptr(),
                        sound as i32,
                        self.attempt as i32,
                        portrait.map_or(std::ptr::null(), |img| img.pixels.as_ptr().cast()),
                        portrait.map_or(0, |img| img.width()),
                        portrait.map_or(0, |img| img.height()),
                        group.as_ptr(),
                        icon.as_ptr(),
                        color,
                        round,
                        matches!(t, Target::Native(..)) && sender_allowed(level, locked),
                        lang.0,
                        route.as_ptr(),
                    )
                }

                if matches!(t, Target::Test) {
                    self.test_token = self.attempt as i32;
                    self.test_result = Some(DeliveryState::Waiting);
                }
                self.sent
                    .insert(self.attempt as i32, (t, DeliveryState::Waiting));
            }
            self.testing = false;
        }
    }
    #[cfg(test)]
    pub(crate) fn qa_permissions(&self, ui: &mut Ui, l: Lang, cfg: &Prefs, blocked: bool) {
        self.permission_details(
            ui,
            l,
            cfg,
            true,
            Permissions {
                authorization: 2,
                alerts: 2,
                sound: 2,
                badges: if blocked { 1 } else { 2 },
                style: 1,
                center: 2,
            },
        );
    }
    fn permission_details(&self, ui: &mut Ui, l: Lang, cfg: &Prefs, online: bool, p: Permissions) {
        let t = |a, b| l.t(a, b);
        let enabled = |yes| {
            if yes {
                t("Да", "Yes")
            } else {
                t("Нет", "No")
            }
        };
        let paused = self.opts.paused_until > jiff::Timestamp::now().as_millisecond();
        let meeting = cfg.signals.meeting && self.registered && unsafe { mf_presenting() };
        let rows = [
            (t("Уведомления", "Notifications"), p.authorization(l)),
            (
                t("Баннеры и оповещения", "Banners and alerts"),
                Permissions::setting(p.alerts, l),
            ),
            (t("Стиль уведомлений", "Alert style"), p.style(l)),
            (
                t("Центр уведомлений", "Notification Center"),
                Permissions::setting(p.center, l),
            ),
            (t("Звук", "Sound"), Permissions::setting(p.sound, l)),
            (
                t("Значки Dock", "Dock badges"),
                Permissions::setting(p.badges, l),
            ),
        ];
        ui.label(title("macOS", 14.));
        Grid::new("notification-permissions")
            .num_columns(2)
            .spacing([16., 5.])
            .show(ui, |ui| {
                for (name, value) in rows {
                    ui.label(small(name));
                    ui.label(value);
                    ui.end_row();
                }
            });
        if let Some(reason) = p.banner_issue(l) {
            ui.label(small(reason));
        }
        if cfg.signals.taskbar != 5
            && p.authorization != 1
            && let Some(reason) = p.dock_issue(l)
        {
            ui.label(small(reason));
        }
        open_notifications(ui, l);
        ui.add_space(6.);
        ui.label(title("MatterFlow", 14.));
        let local = [
            (t("Подключение Mattermost", "Mattermost online"), online),
            (
                t("Уведомления Mattermost", "Mattermost notifications"),
                cfg.mm_notify,
            ),
            (t("Не беспокоить", "Do not disturb"), self.opts.quiet),
            (t("Пауза", "Paused"), paused),
            (
                t("Тишина по расписанию", "Quiet hours active"),
                cfg.signals.quiet_now(),
            ),
            (
                t("Заглушено при презентации", "Muted for presentation"),
                meeting,
            ),
            (
                t("Уведомлять в открытом чате", "Notify in active chat"),
                cfg.signals.active,
            ),
        ];
        for (name, value) in local {
            ui.label(small(format!("{name}  ·  {}", enabled(value))));
        }
        if cfg.level(false) >= 3 {
            ui.label(small(t(
                "В настройках содержимого отключён показ.",
                "Display is off in preview settings.",
            )));
        }
        ui.label(title(t("Последняя проверка", "Last test"), 14.));
        ui.label(small(self.test_result.map_or(
            t("Проверка ещё не запускалась", "Not tested yet"),
            |r| r.label(l),
        )));
        ui.label(small(t("Доставка в Центр уведомлений не подтверждает показ баннера. На него влияют «Фокусирование» и настройки экрана macOS.","Delivery to Notification Center does not confirm a visible banner. Check Focus and display settings in macOS.")));
    }
    pub fn diagnostics(
        &self,
        l: Lang,
        _private: &bool,
        _locked: u8,
        _preview: Option<u8>,
    ) -> String {
        let p = unsafe { mf_permissions() };
        format!("macOS · {} · {}", p.authorization(l), p.style(l))
    }
    fn dismiss_if(&mut self, mut remove: impl FnMut(&Target) -> bool) {
        self.sent.retain(|&token, (t, state)| {
            if !remove(t) {
                return true;
            }
            if token == self.test_token
                && matches!(t, Target::Test)
                && *state == DeliveryState::Waiting
            {
                self.test_result = Some(DeliveryState::Cancelled);
            }
            unsafe { mf_dismiss(token) };
            false
        });
    }
    fn discard(&mut self, web: bool) {
        self.queue.retain(|t| t.web() != web);
        self.dismiss_if(|t| t.web() == web)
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
                "Сворачивать в Dock при закрытии",
                "Minimize to Dock on close",
            ),
        );
        if !unsafe { mf_can_autorun() } {
            ui.label(small(t(
                "Автозапуск доступен с macOS 13",
                "Login at startup requires macOS 13",
            )));
        } else if kit::toggle(
            ui,
            &mut self.opts.auto,
            t("Запускать с macOS", "Start with macOS"),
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
                t("macOS отклонила операцию", "macOS operation failed"),
            );
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.dismiss_if(|_| true);
        self.save_options();
    }
}
impl Prefs {
    pub(super) fn level(&self, locked: bool) -> u8 {
        let level = self
            .preview_mode
            .unwrap_or(if self.private { 2 } else { 0 })
            .min(3);
        if locked {
            level.max(self.locked_mode.clamp(2, 3))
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
fn notice_style(
    t: &Target,
    c: &crate::controller::Chat,
    body: &str,
    level: u8,
    locked: bool,
    portraits: bool,
) -> (CString, CString, u32, bool) {
    use std::hash::{Hash, Hasher};
    let mut group = std::collections::hash_map::DefaultHasher::new();
    let (mut text, color, round) = match t {
        Target::Native(page, rev, _, a) => {
            (page, rev, &c.dm_scope, &a.channel).hash(&mut group);
            let kind = c
                .channels
                .iter()
                .find(|ch| ch.id == a.channel)
                .map_or("", |ch| ch.kind.as_str());
            let ((r, g, b), initials) =
                chats::avatar_style(body.split(['·', '\n']).next().unwrap_or(""), &a.user);
            let label = if a.reply {
                "↩".into()
            } else if level == 1 || kind == "D" {
                initials
            } else if kind == "G" {
                "••".into()
            } else {
                "#".into()
            };
            (
                label,
                u32::from_be_bytes([0, r, g, b]),
                kind == "D" && !a.reply,
            )
        }
        Target::Web(p, rev, _) => {
            (p, rev).hash(&mut group);
            ("eX".into(), 0x437dde, false)
        }
        Target::Jira(..) => {
            "jira".hash(&mut group);
            ("J".into(), 0x2261dc, false)
        }
        Target::Test => ("MF".into(), 0x427aca, false),
    };
    if !sender_allowed(level, locked) || !portraits {
        text.clear()
    }
    let id = if level >= 2 || locked {
        String::new()
    } else {
        format!("{:016x}", group.finish())
    };
    (
        CString::new(id).unwrap_or_default(),
        CString::new(text).unwrap_or_default(),
        color,
        round,
    )
}
fn notice_body(t: &Target, c: &crate::controller::Chat, l: Lang, level: u8) -> String {
    let generic = l.t("Новое сообщение", "New message");
    if level >= 2 {
        return generic.to_owned();
    }
    match t {
        Target::Jira(_, n, c) => format!(
            "{} · {n}    {} · {c}",
            l.t("Назначения", "Assignments"),
            l.t("Заявки с комментариями", "Issues with comments")
        ),
        Target::Test => l.t("Проверка уведомлений", "Notification test").to_owned(),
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
                .map(|u| u.title())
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
            if a.reply {
                header.push_str(l.t(" · Обсуждение", " · Thread"));
            }
            let mut body = if a.event == alerts::REACTION {
                l.t("Реакция на ваше сообщение", "Reaction to your message")
                    .into()
            } else {
                plain(&a.body)
            };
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
    pub fn alert_reset(&mut self, ui: &mut Ui, l: Lang, cfg: &mut Prefs) {
        if super::notify::reset_rules(ui, l) {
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
            kit::section(ui, t("Общий режим", "General"));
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
            super::notify::settings(ui, l, &mut cfg.signals);
            super::notify::group(
                ui,
                "services",
                "users-round",
                t("Сервисы и аккаунты", "Services and accounts"),
                "",
                |ui| {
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
                },
            );
        }
        let mut level = cfg.level(false);
        let paused =
            self.opts.quiet || self.opts.paused_until > jiff::Timestamp::now().as_millisecond();
        let labels = [
            t("Отправитель и сообщение", "Sender and message"),
            t("Только отправитель", "Sender only"),
            t("Скрывать содержимое", "New message only"),
            t("Отключить уведомления", "Turn off notifications"),
        ];
        if privacy {
            kit::section(ui, t("На заблокированном экране", "On the lock screen"));
            for (i, label) in labels.iter().enumerate().skip(level.max(2) as usize) {
                let locked = cfg.level(true);
                if kit::choice(ui, locked == i as u8, label).clicked() {
                    cfg.locked_mode = i as u8
                }
            }
            ui.label(small(t(
                "При блокировке MatterFlow скрывает имя, текст и фото. Показ уведомлений зависит от настроек macOS.",
                "MatterFlow hides names, text and photos when locked. macOS controls notification visibility.",
            )));
        } else {
            let current = labels[level.min(3) as usize];
            super::notify::group(
                ui,
                "content",
                "eye",
                t("Содержимое и проверка", "Preview and test"),
                current,
                |ui| {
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
                    ui.label(small(t("Фото или инициалы передаются как вложение. Вид баннера и показ вложения зависят от macOS.","Photos or initials are attachments. macOS controls the banner layout and attachment visibility.")));
                    Frame::NONE
                        .fill(field_color())
                        .corner_radius(12)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if level == 3 || !cfg.mm_notify || paused {
                                ui.label(small(t("Показ выключен", "Notifications are off")));
                                return;
                            }
                            ui.horizontal(|ui| {
                                ui.label(small("Mattermost"));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(small(t("Сейчас", "Now")));
                                });
                            });
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
                                if level < 2 && cfg.signals.portraits {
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
                        self.registered
                            && !paused
                            && !cfg.signals.quiet_now()
                            && !(cfg.signals.meeting && unsafe { mf_presenting() })
                            && cfg.mm_notify
                            && level < 3
                            && !self.testing
                            && self.test_result != Some(DeliveryState::Waiting),
                        button(t("Проверить уведомления", "Test notifications")),
                    );
                    if test.clicked() {
                        self.test_result = None;
                        self.testing = true;
                        ui.ctx().request_repaint();
                    }
                    if self.testing {
                        ui.label(small(t("Тестовое событие в очереди", "Test queued")));
                    } else if let Some(state) = self.test_result {
                        ui.label(small(state.label(l)));
                    }
                    let p = unsafe { mf_permissions() };
                    ui.collapsing(
                        t("Диагностика уведомлений", "Notification diagnostics"),
                        |ui| {
                            self.permission_details(ui, l, cfg, online, p);
                            let status = if self.read_status.1 {
                                t(
                                    "Неполные данные. Ожидается повторная сверка.",
                                    "Incomplete data. Retry pending.",
                                )
                                .to_owned()
                            } else if let Some(at) = self.read_status.0 {
                                let age = at.elapsed().as_secs();
                                if l.0 {
                                    format!("Last successful check {age} s ago")
                                } else {
                                    format!("Последняя успешная сверка {age} с назад")
                                }
                            } else {
                                t(
                                    "Пока нет подтверждения сервера",
                                    "Waiting for server confirmation",
                                )
                                .to_owned()
                            };
                            ui.label(small(format!(
                                "{} · {status}",
                                t("Прочтение в основном аккаунте", "Main account read sync")
                            )));
                            for a in &cfg.accounts {
                                if let Some(w) = web.get(&a.id) {
                                    ui.label(small(format!(
                                        "{}   {}",
                                        a.name,
                                        if w.hosted_notifications
                                            && w.decisions[0] == Some(true)
                                            && a.notify
                                        {
                                            t("Разрешены", "Allowed")
                                        } else {
                                            t("См. разрешения сервиса", "Check service permissions")
                                        }
                                    )));
                                }
                            }
                        },
                    );
                },
            );
        }
    }
}

#[cfg(test)]
mod notification_tests {
    use super::*;

    #[test]
    fn settings_backup_and_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        let mut settings = Options::default().migrate();
        settings.quiet = true;
        settings.services.mm_notify = false;
        settings.services.setup_stamp = "mac-0.0.4".into();
        settings
            .folders
            .entry("fixture".into())
            .or_default()
            .skip_new
            .insert("muted".into());
        let data = serde_json::to_vec(&settings).unwrap();
        std::fs::write(&path, &data).unwrap();
        let (first, warning) = read_options(&path).unwrap();
        assert!(!warning && first.quiet && !first.services.mm_notify);
        assert!(first.folders["fixture"].skip_new.contains("muted"));
        std::fs::write(&path, b"{").unwrap();
        let (second, warning) = read_options(&path).unwrap();
        assert!(warning && second.quiet && !second.services.mm_notify);
        assert_eq!(
            std::fs::read(path.with_extension("before-0.0.5.json")).unwrap(),
            data
        );
        assert_eq!(std::fs::read(path).unwrap(), b"{");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }
    #[test]
    fn macos_saved_window_survives_zoom_changes() {
        let mut opts = Options::default();
        opts.services.interface_zoom = 200;
        opts.position = Some([40., 20.]);
        opts.size = Some([520., 355.]);
        assert_eq!(opts.legacy_geometry(), [80., 40., 1040., 710.]);
        opts.native_rect = Some([-1200, 40, 1040, 742]);
        for zoom in [60, 100, 150, 200] {
            opts.services.interface_zoom = zoom;
            let data = serde_json::to_vec(&opts).unwrap();
            let saved = decode_options(&data).unwrap();
            assert_eq!(saved.native_rect, opts.native_rect);
            assert_eq!(saved.services.interface_zoom, zoom);
        }
    }
    #[test]
    fn preserves_legacy_names_and_privacy() {
        let o=decode_options(br#"{"services":{"force_transliteration":false,"transliterate":true,"preview_mode":2,"locked_mode":3,"mm_notify":false},"paused_until":777,"quiet":true}"#).unwrap();
        assert!(o.services.transliterate && !o.services.name_rules.force);
        assert_eq!(
            (o.services.preview_mode, o.services.locked_mode),
            (Some(2), 3)
        );
        assert!(o.services.mm_notify && !o.quiet && o.paused_until == 0);
        assert!(sender_allowed(1, false) && !sender_allowed(0, true) && !sender_allowed(2, false));
    }
    #[test]
    fn notification_permissions_are_independent() {
        let l = Lang(false);
        let mut p = Permissions {
            authorization: 2,
            alerts: 2,
            sound: 2,
            badges: 0,
            style: 1,
            center: 2,
        };
        assert!(p.dock_issue(l).is_some() && p.banner_issue(l).is_none());
        p.badges = 1;
        assert!(p.dock_issue(l).is_some() && p.banner_issue(l).is_none());
        p.badges = 2;
        p.style = 0;
        assert!(p.dock_issue(l).is_none() && p.banner_issue(l).is_some());
        p.style = 2;
        p.alerts = 1;
        assert!(p.banner_issue(l).is_some());
        p.authorization = 1;
        assert!(p.dock_issue(l).is_some());
        let defaults = alerts::Config::default();
        assert_eq!((defaults.taskbar, defaults.tray), (0, 0));
        for dock in 0..6 {
            for menu in 0..6 {
                let mut o = Options::default().migrate();
                o.services.signals.taskbar = dock;
                o.services.signals.tray = menu;
                let saved = decode_options(&serde_json::to_vec(&o).unwrap())
                    .unwrap()
                    .services
                    .signals;
                assert_eq!((saved.taskbar, saved.tray), (dock, menu));
                assert_eq!(badge_count(&[0; 6], dock, 0), 0);
            }
        }
    }
    #[test]
    fn independent_badges_and_reset() {
        let totals = [3, 8, 2, 1, 1, 0];
        assert_eq!(
            (0..6)
                .map(|mode| badge_count(&totals, mode, 4))
                .collect::<Vec<_>>(),
            [7, 12, 2, 1, -1, 0]
        );
        assert_eq!(badge_count(&[0; 6], 4, 0), 0);
        let mut old = Options::default();
        old.services.preview_mode = Some(2);
        old.services.mm_notify = false;
        old.quiet = true;
        old.folders
            .entry("team".into())
            .or_default()
            .skip_new
            .insert("ch".into());
        let mut current = old.migrate();
        assert_eq!(current.services.preview_mode, Some(2));
        assert!(
            current.services.mm_notify
                && !current.quiet
                && current.folders["team"].skip_new.is_empty()
        );
        current.quiet = true;
        assert!(current.migrate().quiet);
    }

    #[test]
    fn native_delivery_states_are_distinct() {
        use DeliveryState::*;
        for (code, state) in [
            (-2, Denied),
            (-1, Failed),
            (0, Waiting),
            (1, Accepted),
            (2, Delivered),
            (99, Failed),
        ] {
            assert_eq!(DeliveryState::from_native(code), state);
        }
        assert_ne!(Accepted.label(Lang(false)), Delivered.label(Lang(false)));
    }

    #[test]
    fn notification_route_requires_original_login() {
        let mut v = Controller::new(Context::default(), false);
        v.isolated = true;
        let session = |secret: &str| {
            let session: matterflow::api::Session = serde_json::from_value(
                serde_json::json!({"base":"http://127.0.0.1:1","user_id":"test","token":secret}),
            )
            .unwrap();
            matterflow::api::Api::restore(&session).unwrap()
        };
        v.chat.dm_scope = "scope-a".into();
        v.api = Some(session("synthetic-login"));
        let route = Route {
            scope: v.api.as_ref().unwrap().notice_scope("scope-a").unwrap(),
            page: Page::Mattermost,
            channel: "c".repeat(26),
            post: "p".repeat(26),
            root: String::new(),
            at: 5,
        };
        assert!(route.matches(&v));
        let data = serde_json::to_string(&route).unwrap();
        assert!(!data.contains("synthetic-login") && !data.contains("scope-a"));
        v.chat.dm_scope = "scope-b".into();
        assert!(!route.matches(&v));
        v.chat.dm_scope = "scope-a".into();
        v.api = Some(session("new-login"));
        assert!(!route.matches(&v));
        v.api = None;
        assert!(!route.matches(&v));
    }

    #[test]
    fn notification_privacy_and_sound() {
        let mut controller = Controller::new(Context::default(), false);
        let chat = &mut controller.chat;
        chat.users.insert(
            "sender".into(),
            User {
                username: "test.login".into(),
                first_name: "Bruce".into(),
                last_name: "Willis".into(),
                ..Default::default()
            },
        );
        let mut target = Target::Native(
            Page::Mattermost,
            1,
            "post".into(),
            crate::controller::Alert {
                root: String::new(),
                event: 0,
                explicit: false,
                audible: true,
                enqueued: Instant::now(),
                user: "sender".into(),
                channel: "channel".into(),
                at: 1,
                body: "Synthetic **test**".into(),
                attachment: None,
                reply: false,
            },
        );
        let mut cfg = Prefs::default();
        cfg.preview_mode = Some(0);
        for saved in [0, 1, 2, 3] {
            cfg.locked_mode = saved;
            assert_eq!(cfg.level(true), saved.max(2));
            assert_eq!(cfg.locked_mode, saved);
        }
        cfg.locked_mode = 2;
        let render = |level, visible| {
            matterflow::model::with_name_rules((1, true, visible), Default::default(), || {
                notice_body(&target, chat, Lang(false), level)
            })
        };
        assert_eq!(
            render(cfg.level(false), true),
            "Брюс Уиллис\nSynthetic test"
        );
        assert_eq!(render(cfg.level(true), true), "Новое сообщение");
        assert_eq!(render(1, true), "Брюс Уиллис");
        assert_eq!(render(1, false), "test.login");
        if let Target::Native(_, _, _, alert) = &mut target {
            alert.event = alerts::REACTION;
            alert.body.clear();
        }
        let reaction = notice_body(&target, chat, Lang(false), 0);
        assert!(reaction.ends_with("Реакция на ваше сообщение"));
        assert_eq!(
            notice_body(&target, chat, Lang(false), 2),
            "Новое сообщение"
        );
        assert!(!notice_body(&Target::Test, chat, Lang(false), 0).contains("MatterFlow"));
        cfg.preview_mode = Some(3);
        assert_eq!(cfg.level(true), 3);
        let mut desktop = Desktop::new(false);
        assert!(desktop.allow_native_sound(chat, "channel"));
        desktop.set_chat_sound(&chat.dm_scope, "channel", false);
        assert!(!desktop.allow_native_sound(chat, "channel"));
        assert!(desktop.allow_native_sound(chat, "other"));
        chat.me.notify_props = serde_json::json!({"desktop_sound":"off"});
        assert!(!desktop.allow_native_sound(chat, "other"));
    }
}
