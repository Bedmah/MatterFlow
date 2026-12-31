use super::services::{Page, Prefs, Services};
use super::*;
use crate::controller::alerts;
use std::collections::VecDeque;
use std::time::Instant;
struct Displayed {
    token: u64,
    target: Target,
    // Dropping the sender asks the original bus connection to withdraw the banner.
    _cancel: tokio::sync::oneshot::Sender<()>,
}
// Switching teams keeps the session alive but changes the active membership
// list and the team used by thread read requests.
#[derive(Clone, PartialEq, Eq)]
struct NoticeScope {
    session: u64,
    team: String,
}
impl NoticeScope {
    fn new(v: &Controller) -> Self {
        Self { session: v.serial_session, team: v.chat.team.clone() }
    }
    fn matches(&self, v: &Controller) -> bool {
        self.session == v.serial_session && self.team == v.chat.team
    }
}
enum Target {
    Jira(u64, usize, usize),
    Native(Page, NoticeScope, String, crate::controller::Alert),
    Test,
}
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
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
    size_zoom: Option<f32>,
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
    path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|v| serde_json::from_slice::<Options>(&v).ok())
        .unwrap_or_default()
        .migrate()
}

// Restore before eframe chooses the initial position. A late InnerSize
// command could otherwise enlarge a centered window past the screen edge.
pub(crate) fn initial_size() -> Vec2 {
    let opts = read();
    let factor = opts.size_zoom
        .unwrap_or(opts.services.interface_zoom.clamp(60, 200) as f32 / 100.);
    opts.size
        .map(|[w, h]| vec2(w, h) * factor)
        .filter(|s| s.is_finite() && s.min_elem() > 0.)
        .unwrap_or(vec2(1040., 710.))
        .max(vec2(390., 294.))
}

pub fn policy_changed() -> bool {
    thread_local! {static LAST:std::cell::Cell<Option<Instant>>=const{std::cell::Cell::new(None)};}
    if LAST
        .get()
        .is_none_or(|t| t.elapsed() > Duration::from_secs(30))
    {
        LAST.set(Some(Instant::now()));
        return true;
    }
    false
}
pub(super) struct Desktop {
    enabled: bool,
    ready: bool,
    opts: Options,
    checkpoint: Instant,
    previous: Vec<u8>,

    pub switch: Option<Page>,
    pub count: i64,
    pub hidden: bool,
    error: bool,
    testing: bool,
    accepted: Option<bool>,
    read_status: (Option<Instant>, bool),
    shown: bool,
    registered: bool,
    queue: VecDeque<Target>,
    displayed: VecDeque<Displayed>,
    next_token: u64,

    since: Instant,
    tray: Option<tray::Control>,
    badge: String,
    events: (
        std::sync::mpsc::Sender<banner::Event>,
        std::sync::mpsc::Receiver<banner::Event>,
    ),
}
impl Desktop {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ready: false,
            registered: enabled,
            opts: if enabled { read() } else { Options::default() },
            checkpoint: Instant::now(),
            previous: vec![],

            switch: None,
            count: 0,
            hidden: false,
            error: false,
            testing: false,
            accepted: None,
            read_status: (None, false),
            shown: false,
            queue: VecDeque::new(),
            displayed: VecDeque::new(),
            next_token: 0,

