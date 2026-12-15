//! Shared navigation and explicit service lifetimes. No browser work at construction.
use super::*;
use express::{Express, Phase};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Page {
    #[default]
    Mattermost,
    Express,
    Instance(u64),
    Settings,
}
impl Page {
    pub fn web(self) -> bool {
        matches!(self, Self::Express | Self::Instance(_))
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub accounts: Vec<Account>,
    pub flat_dms: HashSet<String>,
    pub chat_setup: HashSet<String>,
    pub link_cards: bool,
    pub list_width: f32,
    pub order: Vec<Page>,
    migrated: bool,
    floats: HashSet<Page>,
    pub thread_width: f32,
    pub names: u8,
    names_chosen: bool,
    pub transliterate: bool,
    pub classic: bool,
    pub classic_nav: bool,
    pub narrow_folders: bool,
    pub avatars: bool,
    pub text_size: u8,
    pub hide_joins: bool,
    pub compact_rows: bool,
    pub hide_empty: bool,
    pub ctrl_enter: bool,
    pub strip: u8,
    pub reversed: bool,
    pub background_consent: bool,
    pub zoom: i32,
    pub mm: bool,
    pub mm_auto: bool,
    pub mm_background: bool,
    pub mm_notify: bool,
    pub x: bool,
    pub x_auto: bool,
    pub x_background: bool,
    pub x_notify: bool,
    pub x_sound: usize,
    pub private: bool,
    pub preview_mode: Option<u8>,
    pub locked_mode: u8,
    pub shortcuts: bool,
    url: String,
    trusted: String,
    pub layout: Option<Page>,
    pub tab: Page,
    last_instance: Option<Page>,
    x_rect: Option<[i32; 4]>,
    x_max: bool,
    m_rect: Option<[f32; 4]>,
    m_max: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            accounts: vec![],
            flat_dms: HashSet::new(),
            chat_setup: HashSet::new(),
            link_cards: true,
            list_width: 0.,
            order: vec![],
            migrated: false,
            floats: HashSet::new(),
            thread_width: 400.,
            names: 1,
            names_chosen: false,
            transliterate: false,
            classic: false,
            classic_nav: false,
            narrow_folders: false,
            avatars: false,
            text_size: 15,
            hide_joins: false,
            compact_rows: false,
            hide_empty: true,
            ctrl_enter: false,
            strip: 0,
            reversed: false,
            background_consent: false,
            zoom: 100,
            mm: true,
            mm_auto: true,
            mm_background: true,
            mm_notify: true,
            x: false,
            x_auto: true,
            x_background: true,
            x_notify: true,
            x_sound: 2,
            private: true,
            preview_mode: None,
            locked_mode: 2,
            shortcuts: true,
            url: express::HOME.into(),
            trusted: String::new(),
            layout: None,
            tab: Page::Mattermost,
            last_instance: None,
            x_rect: None,
            x_max: false,
            m_rect: None,
            m_max: false,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: Page,
    pub name: String,
    pub url: String,
    pub trusted: String,
    pub enabled: bool,
    pub auto: bool,
    pub background: bool,
    pub consent: bool,
    pub notify: bool,
    pub sound: usize,
    pub zoom: i32,
    rect: Option<[i32; 4]>,
    max: bool,
}
impl Account {
    pub fn fresh(lab: bool) -> Self {
        Self {
            id: Page::Instance(rand::random::<u64>().max(1)),
            name: String::new(),
            url: if lab { express::LAB } else { express::HOME }.into(),
            trusted: String::new(),
            enabled: true,
            auto: true,
            background: true,
            consent: true,
            notify: true,
            sound: 2,
            zoom: 100,
            rect: None,
            max: false,
        }
    }
}
#[derive(Clone, Copy)]
enum Confirm {
    Logout,
    Erase,
    Web(Page),
    Remove(Page),
}
pub struct Services {
    pub(crate) welcome: bool,
    pub(super) setup_url: Option<String>,
    pub(super) setup_error: bool,
    pub cfg: Prefs,
    pub webs: HashMap<Page, Express>,
    pub page: Page,
    pub detached: HashSet<Page>,
    pub quit: bool,
    pub(super) mm_started: bool,
    initialized: bool,
    focus_mm: bool,
    pub(super) mm_focused: bool,
    mm_initial: bool,
    return_to: Page,
    drag: Option<Page>,
    confirm: Option<Confirm>,
    error: Option<&'static str>,
    ask_background: Option<Page>,
    settings: Page,
    pub(super) settings_section: usize,
    edit: Option<Account>,
    adding: bool,
    shortcut: Option<usize>,
    pub(super) lab: bool,
}
impl Services {
    pub fn new(mut cfg: Prefs, lab: bool) -> Self {
        let lab = cfg!(any(test, feature = "lab")) && lab;
        if !cfg.names_chosen && cfg.names == 0 {
            cfg.names = 1
        }
        cfg.names_chosen = true;
        cfg.text_size = cfg.text_size.clamp(13, 20);
        if !cfg.migrated {
            cfg.migrated = true;
            cfg.accounts = vec![Account {
                id: Page::Express,
                name: "eXpress".into(),
                url: cfg.url.clone(),
                trusted: cfg.trusted.clone(),
                enabled: cfg.x,
                auto: cfg.x_auto,
                background: cfg.x_background,
                consent: cfg.background_consent || cfg.x && cfg.x_background,
                notify: cfg.x_notify,
                sound: cfg.x_sound,
                zoom: cfg.zoom,
                rect: cfg.x_rect,
                max: cfg.x_max,
            }];
            cfg.order = vec![Page::Mattermost, Page::Express];
            if cfg.reversed {
                cfg.order.reverse()
            }
            if let Some(p) = cfg.layout {
                cfg.floats.insert(p);
            }
        }
        let mut webs = HashMap::new();
        cfg.accounts.retain_mut(|a| {
            if !a.id.web() || a.id == Page::Instance(0) || webs.contains_key(&a.id) {
                return false;
            }
            if lab {
                a.url = express::LAB.into();
                a.trusted.clear()
            }
            a.zoom = a.zoom.clamp(50, 200);
            if a.name.trim().is_empty() {
                a.name = "eXpress".into()
            }
            webs.insert(a.id, Self::runtime(a, lab));
            true
        });
        let mut seen = HashSet::new();
        cfg.order
            .retain(|p| (*p == Page::Mattermost || webs.contains_key(p)) && seen.insert(*p));
        for p in std::iter::once(Page::Mattermost).chain(cfg.accounts.iter().map(|a| a.id)) {
            if seen.insert(p) {
                cfg.order.push(p)
            }
        }
        let mm_started = cfg.mm && cfg.mm_auto;
        let restoring = |p: Page| {
            if p.web() {
                cfg.accounts
                    .iter()
                    .any(|a| a.id == p && a.enabled && a.auto)
            } else {
                p == Page::Mattermost && mm_started
            }
        };
        let detached: HashSet<_> = cfg
            .floats
            .iter()
            .copied()
            .filter(|p| restoring(*p))
            .collect();
        let page = std::iter::once(cfg.last_instance.unwrap_or(cfg.tab))
            .chain(cfg.order.iter().copied())
            .find(|p| restoring(*p) && !detached.contains(p))
            .unwrap_or(Page::Settings);
        let welcome = !lab && !cfg.accounts.iter().any(|a| a.enabled) && (!cfg.mm || cfg.mm_auto);
        let settings = cfg.accounts.first().map_or(Page::Mattermost, |a| a.id);
        Self {
            cfg,
            webs,
            page,
            detached,
            welcome,
            setup_url: None,
            setup_error: false,
            quit: false,
            mm_started,
            initialized: false,
            focus_mm: false,
            mm_focused: false,
            mm_initial: true,
            return_to: page,
            drag: None,
            confirm: None,
            error: None,
            ask_background: None,
            settings,
            settings_section: 0,
            edit: None,
            adding: false,
            shortcut: None,
            lab,
        }
    }
    fn runtime(a: &Account, lab: bool) -> Express {
        let mut w = Express::new(lab);
        w.instance = if let Page::Instance(n) = a.id { n } else { 0 };
        w.title = a.name.clone();
        w
    }
    pub fn name(&self, p: Page) -> &str {
        self.cfg
            .accounts
            .iter()
            .find(|a| a.id == p)
            .map_or("Mattermost", |a| &a.name)
    }
    pub fn add(&mut self, mut a: Account) -> Option<Page> {
        let url = express::canonical(a.url.trim(), self.lab)?;
        if self.lab && url != express::LAB {
            return None;
        }
        if express::trusted_origins(&a.trusted).is_none() || a.name.trim().is_empty() {
            return None;
        }
        a.url = url;
        a.name = a.name.trim().into();
        a.consent = a.background;
        while !matches!(a.id, Page::Instance(1..)) || self.webs.contains_key(&a.id) {
            a.id = Account::fresh(self.lab).id
        }
        let p = a.id;
        let mut w = Self::runtime(&a, self.lab);
        if self.lab
            && let Some(first) = self.webs.get(&Page::Express)
        {
            w.root = first.root.clone()
        }
        self.webs.insert(p, w);
        self.cfg.accounts.push(a);
        self.cfg.order.push(p);
        Some(p)
    }
    fn open_web(&mut self, ctx: &Context, p: Page, restore: bool) {
        if let Some(a) = self.cfg.accounts.iter().find(|a| a.id == p)
            && let Some(w) = self.webs.get_mut(&p)
        {
            w.start(ctx, &a.url, &a.trusted, false, restore)
        }
    }
    fn mm_on(&mut self, s: &mut Controller) {
        self.cfg.mm = true;
        if !self.mm_started || s.paused {
            s.resume_native();
            self.mm_started = true
        }
    }
    pub fn select(&mut self, ctx: &Context, s: &mut Controller, p: Page) {
        if p.web() && !self.webs.contains_key(&p) {
            return;
        }
        self.welcome = false;
        self.setup_url = None;
        self.confirm = None;
        self.error = None;
        let old = self.page;
        let floating = self.detached.contains(&p);
        if old != p
            && !floating
            && old.web()
            && p != Page::Settings
            && self.webs[&old].phase == Phase::Unknown
            && self
                .cfg
                .accounts
                .iter()
                .any(|a| a.id == old && a.background && !a.consent)
        {
            self.ask_background = Some(old);
        }
        match p {
            Page::Mattermost => {
                self.mm_on(s);
                self.focus_mm = true
            }
            Page::Settings => {
                if old != p {
                    self.return_to = old;
                }
                if old.web() {
                    self.settings = old;
                    self.settings_section = 1;
                    self.edit = None;
                    self.adding = false;
                }
            }
            _ => {
                if !self.webs[&p].active() {
                    self.open_web(ctx, p, false)
                }
                self.webs.get_mut(&p).unwrap().focus()
            }
        }
        if !floating {
            self.page = p;
            if old != p {
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id)
                    }
                })
            }
        }
        ctx.request_repaint()
    }
    fn fallback(&self) -> Page {
        std::iter::once(Page::Mattermost)
            .chain(self.cfg.order.iter().copied())
            .find(|p| {
                !self.detached.contains(p)
                    && if p.web() {
                        self.webs[p].active()
                    } else {
                        self.mm_started
                    }
            })
            .unwrap_or(Page::Settings)
    }
    pub fn detach(&mut self, ctx: &Context, s: &mut Controller, p: Page) {
        if p == Page::Settings || p.web() && !self.webs.contains_key(&p) {
            return;
        }
        if p == Page::Mattermost {
            self.mm_initial = true
        }
        if self.detached.remove(&p) {
            self.select(ctx, s, p)
        } else {
            self.detached.insert(p);
            self.select(ctx, s, p);
            if self.page == p || self.page == Page::Settings {
                self.page = self.fallback()
            }
        }
        ctx.request_repaint()
    }
    pub fn disable(&mut self, p: Page) {
        if let Some(w) = self.webs.get_mut(&p) {
            w.stop(Phase::Off)
        }
        if let Some(a) = self.cfg.accounts.iter_mut().find(|a| a.id == p) {
            a.enabled = false
        }
        self.detached.remove(&p);
        if self.page == p {
            self.page = self.fallback()
        }
        if self.return_to == p {
            self.return_to = self.fallback()
        }
        if self.ask_background == Some(p) {
            self.ask_background = None
        }
    }
    fn update(&mut self, ctx: &Context, s: &mut Controller, desktop: &mut desktop::Desktop) {
        let mut closed = vec![];
        let mut key = self.shortcut.take();
        let keys = if self.cfg.shortcuts {
            self.cfg.order.len().min(9)
        } else {
            0
        };
        for a in &mut self.cfg.accounts {
            let p = a.id;
            let w = self.webs.get_mut(&p).unwrap();
            if !self.initialized
                && a.enabled
                && a.auto
                && (a.background || self.page == p || self.detached.contains(&p))
            {
                w.start(ctx, &a.url, &a.trusted, false, true)
            }
            w.allow_notifications = a.notify;
            w.zoom = a.zoom;
            w.pump(ctx, desktop.hwnd, keys);
            a.zoom = w.zoom;
            if w.signed && w.phase != Phase::Login {
                a.enabled = true;
                a.consent = a.background
            }
            if w.phase == Phase::Unknown && a.consent && a.background {
                a.enabled = true;
            }
            if matches!(w.phase, Phase::Cleared | Phase::Expired) {
                a.enabled = false;
            }
            if self.ask_background == Some(p)
                && (w.signed || !w.active() || w.phase == Phase::Expired)
            {
                self.ask_background = None
            }
            if std::mem::take(&mut w.detach_closed) {
                closed.push(p)
            }
            if w.next_retry.is_some_and(|t| t <= Instant::now())
                && (a.enabled || self.page == p || self.detached.contains(&p))
            {
                w.start(ctx, &a.url, &a.trusted, false, true)
            }
            key = key.or(w.requested.take());
        }
        self.initialized = true;
        for p in closed {
            if self.detached.contains(&p) {
                self.detach(ctx, s, p)
            } else {
                self.page = Page::Settings
            }
        }
        let key = key.or_else(|| shortcut(ctx, keys));
        if let Some(next) = desktop
            .switch
            .take()
            .or_else(|| key.and_then(|k| self.cfg.order.get(k).copied()))
        {
            if !self.detached.contains(&next) {
                express::platform::activate(desktop.hwnd)
            }
            let section = self.settings_section;
            self.select(ctx, s, next);
            if next == Page::Settings {
                self.settings_section = section;
            }
        }
        if self.focus_mm && !self.detached.contains(&Page::Mattermost) {
            if self.page == Page::Mattermost && !desktop.hwnd.is_null() {
                express::platform::activate(desktop.hwnd)
            }
            self.focus_mm = false
        }
    }
    fn apply_visibility(
        &mut self,
        ctx: &Context,
        s: &mut Controller,
        desktop: &mut desktop::Desktop,
    ) {
        let front = !desktop.hidden && !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let modal =
            self.ask_background.is_some() || self.webs.values().any(|w| w.permission().is_some());
        for a in &mut self.cfg.accounts {
            let p = a.id;
            let w = self.webs.get_mut(&p).unwrap();
            let detached = self.detached.contains(&p);
            let show = detached || self.page == p && front;
            let keep = a.background
                && (w.signed || a.enabled && a.consent)
                && !matches!(w.phase, Phase::Expired | Phase::Cleared | Phase::Login);
            if w.active()
                && !show
                && !keep
                && self.ask_background != Some(p)
                && w.phase != Phase::Clearing
                && !(self.page == Page::Settings && front && w.phase != Phase::Expired)
            {
                w.stop(match w.phase {
                    Phase::Expired | Phase::Offline => w.phase,
                    _ => Phase::Off,
                });
            }
            w.place(
                desktop.hwnd,
                (ctx.available_rect().top() * ctx.pixels_per_point()).round() as i32,
                show && (detached || !modal && !Popup::is_any_open(ctx)),
                detached,
                &mut a.rect,
                &mut a.max,
            );
        }
        let mm_shown =
            self.page == Page::Mattermost && front || self.detached.contains(&Page::Mattermost);
        if self.mm_started && !self.cfg.mm_background && !mm_shown && !s.paused {
            s.suspend_native();
        } else if self.mm_started && self.cfg.mm && s.paused && (mm_shown || self.cfg.mm_background)
        {
            s.resume_native()
        }
        if self.page != Page::Settings {
            self.cfg.last_instance = matches!(self.page, Page::Instance(_)).then_some(self.page);
            self.cfg.tab = if self.cfg.last_instance.is_some() {
                Page::Mattermost
            } else {
                self.page
            }
        }
        self.cfg.floats.clone_from(&self.detached);
        // Mirror the original profile for a rollback to 0.0.7.
        if let Some(a) = self.cfg.accounts.iter().find(|a| a.id == Page::Express) {
            self.cfg.url.clone_from(&a.url);
            self.cfg.trusted.clone_from(&a.trusted);
            self.cfg.x = a.enabled;
            self.cfg.x_auto = a.auto;
            self.cfg.x_background = a.background;
            self.cfg.background_consent = a.consent;
            self.cfg.zoom = a.zoom;
            self.cfg.x_notify = a.notify;
            self.cfg.x_sound = a.sound;
            self.cfg.x_max = a.max;
            self.cfg.x_rect = a.rect;
        } else {
            self.cfg.x = false
        }
        self.cfg.layout = self
            .detached
            .iter()
            .copied()
            .find(|p| matches!(p, Page::Mattermost | Page::Express));
        desktop.persist(&self.cfg);
    }
}
fn shortcut(ctx: &Context, n: usize) -> Option<usize> {
    let keys = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    ctx.input_mut(|i| {
        keys.iter()
            .take(n)
            .position(|k| i.consume_key(Modifiers::CTRL, *k))
    })
}
fn service_tab(
    ui: &mut Ui,
    active: bool,
    web: bool,
    connected: bool,
    badge: Option<String>,
    compact: bool,
    label: &str,
) -> Response {
    let w = if compact {
        if web { 72. } else { 44. }
    } else if web {
        (84. + label.chars().count() as f32 * 7.).min(220.)
    } else {
        152.
    } + if badge.is_some() { 38. } else { 0. };
    let (r, out) = ui.allocate_exact_size(
        vec2(w, if compact { 28. } else { 36. }),
        Sense::click_and_drag(),
    );
    let p = ui.painter();
    if active || out.hovered() {
        p.rect_filled(
            r,
            9,
            if active {
                selected_color()
            } else {
                field_color()
            },
        );
    }
    if out.has_focus() {
        p.rect_stroke(r, 9, Stroke::new(1_f32, acc_color()), StrokeKind::Inside);
    }
    let c = pos2(r.left() + 19., r.center().y);
    icons::logo_service(ui, c, web, compact);
    if compact && web {
        p.text(
            c + vec2(23., 0.),
            Align2::CENTER_CENTER,
            label.split(' ').next().unwrap_or(""),
            semibold(13.),
            txt_color(),
        );
    }
    if !compact {
        truncated(
            ui,
            c + vec2(21., -1.),
            label,
            semibold(14.),
            if active { txt_color() } else { dim_color() },
            w - if badge.is_some() { 101. } else { 63. },
        );
    }
    let dot = pos2(r.right() - if compact { 6. } else { 13. }, c.y);
    p.circle_filled(dot, 3.5, if connected { ok_color() } else { dim_color() });
    if let Some(n) = badge {
        p.text(
            dot - vec2(25., 1.),
            Align2::CENTER_CENTER,
            n,
            semibold(13.),
            acc_color(),
        );
    }
    out
}
fn amount(n: i64) -> Option<String> {
    (n > 0).then(|| {
        if n > 999 {
            "999+".into()
        } else {
            n.to_string()
        }
    })
}
impl App {
    pub(super) fn surface(&mut self, ctx: &Context) {
        if self.state.api.is_some()
            || self.state.form.saved && !self.state.form.busy
            || self.state.error.is_some()
            || self.dock.cfg.accounts.iter().any(|a| a.enabled)
        {
            self.dock.welcome = false;
        }
        if self.dock.welcome && !self.state.form.busy {
            self.welcome(ctx);
            return;
        }
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let d = &mut self.dock;
        let s = &mut self.state;
        let mut switch = None;
        let mut pop = None;
        let mut tear = None;
        let mut change = None;
        let mut edit = None;
        let mut disable = None;
        let mut reconnect = None;
        let mut remove = None;
        let compact = d.cfg.strip == 2
            || d.cfg.strip == 1
                && d.cfg
                    .accounts
                    .iter()
                    .filter(|a| a.enabled || d.webs[&a.id].active())
                    .count()
                    + usize::from(d.cfg.mm)
                    <= 1;
        let height = if compact { 32. } else { 44. };
        let bar = (height * ctx.pixels_per_point()).round() as i32;
        let nav = if d.page == Page::Settings {
            d.return_to
        } else {
            d.page
        };
        TopBottomPanel::top("services")
            .exact_height(height)
            .frame(
                Frame::NONE
                    .fill(rail_color())
                    .inner_margin(Margin::symmetric(8, if compact { 2 } else { 4 })),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                ui.horizontal_centered(|ui| {
                    let icon_only = compact || ui.available_width() < 790.;
                    let reserve = if d.cfg.strip == 2 || self.upgrade.available().is_none() {
                        0.
                    } else if icon_only {
                        52.
                    } else {
                        192.
                    };
                    let width = (ui.available_width() - 44. - reserve).max(60.);
                    ScrollArea::horizontal()
                        .id_salt("service-strip")
                        .max_width(width)
                        .auto_shrink([false, true])
                        .scroll_source(egui::scroll_area::ScrollSource {
                            drag: false,
                            ..Default::default()
                        })
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let mut hit = None;
                                let mut from = None;
                                for (idx, &p) in d.cfg.order.iter().enumerate() {
                                    if compact && p != nav && (nav != Page::Settings || idx != 0) {
                                        continue;
                                    }
                                    let w = d.webs.get(&p);
                                    let count = if let Some(w) = w {
                                        w.unread
                                            .and_then(|n| amount(n as i64))
                                            .or_else(|| w.activity.then(|| "•".into()))
                                    } else {
                                        amount(self.desktop.count)
                                    };
                                    let connected = w.map_or(s.chat.online && !s.paused, |w| {
                                        w.loaded && matches!(w.phase, Phase::Unknown | Phase::Ready)
                                    });
                                    let label = if p.web() {
                                        format!(
                                            "{} · {}",
                                            d.cfg
                                                .accounts
                                                .iter()
                                                .position(|a| a.id == p)
                                                .unwrap_or(0)
                                                + 1,
                                            d.name(p)
                                        )
                                    } else {
                                        d.name(p).into()
                                    };
                                    let r = service_tab(
                                        ui,
                                        d.page == p,
                                        p.web(),
                                        connected,
                                        count,
                                        compact,
                                        &label,
                                    );
                                    if d.page == p
                                        && ui
                                            .ctx()
                                            .data(|a| a.get_temp::<Page>(Id::new("last-nav")))
                                            != Some(p)
                                    {
                                        r.scroll_to_me(None);
                                        ui.ctx()
                                            .data_mut(|a| a.insert_temp(Id::new("last-nav"), p));
                                    }
                                    qa_rect(
                                        ui,
                                        s,
                                        match p {
                                            Page::Mattermost => "mm_tab",
                                            Page::Express => "x_tab",
                                            _ => "office_tab",
                                        },
                                        r.rect,
                                    );
                                    if r.dragged()
                                        && let Some(pos) = ctx.pointer_latest_pos()
                                        && (pos.y < r.rect.top() - 10.
                                            || pos.y > r.rect.bottom() + 10.
                                            || pos.x < -6.
                                            || pos.x > ctx.content_rect().right() + 6.)
                                    {
                                        tear = Some(p)
                                    }
                                    if r.drag_stopped() {
                                        from = Some(idx)
                                    }
                                    if ctx
                                        .pointer_latest_pos()
                                        .is_some_and(|pos| r.rect.contains(pos))
                                    {
                                        hit = Some(idx)
                                    }
                                    let menu = |ui: &mut Ui| {
                                        ui.set_min_width(210.);
                                        if compact {
                                            for &service in &d.cfg.order {
                                                if ui
                                                    .selectable_label(
                                                        service == d.page,
                                                        if service.web() {
                                                            format!(
                                                                "{} · {}",
                                                                d.cfg
                                                                    .accounts
                                                                    .iter()
                                                                    .position(|a| a.id == service)
                                                                    .unwrap_or(0)
                                                                    + 1,
                                                                d.name(service)
                                                            )
                                                        } else {
                                                            d.name(service).into()
                                                        },
                                                    )
                                                    .clicked()
                                                {
                                                    switch = Some(service);
                                                    ui.close()
                                                }
                                            }
                                            ui.separator();
                                        }
                                        let mut item = |name: &str| {
                                            if ui.button(name).clicked() {
                                                ui.close();
                                                true
                                            } else {
                                                false
                                            }
                                        };
                                        if item(if d.detached.contains(&p) {
                                            t("Вернуть вкладку", "Merge window")
                                        } else {
                                            t("В отдельное окно", "Detach tab")
                                        }) {
                                            pop = Some(p)
                                        }
                                        if idx > 0 && item(t("Переместить влево", "Move left"))
                                        {
                                            change = Some((idx, idx - 1))
                                        }
                                        if idx + 1 < d.cfg.order.len()
                                            && item(t("Переместить вправо", "Move right"))
                                        {
                                            change = Some((idx, idx + 1))
                                        }
                                        if p.web() && item(t("Переименовать", "Rename"))
                                        {
                                            edit = Some(p)
                                        }
                                        if item(t(
                                            "Уведомления и настройки",
                                            "Notifications and settings",
                                        )) {
                                            edit = Some(p)
                                        }
                                        if item(t("Переподключить", "Reconnect")) {
                                            reconnect = Some(p)
                                        }
                                        if item(t("Отключить", "Disable")) {
                                            disable = Some(p)
                                        }
                                        if p.web() && item(t("Удалить сервис…", "Remove service…"))
                                        {
                                            remove = Some(p)
                                        }
                                    };
                                    if compact {
                                        Popup::menu(&r).show(menu);
                                    } else {
                                        r.context_menu(menu);
                                        if r.clicked() {
                                            switch = Some(p)
                                        }
                                    }
                                    let key = if d.cfg.shortcuts && idx < 9 {
                                        format!("   Ctrl+{}", idx + 1)
                                    } else {
                                        String::new()
                                    };
                                    let status = w.map_or("", |w| w.phase.label(lang.0));
                                    r.on_hover_text(format!("{label}{key}   {status}"));
                                }
                                if let (Some(a), Some(b)) = (from, hit)
                                    && a != b
                                {
                                    change = Some((a, b))
                                }
                            });
                        });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let gear = tool(
                            ui,
                            if d.page == Page::Settings {
                                "x"
                            } else {
                                "settings-2"
                            },
                            t(
                                "Настройки сервисов · ПКМ для меню трея",
                                "Service settings · Right click for tray menu",
                            ),
                            if compact { 28. } else { 36. },
                        );
                        qa_rect(ui, s, "services_tab", gear.rect);
                        if gear.secondary_clicked()
                            || (gear.has_focus()
                                && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F10)))
                        {
                            self.desktop.system_menu()
                        }
                        if reserve > 0. && self.upgrade.header(ui, lang, s, icon_only) {
                            switch = Some(Page::Settings);
                            d.settings_section = 2;
                        }
                        if gear.clicked() {
                            switch = Some(if d.page == Page::Settings {
                                if d.return_to == Page::Settings
                                    || d.detached.contains(&d.return_to)
                                {
                                    d.fallback()
                                } else {
                                    d.return_to
                                }
                            } else {
                                Page::Settings
                            })
                        }
                    });
                });
            });
        if let Some((a, b)) = change {
            let p = d.cfg.order.remove(a);
            d.cfg.order.insert(b, p)
        }
        if let Some(p) = tear {
            if !d.detached.contains(&p) {
                d.detach(ctx, s, p)
            }
            d.drag = Some(p);
            ctx.stop_dragging()
        }
        if let Some(p) = d.drag {
            let host = if p.web() {
                d.webs.get(&p).and_then(|w| w.host())
            } else {
                express::platform::native_host()
            };
            if express::platform::drag(host) {
                ctx.request_repaint_after(Duration::from_millis(12))
            } else {
                d.drag = None;
                if express::platform::over_strip(self.desktop.hwnd, bar) {
                    pop = Some(p)
                }
            }
        }
        for (p, w) in &mut d.webs {
            if std::mem::take(&mut w.drop_test)
                && express::platform::over_strip(self.desktop.hwnd, bar)
                || std::mem::take(&mut w.toggle)
            {
                pop = Some(*p)
            }
        }
        if d.cfg.shortcuts
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::D))
        {
            pop = Some(nav)
        }
        if let Some(p) = switch {
            d.select(ctx, s, p)
        }
        if let Some(p) = pop {
            d.detach(ctx, s, p)
        }
        if let Some(p) = edit.or(remove) {
            d.select(ctx, s, Page::Settings);
            d.settings_section = usize::from(p.web());
            d.settings = p;
            d.edit = None;
            d.adding = false;
            if remove.is_some() {
                d.confirm = Some(Confirm::Remove(p))
            }
        }
        if let Some(p) = disable {
            if p.web() {
                d.disable(p)
            } else if s.suspend_native() {
                d.cfg.mm = false;
                d.mm_started = false;
                d.detached.remove(&p);
                if d.page == p {
                    d.page = d.fallback()
                }
            } else {
                d.select(ctx, s, Page::Settings);
                d.error = Some("Завершите вход или отправку.")
            }
        }
        if let Some(p) = reconnect {
            if p.web() {
                d.open_web(ctx, p, false)
            } else {
                s.suspend_native();
            }
            d.select(ctx, s, p)
        }
        d.apply_visibility(ctx, s, &mut self.desktop);
        match d.page {
            Page::Mattermost => self.native_panel(ctx),
            Page::Settings => self.service_settings(ctx),
            _ => self.web_backdrop(ctx),
        }
        if self.dock.detached.contains(&Page::Mattermost) {
            self.detached_mm(ctx)
        }
        let d = &mut self.dock;
        if let Some(p) = d.ask_background {
            let mut choice = None;
            let modal=Modal::new(Id::new("web-background")).show(ctx,|ui|{
 ui.set_width(372.);
 ui.label(title(d.name(p),18.));
 ui.label(t("Получать уведомления в фоне, даже если сайт не сообщает о входе? Выбор можно изменить в настройках.","Keep receiving notifications when the site does not report sign-in? You can change this in settings."));
 ui.horizontal_wrapped(|ui|{
 if ui.add(primary(t("Получать в фоне","Keep connected"))).clicked(){choice=Some(true)}
 if ui.add(button(t("Только при открытии","Only when open"))).clicked(){choice=Some(false)}
 });});
            if let Some(keep) = choice
                && let Some(a) = d.cfg.accounts.iter_mut().find(|a| a.id == p)
            {
                a.consent = keep;
                a.background = keep;
                a.enabled = keep;
            }
            if choice.is_some() || modal.should_close() || self.desktop.hidden {
                d.ask_background = None;
                ctx.request_repaint()
            }
        } else if let Some((p, index)) = d
            .cfg
            .order
            .iter()
            .find_map(|p| d.webs.get(p).and_then(|w| w.permission().map(|n| (*p, n))))
        {
            let mut action = None;
            let dialog = Modal::new(Id::new(("web-consent", p))).show(ctx, |ui| {
                ui.set_width(384.);
                ui.label(title(d.name(p), 20.));
                if let Some(a) = d.cfg.accounts.iter().find(|a| a.id == p) {
                    ui.label(small(&a.url));
                }
                ui.add_space(8.);
                ui.label(
                    [
                        t(
                            "Разрешить уведомления о сообщениях и звонках?",
                            "Allow new message and call notifications?",
                        ),
                        t("Разрешить доступ к камере?", "Allow camera access?"),
                        t("Разрешить доступ к микрофону?", "Allow microphone access?"),
                        t("Разрешить чтение буфера обмена?", "Allow clipboard access?"),
                        t(
                            "Разрешить доступ к местоположению?",
                            "Allow location access?",
                        ),
                    ][index],
                );
                ui.add_space(12.);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(primary(t("Разрешить", "Allow"))).clicked() {
                        action = Some(Some(true))
                    }
                    if ui.add(button(t("Запретить", "Block"))).clicked() {
                        action = Some(Some(false))
                    }
                    if ui.add(button(t("Решить позже", "Decide later"))).clicked() {
                        action = Some(None)
                    }
                });
            });
            if dialog.should_close()
                || self.desktop.hidden
                || ctx.input(|i| i.viewport().close_requested())
            {
                action = Some(None)
            }
            if let Some(v) = action {
                d.webs.get_mut(&p).unwrap().answer(v);
                ctx.request_repaint()
            }
        }
    }
    fn detached_mm(&mut self, ctx: &Context) {
        let id = ViewportId::from_hash_of("mattermost-window");
        let mut builder = ViewportBuilder::default()
            .with_title("Mattermost  ·  MatterFlow")
            .with_min_inner_size([700., 510.]);
        if self.dock.mm_initial {
            self.dock.mm_initial = false;
            if let Some([x, y, w, h]) = self.dock.cfg.m_rect {
                let p = ctx.pixels_per_point();
                if express::platform::valid([
                    (x * p) as i32,
                    (y * p) as i32,
                    (w * p) as i32,
                    (h * p) as i32,
                ]) {
                    builder = builder.with_position(pos2(x, y)).with_inner_size([w, h]);
                }
            } else {
                builder = builder.with_inner_size([1000., 700.]);
            }
            builder = builder.with_maximized(self.dock.cfg.m_max)
        }
        ctx.show_viewport_immediate(id, builder, |sub, class| {
            if class == ViewportClass::Embedded {
                self.dock.detached.remove(&Page::Mattermost);
                return;
            }
            let v = sub.input(|i| i.viewport().clone());
            let mut join = v.close_requested()
                || self.dock.cfg.shortcuts
                    && sub.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::D));
            TopBottomPanel::top("mm-detached")
                .exact_height(38.)
                .frame(Frame::NONE.fill(rail_color()).inner_margin(2))
                .show(sub, |ui| {
                    ui.horizontal_centered(|ui| {
                        let tab = service_tab(
                            ui,
                            true,
                            false,
                            self.state.chat.online,
                            None,
                            false,
                            "Mattermost",
                        );
                        if tab.drag_started() {
                            self.dock.drag = Some(Page::Mattermost);
                            sub.request_repaint_of(ViewportId::ROOT)
                        }
                        if tool(
                            ui,
                            "panel-top-close",
                            self.lang.t("Вернуть вкладку", "Merge window"),
                            32.,
                        )
                        .clicked()
                        {
                            join = true
                        }
                    });
                });
            if join {
                self.dock.detach(sub, &mut self.state, Page::Mattermost);
                sub.request_repaint_of(ViewportId::ROOT);
                return;
            }
            if self.dock.focus_mm {
                sub.send_viewport_cmd(ViewportCommand::Minimized(false));
                sub.send_viewport_cmd(ViewportCommand::Focus);
                self.focus = true;
                self.dock.focus_mm = false
            }
            if v.minimized != Some(true) {
                self.dock.cfg.m_max = v.maximized == Some(true);
                if !self.dock.cfg.m_max
                    && let (Some(o), Some(i)) = (v.outer_rect, v.inner_rect)
                {
                    self.dock.cfg.m_rect = Some([o.left(), o.top(), i.width(), i.height()])
                }
            }
            self.dock.mm_focused = v.focused.unwrap_or(false);
            if self.dock.cfg.shortcuts
                && let Some(n) = shortcut(sub, self.dock.cfg.order.len())
            {
                self.dock.shortcut = Some(n);
                sub.request_repaint_of(ViewportId::ROOT)
            }
            #[cfg(feature = "lab")]
            if self.state.isolated && self.state.api.is_some() {
                let id = Id::new((
                    "compose",
                    &self.state.chat.dm_scope,
                    &self.state.chat.current,
                ));
                let focused = sub.memory(|m| m.has_focus(id));
                sub.input(|i| {
                    for evt in &i.events {
                        match evt {
                            Event::Text(_) => println!("editor text event focus={focused}"),
                            Event::PointerButton { pos, pressed, .. } => {
                                println!("editor pointer {pos:?} {pressed} focus={focused}")
                            }
                            Event::Key { .. } => println!("editor key focus={focused}"),
                            _ => {}
                        }
                    }
                });
            }
            self.native_panel(sub);
        });
    }
    fn web_backdrop(&mut self, ctx: &Context) {
        let d = &mut self.dock;
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.32).max(15.));
                    ui.label(title(d.name(d.page), 28.));
                    ui.label(d.webs[&d.page].phase.label(self.lang.0));
 if !d.webs[&d.page].active()&&ui.button(self.lang.t("Изменить адрес","Change address")).clicked(){d.select(ctx,&mut self.state,Page::Settings);return}
                    if matches!(
                        d.webs[&d.page].phase,
                        Phase::Blocked | Phase::Failed | Phase::Offline
                    ) {
                        ui.label(small(self.lang.t(
                            "Проверьте сеть и список доверенных адресов в настройках сервисов.",
                            "Check network and trusted sites in service settings.",
                        )));
                        if ui
                            .add(button(self.lang.t("Повторить подключение", "Retry")))
                            .clicked()
                        {
                            d.open_web(ctx, d.page, false)
                        }
                    }
                    if d.webs[&d.page].active() {
                        if !d.webs[&d.page].shown
                            && matches!(
                                d.webs[&d.page].phase,
                                Phase::Starting | Phase::Restoring | Phase::Clearing
                            )
                        {
                            ui.spinner();
                        }
                    } else {
                        if ui
                            .add(primary(self.lang.t("Открыть eXpress", "Open eXpress")))
                            .clicked()
                        {
                            d.open_web(ctx, d.page, false)
                        }
                        if d.webs[&d.page].phase == Phase::Unavailable {
                            ui.label(small(self.lang.t("Для eXpress нужен WebView2 Runtime. Mattermost можно использовать отдельно.","eXpress requires WebView2 Runtime. You can still use Mattermost.")));ui.hyperlink_to("Microsoft Edge WebView2 Runtime",
                                "https://developer.microsoft.com/microsoft-edge/webview2/",
                            );
                        } else {
                            ui.label(small(d.name(d.page)));
                        }
                    };
                });
            });
    }
    pub(super) fn services_tick(&mut self, ctx: &Context) {
        self.dock.update(ctx, &mut self.state, &mut self.desktop);
        self.state.foreground = if self.dock.detached.contains(&Page::Mattermost) {
            self.dock.mm_focused
        } else {
            self.dock.page == Page::Mattermost && !self.desktop.hidden && ctx.input(|i| i.focused)
        };
    }

    fn service_settings(&mut self, ctx: &Context) {
        let s = &mut self.state;
        let d = &mut self.dock;
        let language = self.lang;
        let t = |a, b| language.t(a, b);
        let mut switch = None;
        let mut pop = None;
        let draw = |ui: &mut Ui| {
            let width = ui.available_width().min(568.);
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(title(t("Сервисы", "Services"), 21.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let more = tool(ui, "ellipsis", t("Окно", "Window"), 32.);
                    Popup::menu(&more).show(|ui| {
                        if ui.button(t("Свернуть", "Minimize")).clicked() {
                            self.desktop.minimize(ctx);
                            ui.close()
                        }
                        if ui
                            .button(t("Завершить MatterFlow", "Quit MatterFlow"))
                            .clicked()
                        {
                            d.quit = true;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    });
                });
            });
            ui.add_space(6.);
            let mut tab = d.settings_section;
            ui.horizontal_wrapped(|ui| {
                for (i, label) in [
                    "Mattermost",
                    "eXpress",
                    t("Общие и о программе", "General & About"),
                    t("Уведомления", "Notifications"),
                ]
                .iter()
                .enumerate()
                {
                    let r = ui.selectable_value(&mut tab, i, *label);
                    if i == 1 {
                        qa_rect(ui, s, "qa_ex_settings", r.rect);
                    }
                }
            });
            d.settings_section = tab;
            ui.add_space(8.);
            let card = || {
                Frame::NONE
                    .fill(surface_color())
                    .corner_radius(12)
                    .inner_margin(16)
            };
            if tab == 0 {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(title("Mattermost", 20.));
                        let status = if !d.mm_started || s.paused {
                            t("Отключён", "Off")
                        } else if s.chat.online {
                            t("На связи", "Connected")
                        } else if s.api.is_some() {
                            t("Нет связи", "Offline")
                        } else {
                            t("Ожидается вход", "Sign in required")
                        };
                        ui.colored_label(
                            if s.chat.online {
                                ok_color()
                            } else {
                                dim_color()
                            },
                            status,
                        );
                    });

                    ui.add_space(10.);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(primary(if d.mm_started && !s.paused {
                                t("Открыть", "Open")
                            } else {
                                t("Включить", "Enable")
                            }))
                            .clicked()
                        {
                            switch = Some(Page::Mattermost)
                        }
                        if d.mm_started
                            && !s.paused
                            && ui.add(button(t("Отключить", "Disable"))).clicked()
                        {
                            if s.suspend_native() {
                                d.cfg.mm = false;
                                d.mm_started = false;
                                if d.detached.contains(&Page::Mattermost) {
                                    d.detached.remove(&Page::Mattermost);
                                }
                            } else {
                                d.error = Some("Завершите вход или отправку перед отключением.")
                            }
                        }
                    });
                    ui.add_space(8.);
                    kit::toggle(
                        ui,
                        &mut d.cfg.mm_auto,
                        t("Запускать с MatterFlow", "Start with MatterFlow"),
                    );
                    kit::toggle(
                        ui,
                        &mut d.cfg.mm_background,
                        t("Работать в фоне", "Keep active in background"),
                    );
                    kit::toggle(
                        ui,
                        &mut d.cfg.mm_notify,
                        t("Уведомления Windows", "Windows notifications"),
                    );
                    ui.label(small(t("Звук Mattermost", "Mattermost sound")));
                    self.desktop.sound(ui, self.lang);
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(button(if d.detached.contains(&Page::Mattermost) {
                                t("Объединить", "Merge")
                            } else {
                                t("В отдельное окно", "Detach")
                            }))
                            .clicked()
                        {
                            pop = Some(Page::Mattermost)
                        }
                        if ui.add(button(t("Переподключить", "Reconnect"))).clicked()
                            && s.suspend_native()
                        {
                            d.mm_on(s);
                            switch = Some(Page::Mattermost)
                        }
                    });
                    ui.label(small(format!(
                        "{} {}   ·   {} {}",
                        t("Аккаунт", "Account"),
                        s.slot + 1,
                        s.chat.channels.len(),
                        t("чатов", "chats")
                    )));
                    ui.horizontal_wrapped(|ui| {
                        if s.api.is_some()
                            && ui.add(button(t("Выйти из аккаунта", "Sign out"))).clicked()
                        {
                            d.confirm = Some(Confirm::Logout)
                        }
                        if ui.add(button(t("Забыть вход", "Forget sign-in"))).clicked() {
                            d.confirm = Some(Confirm::Erase)
                        }
                    });
                });
            } else if tab == 1 {
                let mut save = false;
                let mut connect = false;
                let mut stop = false;
                ui.horizontal_wrapped(|ui| {
                    for a in &d.cfg.accounts {
                        if ui
                            .selectable_label(!d.adding && d.settings == a.id, &a.name)
                            .clicked()
                        {
                            d.settings = a.id;
                            d.edit = None;
                            d.adding = false;
                            d.error = None;
                        }
                    }
                    let add = ui.add(button(t("+ Добавить сервис", "+ Add service")));
                    qa_rect(ui, s, "qa_add_service", add.rect);
                    if add.clicked() {
                        d.adding = true;
                        d.edit = Some(Account::fresh(d.lab));
                        d.error = None
                    }
                });
                if !d.adding && d.edit.is_none() {
                    d.edit = d
                        .cfg
                        .accounts
                        .iter()
                        .find(|a| a.id == d.settings)
                        .or_else(|| d.cfg.accounts.first())
                        .cloned();
                    if let Some(a) = &d.edit {
                        d.settings = a.id
                    }
                }
                if let Some(edit) = &mut d.edit {
                    let p = edit.id;
                    card().show(ui,|ui|{
 ui.set_width(ui.available_width());
 let new=d.adding;
 ui.horizontal_wrapped(|ui|{
 ui.label(title(if new{t("Новый eXpress","Add eXpress")}else{"eXpress"},20.));
 if let Some(w)=d.webs.get(&p){ui.colored_label(if w.loaded{ok_color()}else{dim_color()},w.phase.label(language.0));}
 });
 if new{ui.label(small(t("У нового подключения свои данные и сеанс.","Each connection has its own data and session.")));}else if let Some(a)=d.cfg.accounts.iter().find(|a|a.id==p){
 ui.label(title(&a.name,15.));ui.label(small(t("Для имени и адресов нажмите «Сохранить». Остальные настройки применяются сразу.","Save name and URL changes. Other settings apply immediately.")));}
ui.label(small(t("Название вкладки","Tab name")));
 let name=ui.add(TextEdit::singleline(&mut edit.name).hint_text("eXpress Work").char_limit(32).desired_width(f32::INFINITY).margin(8));
 qa_rect(ui,s,"qa_instance_name",name.rect);
 ui.label(small(t("Адрес веб-клиента","Web app URL")));
 ui.add_enabled(!s.isolated,TextEdit::singleline(&mut edit.url).desired_width(f32::INFINITY).char_limit(2048).margin(8));
 ui.collapsing(t("Доверенные сайты SSO и SmartApps","Trusted SSO and SmartApps sites"),|ui|{
 ui.label(small(t("Точные HTTPS-адреса через пробел. Добавляйте только проверенные сайты.","Enter trusted HTTPS origins separated by spaces.")));
 ui.add(TextEdit::multiline(&mut edit.trusted).hint_text("https://sso.example.org").desired_width(f32::INFINITY).desired_rows(2).char_limit(2048));});
 if let Some(a)=d.cfg.accounts.iter().find(|a|a.id==p)&&edit.url!=a.url{ui.label(small(t("При смене адреса используется отдельный профиль. Прежние данные сохранятся.","Changing the URL selects a separate profile. Previous data is retained.")));}
 ui.horizontal_wrapped(|ui|{
 let b=ui.add(primary(if new{t("Добавить","Add")}else{t("Сохранить","Save")}));qa_rect(ui,s,"qa_save_instance",b.rect);save=b.clicked();
 if new{if ui.add(button(t("Отмена","Cancel"))).clicked(){stop=true}}else{
 let active=d.webs[&p].active();
 connect=ui.add(button(if active{t("Переподключить","Reconnect")}else{t("Включить","Enable")})).clicked();
 if active||d.cfg.accounts.iter().any(|a|a.id==p&&a.enabled){stop=ui.add(button(t("Отключить","Disable"))).clicked();}
 }
 });
 ui.separator();
 let a=if new{edit}else{d.cfg.accounts.iter_mut().find(|a|a.id==p).unwrap()};
 kit::toggle(ui,&mut a.auto,t("Запускать с MatterFlow","Start with MatterFlow"));
 let mut consent=a.consent&&a.background;
 if kit::toggle(ui,&mut consent,t("Получать уведомления в фоне","Receive notifications in background")).changed(){a.background=consent;a.consent=consent;if consent&&d.webs.get(&p).is_some_and(|w|w.active()){a.enabled=true}}
 kit::toggle(ui,&mut a.notify,t("Уведомления Windows","Windows notifications"));
 if new{return}
 let w=d.webs.get_mut(&p).unwrap();
 if !a.notify||w.decisions[0]==Some(false){ui.colored_label(bad_color(),t("Уведомления отключены","Notifications disabled"));}
 ui.horizontal_wrapped(|ui|{
 ui.label(t("Масштаб","Zoom"));ui.add(Slider::new(&mut a.zoom,50..=200).step_by(5.).suffix("%"));
 if ui.add(button(t("Сбросить","Reset"))).clicked(){a.zoom=100}
 });
 ui.label(small(t("Системный звук","System sound")));
 ui.horizontal_wrapped(|ui|{for(i,label)in [t("Обычный","Default"),t("Сигнал","Chime"),t("Без звука","Silent")].into_iter().enumerate(){ui.selectable_value(&mut a.sound,i,label);}});
 ui.label(small(t("Звуки сайта и звонки настраиваются в eXpress.","Manage call and site audio in eXpress.")));
 let diag=ui.collapsing(t("Диагностика уведомлений","Notification diagnostics"),|ui|{
 let permission=match w.decisions[0]{Some(true)=>t("разрешены","allowed"),Some(false)=>t("запрещены","blocked"),None if w.permission_checked=>t("по запросу","ask"),None=>t("неизвестно","unknown")};
 let state=if w.shown{t("открыт","visible")}else if w.active()&&a.background&&a.consent{t("в фоне","background")}else{t("скрыт или выключен","hidden or off")};
 let data=format!("{} · {}\n{} · {}\n{}\n{} · {}\n{}   {} / {} / {} / {} / {}\n{}",
 w.phase.label(language.0),state,t("Разрешения сайта","Site permissions"),permission,
 self.desktop.diagnostics(language,&d.cfg.private,d.cfg.locked_mode,d.cfg.preview_mode),
 t("Видимость по данным сайта","Document visible"),match w.site_visible{Some(true)=>t("да","yes"),Some(false)=>t("нет","no"),None=>"—"},
 t("Получено / в очередь / принято Windows / показано / нажато","Received / queued / accepted / shown / clicked"),w.received,w.queued,w.accepted,w.displayed,w.clicked,t("С начала сеанса MatterFlow","Since MatterFlow started"));
let last=w.last_notice.map_or_else(||"—".to_string(),|(at,n)|format!("{} {} · {}",chats::stamp(at,true),chats::stamp(at,false),[t("получено","received"),t("в очереди","queued"),t("передано Windows","accepted"),t("показано","shown"),t("нажато","clicked")][n]));
let data=format!("{} · {last}\n{data}",t("Последнее событие","Latest event"));
ui.label(small(&data));
ui.collapsing(t("Подробности","Details"),|ui|ui.label(small(w.stats())));
let data=format!("{data}\n{}",w.stats());
 ui.label(small(t("Проверьте расписание и звук в eXpress, уведомления чата и режим «Не беспокоить» Windows. Для проверки откройте другую вкладку. События Service Worker могут быть недоступны.","Check eXpress schedules, chat mutes and Windows Do Not Disturb. Switch tabs to test. Service worker alerts may be unavailable.")));
 if ui.add(button(t("Копировать без личных данных","Copy anonymous diagnostics"))).clicked(){ctx.copy_text(data)}
 });
 qa_rect(ui,s,"qa_diag",diag.header_response.rect);
 ui.collapsing(t("Разрешения сайта","Site permissions"),|ui|{
 if !w.active(){ui.label(small(t("Откройте сервис для изменения разрешений.","Open service to manage permissions.")));return}
 for(i,name)in[t("Уведомления","Notifications"),t("Камера","Camera"),t("Микрофон","Microphone"),t("Буфер обмена","Clipboard"),t("Местоположение","Location")].iter().enumerate(){
 ui.push_id(i,|ui|{ui.horizontal_wrapped(|ui|{
 ui.label(*name);
 for(option,label)in[(Some(true),t("Разрешить","Allow")),(Some(false),t("Запретить","Block")),(None,t("Спросить снова","Ask again"))]{
 if ui.selectable_label(w.decisions[i]==option,label).clicked(){w.change_permission(i,option)}
 }
 });});}
 if w.permission_error{ui.colored_label(bad_color(),t("Не удалось получить или изменить разрешения. Проверьте политики организации.","Permission error. Check organization policy."));}
 });
 ui.separator();
 if w.active(){ui.horizontal_wrapped(|ui|{
 if ui.add(button(if d.detached.contains(&p){t("Объединить","Merge")}else{t("В отдельное окно","Detach")})).clicked(){pop=Some(p)}
 ui.label(small(format!("{}  ·  {}",t("Веб-окна","Web windows"),w.windows())));
 });}
 ui.label(small(t("Для выхода используйте меню профиля в eXpress. Затем можно очистить данные сайта на этом ПК.","Sign out in the eXpress profile menu before clearing local site data.")));
 ui.horizontal_wrapped(|ui|{
 if ui.add(button(t("Открыть","Open"))).clicked(){switch=Some(p)}
 if ui.add_enabled(w.phase!=Phase::Clearing,button(t("Очистить данные","Clear data"))).clicked(){d.confirm=Some(Confirm::Web(p))}
 if ui.add(button(t("Удалить сервис","Remove service"))).clicked(){d.confirm=Some(Confirm::Remove(p))}
 });
 });
                    if save || connect {
                        let mut input = d.edit.clone().unwrap();
                        let url = express::canonical(input.url.trim(), d.lab);
                        let valid = url.is_some()
                            && (!d.lab || url.as_deref() == Some(express::LAB))
                            && !input.name.trim().is_empty()
                            && express::trusted_origins(&input.trusted).is_some();
                        if !valid {
                            d.error = Some("Проверьте название, адрес HTTPS и доверенные сайты.")
                        } else {
                            d.error = None;
                            if d.adding {
                                if let Some(id) = d.add(input) {
                                    d.settings = id;
                                    d.adding = false;
                                    d.edit = None;
                                    switch = Some(id)
                                }
                            } else {
                                let a = d.cfg.accounts.iter_mut().find(|a| a.id == p).unwrap();
                                input.url = url.unwrap();
                                let reload = a.url != input.url || a.trusted != input.trusted;
                                a.name = input.name.trim().into();
                                a.url = input.url;
                                a.trusted = input.trusted;
                                let w = d.webs.get_mut(&p).unwrap();
                                w.title = a.name.clone();
                                if let Some(hwnd) = w.host() {
                                    unsafe {
                                        windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                            hwnd,
                                            express::platform::wide(&format!(
                                                "{}  ·  MatterFlow",
                                                w.title
                                            ))
                                            .as_ptr(),
                                        );
                                    }
                                }
                                if reload || connect {
                                    d.open_web(ctx, p, false);
                                    switch = Some(p)
                                }
                                d.edit = None;
                            }
                        }
                    } else if stop {
                        if !d.adding {
                            d.disable(p)
                        }
                        d.edit = None;
                        d.adding = false
                    }
                }
            } else if tab == 2 {
                card().show(ui, |ui| {
                    kit::section(ui, t("Окно и язык", "Window and language"));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(t("Панель сервисов", "Service bar"));
                        for (i, name) in [
                            t("Всегда", "Always"),
                            t("Скрывать для одного сервиса", "Hide with one service"),
                            t("Компактно", "Compact"),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            ui.selectable_value(&mut d.cfg.strip, i as u8, name);
                        }
                    });
                    self.desktop.general(ui, self.lang, s.isolated);
                    self.upgrade.controls(ui, self.lang, s);
                    settings::contact(ui, self.lang);
                    kit::toggle(
                        ui,
                        &mut d.cfg.shortcuts,
                        t("Переключать по Ctrl+1…9", "Switch with Ctrl+1…9"),
                    );
                    kit::toggle(ui, &mut self.light, t("Светлая тема", "Light theme"));
                    if ui.add(button(t("English", "Русский"))).clicked() {
                        self.lang.0 = !self.lang.0
                    }
                });
            } else {
                card().show(ui, |ui| {
                    self.desktop.alert_settings(
                        ui,
                        language,
                        &mut d.cfg,
                        &d.webs,
                        s.chat.online,
                        false,
                    );
                    ui.collapsing(t("Экран блокировки", "Lock screen"), |ui| {
                        self.desktop.alert_settings(
                            ui,
                            language,
                            &mut d.cfg,
                            &d.webs,
                            s.chat.online,
                            true,
                        );
                    });
                });
            }

            if let Some(e) = d.error {
                ui.colored_label(bad_color(), e);
            }
            if let Some(e) = s.error {
                ui.colored_label(bad_color(), self.lang.error(e));
            }
        };
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()).inner_margin(20))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    let w = ui.available_width();
                    ui.horizontal_top(|ui| {
                        ui.add_space(((w - 568.) / 2. - 6.).max(0.));
                        ui.vertical(draw);
                    });
                });
            });
        if let Some(page) = switch {
            d.select(ctx, s, page)
        }
        if let Some(page) = pop {
            d.detach(ctx, s, page)
        }
        if let Some(what) = &d.confirm {
            let message=match what{
                Confirm::Remove(p)=>format!("{} «{}»? {}",t("Удалить вкладку","Remove tab"),d.name(*p),t("Профиль останется на диске. Для удаления данных сначала выберите «Очистить данные».","Profile stays on disk. Use Clear data first to erase it.")),
 Confirm::Web(p)=>format!("{}  {}  {}",t("Удалить данные профиля","Delete profile data for"),d.name(*p),t("включая cookies, ключи веб-клиента и локальные данные? Серверная сессия может остаться активной.","including cookies, web keys and local data? The server session may remain active.")),
                Confirm::Logout=>t("Завершить сеанс Mattermost и удалить сохранённый вход?","Sign out of Mattermost and remove the saved sign-in?").into(),
                Confirm::Erase=>t("Забыть локальный вход Mattermost в выбранном слоте? Черновики в памяти будут потеряны. Серверный сеанс сохранится.","Remove this local sign-in and drafts? The server session stays active.").into()
            };
            Modal::new(Id::new("service_confirm")).show(ctx, |ui| {
                ui.set_width(365.);
                ui.label(message);
                ui.horizontal(|ui| {
                    if ui.add(button(t("Отмена", "Cancel"))).clicked() {
                        d.confirm = None
                    }
                    if ui.add(primary(t("Подтвердить", "Confirm"))).clicked() {
                        match d.confirm.take() {
                            Some(Confirm::Web(p)) => {
                                d.disable(p);
                                if let Some(a) = d.cfg.accounts.iter().find(|a| a.id == p) {
                                    d.webs
                                        .get_mut(&p)
                                        .unwrap()
                                        .start(ctx, &a.url, &a.trusted, true, false);
                                }
                            }
                            Some(Confirm::Remove(p)) => {
                                d.disable(p);
                                d.webs.remove(&p);
                                d.cfg.order.retain(|v| *v != p);
                                d.cfg.accounts.retain(|a| a.id != p);
                                d.edit = None;
                                d.settings = Page::Mattermost;
                                d.return_to = d.fallback();
                            }
                            Some(Confirm::Logout) => {
                                s.logout(None);
                                d.mm_started = true;
                                d.cfg.mm = true;
                                d.page = Page::Mattermost
                            }
                            Some(Confirm::Erase) => {
                                s.erase_local();
                                d.mm_started = false;
                                d.cfg.mm = false;
                                d.detached.remove(&Page::Mattermost);
                            }
                            None => {}
                        }
                    }
                });
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_site_separate_identity_order_and_consent() {
        let mut d = Services::new(Prefs::default(), true);
        let mut a = Account::fresh(true);
        assert!(d.add(a.clone()).is_none());
        a.name = "R&D".into();
        let p = d.add(a.clone()).unwrap();
        let q = d.add(a).unwrap();
        assert_ne!(p, q);
        assert_ne!(d.webs[&p].instance, d.webs[&q].instance);
        assert_eq!(d.webs[&Page::Express].instance, 0);
        d.disable(p);
        d.cfg.accounts[2].name = "Office".into();
        d.cfg.accounts[2].zoom = 130;
        d.cfg.order = vec![q, q, Page::Mattermost, p, Page::Express];
        d.cfg.last_instance = Some(q);
        let d = Services::new(
            serde_json::from_slice(&serde_json::to_vec(&d.cfg).unwrap()).unwrap(),
            true,
        );
        assert_eq!(d.page, q);
        assert_eq!(d.cfg.order, vec![q, Page::Mattermost, p, Page::Express]);
        assert_eq!(d.name(q), "Office");
        assert_eq!(d.cfg.accounts[2].zoom, 130);
        assert!(!d.cfg.accounts[1].enabled && d.cfg.accounts[2].enabled);
        assert!(d.webs.values().all(|w| !w.active()));
    }
    #[test]
    fn migrate_old_preferences_without_initializing_runtime() {
        let old = Services::new(serde_json::from_str(r#"{"names":0}"#).unwrap(), true);
        assert_eq!(old.cfg.names, 1);
        assert!(old.cfg.link_cards && old.cfg.chat_setup.is_empty());
        let mut cfg = old.cfg;
        cfg.chat_setup.insert("scope_a".into());
        cfg.flat_dms.insert("scope_a".into());
        cfg.link_cards = false;
        cfg.list_width = 319.5;
        cfg.names = 0;
        cfg.classic = true;
        cfg.text_size = 19;
        cfg.transliterate = true;
        let again = Services::new(
            serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap(),
            true,
        );
        assert_eq!(again.cfg.names, 0);
        assert!(again.cfg.chat_setup.contains("scope_a") && again.cfg.flat_dms.contains("scope_a"));
        assert!(!again.cfg.chat_setup.contains("scope_b") && !again.cfg.link_cards);
        assert_eq!(again.cfg.list_width, 319.5);
        assert_eq!(again.cfg.text_size, 19);
        assert!(again.cfg.classic && again.cfg.transliterate);
        let blank: Prefs = serde_json::from_str("{}").unwrap();
        let native = Services::new(blank, true);
        assert_eq!(native.page, Page::Mattermost);
        assert!(!native.webs[&Page::Express].active());
        assert!(!native.cfg.background_consent);
        let mut prefs: Prefs =
            serde_json::from_str(r#"{"x":true,"x_auto":true,"x_background":true,"mm":false}"#)
                .unwrap();
        let restored = Services::new(prefs.clone(), true);
        assert_eq!(restored.cfg.zoom, 100);
        assert!(restored.cfg.accounts[0].consent);
        assert!(!restored.webs[&Page::Express].signed);
        prefs.x = false;
        prefs.zoom = 120;
        prefs.strip = 2;
        prefs.reversed = true;
        let disabled = Services::new(
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap(),
            true,
        );
        assert_eq!(disabled.cfg.zoom, 120);
        assert_eq!(disabled.cfg.strip, 2);
        assert!(disabled.cfg.reversed);
        assert!(!disabled.webs[&Page::Express].active());
        assert_eq!(disabled.page, Page::Settings);
    }
}
