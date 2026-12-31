//! Shared navigation and explicit service lifetimes. No browser work at construction.
use super::*;
#[path = "native.rs"]
mod native;
use express::{Express, Phase};
use native::{Native, NativePrefs};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Page {
    #[default]
    Mattermost,
    Native(u8),
    Express,
    Instance(u64),
    Jira,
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
    pub signals: crate::controller::alerts::Config,
    pub ad:matterflow::directory::Settings,
    pub ad_seen:HashSet<String>,
    pub hide_jira_tab:bool,pub mute_jira:bool,
    pub hide_jira_badges:bool,pub hide_jira_cards:bool,
    pub jira: matterflow::jira::Config,
    pub(super) jira_resume: jira::Resume,
    pub graphite: bool,
    pub graphite_tone: u8,
    // Palette active before chat backgrounds became independent of the UI theme.
    pub(super) original_wall_light: Option<bool>,
    pub(super) wallpapers: HashMap<String, wallpaper::Style>,
    pub(super) local_overlays: HashMap<String, wallpaper::Style>,
    pub quick: HashMap<String, crate::controller::quick::Quick>,
    pub(crate) native: std::collections::BTreeMap<u8, NativePrefs>,
    pub mm_name: String,
    pub sharing: HashSet<String>,
    pub accounts: Vec<Account>,
    pub flat_dms: HashSet<String>,
    // Existing profiles predating this switch used threaded DMs unless opted in.
    #[serde(default)]
    pub flat_default:bool,
    pub flat_chosen:HashSet<String>,
    pub jira_seen:HashSet<String>,
    pub chat_setup: HashSet<String>,
    pub setup_stamp: String,
    pub news_seen:String,
    #[serde(default)]
    pub skip_update_guide: bool,
    pub hide_quick:bool,
    pub interface_zoom: i32,
    pub channel_notice: HashMap<String, String>,
    pub animations: bool,
    pub deferred_folders: bool,
    pub setup_skip: bool,
    pub link_cards: bool,
    pub wheel_zoom: bool,
    pub(super) spell:super::spell::Options,
    pub list_width: f32,
    pub order: Vec<Page>,
    migrated: bool,
    floats: HashSet<Page>,
    pub thread_width: f32,
    pub details_width: f32,
    pub topics_width: f32,
    pub names: u8,
    names_chosen: bool,
    pub transliterate: bool,
    #[serde(default)] pub name_rules: matterflow::model::NameRules,
    pub classic: bool,
    pub classic_nav: bool,
    pub narrow_folders: bool,
    pub avatars: bool,
    pub text_size: u8,
    pub hide_joins: bool,
    pub hide_events: bool,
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
impl Prefs {
    pub fn rules_for_display(&self)->matterflow::model::NameRules{
        matterflow::model::NameRules{directory:false,..self.name_rules.valid()}
    }
    pub(crate) fn sync_quick(&mut self, s: &mut Controller) {
        s.chat.hide_quick=self.hide_quick;
        let q = &mut s.chat.quick;
        if s.chat.dm_scope.is_empty() || q.loaded && !q.dirty {
            return;
        }
        let id = format!("{}-{}", s.slot, s.chat.dm_scope);
        if !q.loaded {
            if let Some(saved) = self.quick.get(&id) {
                q.favorites.clone_from(&saved.favorites);
                q.history.clone_from(&saved.history);
                q.favorites.truncate(6);
                q.history.truncate(64);
            }
            q.loaded = true;
        }
        if std::mem::take(&mut q.dirty) {
            self.quick.insert(id, q.clone());
        }
    }
}
impl Prefs {
    pub(super) fn inline_for(&self,key:&str)->bool{
        self.flat_dms.contains(key) || (self.flat_default && !self.flat_chosen.contains(key) && !self.chat_setup.contains(key))
    }
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            graphite:false,graphite_tone:graphite::SKY,
            original_wall_light:None,
            wallpapers: Default::default(),
            local_overlays: Default::default(),
            quick: Default::default(),
            accounts: vec![],
            native: Default::default(),
            mm_name: String::new(),
            sharing: HashSet::new(),
            flat_dms: HashSet::new(),
            flat_default:true,flat_chosen:Default::default(),jira_seen:Default::default(),
            chat_setup: HashSet::new(),
            setup_stamp: String::new(),
            news_seen:String::new(),skip_update_guide:false,hide_quick:false,
            interface_zoom: 100,
            channel_notice: HashMap::new(),
            animations: true,
            jira: Default::default(),
            signals:Default::default(),jira_resume: Default::default(),ad:Default::default(),ad_seen:Default::default(),hide_jira_tab:false,mute_jira:false,hide_jira_badges:false,hide_jira_cards:false,
            deferred_folders: false,
            setup_skip: false,
            link_cards: true,
            wheel_zoom: false,
            spell:Default::default(),
            list_width: 0.,
            order: vec![],
            migrated: false,
            floats: HashSet::new(),
            thread_width: 400.,
            details_width: 0.,
            topics_width: 320.,
            names: 1,
            names_chosen: false,
            transliterate: false,
            name_rules: Default::default(),
            classic: false,
            classic_nav: false,
            narrow_folders: false,
            avatars: false,
            text_size: 15,
            hide_joins: false,
            hide_events: false,
            compact_rows: false,
            hide_empty: true,
            ctrl_enter: false,
            strip: 2,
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
            private: false,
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
// Labels also appear in window titles and the menu bar. Keep addresses,
// control characters and bidi overrides out of these surfaces. The tray
// already escapes ampersands for native menu items.
fn valid_tab_name(label: &str) -> bool {
    label.chars().count() <= 64
        && label.chars().all(|c| c.is_alphanumeric() || " -_()·&#+[],!–—№".contains(c))
}
impl Account {
    fn problem(&self, lab:bool, new:bool, l:Lang)->Option<&'static str>{
        if !new && self.name.trim().is_empty(){
            return Some(l.t("Введите название вкладки.","Enter a tab name."));
        }
        if !valid_tab_name(self.name.trim()) {
            return Some(l.t(
                "Укажите короткое название вкладки без адреса, например «Работа #2».",
                "Use a short tab name without an address, for example Work #2.",
            ));
        }
        let url = express::canonical(&self.url,lab);
        if url.is_none() || lab && url.as_deref()!=Some(express::LAB){
            return Some(l.t("Укажите HTTPS-адрес веб-клиента без логина, параметров и фрагмента.","Enter the HTTPS web app URL without credentials, query or fragment."));
        }
        if express::trusted_origins(&self.trusted).is_none(){
            return Some(l.t("Проверьте доверенные сайты. Нужны HTTPS-адреса без путей, через пробел.","Use space-separated HTTPS origins without paths for trusted sites."));
        }
        None
    }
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
    Logout(Page),
    Erase(Page),
    Web(Page),
    Remove(Page),
}
pub struct Services {
    pub(super) jira: jira::Manager,
    pub(crate) natives: HashMap<Page, Box<Native>>,
    pub(super) mm_settings: Page,
    focus_account: Option<Page>,
    pub(crate) welcome: bool,
    pub(super) setup_web: bool,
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
    details: bool,
    account_tab: usize,
    drafts: HashMap<Page, Account>,
    new_draft: Option<Account>,
    quick_back: Option<(Page, Page)>,
    adding: bool,
    shortcut: Option<usize>,
    pub(super) lab: bool,
}
impl Services {
    pub fn new(mut cfg: Prefs, lab: bool) -> Self {
        let lab = cfg!(any(test, feature = "lab")) && lab;
        if cfg.graphite_tone>=7 {cfg.graphite_tone=graphite::SKY;}
        // 0.1.1 stores Some(level) for every explicit choice, including the default.
        for (key, value) in cfg
            .wallpapers
            .iter_mut()
            .chain(cfg.local_overlays.iter_mut())
        {
            value.migrate(key.ends_with("-1"));
        }
        if cfg.preview_mode.is_none() {
            cfg.private = false;
            cfg.preview_mode = Some(0);
        }
        if !cfg.names_chosen && cfg.names == 0 {
            cfg.names = 1
        }
        cfg.names_chosen = true;
        cfg.text_size = cfg.text_size.clamp(13, 20);
        cfg.interface_zoom = cfg.interface_zoom.clamp(60, 200);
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
        cfg.native.retain(|i, _| *i < 8);
        cfg.order.retain(|p| {
            (*p == Page::Mattermost
                || matches!(p,Page::Native(i) if cfg.native.contains_key(i))
                || webs.contains_key(p))
                && seen.insert(*p)
        });
        for p in std::iter::once(Page::Mattermost)
            .chain(cfg.accounts.iter().map(|a| a.id))
            .chain(cfg.native.keys().copied().map(Page::Native))
        {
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
                if let Page::Native(i) = p {
                    cfg.native.get(&i).is_some_and(|a| a.enabled && a.auto)
                } else {
                    p == Page::Mattermost && mm_started
                }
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
        let welcome = !lab
            && cfg.native.is_empty()
            && !cfg.accounts.iter().any(|a| a.enabled)
            && (!cfg.mm || cfg.mm_auto);
        let settings = cfg.accounts.first().map_or(Page::Mattermost, |a| a.id);
        Self {
            cfg,
            webs,
            page,
            detached,
            welcome,
            setup_web: false,
            setup_error: false,
            quit: false,
            mm_started,
            initialized: false,
            focus_mm: false,
            mm_focused: false,
            mm_initial: true,
            natives: Default::default(),
            mm_settings: Page::Mattermost,
            jira: Default::default(),
            focus_account: None,
            return_to: page,
            drag: None,
            confirm: None,
            error: None,
            ask_background: None,
            settings,
            settings_section: 0,
            edit: None,
            details: false,
            account_tab: 0,
            drafts: HashMap::new(),
            new_draft: None,
            quick_back: None,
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
        if let Page::Native(i) = p {
            return self.cfg.native.get(&i).map_or("Mattermost", |a| &a.name);
        }
        if p == Page::Mattermost && !self.cfg.mm_name.trim().is_empty() {
            return &self.cfg.mm_name;
        }
        self.cfg
            .accounts
            .iter()
            .find(|a| a.id == p)
            .map_or("Mattermost", |a| &a.name)
    }
    fn next_express_name(&self)->String {
        let mut n = self.cfg.accounts.len()+1;
        loop {
            let name = if n==1 {"eXpress".to_owned()}else{format!("eXpress {n}")};
            if !self.cfg.accounts.iter().any(|a| a.name.trim().eq_ignore_ascii_case(&name)){
                return name;
            }
            n+=1;
        }
    }
    // Never replace another account's endpoint or inherit its SSO allow-list
    // when the welcome screen is shown after all services were disabled.
    pub(super) fn welcome_web(&mut self, url: String) -> Option<Page> {
        if let Some(a) = self.cfg.accounts.iter().find(|a| a.url == url) {
            return Some(a.id);
        }
        // A macOS WebKit store may persist even when this account is disabled.
        let mut a = Account::fresh(self.lab);
        a.url = url;
        a.consent = false;
        a.enabled = false;
        self.add(a)
    }
    pub fn add(&mut self, mut a: Account) -> Option<Page> {
        let url = express::canonical(a.url.trim(), self.lab)?;
        if self.lab && url != express::LAB {
            return None;
        }
        express::trusted_origins(&a.trusted)?;
        a.url = url;
        a.name = if a.name.trim().is_empty(){self.next_express_name()}else{a.name.trim().into()};
        a.consent &= a.background;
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
    // Only on explicit opt-in, never as a per-frame retry or a way to
    // restart a disabled profile, a blocked site or a signed-out session.
    fn resume_background(&mut self, ctx: &Context, p: Page) {
        if self.cfg.accounts.iter().any(|a| a.id == p && a.enabled && a.background && a.consent)
            && self.webs.get(&p).is_some_and(|w| !w.active() && w.phase == Phase::Off)
        {
            self.open_web(ctx, p, true);
            ctx.request_repaint();
        }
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
    fn park_edit(&mut self) {
        if let Some(edit) = self.edit.take() {
            if self.adding {
                self.new_draft = Some(edit)
            } else if self.cfg.accounts.iter().any(|a| {
                a.id == edit.id
                    && (a.name != edit.name || a.url != edit.url || a.trusted != edit.trusted)
            }) {
                self.drafts.insert(edit.id, edit);
            }
        }
        self.adding = false;
    }
    pub fn select(&mut self, ctx: &Context, s: &mut Controller, p: Page) {
        if p.web() && !self.webs.contains_key(&p) {
            return;
        }
        self.welcome = false;
        self.setup_web = false;
        self.confirm = None;
        self.error = None;
        let old = self.page;
        let previous_web = if old == Page::Settings { self.return_to } else { old };
        let floating = self.detached.contains(&p);
        if old != p
            && !floating
            && (old.web() || old == Page::Settings && self.return_to.web())
            && p != Page::Settings
            && p != previous_web
            && self.webs.get(&previous_web).is_some_and(|w|w.phase == Phase::Unknown)
            && self
                .cfg
                .accounts
                .iter()
                .any(|a| a.id == previous_web && a.background && !a.consent)
        {
            self.ask_background = Some(previous_web);
        }
        match p {
            Page::Native(i) => {
                let Some(a) = self.cfg.native.get_mut(&i) else {
                    return;
                };
                a.enabled = true;
                if let Some(n) = self.natives.get_mut(&p) {
                    n.started = true;
                    if n.state.paused {
                        n.state.resume_native();
                    }
                }
                self.focus_account = Some(p);
                self.mm_settings = p;
            }
            Page::Mattermost => {
                self.mm_settings = p;
                self.mm_on(s);
                self.focus_mm = true
            }
            Page::Jira => { if !self.jira.visible() { return; } }
            Page::Settings => {
                if old != p {
                    self.return_to = old;
                }
                if matches!(old, Page::Mattermost | Page::Native(_)) {
                    self.mm_settings = old;
                }
                if old != p {
                    self.details = false;
                    if old.web() && self.settings_section != 4 && self.settings_section != 5 {
                        self.park_edit();
                        self.settings = old;
                        self.settings_section = 1;
                        self.edit = self.drafts.remove(&old);
                    } else if !old.web() && self.settings_section <= 1 {
                        self.settings_section = 0;
                    }
                }
            }
            _ => {
                let Some(web) = self.webs.get(&p) else { return };
                if !web.active() { self.open_web(ctx, p, false); }
                if let Some(web) = self.webs.get_mut(&p) {
                    if floating && let Some(host) = web.host() {
                        express::platform::activate(host);
                    }
                    web.focus();
                }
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
                        self.webs.get(p).is_some_and(|w|w.active())
                    } else {
                        self.natives
                            .get(p)
                            .map_or(*p == Page::Mattermost && self.mm_started, |n| n.started)
                    }
            })
            .unwrap_or(Page::Settings)
    }
    pub fn detach(&mut self, ctx: &Context, s: &mut Controller, p: Page) {
        if p == Page::Settings || p.web() && !self.webs.contains_key(&p) {
            return;
        }
        if let Some(n) = self.natives.get_mut(&p) {
            n.initial = true;
        } else if p == Page::Mattermost {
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
        let tabs = self.tabs(s);
        let keys = if self.cfg.shortcuts {
            tabs.len().min(9)
        } else {
            0
        };
        for a in &mut self.cfg.accounts {
            let p = a.id;
            let Some(w) = self.webs.get_mut(&p) else { continue };
            if !self.initialized
                && !w.active()
                && a.enabled
                && a.auto
                && (a.background || self.page == p || self.detached.contains(&p))
            {
                w.start(ctx, &a.url, &a.trusted, false, true)
            }
            w.allow_notifications = a.notify && w.decisions[0] != Some(false);
            w.zoom = a.zoom;
            w.pump(ctx, desktop.hwnd, keys);
            w.allow_notifications = a.notify && w.decisions[0] != Some(false);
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
            // Programmatically closing NSWindow on access failure does not
            // call windowShouldClose. Return the error and retry UI to its tab.
            if std::mem::take(&mut w.detach_closed)
                || matches!(w.phase, Phase::Access(_)) && !w.active() && self.detached.contains(&p)
            {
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
            if self.detached.remove(&p) {
                // A failed detached browser is already stopped. Re-selecting it
                // would immediately restart it, losing the error and retry UI.
                self.page=p;
                if let Some(web)=self.webs.get_mut(&p) {web.focus();}
                ctx.request_repaint();
            }
        }
        let key = key.or_else(|| shortcut(ctx, keys));
        if let Some(next) = desktop
            .switch
            .take()
            .or_else(|| key.and_then(|k| tabs.get(k).copied()))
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
        if self
            .focus_account
            .is_some_and(|p| !self.detached.contains(&p))
        {
            if self.focus_account == Some(self.page) && !desktop.hwnd.is_null() {
                express::platform::activate(desktop.hwnd)
            }
            self.focus_account = None;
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
            let Some(w) = self.webs.get_mut(&p) else { continue };
            let detached = self.detached.contains(&p);
            let show = detached || self.page == p && front;
            if show && w.resume_visible && !w.active() {
                w.start(ctx,&a.url,&a.trusted,false,false);
            }
            let login=w.keep_login(ctx,show,a.background && a.consent);
            let keep = a.background
                && (w.signed || a.enabled && a.consent)
                && (w.signed || w.windows() <= 1)
                && !matches!(w.phase, Phase::Expired | Phase::Cleared | Phase::Login);
            if w.active()
                && !show
                && !keep
                && !login
                && self.ask_background != Some(p)
                && w.phase != Phase::Clearing
                && !(self.page == Page::Settings && front && w.phase != Phase::Expired)
            {
                w.stop(match w.phase {
                    Phase::Expired | Phase::Offline => w.phase,
                    _ => Phase::Off,
                });
                w.resume_visible = self.page == p && w.phase==Phase::Off;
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
        let configuring = self.page == Page::Settings && match self.settings_section {
            0 => self.mm_settings == Page::Mattermost,
            7 => self.cfg.ad.slot == s.slot,
            _ => false,
        };
        let mm_shown =
            (self.page == Page::Mattermost || configuring) && front || self.detached.contains(&Page::Mattermost);
        if self.mm_started && !self.cfg.mm_background && !mm_shown && !s.paused {
            s.suspend_native();
        } else if self.mm_started && self.cfg.mm && s.paused && (mm_shown || self.cfg.mm_background)
        {
            s.resume_native()
        }
        if !matches!(self.page, Page::Settings | Page::Jira) {
            self.cfg.last_instance =
                matches!(self.page, Page::Instance(_) | Page::Native(_)).then_some(self.page);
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
            .position(|k| i.consume_key(Modifiers::COMMAND, *k))
    })
}

// Keep the connection picker visible while the form scrolls.
fn connections(ui:&mut Ui,d:&mut Services,s:&Controller,l:Lang)->usize {
    let t=|a,b|l.t(a,b);
    let mut tab=d.settings_section;
    let w=ui.available_width();
let single=w>=800.;
let compact=w<530.;
let tiny=w<355.;
if tab<2 {d.account_tab=tab;}
let account=t("Аккаунты","Accounts");
    let mm=jira::accounts(d,s);
    let has_owner=mm.iter().any(|a| a.0==d.cfg.jira.slot && a.1==d.cfg.jira.scope);
    let status=if d.cfg.jira.base.is_empty(){t("Подключить","Connect")}
        else if !d.cfg.jira.enabled{t("На паузе","Paused")}
        else if !has_owner{t("Войдите в чат","Sign in")}
        else if d.jira.problem(){t("Проверить вход","Check sign-in")}
        else if d.jira.visible(){t("Подключено","Connected")}else{t("Обновление…","Updating…")};
    #[cfg(windows)]
    let ad=if !d.cfg.ad.enabled { t("Подключить","Connect") } else {
        match d.controller(s, if s.slot==d.cfg.ad.slot{Page::Mattermost}else{Page::Native(d.cfg.ad.slot)}){
          Some(a) if a.chat.dm_scope==d.cfg.ad.scope && a.api.is_some()=>if a.ad.blocked{t("Ограничено","Restricted")}else if a.ad.fail>0{t("Нет связи","Offline")}else if a.ad.last>0{t("Подключено","Connected")}else{t("Включено","Enabled")},
          _=>t("Войдите в чат","Sign in"),
        }
    };
    let items=[
    (0,account,"Mattermost · eXpress","message-circle","qa_accounts"),
    (6,"Jira",status,"","qa_connect_jira"),
    (7,if compact{"AD"}else{"Active Directory"},t("В разработке","In development"),"users-round","qa_connect_ad"),
    (2,t("Общие","General"),"","settings-2","qa_general"),
    (3,t("Уведомления","Notifications"),"","bell","qa_notifications"),
    (4,t("О приложении","About"),"","circle-help","qa_service_about"),
];
let lines=if single{1}else{2};
let columns=items.len().div_ceil(lines);
ui.spacing_mut().item_spacing.y=6.;
for row in items.chunks(columns){
    ui.horizontal(|ui|{
        let gap = 4.;
        ui.spacing_mut().item_spacing.x = gap;
        let space = w - gap * (row.len() - 1) as f32;
        for &(i,name,desc,icon,qa) in row{
            let on=tab==i || (i==0 && tab==1);
            let weight=if cfg!(target_os="macos"){1./row.len() as f32}else if single{match i{0=>0.165,6=>0.105,7=>0.208,2=>0.136,3=>0.192,_=>0.194}}else{1./3.};
            let (r,b)=ui.allocate_exact_size(vec2((space*weight).floor(),if tiny{32.}else{40.}),Sense::click());
            let k=motion::level(ui.ctx(),b.id,on,false);
            if k>0. || b.hovered(){
                ui.painter().rect_filled(r,9,if k>0.{selected_color().gamma_multiply(k)}else{field_color()});
            }
            kit::focus_ring(ui, &b, r, 9);
            let fg=if on{acc_color()}else if b.hovered(){txt_color()}else{dim_color()};
            let f=semibold(if compact{13.}else{14.});
            let size=ui.painter().layout_no_wrap(name.into(),f.clone(),fg).size().x;
            let with_icon=r.width()>=size+38.;
            let block=if with_icon{size+25.}else{size};
            let at=r.left_center()+vec2(((r.width()-block)/2.).max(4.),0.);
            if with_icon{
                let p=at+vec2(9.,0.);
                if i==6{jira::badge(ui,p,17.)}else{mark(ui,p,icon,17.,fg)}
            }
            let start=at+vec2(if with_icon{25.}else{0.},0.);
            truncated(ui,start,name,f,fg,(r.right()-start.x-3.).max(1.));
            qa_rect(ui,s,qa,r);
            b.widget_info(||WidgetInfo::selected(WidgetType::Button,true,on,name));
            let b=b.on_hover_cursor(CursorIcon::PointingHand);
            let b=if !desc.is_empty(){b.on_hover_text(desc)}else if block>r.width()-8.{b.on_hover_text(name)}else{b};
            if b.clicked(){
                if i==0 {d.details=false;tab=d.account_tab;}else{tab=i;}
                d.error=None;
            }
        }
    });
}
tab
}


#[cfg(test)]
#[test]
fn connections_navigation_and_form_geometry(){
    for width in [380.,460.,720.,1120.,1650.]{
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        a.state.api=Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        a.state.chat.dm_scope="fixture".into();
        a.state.chat.me.id="x".repeat(26);
        a.state.chat.me.username="demo".into();
        a.dock.cfg.mm=true;
        a.dock.page=Page::Settings;
        let draw=|a:&mut App, events:Vec<Event>|{
           let _=ctx.run(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(width,710.))),events,..Default::default()},|ctx|a.service_settings(ctx));
        };
        let rect=|name:&'static str|ctx.data(|d|d.get_temp::<Rect>(Id::new(name))).unwrap_or_else(||panic!("missing {name}"));
        for _ in 0..3{draw(&mut a,vec![])}
        for (k,i) in [("qa_connect_jira",6),("qa_connect_ad",7),("qa_accounts",0),("qa_general",2),("qa_notifications",3),("qa_service_about",4),("qa_connect_jira",6),("qa_accounts",0),("qa_ex_settings",1)]{
            let r=rect(k);
            assert!(r.left()>=0.&&r.right()<=width+1.,"{width} {k} {r:?}");
            let pos=r.center();
            for pressed in [true,false]{
                draw(&mut a,vec![Event::PointerMoved(pos),Event::PointerButton{pos,pressed,button:PointerButton::Primary,modifiers:Modifiers::NONE}])
            }
            for _ in 0..2{draw(&mut a,vec![])}
            assert_eq!(a.dock.settings_section,i,"{width} {k}");
            if i==6{
                let b=rect("qa_jira_connect");
                assert!(b.right()<width && b.bottom()<710. && b.top()>r.bottom(),"{width} {b:?}");
            let enabled=||ctx.data(|v|v.get_temp::<bool>(Id::new("jira_can_connect"))).unwrap();
            if !enabled() {
                assert!(!enabled());
                for (field,input) in [("qa_jira_host","https://jira.example.invalid"),("qa_jira_pat","fixture-only")]{
                    let pos=rect(field).center();
                    for pressed in [true,false]{draw(&mut a,vec![Event::PointerMoved(pos),Event::PointerButton{pos,pressed,button:PointerButton::Primary,modifiers:Modifiers::NONE}]);}
                    draw(&mut a,vec![Event::Paste(input.into())]);
                    draw(&mut a,vec![]);
                }
            }
            assert!(enabled(),"incomplete input at {width}");
        }else if i==7{
            assert!(!a.dock.cfg.ad.enabled && !a.state.ad.check);
            assert!(ctx.data(|v|v.get_temp::<Rect>(Id::new("qa_ad_enable"))).is_none());
            assert!(!a.dock.cfg.rules_for_display().directory);
            draw(&mut a,vec![]);
            }
        }
    }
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
    let base = if compact {
        if label == "eXpress" || label == "Mattermost" {
            50.
        } else {
            (62. + label.chars().count() as f32 * 6.5).min(146.)
        }
    } else {
        (78. + label.chars().count() as f32 * 8.).clamp(144., 252.)
    };
    let w = base + if badge.is_some() { 38. } else { 0. };
    let (r, out) = ui.allocate_exact_size(
        vec2(w, if compact { 28. } else { 36. }),
        Sense::click_and_drag(),
    );
    let p = ui.painter();
    motion::selection(
        ui,
        out.id.with(label),
        r.shrink2(vec2(0., 2.)),
        9,
        active,
        out.hovered(),
    );
    if out.has_focus() {
        p.rect_stroke(r, 9, Stroke::new(1_f32, acc_color()), StrokeKind::Inside);
    }
    let c = pos2(r.left() + 19., r.center().y);
    icons::logo_service(ui, c, web, compact);
    if !compact || base > 50. {
        truncated(
            ui,
            c + vec2(20., -1.),
            label,
            semibold(if compact { 12. } else { 14. }),
            if active { txt_color() } else { dim_color() },
            base - 57.,
        );
    }
    let dot = pos2(r.right() - if compact { 10. } else { 13. }, c.y);
    p.circle_filled(dot, 3.5, if connected { ok_color() } else { dim_color() });
    if let Some(n) = badge {
        if n == "•" {
            p.circle_filled(pos2(c.x + 12., r.top() + 7.), 4., acc_color());
            return out;
        }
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
fn window_title(page: Page) -> String {
    if let Page::Native(i) = page {
        format!("Mattermost  ·  MatterFlow  {}", (b'A' + i) as char)
    } else {
        "Mattermost  ·  MatterFlow".into()
    }
}
fn express_badge(unread: Option<u32>, active: bool) -> Option<String> {
    match unread {
        Some(n) if n > 0 => amount(n as i64),
        _ => active.then(|| "•".to_string()),
    }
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
        let tabs = d.tabs(s);
        let compact = d.cfg.strip == 2 || d.cfg.strip == 1 && tabs.len() <= 1;
        let height = if compact { 32. } else { 44. };
        let bar = (height * ctx.pixels_per_point()).round() as i32;
        let nav = if d.page == Page::Settings {
            d.return_to
        } else {
            d.page
        };
        let team = if d.page == Page::Mattermost {
            self.wall.community(s)
        } else {
            d.natives
                .get(&d.page)
                .and_then(|n| n.wall.community(&n.state))
        }
        .map(str::to_owned);
        let community = team.is_some();
        let mut open_channel = false;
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
                    let reserve = if self.upgrade.available().is_none() {
                        0.
                    } else if icon_only {
                        52.
                    } else {
                        192.
                    };
                    let side = if compact { 28. } else { 36. };
                    let room = ui.available_width() - reserve;
                    let full_tools = room >= 3. * (side + 4.) + 85.;
                    let width =
                        (room - (side + 4.) * if full_tools { 3. } else { 2. } - 4.).max(1.);
                    ui.style_mut().always_scroll_the_only_direction = true;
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
                                for (key_idx, &p) in tabs.iter().enumerate() {
                                    let Some(idx) = d.cfg.order.iter().position(|v| *v == p) else {
                                        continue;
                                    };
                                    let w = d.webs.get(&p);
                                    let native = d.controller(s, p);
                                    let count = if let Some(w) = w {
                                        express_badge(w.unread, w.activity)
                                    } else {
                                        native.and_then(|s| amount(Services::count(s)))
                                    };
                                    let connected = w.map_or_else(
                                        || native.is_some_and(|v| v.chat.online && !v.paused),
                                        |w| {
                                            w.loaded
                                                && matches!(w.phase, Phase::Unknown | Phase::Ready)
                                        },
                                    );
                                    let label = d.label(p);
                                    let r = service_tab(
                                        ui,
                                        d.page == p,
                                        p.web(),
                                        connected,
                                        count,
                                        compact,
                                        &label,
                                    );
                                    let key = Id::new("last-nav");
                                    let position =
                                        (p, idx, width.round() as i32, compact, tabs.len());
                                    if d.page == p
                                        && ctx.data(|a| {
                                            a.get_temp::<(Page, usize, i32, bool, usize)>(key)
                                        }) != Some(position)
                                    {
                                        r.scroll_to_me(None);
                                        ctx.data_mut(|a| a.insert_temp(key, position));
                                    }
                                    qa_rect(
                                        ui,
                                        s,
                                        match p {
                                            Page::Mattermost => "mm_tab",
                                            Page::Native(_) => "mm_extra_tab",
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
                                    r.context_menu(menu);
                                    if r.clicked() {
                                        switch = Some(p)
                                    }
                                    let key = if d.cfg.shortcuts && key_idx < 9 {
                                        format!("   {}{}",desktop_text!("Ctrl+","⌘"),key_idx + 1)
                                    } else {
                                        String::new()
                                    };
                                    let status = w.map_or("", |w| w.phase.label(lang.0));
                                    r.on_hover_text(format!("{label}{key}   {status}"));
                                }
                                if !d.cfg.hide_jira_tab && d.jira.visible() && jira::tab(ui, d.page == Page::Jira).clicked() {
                                    switch = Some(Page::Jira);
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
                                "service-plug"
                            },
                            if d.page == Page::Settings {
                                t("Закрыть настройки сервисов", "Close service settings")
                            } else {
                                t(desktop_text!("Аккаунты и подключения · Jira · Active Directory","Аккаунты и подключения · Jira"), "Connections and accounts · Right-click for tray menu")
                            },
                            if compact { 28. } else { 36. },
                        );
                        qa_rect(ui, s, "services_tab", gear.rect);
                        if gear.secondary_clicked()
                            || (gear.has_focus()
                                && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F10)))
                        {
                            self.desktop.system_menu()
                        }
                        if full_tools {
                            let b = tool(
                                ui,
                                "support",
                                t(
                                    "Поддержка разработчика • Telegram @bebmah",
                                    "Developer support • Telegram @bebmah",
                                ),
                                side,
                            );
                            qa_rect(ui, s, "qa_support", b.rect);
                            if community {
                                Popup::menu(&b).show(|ui| {
                                    ui.set_width(
                                        310_f32
                                            .min((ui.ctx().content_rect().width() - 40.).max(200.)),
                                    );
                                    open_channel = super::support::support(ui, lang);
                                });
                            } else if b.clicked() {
                                ui.ctx()
                                    .open_url(egui::OpenUrl::new_tab(super::settings::SUPPORT_URL));
                            }
                        }
                        let tip = t("Удобства", "Convenience");
                        let mut quick = false;
                        if full_tools {
                            let b = tool(ui, "sliders-horizontal", tip, side);
                            qa_rect(ui, s, "qa_quick_top", b.rect);
                            quick = b.clicked();
                        } else {
                            let b = tool(ui, "ellipsis", t("Ещё", "More"), side);
                            Popup::menu(&b).show(|ui| {
                                ui.set_width(220.);
                                if kit::command(ui, "sliders-horizontal", tip, false, false)
                                    .clicked()
                                {
                                    quick = true;
                                    ui.close()
                                }
                                if community {
                                    ui.separator();
                                    open_channel = super::support::support(ui, lang);
                                } else {
                                    super::support::developer(ui, lang);
                                }
                            });
                        }
                        if quick {
                            let page = std::iter::once(nav)
                                .chain(d.cfg.order.iter().copied())
                                .find(|p| {
                                    !p.web()
                                        && !d.detached.contains(p)
                                        && d.controller(s, *p)
                                            .is_some_and(|v| v.api.is_some() && !v.paused)
                                });
                            if let Some(page) = page {
                                let source = d.page;
                                if let Some(v) = d.controller_mut(s, page) {
                                    if !matches!(v.chat.panel, Panel::Settings) {
                                        v.collection(Panel::Settings);
                                    }
                                    v.chat.conveniences=true;
                                }
                                d.quick_back = (source != page).then_some((page, source));
                                switch = Some(page);
                            } else {
                                switch = Some(Page::Settings);
                                d.settings_section = 5;
                            }
                        }
                        if reserve > 0. {
                            #[cfg(target_os = "macos")]
                            if self.upgrade.header(ui, lang, s, icon_only) {
                                switch = Some(Page::Settings);
                                d.settings_section = 4;
                            }
                            #[cfg(not(target_os = "macos"))]
                            self.upgrade.header(ui, lang, s, icon_only);
                        }
                        if gear.clicked() {
                            switch = Some(if d.page == Page::Settings {
                                if d.return_to == Page::Settings
                                    || d.return_to == Page::Jira && !d.jira.visible()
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
        if let Some((a, b)) = change && a < d.cfg.order.len() && b < d.cfg.order.len() {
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
                express::platform::account_host(&window_title(p))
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
        if open_channel
            && let Some(team) = team
            && let Some(native) = d.controller_mut(s, d.page)
        {
            super::support::open_channel(native, &team, ctx)
        }
        if d.cfg.shortcuts
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::D))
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
            if !p.web() {
                d.mm_settings = p;
            }
            d.settings = p;
            d.park_edit();
            d.edit = d.drafts.remove(&p);
            d.details = true;
            if remove.is_some() {
                d.confirm = Some(Confirm::Remove(p))
            }
        }
        if let Some(p) = disable {
            if p.web() {
                d.disable(p)
            } else if !d.off(s, p) {
                d.select(ctx, s, Page::Settings);
                d.error = Some("Завершите вход или отправку.")
            }
        }
        if let Some(p) = reconnect {
            if p.web() {
                d.open_web(ctx, p, false)
            } else {
                if let Some(n) = d.controller_mut(s, p) {
                    n.suspend_native();
                }
            }
            d.select(ctx, s, p)
        }
        // Native browser controls cover the center panel. Reserve space above
        // the WebView for failures that happen inside a popup or an SSO frame.
        let current=d.page;
        if let Some(w)=d.webs.get(&current) && w.active() && !d.detached.contains(&current)
            && let Some(problem)=w.warning {
            TopBottomPanel::top(Id::new(("web-sign-in-warning",current)))
                .frame(Frame::NONE.fill(surface_color()).inner_margin(9)).show(ctx,|ui|{
                    ui.horizontal_wrapped(|ui|{
                        if ui.link(t("Настройки подключения","Connection settings")).clicked(){
                            d.select(ctx,s,Page::Settings);
                            d.settings_section=1;d.settings=current;d.details=true;
                        }
                        if ui.button(t("Скрыть","Dismiss")).clicked() && let Some(w)=d.webs.get_mut(&current){ w.warning=None; }
                    });
                    ui.label(small(problem.hint(lang.0)));
                });
        }
        d.apply_visibility(ctx, s, &mut self.desktop);
        match d.page {
            p @ (Page::Mattermost | Page::Native(_)) => self.render_account(ctx, p, false),
            Page::Jira => self.jira_page(ctx),
            Page::Settings => self.service_settings(ctx),
            _ => self.web_backdrop(ctx),
        }
        if let Some((origin, back)) = self.dock.quick_back {
            if self.dock.page != origin {
                self.dock.quick_back = None;
            } else if self
                .dock
                .controller(&self.state, origin)
                .is_none_or(|v| !matches!(v.chat.panel, Panel::Settings))
            {
                self.dock.quick_back = None;
                self.dock.select(ctx, &mut self.state, back);
            }
        }
        let floats: Vec<_> = self
            .dock
            .cfg
            .order
            .iter()
            .copied()
            .filter(|p| !p.web() && self.dock.detached.contains(p))
            .collect();
        for p in floats {
            self.render_account(ctx, p, true)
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
            if let Some(v) = action && let Some(web) = d.webs.get_mut(&p) {
                web.answer(v);
                ctx.request_repaint()
            }
        }
    }
    fn detached_mm(&mut self, ctx: &Context, page: Page) {
        let id = ViewportId::from_hash_of(("mattermost-window", page));
        let mut builder = ViewportBuilder::default()
            .with_title(window_title(page))
            .with_min_inner_size([700., 510.]);
        let mut rect = self.dock.cfg.m_rect;
        let mut max = self.dock.cfg.m_max;
        if let Page::Native(i) = page {
            rect = self.dock.cfg.native[&i].rect;
            max = self.dock.cfg.native[&i].max;
        }
        if self.dock.mm_initial {
            self.dock.mm_initial = false;
            if let Some([x, y, w, h]) = rect {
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
            builder = builder.with_maximized(max)
        }
        ctx.show_viewport_immediate(id, builder, |sub, class| {
            if class == ViewportClass::Embedded {
                self.dock.detached.remove(&page);
                return;
            }
            let v = sub.input(|i| i.viewport().clone());
            let mut join = v.close_requested()
                || self.dock.cfg.shortcuts
                    && sub.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::D));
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
                            &self.dock.label(page),
                        );
                        if tab.drag_started() {
                            self.dock.drag = Some(page);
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
                self.dock.detach(sub, &mut self.state, page);
                sub.request_repaint_of(ViewportId::ROOT);
                return;
            }
            if (page == Page::Mattermost && self.dock.focus_mm)
                || self.dock.focus_account == Some(page)
            {
                sub.send_viewport_cmd(ViewportCommand::Minimized(false));
                sub.send_viewport_cmd(ViewportCommand::Focus);
                self.focus = true;
                self.dock.focus_mm = false;
                self.dock.focus_account = None;
            }
            if v.minimized != Some(true) {
                max = v.maximized == Some(true);
                if !max && let (Some(o), Some(i)) = (v.outer_rect, v.inner_rect) {
                    rect = Some([o.left(), o.top(), i.width(), i.height()])
                }
            }
            if let Page::Native(i) = page {
                if let Some(a) = self.dock.cfg.native.get_mut(&i) {
                    a.rect = rect;
                    a.max = max;
                }
            } else {
                self.dock.cfg.m_max = max;
                self.dock.cfg.m_rect = rect;
            }
            self.dock.mm_focused = v.focused.unwrap_or(false) && v.minimized != Some(true);
            if self.dock.cfg.shortcuts
                && let Some(n) = shortcut(sub, self.dock.cfg.order.len())
            {
                self.dock.shortcut = Some(n);
                sub.request_repaint_of(ViewportId::ROOT)
            }
            self.native_panel(sub);
        });
    }
    fn web_backdrop(&mut self, ctx: &Context) {
        let d = &mut self.dock;
        if !d.webs.contains_key(&d.page) {
            d.select(ctx,&mut self.state,Page::Settings);
            return
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.32).max(15.));
                    ui.label(title(d.name(d.page), 28.));
                    ui.label(d.webs[&d.page].phase.label(self.lang.0));
                    if let Phase::Access(cause)=d.webs[&d.page].phase {
                        ui.label(small(cause.hint(self.lang.0)));
                        if ui.add(primary(self.lang.t("Повторить подключение","Reconnect"))).clicked(){d.open_web(ctx,d.page,false);}
                        if ui.link(self.lang.t("Настройки подключения","Connection settings")).clicked(){d.select(ctx,&mut self.state,Page::Settings);}
                        return;
                    }
 if !d.webs[&d.page].active()&&ui.button(self.lang.t("Настройки подключения","Connection settings")).clicked(){d.select(ctx,&mut self.state,Page::Settings);return}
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
                            ui.label(small(self.lang.t(desktop_text!("Для eXpress нужен WebView2 Runtime. Mattermost можно использовать отдельно.","Для eXpress нужен WebKit. Mattermost можно использовать отдельно."),desktop_text!("eXpress requires WebView2 Runtime. You can still use Mattermost.","eXpress requires WebKit. You can still use Mattermost."))));
                        } else {
                            ui.label(small(d.name(d.page)));
                        }
                    };
                });
            });
    }
    pub(super) fn services_tick(&mut self, ctx: &Context) {
        self.dock.update(ctx, &mut self.state, &mut self.desktop);
        ad::tick(ctx,&mut self.dock,&mut self.state,self.desktop.hidden);
        jira::tick(ctx, &mut self.dock, &mut self.state,self.setup.integration(2));
        self.dock
            .pump_native(ctx, &mut self.state, self.desktop.hidden);
        self.state.foreground = if self.dock.detached.contains(&Page::Mattermost) {
            self.dock.mm_focused
        } else {
            self.dock.page == Page::Mattermost && !self.desktop.hidden && ctx.input(|i| i.focused && i.viewport().minimized != Some(true))
        };
    }

    fn service_settings(&mut self, ctx: &Context) {
        let s = &mut self.state;
        let d = &mut self.dock;
        let language = self.lang;
        let t = |a, b| language.t(a, b);
        let mut switch = None;
        let mut pop = None;
        let mut draw = |ui: &mut Ui| {
            if d.controller(s,d.mm_settings).is_none(){d.mm_settings=Page::Mattermost;}
            let wide = ui.available_width() >= 759.;
            let width = ui.available_width().min(880.);
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.add(Label::new(title(if width<365.{t("Подключения","Connections")}else{t("Аккаунты и подключения", "Accounts and connections")}, 20.)).truncate());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let back=if d.return_to==Page::Settings || d.detached.contains(&d.return_to)
                        || d.return_to==Page::Jira && !d.jira.visible()
                        || matches!(d.return_to,Page::Native(_)) && d.controller(s,d.return_to).is_none()
                        || d.return_to.web() && !d.webs.contains_key(&d.return_to){d.fallback()}else{d.return_to};
                    if back!=Page::Settings && tool(ui,"x",t("Вернуться","Back"),32.).clicked(){switch=Some(back);}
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
            let mut tab=connections(ui,d,s,language);
            d.settings_section=tab;
            ui.add_space(6.);
            let owner=match tab{0=>d.mm_settings,1=>d.settings,_=>Page::Settings};
            ScrollArea::vertical().id_salt(("connection-body",tab,owner,d.details,wide)).auto_shrink([false,false]).show(ui,|ui|{
            let width=ui.available_width();
            let card = || {
                Frame::NONE
                    .fill(surface_color())
                    .corner_radius(12)
                    .inner_margin(16)
            };
            if tab < 2 {
                ui.horizontal_top(|ui|{
if wide||!d.details{
 ui.vertical(|ui|{
 ui.set_width(if wide{224.}else{width});
 card().inner_margin(9).show(ui,|ui|{
 ui.set_width(ui.available_width());ui.spacing_mut().item_spacing.y=4.;
 let mut target=None;
 for p in d.cfg.order.clone(){
  let web=p.web();
  let selected=if web{tab==1&&d.settings==p&&!d.adding}else{tab==0&&d.mm_settings==p};
  let (label,status)=if web{
    let Some(w)=d.webs.get(&p)else{continue};
    (d.label(p),if w.phase==Phase::Ready{w.phase.label(language.0)}else if w.loaded{t("Страница открыта","Page loaded")}else{w.phase.label(language.0)})
  }else{
    let Some(v)=d.controller(s,p)else{continue};
    (if v.api.is_some()&&!v.chat.me.title().is_empty(){v.chat.me.title()}else{d.label(p)},
    if v.paused{t("Отключён","Disabled")}else if v.chat.online{t("На связи","Connected")}else if v.api.is_some(){t("Нет связи","Offline")}else{t("Требуется вход","Sign in")})
  };
  let(r,b)=kit::line(ui,57.);
  if selected {
      ui.painter().rect_filled(r, 10, selected_color());
      kit::focus_ring(ui, &b, r, 10);
  }
  b.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, &label));
  icons::logo_service(ui,r.left_center()+vec2(23.,0.),web,false);
  let room=r.width()-if wide{60.}else{76.};
  truncated(ui,r.left_center()+vec2(47.,-10.),&label,semibold(15.),txt_color(),room);
  let live=if web{d.webs.get(&p).is_some_and(|w|w.phase==Phase::Ready)}else{d.controller(s,p).is_some_and(|v|!v.paused&&v.chat.online)};
  truncated(ui,r.left_center()+vec2(47.,11.),status,font(13.),if live{ok_color()}else{dim_color()},room);
  if !wide{mark(ui,r.right_center()-vec2(10.,0.),"chevron-right",15.,dim_color())}
  qa_rect(ui,s,match p{Page::Express=>"qa_ex_settings",Page::Instance(_)=>"qa_ex_second",Page::Native(_)=>"qa_mm_second",_=>"qa_mm_settings"},b.rect);
  if b.on_hover_cursor(CursorIcon::PointingHand).clicked(){target=Some(p)}
 }
 ui.separator();
 let add=kit::command(ui,"plus",t("Добавить аккаунт","Add account"),false,false);
 qa_rect(ui,s,"qa_add_service",add.rect);
 Popup::menu(&add).show(|ui|{
    ui.set_width(215.);
    if d.cfg.native.len()<7{
      ui.menu_button("Mattermost",|ui|{
                                   ui.label(small(t(
                                "Новый или сохранённый вход",
                                "New or remembered sign-in",
                            )));
                            for slot in 0..8 {
                                if slot != s.slot
                                    && !d.cfg.native.contains_key(&slot)
                                    && ui
                                        .button(format!("{} {}", t("Аккаунт", "Account"), slot + 1))
                                        .clicked()
                                {
                                    switch = d.add_native(ctx, s, slot);
                                    ui.close();
                                    break;
                                }
                            }
                        });
    }
    let add_web = kit::command(ui,"plus","eXpress",false,false);
    qa_rect(ui,s,"qa_create_web",add_web.rect);
    if add_web.clicked(){
        d.park_edit();
                                let mut draft=d.new_draft.take().unwrap_or_else(||Account::fresh(d.lab));
                                if draft.name.trim().is_empty(){draft.name=d.next_express_name()}
                                d.edit=Some(draft);d.adding=true;d.details=true;tab=1;d.error=None;ui.close()
    }
 });
 if let Some(p)=target{
    d.park_edit();tab=usize::from(p.web());d.details=true;d.error=None;
    if p.web(){d.settings=p;d.edit=d.drafts.remove(&p);}else{d.mm_settings=p}
 }
 d.settings_section=tab;
 });
 });
 if !wide{return}
}
ui.vertical(|ui|{
ui.set_width(ui.available_width());
if !wide{
 let b=kit::command(ui,"arrow-left",t("Все аккаунты","All accounts"),false,false);qa_rect(ui,s,"qa_accounts_back",b.rect);if b.clicked(){d.details=false;}
}
if tab==0{
                let p = d.mm_settings;
                card().show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    let Some(v)=d.controller(s,p) else{return};
                    let signed=v.api.is_some();
                    let paused=v.paused;
                    let message=if paused{t("Отключён","Off")}else if v.chat.online {t("На связи","Connected")}else if signed{t("Нет связи","Offline")}else{t("Ожидается вход","Sign in required")};
let heading=if signed{v.chat.me.title()}else{d.label(p)};
let err=v.error;
                    let active_ca=v.api.as_ref().is_some_and(|a|a.embedded_root);let mut use_ca=v.api.as_ref().is_some_and(|a|!a.system_only && a.base.starts_with("https://"));let ca_possible=v.api.as_ref().is_some_and(|a|a.base.starts_with("https://"))&&matterflow::policy::Policy::read().embedded_root;
let support=v.receipt_support(language.0);let checking=v.checking_receipts();
let scope=if signed&&!v.chat.dm_scope.is_empty(){Some(format!("{}-{}",v.slot,v.chat.dm_scope))}else{None};
ui.horizontal_wrapped(|ui|{
 let (logo,_)=ui.allocate_exact_size(Vec2::splat(35.),Sense::hover());icons::logo_service(ui,logo.center(),false,false);
 ui.vertical(|ui|{
  ui.set_max_width((ui.available_width()-145.).max(100.));
  ui.add(Label::new(title(heading,18.)).truncate());ui.label(small(format!("Mattermost · {message}")));
 });
                         if ui.add(primary(if paused{t("Включить","Enable")}else{t("Открыть","Open")})).clicked(){switch=Some(p)}
 let menu=tool(ui,"ellipsis",t("Ещё","More"),33.);
 Popup::menu(&menu).show(|ui|{
  ui.set_width(220.);
                          if !paused && kit::command(ui,"cloud-off",t("Отключить","Disable"),false,false).clicked() && !d.off(s,p){ d.error=Some(t("Дождитесь завершения операции.","Wait for the current operation.")); }
                        if kit::command(ui,"panels-top-left",if d.detached.contains(&p){t("Объединить","Merge")}else{t("В отдельное окно","Detach")},false,false).clicked(){pop=Some(p)}
                        if kit::command(ui,"refresh-cw",t("Переподключить","Reconnect"),false,false).clicked(){
    if d.controller_mut(s,p).is_some_and(Controller::suspend_native){switch=Some(p)}
    else{d.error=Some(t("Дождитесь завершения операции.","Wait for the current operation."));}
}
 });
});
if let Some(e)=err{kit::error(ui,&language.error(e))}
ui.separator();
kit::section(ui,t("Подключение","Connection"));
                    let (name,auto,bg,notify)=if let Page::Native(i)=p{
                        let Some(a)=d.cfg.native.get_mut(&i) else{return};
                        (&mut a.name,&mut a.auto,&mut a.background,&mut a.notify)
                    }else{(&mut d.cfg.mm_name,&mut d.cfg.mm_auto,&mut d.cfg.mm_background,&mut d.cfg.mm_notify)};
                    ui.horizontal_wrapped(|ui|{
                        ui.label(t("Название вкладки","Tab name"));
                        ui.add(TextEdit::singleline(name).hint_text("Mattermost").char_limit(40));
                    });
ui.label(small(t("Изменения применяются сразу","Changes apply immediately")));
kit::section(ui,t("Запуск и фон","Startup and background"));
kit::setting(ui,"history",t("Запускать с MatterFlow","Start with MatterFlow"),"",auto);
kit::setting(ui,"monitor-up",t("Работать в фоне","Keep active in background"),"",bg);
kit::section(ui,t("Уведомления","Notifications"));
kit::setting(ui,"bell",t(desktop_text!("Уведомления Windows","Уведомления macOS"),desktop_text!("Windows notifications","macOS notifications")),"",notify);
ui.collapsing(t("Общий звук Mattermost","Shared Mattermost sound"),|ui|self.desktop.sound(ui,language));
ui.separator();
kit::section(ui,t("Конфиденциальность","Privacy"));
                    if let Some(scope)=scope{
let mut share=d.cfg.sharing.contains(&scope);
kit::toggle(ui,&mut share,t("Отправлять подтверждения просмотра","Send read receipts"));
if share{d.cfg.sharing.insert(scope);}else{d.cfg.sharing.remove(&scope);}
}
ui.collapsing(t("Сертификаты и ссылки","Certificates and links"),|ui|{
                     if signed{
let prev=use_ca;
 if !ca_possible{use_ca=false}
 ui.label(small(if active_ca {t("Используются встроенные сертификаты","Using the built-in root certificate")}else{t("Используются системные сертификаты","Using system certificates")}));
ui.add_enabled_ui(ca_possible||use_ca,|ui|{kit::toggle(ui,&mut use_ca,t("Сертификаты Минцифры РФ","Russian Trusted CA certificates"));});
ui.label(small(if ca_possible{t(desktop_text!("Только для этого сервера. Windows и браузер входа используют своё хранилище.","Только для этого сервера. macOS и браузер входа используют своё хранилище."),desktop_text!("This server only. Windows and the sign-in browser retain their trust settings.","This server only. macOS and the sign-in browser retain their trust settings."))}else{t("Нужен HTTPS и разрешение политики организации.","Requires HTTPS and permission from your organization.")}));
if ca_possible&&prev!=use_ca&&let Some(v)=d.controller_mut(s,p){v.set_ca(use_ca);}
}
 protocol::settings(ui,language,d.controller(s,p));
});
if signed{
 kit::section(ui,t("Диагностика","Diagnostics"));
 ui.label(small(if checking{t("Сверяем сведения о просмотре…","Checking read data…")}else{t("Отметки зависят от прав и возможностей сервера.","Receipts depend on server support and permissions.")}));
 let test=ui.add_enabled(!paused&&!checking,button(if checking{t("Проверяем…","Checking…")}else{t("Проверить подтверждения","Check read receipts")}));
if test.clicked()&&let Some(v)=d.controller_mut(s,p){v.check_receipts()}
 ui.collapsing(t("Подробности проверки","Check details"),|ui|{
 ui.label(small(support));
 ui.label(small(t("Проверка только запрашивает данные. Одна галочка означает отправку. Ответ 404 может означать недоступность маршрута или диалога.","Checks only request data. One tick means sent. A 404 may indicate an unavailable route or conversation.")));
 });
}
ui.separator();
ui.collapsing(t("Выход и данные","Sign out and data"),|ui|{
 ui.label(small(t("Выход завершит сеанс. «Забыть вход» удалит учётные данные с этого ПК.","Sign out ends this session. Forget removes the saved sign-in from this PC.")));
                     ui.horizontal_wrapped(|ui|{
                        if signed && ui.add(button(t("Выйти из аккаунта","Sign out"))).clicked(){d.confirm=Some(Confirm::Logout(p))}
                        if ui.add(button(t("Забыть вход","Forget sign-in"))).clicked(){d.confirm=Some(Confirm::Erase(p))}
                        if let Page::Native(i)=p && !signed && d.controller(s,p).is_some_and(|v|!v.form.busy) && ui.add(button(t("Убрать вкладку","Remove tab"))).clicked(){
                            d.off(s,p);d.natives.remove(&p);d.cfg.native.remove(&i);d.cfg.order.retain(|v|*v!=p);d.mm_settings=Page::Mattermost;
                        }
                    });
});
                });
            } else if tab == 1 {
                let mut save = false;
                let mut connect = false;
                let mut resume_background = false;
                let mut stop = false;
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
 let (logo,_)=ui.allocate_exact_size(Vec2::splat(35.),Sense::hover());icons::logo_service(ui,logo.center(),true,false);
 if new{ui.label(title(t("Новый eXpress","Add eXpress"),19.));}
 else if let Some(a)=d.cfg.accounts.iter().find(|a|a.id==p){
    let Some(w)=d.webs.get(&p) else{return};
    ui.vertical(|ui|{ui.set_max_width((ui.available_width()-145.).max(90.));ui.add(Label::new(title(&a.name,18.)).truncate());ui.label(small(if w.phase==Phase::Ready{w.phase.label(language.0)}else if w.loaded{t("Страница загружена","Page loaded")}else{w.phase.label(language.0)}));});
    if ui.add(primary(t("Открыть","Open"))).clicked(){switch=Some(p)}
    let menu=tool(ui,"ellipsis",t("Ещё","More"),33.);
    Popup::menu(&menu).show(|ui|{
      ui.set_width(215.);
      if kit::command(ui,"refresh-cw",if w.active(){t("Переподключить","Reconnect")}else{t("Включить","Enable")},false,false).clicked(){connect=true;ui.close()}
      if (w.active()||a.enabled)&& kit::command(ui,"cloud-off",t("Отключить","Disable"),false,false).clicked(){stop=true;ui.close()}
      if w.active()&&kit::command(ui,"panels-top-left",if d.detached.contains(&p){t("Объединить","Merge")}else{t("В отдельное окно","Detach")},false,false).clicked(){pop=Some(p);ui.close()}
    });
 }
});
if !new {
    ui.separator();
    kit::section(ui,t("Подключение","Connection"));
}
if !new && let Some(problem)=d.webs.get(&p).and_then(|w|w.warning) {
    ui.colored_label(bad_color(),problem.hint(language.0));
    if ui.button(t("Повторить подключение","Reconnect")).clicked(){connect=true;}
}
if new{ui.label(small(t("Откроется веб-клиент eXpress. Сервер организации, логин и пароль укажите на странице входа.","Enter your organization’s server and credentials on the eXpress sign-in page.")));}
else{ui.label(small(t("Для изменения названия или доверенных сайтов нажмите «Сохранить».","Save changes to the name or trusted sites.")));}
ui.label(small(t("Название вкладки","Tab name")));
 let name=ui.add(TextEdit::singleline(&mut edit.name).id_salt(("web_name",p)).hint_text(if new{t("Автоматически","Automatic")}else{"eXpress"}).char_limit(32).desired_width(f32::INFINITY).margin(8));
 qa_rect(ui,s,"qa_instance_name",name.rect);
 ui.collapsing(t("Доверенные сайты SSO и SmartApps","Trusted SSO and SmartApps sites"),|ui|{
 ui.label(small(t(desktop_text!("Доверие к сертификатам eXpress задают Windows и политика браузера.","Доверие к сертификатам eXpress задают macOS и политика браузера."),desktop_text!("eXpress uses Windows and browser trust.","eXpress uses macOS and browser trust."))));
ui.label(small(t("Точные HTTPS-адреса через пробел. Добавляйте только проверенные сайты.","Enter trusted HTTPS origins separated by spaces.")));
 ui.add(TextEdit::multiline(&mut edit.trusted).id_salt(("web_trusted",p)).hint_text("https://sso.example.org").desired_width(f32::INFINITY).desired_rows(2).char_limit(2048));});
 if !new && !d.lab && edit.url!=express::HOME { ui.label(small(t("Используется ранее настроенный веб-клиент.","Using the previously configured web client."))); }
 let problem=edit.problem(d.lab,new,language);
if let Some(reason)=problem{ui.colored_label(bad_color(),reason);}
ui.horizontal_wrapped(|ui|{
let b=ui.add_enabled(problem.is_none(),primary(if new{t("Добавить и открыть","Add and open")}else{t("Сохранить","Save")}));qa_rect(ui,s,"qa_save_instance",b.rect);save=b.clicked();
if new&&ui.add(button(t("Отмена","Cancel"))).clicked(){stop=true}
if !new && ui.link(t("Сбросить поля","Reset fields")).clicked()&&let Some(a)=d.cfg.accounts.iter().find(|a|a.id==p){*edit=a.clone()}
 });
 ui.separator();
 let a=if new{edit}else if let Some(a)=d.cfg.accounts.iter_mut().find(|a|a.id==p){a}else{return};
kit::section(ui,t("Запуск и фон","Startup and background"));
 kit::toggle(ui,&mut a.auto,t("Запускать с MatterFlow","Start with MatterFlow"));
 let mut consent=a.consent&&a.background;
 if kit::toggle(ui,&mut consent,t("Получать уведомления в фоне","Receive notifications in background")).changed(){a.background=consent;a.consent=consent;resume_background=consent && !new;if consent&&d.webs.get(&p).is_some_and(|w|w.active()){a.enabled=true}}
kit::section(ui,t("Уведомления","Notifications"));
 kit::toggle(ui,&mut a.notify,t(desktop_text!("Уведомления Windows","Уведомления macOS"),desktop_text!("Windows notifications","macOS notifications")));
 if new{return}
 let Some(w)=d.webs.get_mut(&p)else{return};
 if a.notify {
    let hint = if !w.active() {
        t("Откройте вкладку eXpress, чтобы проверить вход и разрешения.","Open the eXpress tab to check sign-in and permissions.")
    } else if matches!(w.phase, Phase::Expired | Phase::Login) {
        t("Завершите вход в eXpress.","Finish signing in to eXpress.")
    } else if w.loaded && !w.hosted_notifications {
        t("В этой сессии WebKit уведомления недоступны.","Notifications are unavailable in this WebKit session.")
    } else if w.permission_error {
        t("Не удалось проверить разрешения сайта.","Could not verify site permissions.")
    } else if !w.permission_checked {
        t("Проверяем разрешения сайта…","Checking site permissions…")
    } else if w.decisions[0] != Some(true) {
        if w.decisions[0]==Some(false) {
            t("Сайту запрещено показывать уведомления.","Site notifications are blocked.")
        } else {
            t("Для баннеров нужно разрешение сайта.","Site permission is required for banners.")
        }
    } else if !consent {
        t("Фоновый режим выключен. Для уведомлений держите вкладку открытой.","Background mode is off. Keep the tab open to receive notifications.")
    } else if !a.auto {
        t("После запуска MatterFlow один раз откройте эту вкладку.","Open this tab once after starting MatterFlow.")
    } else {
        t("Баннеры разрешены и в фоне. Включите их также в самом eXpress.","Background banners are allowed. Enable them in eXpress too.")
    };
    ui.label(small(hint));
    if w.loaded && w.hosted_notifications && w.permission_checked && w.decisions[0]!=Some(true)
        && w.permission().is_none() && ui.add(button(t("Разрешить уведомления сайта","Allow site notifications"))).clicked() {
        w.change_permission(0,Some(true));
    }
}
 ui.label(small(t("Системный звук","System sound")));
 ui.horizontal_wrapped(|ui|{for(i,label)in [t("Обычный","Default"),t("Сигнал","Chime"),t("Без звука","Silent")].into_iter().enumerate(){ui.selectable_value(&mut a.sound,i,label);}});
 ui.label(small(t("Звуки сайта и звонки настраиваются в eXpress.","Manage call and site audio in eXpress.")));
ui.separator();
kit::section(ui,t("Оформление и разрешения","Appearance and permissions"));
 ui.horizontal_wrapped(|ui|{
 ui.label(t("Масштаб","Zoom"));ui.add(Slider::new(&mut a.zoom,50..=200).step_by(5.).suffix("%"));
 if ui.add(button(t("Сбросить","Reset"))).clicked(){a.zoom=100}
 });
 ui.collapsing(t("Разрешения сайта","Site permissions"),|ui|{
 if !w.active(){ui.label(small(t("Откройте сервис для изменения разрешений.","Open service to manage permissions.")));return}
 for(i,name)in[t("Уведомления","Notifications"),t("Камера","Camera"),t("Микрофон","Microphone"),t("Буфер обмена","Clipboard"),t("Местоположение","Location")].iter().enumerate(){
 if cfg!(target_os="macos") && i>=3{ui.label(small(format!("{} · WebKit / macOS",name)));continue;}
 ui.push_id(i,|ui|{ui.horizontal_wrapped(|ui|{
 ui.label(*name);
 for(option,label)in[(Some(true),t("Разрешить","Allow")),(Some(false),t("Запретить","Block")),(None,t("Спросить снова","Ask again"))]{
 if ui.selectable_label(w.decisions[i]==option,label).clicked(){w.change_permission(i,option)}
 }
 });});}
 if w.permission_error{ui.colored_label(bad_color(),t("Не удалось получить или изменить разрешения. Проверьте политики организации.","Permission error. Check organization policy."));}
 });
ui.label(small(t("Загрузка страницы не подтверждает вход. Проверьте профиль в eXpress.","Page load does not confirm sign-in. Check your profile in eXpress.")));
 let diag=ui.collapsing(t("Диагностика уведомлений","Notification diagnostics"),|ui|{
 let permission=match w.decisions[0]{Some(true)=>t("разрешены","allowed"),Some(false)=>t("запрещены","blocked"),None if w.permission_checked=>t("по запросу","ask"),None=>t("неизвестно","unknown")};
 let state=if w.shown{t("открыт","visible")}else if w.active()&&a.background&&a.consent{t("в фоне","background")}else{t("скрыт или выключен","hidden or off")};
 let data=format!("{} · {}\n{} · {}\n{}\n{} · {}\n{}   {} / {} / {} / {} / {}\n{}",
 w.phase.label(language.0),state,t("Разрешения сайта","Site permissions"),permission,
 self.desktop.diagnostics(language,&d.cfg.private,d.cfg.locked_mode,d.cfg.preview_mode),
 t("Видимость по данным сайта","Document visible"),match w.site_visible{Some(true)=>t("да","yes"),Some(false)=>t("нет","no"),None=>"—"},
 t(desktop_text!("Получено / в очередь / принято Windows / показано / нажато","Получено / в очередь / принято macOS / доставлено / нажато"),desktop_text!("Received / queued / accepted / shown / clicked","Received / queued / accepted / delivered / clicked")),w.received,w.queued,w.accepted,w.displayed,w.clicked,t("С начала сеанса MatterFlow","Since MatterFlow started"));
let last=w.last_notice.map_or_else(||"—".to_string(),|(at,n)|format!("{} {} · {}",chats::stamp(at,true),chats::stamp(at,false),[t("получено","received"),t("в очереди","queued"),t(desktop_text!("передано Windows","передано macOS"),"accepted"),t(desktop_text!("показано","доставлено"),desktop_text!("shown","delivered")),t("нажато","clicked")][n]));
let data=format!("{} · {last}\n{data}",t("Последнее событие","Latest event"));
ui.label(small(&data));
ui.collapsing(t("Подробности","Details"),|ui|ui.label(small(w.stats())));
let data=format!("{data}\n{}",w.stats());
 ui.label(small(t(desktop_text!("Проверьте расписание и звук в eXpress, уведомления чата и режим «Не беспокоить» Windows. Для проверки откройте другую вкладку. События Service Worker могут быть недоступны.","Проверьте расписание и звук в eXpress, уведомления чата и режим «Не беспокоить» macOS. Для проверки откройте другую вкладку. События Service Worker могут быть недоступны."),desktop_text!("Check eXpress schedules, chat mutes and Windows Do Not Disturb. Switch tabs to test. Service worker alerts may be unavailable.","Check eXpress schedules, chat mutes and macOS Do Not Disturb. Switch tabs to test. Service worker alerts may be unavailable."))));
 if ui.add(button(t("Копировать без личных данных","Copy anonymous diagnostics"))).clicked(){ctx.copy_text(data)}
 });
 qa_rect(ui,s,"qa_diag",diag.header_response.rect);
ui.collapsing(t("Выход и данные","Sign out and data"),|ui|{
 ui.label(small(format!("{}  ·  {}",t("Веб-окна","Web windows"),w.windows())));
 ui.label(small(t("Для выхода используйте меню профиля в eXpress. Затем можно очистить данные сайта на этом ПК.","Sign out in the eXpress profile menu before clearing local site data.")));
 ui.horizontal_wrapped(|ui|{
 if ui.add_enabled(w.phase!=Phase::Clearing,button(t("Очистить данные","Clear data"))).clicked(){d.confirm=Some(Confirm::Web(p))}
 if ui.add(button(t("Удалить сервис","Remove service"))).clicked(){d.confirm=Some(Confirm::Remove(p))}
 });
});
 });
                    if resume_background && !stop && !connect { d.resume_background(ctx,p); }
                    if save || connect {
                        let mut input = d.edit.clone().unwrap();
                        let url = express::canonical(input.url.trim(), d.lab);
                        if let Some(reason)=input.problem(d.lab,d.adding,language) {
                                    d.error=Some(reason)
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
                                let Some(a) = d.cfg.accounts.iter_mut().find(|a| a.id == p) else{return};
                                input.url = url.unwrap();
                                let reload = a.url != input.url || a.trusted != input.trusted;
                                a.name = input.name.trim().into();
                                a.url = input.url;
                                a.trusted = input.trusted;
                                let Some(w) = d.webs.get_mut(&p) else{return};
                                w.title = a.name.clone();
                                #[cfg(windows)]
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
                        d.adding = false;d.details=false;
                    }
                }
}
});
});
            } else if tab == 7 {
                let signed=!jira::accounts(d,s).is_empty();
                card().show(ui,|ui|{
                    ad::settings(ui,d,s,language);
                    if !signed && ui.add(primary(t("К аккаунтам Mattermost","Go to Mattermost accounts"))).clicked(){d.details=false;d.settings_section=0;}
                });
            } else if tab == 6 {
                let opts = jira::accounts(d, s);
                card().show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    let signed=!opts.is_empty();
                    d.jira.settings(ui,s,&mut d.cfg.jira,opts,language);
                    if !signed && ui.add(primary(t("К аккаунтам Mattermost","Go to Mattermost accounts"))).clicked(){d.details=false;d.settings_section=0;}
                });
                if !d.cfg.jira.base.is_empty(){
                    ui.add_space(6.);
                    card().show(ui,|ui|jira::preferences(ui,&mut d.cfg));
                }
            } else if tab == 2 {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    kit::section(ui, t("Окно и запуск", "Window and startup"));
                    self.desktop.general(ui, language, s.isolated);
                    kit::section(ui, t("Оформление и язык", "Appearance and language"));
                    motion::setting(ui, language, &mut d.cfg.animations);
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
                    graphite::picker(ui,s,language,&mut self.light,&mut d.cfg.graphite,&mut d.cfg.graphite_tone);
                    if ui.add(button(t("English", "Русский"))).clicked() {
                        self.lang.0 = !self.lang.0
                    }
                    kit::section(ui, t("Сочетания клавиш", "Keyboard shortcuts"));
                    kit::toggle(
                        ui,
                        &mut d.cfg.shortcuts,
                        t(desktop_text!("Переключать по Ctrl+1…9","Переключать по ⌘1…9"), desktop_text!("Switch with Ctrl+1…9","Switch with ⌘1…9")),
                    );
                    protocol::settings(ui, language, Some(s));
                });
            } else if tab == 4 {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(title(
                        concat!("MatterFlow ", env!("MF_VERSION")),
                        19.,
                    ));
                    self.upgrade.controls(ui, self.lang, s);
                    settings::contact(ui, self.lang);
                });
            } else if tab == 5 {
                card().show(ui, |ui| {
                    kit::section(ui, t("Удобства", "Convenience"));
                    kit::setting(
                        ui,
                        "messages-square",
                        t(
                            "Классический вид без пузырьков",
                            "Classic view without bubbles",
                        ),
                        "",
                        &mut d.cfg.classic,
                    );
                    kit::setting(
                        ui,
                        "quote",
                        t("Ссылки на сообщения как цитаты", "Message links as quotes"),
                        "",
                        &mut d.cfg.link_cards,
                    );
                    kit::setting(
                        ui,
                        "image",
                        t(
                            "Масштабировать фото колёсиком",
                            "Zoom photos with the mouse wheel",
                        ),
                        t(
                            "Без Ctrl. Для перелистывания используйте стрелки",
                            "Without Ctrl. Use the arrow keys to browse",
                        ),
                        &mut d.cfg.wheel_zoom,
                    );
                    ui.label(small(t(
                        "Войдите в Mattermost, чтобы настроить папки, ответы и реакции.",
                        "Sign in to Mattermost for folders, replies and reactions.",
                    )));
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
                    super::notify::overrides(ui,language,&mut d.cfg.signals,&s.chat);
 super::notify::group(ui,"locked","lock",t("Экран блокировки", "Lock screen"),"",|ui| {
                        self.desktop.alert_settings(
                            ui,
                            language,
                            &mut d.cfg,
                            &d.webs,
                            s.chat.online,
                            true,
                        );
                    });
                    self.desktop.alert_reset(ui,language,&mut d.cfg);
                });
            }

            if let Some(e) = d.error {
                ui.colored_label(bad_color(), e);
            }
            if let Some(e) = s.error {
                ui.colored_label(bad_color(), self.lang.error(e));
            }
            });
        };
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()).inner_margin(20))
            .show(ctx, |ui| {
                let w=ui.available_width();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x=0.;
                ui.add_space(((w - 880.) / 2.).max(0.));
                    ui.vertical(|ui|{ui.spacing_mut().item_spacing.x=8.;draw(ui)});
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
                Confirm::Logout(_)=>t("Завершить сеанс Mattermost и удалить сохранённый вход?","Sign out of Mattermost and remove the saved sign-in?").into(),
                Confirm::Erase(_)=>t("Забыть локальный вход Mattermost в выбранном слоте? Черновики в памяти будут потеряны. Серверный сеанс сохранится.","Remove this local sign-in and drafts? The server session stays active.").into()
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
                                d.drafts.remove(&p);
                                d.details = false;
                                d.settings_section = 0;
                                d.edit = None;
                                d.adding = false;
                                d.settings = Page::Mattermost;
                                d.return_to = d.fallback();
                            }
                            Some(Confirm::Logout(p)) => {
                                if let Some(v) = d.controller_mut(s, p) {
                                    v.logout(None)
                                }
                                d.select(ctx, s, p);
                            }
                            Some(Confirm::Erase(p)) => {
                                if let Some(slot) =
                                    d.controller(s, p).map(|v| format!("{}-", v.slot))
                                {
                                    d.cfg.sharing.retain(|v| !v.starts_with(&slot));
                                    d.cfg.quick.retain(|k, _| !k.starts_with(&slot));
                                    d.cfg.wallpapers.retain(|k, _| !k.starts_with(&slot));
                                    d.cfg.local_overlays.retain(|k, _| !k.starts_with(&slot));
                                }
                                if let Some(v) = d.controller_mut(s, p) {
                                    v.erase_local();
                                }
                                d.off(s, p);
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
    fn express27_activity_survives_a_zero_dom_counter() {
        for n in [None, Some(0)] {
            assert_eq!(express_badge(n, true).as_deref(), Some("•"));
            assert_eq!(express_badge(n, false), None);
        }
        assert_eq!(express_badge(Some(3), true).as_deref(), Some("3"));
    }
    #[test]
    fn macos_detached_access_failure_returns_to_tab() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let d = &mut app.dock;
        let p = Page::Express;
        d.initialized = true;
        d.page = Page::Mattermost;
        d.detached.insert(p);
        d.webs.get_mut(&p).unwrap().stop(Phase::Access(express::AccessProblem::Certificate));
        d.update(&ctx, &mut app.state, &mut app.desktop);
        let _ = ctx.run(Default::default(), |ctx| {
            d.apply_visibility(ctx, &mut app.state, &mut app.desktop)
        });
        assert_eq!(d.page, p);
        assert!(matches!(d.webs[&p].phase, Phase::Access(_)));
        assert!(!d.detached.contains(&p) && !d.cfg.floats.contains(&p));
    }
    #[test]
    fn native_relaunch_retains_geometry_order_and_scoped_reactions() {
        let normalize = matterflow::api::normalize;
        let key = |base: &str, who: &str| {
            crate::controller::conversation::scope(&normalize(base).unwrap(), who)
        };
        let alice = key("https://Chat.example.org/", "a");
        assert_eq!(alice, key("https://chat.example.org", "a"));
        assert_ne!(alice, key("https://chat.example.org/mm", "a"));
        let mut v = Controller::new(Default::default(), false);
        v.isolated = true;
        v.slot = 2;
        v.chat.dm_scope = alice.clone();
        let mut d = Services::new(Prefs::default(), true);
        let mut a = Account::fresh(true);
        a.name = "Lab 12".into();
        let x = d.add(a).unwrap();
        d.cfg.native.insert(
            1,
            NativePrefs {
                auto: false,
                ..Default::default()
            },
        );
        d.cfg.order = vec![x, Page::Native(1), Page::Mattermost, Page::Express];
        d.cfg.details_width = 362.;
        d.cfg.thread_width = 428.;
        d.cfg.sharing.insert(format!("2-{alice}"));
        d.cfg.sync_quick(&mut v);
        v.chat.quick.toggle("heart".into());
        d.cfg.sync_quick(&mut v);
        let mut d = Services::new(
            serde_json::from_slice(&serde_json::to_vec(&d.cfg).unwrap()).unwrap(),
            true,
        );
        d.restore_accounts(&Context::default(), &v);
        assert_eq!(
            d.cfg.order,
            vec![x, Page::Native(1), Page::Mattermost, Page::Express]
        );
        assert_eq!(d.label(x), "Lab 12");
        assert_eq!((d.cfg.details_width, d.cfg.thread_width), (362., 428.));
        let mut other = Controller::new(Default::default(), false);
        other.slot = 2;
        other.chat.dm_scope = key("https://chat.example.org/", "b");
        assert_ne!(v.serial_session, other.serial_session);
        d.cfg.sync_quick(&mut other);
        assert!(other.chat.quick.favorites.is_empty());
        assert!(
            !d.cfg
                .sharing
                .contains(&format!("2-{}", other.chat.dm_scope))
        );
        v.chat.quick = Default::default();
        d.cfg.sync_quick(&mut v);
        assert_eq!(v.chat.quick.favorites, ["heart"]);
    }
    #[test]
    fn events22_add_second_web_with_defaults(){
        let mut d=Services::new(Prefs::default(),true);
        let mut a=Account::fresh(true);
        assert!(a.problem(true,true,Lang(false)).is_none());
        assert!(a.problem(true,false,Lang(false)).is_some());
        let id=d.add(a.clone()).unwrap();
        assert_eq!(d.cfg.accounts[1].name,"eXpress 2");
        assert_ne!(d.webs[&id].instance,d.webs[&Page::Express].instance);
        let mut restored=Services::new(serde_json::from_slice(&serde_json::to_vec(&d.cfg).unwrap()).unwrap(),true);
        assert_eq!(restored.cfg.accounts[1].id,id);
        assert_eq!(restored.next_express_name(),"eXpress 3");
        restored.cfg.accounts[0].name="express 3".into();
        assert_eq!(restored.next_express_name(),"eXpress 4");
        a.trusted="https://example.org/path".into();
        assert!(a.problem(true,true,Lang(false)).unwrap().contains("сайты"));
        assert!(d.add(a.clone()).is_none());
        a.trusted.clear();a.url="http://example.org".into();
        assert!(a.problem(false,true,Lang(false)).unwrap().contains("HTTPS"));
        a.url=express::HOME.into();
        assert!(a.problem(false,true,Lang(false)).is_none());
    }
    #[test]
    fn same_site_separate_identity_order_and_consent() {
        let mut d = Services::new(Prefs::default(), true);
        let mut a = Account::fresh(true);
        let mut invalid=a.clone();
        invalid.url.clear();
        assert!(d.add(invalid).is_none());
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
        assert!(!cfg.wheel_zoom);
        cfg.wheel_zoom = true;
        cfg.link_cards = false;
        cfg.list_width = 319.5;
        cfg.names = 0;
        cfg.classic = true;
        cfg.text_size = 19;
        cfg.transliterate = true;
        cfg.name_rules.force = true;
        let again = Services::new(
            serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap(),
            true,
        );
        assert_eq!(again.cfg.names, 0);
        assert!(again.cfg.chat_setup.contains("scope_a") && again.cfg.flat_dms.contains("scope_a"));
        assert!(again.cfg.wheel_zoom);
        assert!(!again.cfg.chat_setup.contains("scope_b") && !again.cfg.link_cards);
        assert_eq!(again.cfg.list_width, 319.5);
        assert_eq!(again.cfg.text_size, 19);
        assert!(again.cfg.classic && again.cfg.transliterate && again.cfg.name_rules.force);
        let blank: Prefs = serde_json::from_str("{}").unwrap();
        assert!(blank.name_rules.force);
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

#[cfg(test)]
#[path = "connections_qa.rs"]
mod connections_qa;
