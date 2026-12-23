use super::*;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NativePrefs {
    pub name: String,
    pub enabled: bool,
    pub auto: bool,
    pub background: bool,
    pub notify: bool,
    pub rect: Option<[f32; 4]>,
    pub max: bool,
}
impl Default for NativePrefs {
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: true,
            auto: true,
            background: true,
            notify: true,
            rect: None,
            max: false,
        }
    }
}

pub(crate) struct Native {
    pub state: Controller,
    pub started: bool,
    pub focused: bool,
    pub(super) initial: bool,
    viewer: Option<viewer::Viewer>,
    layout: feed::LayoutCache,
    thread_layout: feed::LayoutCache,
    nav: nav::State,
    settings_page: usize,
    focus: bool,
    pub(in crate::ui) media: media::Media,
    pub(super) wall: wallpaper::Cache,
    uploads: uploads::Uploads,
    data: egui::util::IdTypeMap,
    epoch: u64,
}
impl Native {
    fn new(ctx: &Context, primary: &Controller, slot: u8, cfg: &NativePrefs) -> Self {
        let mut state = Controller::with_runtime(ctx.clone(), false, primary.rt.clone());
        state.isolated = primary.isolated;
        state.slot = slot;
        state.foreground = false;
        let started = cfg.enabled && cfg.auto;
        if started && cfg.background {
            state.restore()
        } else {
            state.paused = true
        }
        Self {
            state,
            started,
            focused: false,
            initial: true,
            viewer: None,
            layout: Default::default(),
            thread_layout: Default::default(),
            nav: Default::default(),
            settings_page: 0,
            focus: true,
            media: Default::default(),
            wall: Default::default(),
            uploads: Default::default(),
            data: Default::default(),
            epoch: 0,
        }
    }
    fn exchange(&mut self, app: &mut App, ctx: &Context) {
        use std::mem::swap;
        swap(&mut self.state, &mut app.state);
        swap(&mut self.viewer, &mut app.viewer);
        swap(&mut self.layout, &mut app.layout);
        swap(&mut self.thread_layout, &mut app.thread_layout);
        swap(&mut self.nav, &mut app.nav);
        swap(&mut self.settings_page, &mut app.settings_page);
        swap(&mut self.focus, &mut app.focus);
        swap(&mut self.media, &mut app.media);
        swap(&mut self.uploads, &mut app.uploads);
        swap(&mut self.wall, &mut app.wall);
        swap(&mut self.initial, &mut app.dock.mm_initial);
        swap(&mut self.focused, &mut app.dock.mm_focused);
        ctx.data_mut(|d| swap(&mut self.data, d));
    }
}
impl Services {
    pub(crate) fn restore_accounts(&mut self, ctx: &Context, primary: &Controller) {
        let first = primary.slot;
        self.cfg.native.retain(|i, _| *i < 8 && *i != first);
        self.cfg
            .order
            .retain(|p| !matches!(p,Page::Native(i) if !self.cfg.native.contains_key(i)));
        self.detached.retain(|p| self.cfg.order.contains(p));
        if !self.cfg.order.contains(&self.page) {
            self.page = Page::Mattermost;
        }
        for (&slot, cfg) in &self.cfg.native {
            self.natives.insert(
                Page::Native(slot),
                Box::new(Native::new(ctx, primary, slot, cfg)),
            );
        }
    }
    pub fn native_settings(&mut self, slot: u8) {
        self.settings_section = 0;
        self.mm_settings = if self.cfg.native.contains_key(&slot) {
            Page::Native(slot)
        } else {
            Page::Mattermost
        };
    }
    pub fn add_native(&mut self, ctx: &Context, primary: &Controller, slot: u8) -> Option<Page> {
        if slot >= 8 || slot == primary.slot || self.cfg.native.contains_key(&slot) {
            return None;
        }
        let p = Page::Native(slot);
        let mut a = NativePrefs::default();
        for suffix in ['Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И'] {
            let name = format!("Mattermost {suffix}");
            if self.cfg.native.values().all(|v| v.name != name) {
                a.name = name;
                break;
            }
        }
        let n = Native::new(ctx, primary, slot, &a);
        self.cfg.native.insert(slot, a);
        self.cfg.order.push(p);
        self.natives.insert(p, Box::new(n));
        self.mm_settings = p;
        Some(p)
    }
    pub fn controller<'a>(&'a self, primary: &'a Controller, p: Page) -> Option<&'a Controller> {
        if p == Page::Mattermost {
            Some(primary)
        } else {
            self.natives.get(&p).map(|a| &a.state)
        }
    }
    pub fn controller_mut<'a>(
        &'a mut self,
        primary: &'a mut Controller,
        p: Page,
    ) -> Option<&'a mut Controller> {
        if p == Page::Mattermost {
            Some(primary)
        } else {
            self.natives.get_mut(&p).map(|a| &mut a.state)
        }
    }
    pub fn label(&self, p: Page) -> String {
        let base = if p.web() { "eXpress" } else { "Mattermost" };
        let label = self.name(p).trim();
        if label.is_empty()
            || label.chars().count() > 64
            || !label
                .chars()
                .all(|c| c.is_alphanumeric() || " -_()·".contains(c))
        {
            return base.into();
        }
        label.to_owned()
    }
    pub fn tabs(&self, primary: &Controller) -> Vec<Page> {
        self.cfg
            .order
            .iter()
            .copied()
            .filter(|p| {
                if self.page == *p || self.detached.contains(p) {
                    return true;
                }
                match p {
                    Page::Mattermost => {
                        self.cfg.mm
                            && (primary.api.is_some()
                                || primary.form.saved
                                || primary.form.busy
                                || self.cfg.native.is_empty()
                                    && !self.cfg.accounts.iter().any(|a| a.enabled))
                    }
                    Page::Native(i) => {
                        self.cfg.native.get(i).is_some_and(|a| a.enabled)
                            && self.natives.get(p).is_some_and(|n| {
                                n.state.api.is_some()
                                    || n.state.form.busy
                                    || n.state.form.saved
                                    || !n.started
                            })
                    }
                    _ => {
                        self.webs.get(p).is_some_and(|w| w.active())
                            || self.cfg.accounts.iter().any(|a| a.id == *p && a.enabled)
                    }
                }
            })
            .collect()
    }
    pub fn notify(&self, p: Page) -> bool {
        match p {
            Page::Native(i) => self
                .cfg
                .native
                .get(&i)
                .is_some_and(|a| a.enabled && a.notify),
            Page::Mattermost => self.cfg.mm_notify && self.cfg.mm,
            _ => false,
        }
    }
    pub fn count(s: &Controller) -> i64 {
        if s.paused || s.api.is_none() {
            0
        } else {
            s.chat
                .channels
                .iter()
                .map(|ch| s.chat.unread_count(ch))
                .fold(0_i64, i64::saturating_add)
        }
    }
    pub(super) fn off(&mut self, s: &mut Controller, p: Page) -> bool {
        if !self
            .controller_mut(s, p)
            .is_some_and(Controller::suspend_native)
        {
            return false;
        }
        if let Page::Native(i) = p {
            self.cfg.native.get_mut(&i).unwrap().enabled = false;
            self.natives.get_mut(&p).unwrap().started = false;
        } else {
            self.cfg.mm = false;
            self.mm_started = false;
        }
        self.detached.remove(&p);
        if self.page == p {
            self.page = self.fallback()
        }
        if self.return_to == p {
            self.return_to = self.fallback()
        }
        true
    }
    pub(crate) fn pump_native(&mut self, ctx: &Context, primary: &mut Controller, hidden: bool) {
        let front = !hidden && ctx.input(|i| i.focused && i.viewport().minimized != Some(true));
        for (&p, n) in &mut self.natives {
            let Page::Native(i) = p else { continue };
            let Some(a) = self.cfg.native.get(&i) else { continue };
            let detached = self.detached.contains(&p);
            let configuring=self.page==Page::Settings && front && match self.settings_section {
                0=>self.mm_settings==p, 7=>self.cfg.ad.slot==i, _=>false,
            };
            let visible = detached || configuring
                || self.page == p && !hidden && ctx.input(|i| i.viewport().minimized != Some(true));
            let s = &mut n.state;
            s.foreground = if detached {
                n.focused
            } else {
                self.page == p && front
            };
            if n.started && !a.background && !visible && !s.paused {
                s.suspend_native();
            } else if n.started && a.enabled && s.paused && (visible || a.background) {
                s.resume_native()
            }
            s.set_receipt_sharing(
                self.cfg
                    .sharing
                    .contains(&format!("{}-{}", s.slot, s.chat.dm_scope)),
            );
            s.tick();
            self.cfg.sync_quick(s);
            if n.epoch != s.serial_session {
                n.data = Default::default();
                n.nav = Default::default();
                n.viewer = None;
                n.media = Default::default();
                n.uploads = Default::default();
                n.wall = Default::default();
                n.layout = Default::default();
                n.thread_layout = Default::default();
                n.epoch = s.serial_session;
            }
            if !s.paused {
                n.media.poll(ctx, s)
            }
            if !visible || s.paused || s.api.is_none() || s.chat.extra.viewer.is_some() {
                n.media.poster = None;n.media.movie = None
            }
            if s.paused || s.api.is_none() || s.chat.extra.viewer.is_none() {
                n.viewer = None
            }
            if !s.chat.dm_scope.is_empty() {
                s.set_inline_dm(self.cfg.inline_for(&s.chat.dm_scope));
            }
        }
        primary.set_receipt_sharing(
            self.cfg
                .sharing
                .contains(&format!("{}-{}", primary.slot, primary.chat.dm_scope)),
        );
    }
}
impl App {
    pub(crate) fn render_account(&mut self, ctx: &Context, page: Page, detached: bool) {
        let mut n = self.dock.natives.remove(&page);
        if let Some(n) = &mut n {
            n.exchange(self, ctx)
        } else if page != Page::Mattermost {
            return;
        }
        let ex = &self.state.chat.extra;
        let (mode, local, full) = name_policy(
            &ex.cfg,
            ex.pref("display_settings", "name_format"),
            self.dock.cfg.names,
            self.dock.cfg.transliterate,
        );
        display_names_with_force((mode, local, full), self.dock.cfg.force_transliteration);
        if detached {
            self.detached_mm(ctx, page)
        } else {
            self.native_panel(ctx)
        }
        if let Some(mut n) = n {
            n.exchange(self, ctx);
            self.dock.natives.insert(page, n);
        }
    }
}