            since: Instant::now() - Duration::from_secs(5),
            tray: None,
            badge: String::new(),
            events: std::sync::mpsc::channel(),
        }
    }
    pub fn system_menu(&mut self) {
        self.switch = Some(Page::Settings)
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
            || old.signals != cfg.signals
            || old.ad != cfg.ad
            || old.ad_seen != cfg.ad_seen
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
    pub fn minimize(&self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
    }
    pub fn slot(&self) -> u8 {
        self.opts.slot.min(7)
    }
    pub fn tick(
        &mut self,
        ctx: &Context,
        s: &mut Controller,
        light: &mut bool,
        lang: &mut Lang,
        dock: &mut Services,
        _updates: &mut upgrade::Manager,
    ) {
        if !self.ready {
            if self.enabled {
                *light = self.opts.light;
                lang.0 = self.opts.en;

                if self.opts.maximized {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(true))
                }
                self.tray = Some(tray::start(ctx.clone(), &s.rt, self.opts.en));
            }
            self.ready = true;
        }
        if self.enabled {
            geometry::constrain(ctx, vec2(700., 510.), true);
        }
        let v = ctx.input(|i| i.viewport().clone());
        self.opts.light = *light;
        self.opts.en = lang.0;
        self.opts.slot = s.slot;
        if !self.hidden && v.minimized != Some(true) {
            self.opts.maximized = v.maximized == Some(true);
            if !self.opts.maximized
                && let Some(r) = v.inner_rect
                && r.size().min_elem() > 0.
            {
                self.opts.size = Some([r.width(), r.height()]);
                self.opts.size_zoom = Some(ctx.zoom_factor());
            }
        }
        if let Some(t) = &self.tray {
            if t.online() && self.opts.tray && v.close_requested() && !dock.quit
                && !super::wayland::active()
            {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.hidden = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            if let Some(action) = t.poll() {
                if action == 2 {
                    dock.quit = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close)
                } else {
                    self.hidden = false;
                    protocol::restore(ctx);
                    if action == 1 {
                        self.switch = Some(Page::Settings)
                    }
                }
            }
            if self.hidden && !t.online() {
                self.hidden = false;
                protocol::restore(ctx)
            }
        }
        IN_TRAY.set(self.hidden || v.minimized == Some(true));
        self.read_status = s.read_diagnostics();
        let stale = |t: &Target| {
            let Target::Native(p, rev, id, a) = t else {
                return false;
            };
            !dock.notify(*p)
                || dock.controller(s, *p).is_none_or(|v| {
                    v.paused
                        || !rev.matches(v)
                        || dock.cfg.signals.thread_quiet(&v.chat.dm_scope, &a.root)
                        || v.api.is_none()
                        || v.chat.retired_alerts.iter().any(|(channel, post)| {
                            channel == &a.channel && post.as_ref().is_none_or(|q| q == id)
                        })
                        || v.chat.notice_seen(&a.channel, if a.reply { &a.root } else { "" }, a.at)
                })
        };
        self.queue.retain(|t| !stale(t));
        self.displayed.retain(|d| !stale(&d.target));
        while let Ok(event) = self.events.1.try_recv() {
            match event {
                banner::Event::Accepted(ok) => self.accepted = Some(ok),
                banner::Event::Finished(token) => self.displayed.retain(|d| d.token != token),
                banner::Event::Action(token, read) => {
                    let Some(index) = self.displayed.iter().position(|d| d.token == token) else { continue };
                    let Some(Displayed {target: Target::Native(page,rev,post,a), ..}) =
                        self.displayed.remove(index) else { continue };
                    if let Some(dest) = dock
                        .controller_mut(s, page)
                        .filter(|v| rev.matches(v) && !v.paused && v.api.is_some())
                    {
                        if read {
                            if a.reply && !a.root.is_empty() && dest.chat.extra.crt && !dest.chat.inline(&a.channel) {
                                dest.read_discussion(a.root, a.at, false);
                            } else {
                                dest.read_channel_notice(&a.channel);
                            }
                            continue;
                        }
                        self.hidden = false;
                        protocol::restore(ctx);
                        self.switch = Some(page);
                        dest.chat.parked_chat = false;
                        dest.jump_notice(post, a.channel);
                    }
                }
            }
        }
        s.chat.retired_alerts.clear();
        for n in dock.natives.values_mut() {
            n.state.chat.retired_alerts.clear()
        }
        for state in std::iter::once(&mut *s).chain(dock.natives.values_mut().map(|n| &mut n.state))
        {
            if state.chat.signals != dock.cfg.signals {
                state.chat.signals.clone_from(&dock.cfg.signals);
            }
        }

        if !self.enabled {
            return;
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

        let label = if self.count > 0 && cfg.tray == 4 {
            "MatterFlow •".into()
        } else if self.count > 0 {
            format!("MatterFlow · {}", self.count)
        } else {
            "MatterFlow".into()
        };
        if self.badge != label {
            ctx.send_viewport_cmd(ViewportCommand::Title(label.clone()));
            self.badge = label;
        }
        let level = dock.cfg.level(false);
        let remaining = self
            .opts
            .paused_until
            .saturating_sub(jiff::Timestamp::now().as_millisecond());
        if remaining > 0 {
            ctx.request_repaint_after(Duration::from_millis(remaining as u64))
        }
        let scheduled = dock.cfg.signals.quiet_now();
        let current_time = alerts::now();

        let quiet = self.opts.quiet || remaining > 0;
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
            self.queue.clear();
            self.displayed.clear();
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
                if v.chat.extra.alerts.is_empty() { continue; }
                let origin = NoticeScope::new(v);
                let rules = &v.chat.signals;
                for (_, id, mut payload) in v.chat.extra.alerts.drain(..) {
                    if rules.thread_quiet(&v.chat.dm_scope, &payload.root) {
                        continue;
                    }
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
                        self.queue.retain(|t|!matches!(t,Target::Native(k,rev,_,a) if *k==p&&*rev==origin&&a.channel==payload.channel&&a.enqueued.elapsed()<Duration::from_secs(3)&&(!a.explicit||payload.explicit)));
                    }

                    if allow && !v.paused && !self.queue.iter().any(|t| matches!(t,Target::Native(k,rev,post,_) if *k==p&&*rev==origin&&post==&id)){
                        self.queue.push_back(Target::Native(p,origin.clone(),id,payload));
                    }
                }
            }
        }

        let unread = |t: &Target| match t {
            Target::Jira(id, ..) => {
                !scheduled
                    && !dock.cfg.mute_jira
                    && dock.cfg.signals.rules[alerts::JIRA] > 0
                    && dock.jira.valid(*id)
            }
            Target::Native(p, rev, _, a) => dock.controller(s, *p).is_some_and(|v| {
                rev.matches(v)
                    && !v.chat.signals.thread_quiet(&v.chat.dm_scope, &a.root)
                    && dock.notify(*p)
                    && v.chat.signals.delivery(
                        a.event,
                        a.explicit,
                        &v.chat.policy(&a.channel),
                        scheduled,
                        alerts::now(),
                    ) > 0
                    && !v.open_chat_suppresses(&a.channel, if a.reply { &a.root } else { "" })
                    && !v.chat.notice_seen(&a.channel, if a.reply { &a.root } else { "" }, a.at)
                    && v.chat
                        .extra
                        .presence
                        .get(&v.chat.me.id)
                        .is_none_or(|v| v != "dnd")
                    && v.chat.members.get(&a.channel).is_none_or(|m| {
                        m.notify_props["mark_unread"] != "mention"
                            && m.notify_props["desktop"] != "none"
                    })
            }),
            _ => true,
        };
        self.queue.retain(unread);
        self.displayed.retain(|d| unread(&d.target));
        while self.queue.len() > 20 {
            self.queue.pop_front();
        }

        if !self.queue.is_empty() {
            if self.since.elapsed() < Duration::from_secs(2) {
                ctx.request_repaint_after(Duration::from_secs(1));
                return;
            }
            let t = self.queue.pop_front().unwrap();
            let (chat, sound) = match &t {
                Target::Native(p, _, _, a) => {
                    let c = &dock.controller(s, *p).unwrap().chat;
                    (c, a.audible && self.allow_native_sound(c, &a.channel))
                }
                _ => (&s.chat, true),
            };
            let title = notice_source(&t);
            let body = notice_body(&t, chat, *lang, level);
            let locked = dock.cfg.level(true);
            let hidden = notice_body(&t, chat, *lang, locked);
            let sound = if sound { self.opts.sound } else { 2 };
            self.next_token = self.next_token.wrapping_add(1);
            let token = self.next_token;
            let (cancel, receiver) = tokio::sync::oneshot::channel();
            let note = banner::Banner {
                title,
                body,
                locked_body: hidden,
                locked,
                sound,
                token,
                interactive: matches!(&t, Target::Native(..)),
                read_label: lang.t("Прочитано", "Mark as read"),
            };
            self.displayed.push_back(Displayed { token, target: t, _cancel: cancel });
            while self.displayed.len() > 32 { self.displayed.pop_front(); }
            s.rt.spawn(note.send(ctx.clone(), self.events.0.clone(), receiver));
            self.testing = false;
            self.since = Instant::now();
            ctx.request_repaint_after(Duration::from_secs(2));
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
        if super::wayland::active() {
            ui.label(t(
                "В Wayland закрытие окна завершает MatterFlow. Для работы в фоне сверните окно.",
                "On Wayland, closing the window quits MatterFlow. Minimize to keep it running.",
            ));
        } else {
            kit::toggle(
                ui,
                &mut self.opts.tray,
                t(
                    "При закрытии оставаться в трее, если он доступен",
                    "Close to tray when available",
                ),
            );
        }
        if kit::toggle(
            ui,
            &mut self.opts.auto,
            t("Запускать с Linux", "Start with Linux"),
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
                t("Linux отклонила операцию", "Linux operation failed"),
            );
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.save_options();
    }
}
fn autorun(enable: bool) -> bool {
    let Some(home) = directories::BaseDirs::new() else {
        return false;
    };
    let d = home.config_dir().join("autostart");
    let p = d.join("matterflow.desktop");
    if !enable {
        return std::fs::remove_file(p)
            .map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |_| true);
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(path) = exe
        .to_str()
        .filter(|v| !v.contains(['\n', '"', '%', '\\', '`', '$']))
    else {
        return false;
    };
    std::fs::create_dir_all(d).is_ok()&&std::fs::write(p,format!("[Desktop Entry]\nType=Application\nName=MatterFlow\nExec=\"{path}\" --autostart\nIcon=matterflow\n")).is_ok()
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
fn notice_source(t: &Target) -> &'static str {
    match t {
        Target::Native(..) | Target::Test => "Mattermost",
        Target::Jira(..) => "Jira",
    }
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
        _web: &std::collections::HashMap<Page, express::Express>,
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
                },
            );
        }
        let mut level = cfg.level(false);
        let labels = [
            t("Отправитель и сообщение", "Sender and message"),
            t("Только отправитель", "Sender only"),
            t("Скрывать содержимое", "New message only"),
            t("Отключить уведомления", "Turn off notifications"),
        ];
        if !privacy {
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
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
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
                            t("Уведомление показано", "Notification displayed")
                        } else if sent {
                            t("Система приняла уведомление", "Notification accepted")
                        } else {
                            t("Linux отклонила запрос", "Linux rejected the request")
                        }));
                    }
                    ui.collapsing(t("Диагностика","Diagnostics"),|ui|{
 let status = if self.read_status.1 {
     t("Прочтения · ожидается повторная сверка", "Reads · retry pending").to_string()
 } else if let Some(at) = self.read_status.0 {
     format!("{} {} {}", t("Прочтения · сверка", "Reads · checked"), at.elapsed().as_secs(), t("с назад", "s ago"))
 } else {
     t("Прочтения · ещё нет подтверждения от сервера", "Reads · awaiting server confirmation").to_string()
 };
 ui.label(small(status));
 let ready=self.accepted == Some(true);
 for (name,ok) in [("Mattermost",online),("Linux Shell",ready),(t("Разрешён показ вне режима тишины","Alerts allowed outside quiet mode"),!self.opts.quiet&&level<3)]{
 ui.label(small(format!("{}    {}",name,if ok{t("Готово","Ready")}else{t("Отключено или нет подтверждения","Off or unconfirmed")})));}
 ui.label(small(t("Доступность оболочки не гарантирует показ баннера. Проверьте раздел уведомлений Linux и разрешения сайта.","Check Linux notifications and site permissions. Shell readiness does not confirm display.")));
 });
                },
            );
        } else {
            kit::section(ui, t("На заблокированном экране", "On the lock screen"));
            for (i, label) in labels.iter().enumerate().skip(level as usize) {
                if kit::choice(ui, cfg.level(true) == i as u8, label).clicked() {
                    cfg.locked_mode = i as u8
                }
            }
            ui.label(small(t(
                "Показ на экране блокировки также зависит от параметров Linux.",
                "Linux also controls lock-screen visibility.",
            )));
        }
    }
}

#[test]
fn notification_actions_require_the_original_team_and_session() {
    let mut account = Controller::new(Context::default(), false);
    account.chat.team = "first".into();
    let scope = NoticeScope::new(&account);
    assert!(scope.matches(&account));
    account.chat.team = "second".into();
    assert!(!scope.matches(&account));
    account.chat.team = "first".into();
    account.serial_session += 1;
    assert!(!scope.matches(&account));
}
