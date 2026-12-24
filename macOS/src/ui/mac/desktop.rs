use super::services::{Page, Prefs, Services};
use super::*;
use crate::controller::alerts;
use std::collections::VecDeque;
use std::time::Instant;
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
    fn mf_poll() -> i32;
    fn mf_menu();
    fn mf_commands(json: *const c_char, english: bool);
    fn mf_badge(n: i64, menu: i64);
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

fn read() -> Options {
    let Some(data) = path().and_then(|p| std::fs::read(p).ok()) else {
        return Options::default().migrate();
    };
    decode_options(&data)
}
fn decode_options(data: &[u8]) -> Options {
    let mut opts = serde_json::from_slice::<Options>(data).unwrap_or_default();
    if opts.alert_schema == 0
        && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&data)
        && let Some(force) = json["services"]["force_transliteration"].as_bool()
    {
        opts.services.name_rules.force = force;
    }
    opts.migrate()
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
    face: Option<NotificationFace>,
    enabled: bool,
    ready: bool,
    opts: Options,
    checkpoint: Instant,
    previous: Vec<u8>,
    commands: Vec<(i32, String)>,
    pub hwnd: NativeView,
    registered: bool,
    pub switch: Option<Page>,
    pub count: i64,
    queue: VecDeque<Target>,
    since: Instant,
    target: Option<Target>,
    pub hidden: bool,
    error: bool,
    level: u8,
    testing: bool,
    test_result: Option<DeliveryState>,
    delivery: DeliveryState,
    attempt: u32,
}
impl Desktop {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            registered: false,
            switch: None,
            count: 0,
            queue: VecDeque::new(),
            since: Instant::now(),
            ready: false,
            checkpoint: Instant::now(),
            previous: vec![],
            commands: vec![],
            face: None,
            opts: if enabled { read() } else { Options::default() },
            hwnd: std::ptr::null_mut(),
            target: None,
            hidden: false,

            error: false,
            level: 2,
            testing: false,
            test_result: None,
            delivery: DeliveryState::Waiting,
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
        let flush = old.ad != cfg.ad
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
        unsafe { mf_menu() }
    }
    pub fn minimize(&self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
    }
    pub fn slot(&self) -> u8 {
        self.opts.slot.min(7)
    }

    pub fn attach(&mut self, frame: &eframe::Frame, _ctx: &Context) {
        if self.hwnd.is_null()
            && self.enabled
            && let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::AppKit(win) = handle.as_raw()
        {
            self.hwnd = win.ns_view.as_ptr();
            unsafe { mf_attach(self.hwnd) };
            self.registered = true;
        }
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
                if let Some([w, h]) = self.opts.size {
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
        let revoked = |t: &Target| {
            matches!(t,Target::Jira(id,..) if !dock.jira.valid(*id))
                || matches!(t,Target::Web(p,rev,_) if dock.webs.get(p).is_none_or(|w|w.revision!=*rev||!w.allow_notifications))
        };
        self.queue.retain(|t| !revoked(t));
        if self.target.as_ref().is_some_and(revoked) {
            self.dismiss_balloon()
        }
        if !self.hidden && v.minimized != Some(true) && !self.hwnd.is_null() {
            self.opts.maximized = v.maximized == Some(true);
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
        if self.face.as_ref().is_some_and(|face| {
            !dock.cfg.signals.portraits
                || !sender_allowed(level, locked)
                || dock.controller(s, face.key.0).is_none_or(|owner| {
                    owner.serial_session != face.key.1
                        || owner.chat.dm_scope != face.key.2
                        || owner.api.is_none()
                })
        }) {
            self.face = None;
            if matches!(self.target, Some(Target::Native(..))) {
                self.dismiss_balloon();
            }
        }
        if level > self.level {
            self.dismiss_balloon()
        }
        self.level = level;
        ctx.request_repaint_after(Duration::from_millis(250));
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
            && let Ok(json) = CString::new(serde_json::to_vec(&menu).unwrap())
        {
            unsafe { mf_commands(json.as_ptr(), lang.0) }
            self.commands = menu;
        }
        if let Some(target) = self.target.as_ref() {
            let state = DeliveryState::from_native(unsafe { mf_notice_state(self.attempt as i32) });
            if state != self.delivery {
                match target {
                    Target::Test => self.test_result = Some(state),
                    Target::Web(p, _, _) => {
                        if let Some(w) = dock.webs.get_mut(p) {
                            if self.delivery == DeliveryState::Waiting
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
                self.delivery = state;
                if matches!(state, DeliveryState::Denied | DeliveryState::Failed) {
                    self.dismiss_balloon();
                }
            }
        }
        let event = unsafe { mf_poll() };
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
                dock.setup_url = None;
            }
            _ => {}
        }
        if event > 0
            && event == self.attempt as i32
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
                Target::Jira(id, ..) => {
                    if dock.jira.valid(id) {
                        self.switch = Some(Page::Jira)
                    }
                }
                Target::Test => {
                    self.test_result = Some(DeliveryState::Delivered);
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
        let pending = !self.queue.is_empty()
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
                        self.queue.retain(|t|!matches!(t,Target::Native(k,rev,_,a) if *k==p&&*rev==v.serial_session&&a.channel==payload.channel&&a.enqueued.elapsed()<Duration::from_secs(3)&&(!a.explicit||payload.explicit)));
                    }

                    if allow && !v.paused && !self.queue.iter().chain(self.target.iter()).any(|t| matches!(t,Target::Native(k,rev,post,_) if *k==p&&*rev==v.serial_session&&post==&id)){
                        self.queue.push_back(Target::Native(p,v.serial_session,id,payload));
                    }
                }
            }
        }
        for p in &dock.cfg.order {
            let Some(w) = dock.webs.get_mut(p) else {
                continue;
            };
            for n in w.notices.drain(..) {
                if quiet || scheduled || level >= 3 || !w.allow_notifications {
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
                            && v.chat.signals.delivery(
                                a.event,
                                a.explicit,
                                &v.chat.policy(&a.channel),
                                scheduled,
                                alerts::now(),
                            ) > 0
                            && (v.chat.signals.active
                                || !v.foreground
                                || v.chat.current != a.channel
                                || v.chat.parked_chat
                                || a.reply)
                            && v.chat
                                .extra
                                .presence
                                .get(&v.chat.me.id)
                                .is_none_or(|v| v != "dnd")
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

        if self.since.elapsed() > Duration::from_secs(3)
            && !self.queue.is_empty()
            && self.delivery != DeliveryState::Waiting
        {
            self.dismiss_balloon()
        }
        let mut portrait = false;
        if self.target.is_none()
            && dock.cfg.signals.portraits
            && sender_allowed(level, locked)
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
                            media::decode(&media_key, bytes)?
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
                portrait = f.photo.is_some();
            }
        }
        if self.target.is_none()
            && let Some(t) = self.queue.pop_front()
        {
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

            let portrait = self
                .face
                .as_ref()
                .filter(|_| portrait)
                .and_then(|f| f.photo.as_ref());
            self.attempt = self.attempt.wrapping_add(1).max(1);
            if let (Ok(title), Ok(body)) = (CString::new(source), CString::new(body)) {
                unsafe {
                    mf_notify(
                        title.as_ptr(),
                        body.as_ptr(),
                        sound as i32,
                        self.attempt as i32,
                        portrait.map_or(std::ptr::null(), |img| img.pixels.as_ptr().cast()),
                        portrait.map_or(0, |img| img.width()),
                        portrait.map_or(0, |img| img.height()),
                    )
                }
                self.delivery = DeliveryState::Waiting;
                if matches!(t, Target::Test) {
                    self.test_result = Some(DeliveryState::Waiting);
                }
                self.target = Some(t);
                self.since = Instant::now();
            }
            self.testing = false;
        }
    }
    pub fn diagnostics(
        &self,
        l: Lang,
        _private: &bool,
        _locked: u8,
        _preview: Option<u8>,
    ) -> String {
        l.t(
            "Проверьте разрешения в настройках уведомлений macOS.",
            "Check notification permissions in System Settings.",
        )
        .into()
    }
    fn dismiss_balloon(&mut self) {
        if matches!(self.target, Some(Target::Test)) && self.delivery == DeliveryState::Waiting {
            self.test_result = Some(DeliveryState::Cancelled);
        }
        if self.target.take().is_some() {
            unsafe { mf_dismiss(self.attempt as i32) }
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
                "Сворачивать в Dock при закрытии",
                "Minimize to Dock on close",
            ),
        );
        if kit::toggle(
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
        self.dismiss_balloon();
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
            let mut body = if a.event == alerts::REACTION {
                l.t("Реакция на ваше сообщение", "Reaction to your message").into()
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
            for (i, label) in labels.iter().enumerate().skip(level as usize) {
                let locked = cfg.level(true);
                if kit::choice(ui, locked == i as u8, label).clicked() {
                    cfg.locked_mode = i as u8
                }
            }
            ui.label(small(t(
                "Показ на экране блокировки также зависит от параметров macOS.",
                "macOS also controls lock-screen visibility.",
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
                    ui.collapsing(t("Диагностика","Diagnostics"),|ui|{
let ready=self.registered;
 for a in &cfg.accounts{if let Some(w)=web.get(&a.id){ui.label(small(format!("{}   {}",a.name,if w.hosted_notifications&&w.decisions[0]==Some(true)&&a.notify{t("Разрешены","Allowed")}else{t("См. разрешения сервиса","Check service permissions")})));}} for (name,ok) in [("Mattermost",online),("macOS Shell",ready),(t("Разрешён показ вне режима тишины","Alerts allowed outside quiet mode"),!paused&&level<3)]{
 ui.label(small(format!("{}    {}",name,if ok{t("Готово","Ready")}else{t("Отключено или нет подтверждения","Off or unconfirmed")})));}
 ui.label(small(t("Доступность оболочки не гарантирует показ баннера. Проверьте раздел уведомлений macOS и разрешения сайта.","Check macOS notifications and site permissions. Shell readiness does not confirm display.")));
 });
                },
            );
        }
    }
}

#[cfg(test)]
mod notification_tests {
    use super::*;

    #[test]
    fn preserves_legacy_names_and_privacy() {
        let o=decode_options(br#"{"services":{"force_transliteration":false,"transliterate":true,"preview_mode":2,"locked_mode":3,"mm_notify":false},"paused_until":777,"quiet":true}"#);
        assert!(o.services.transliterate && !o.services.name_rules.force);
        assert_eq!(
            (o.services.preview_mode, o.services.locked_mode),
            (Some(2), 3)
        );
        assert!(o.services.mm_notify && !o.quiet && o.paused_until == 0);
        assert!(sender_allowed(1, false) && !sender_allowed(0, true) && !sender_allowed(2, false));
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
        assert_eq!(notice_body(&target, chat, Lang(false), 2), "Новое сообщение");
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
