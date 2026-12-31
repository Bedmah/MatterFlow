thread_local! {static IS_LIGHT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
use crate::controller::{Controller, Delivery, Panel};
use eframe::egui::{self, *};
use matterflow::{api::Error, model::*};
use std::time::Duration;
mod spell;
mod shaping;
mod auth;
mod icons;
mod inbox;
mod kit;
mod ktalk;
pub mod protocol;
mod settings;
mod status;
mod tray;
pub(crate) mod transfer;
pub(crate) mod relay;
mod upgrade;
use crate::controller::planner::{self, Shelf};
use icons::{mark, tool};
mod chats;
mod choices;
mod desktop;
mod geometry;
pub(crate) use desktop::initial_size;
mod banner;
mod support;
thread_local! {static IN_TRAY:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
#[allow(dead_code)]
pub fn in_tray() -> bool {
    IN_TRAY.get()
}
mod discussions;
mod editor;
pub mod express;
mod feed;
mod split;
mod peek;
mod forward;
mod invite;
mod lookup;
mod media;
mod motion;
mod travel;
mod nav;
mod notify;
mod panel;
mod paste;
mod wayland;
pub(crate) use wayland::{prepare as prepare_wayland, pump_wayland_output};
mod uploads;
mod wallpaper;
mod graphite;
use graphite::button_color;
pub use paste::{Pasted, clipboard_sequence, request as paste_request, read_paste};
mod playback;
mod popup;
mod rich;
mod jira;
mod ad;
pub mod services;
mod video;
mod video_stream;
mod viewer;

fn bg_color() -> Color32 {
    if graphite::active(){return graphite::rgb(0x121212);}
    if IS_LIGHT.get() {
        Color32::from_rgb(246, 248, 252)
    } else {
        Color32::from_rgb(18, 24, 35)
    }
}
fn surface_color() -> Color32 {
    if graphite::active(){return graphite::rgb(0x181818);}
    if IS_LIGHT.get() {
        Color32::from_rgb(255, 255, 255)
    } else {
        Color32::from_rgb(26, 34, 48)
    }
}
fn rail_color() -> Color32 {
    if graphite::active(){return graphite::rgb(0x121212);}
    if IS_LIGHT.get() {
        Color32::from_rgb(231, 238, 249)
    } else {
        Color32::from_rgb(13, 19, 30)
    }
}
fn line_color() -> Color32 {
    if graphite::active(){return graphite::rgb(0x39393b);}
    if IS_LIGHT.get() {
        Color32::from_rgb(214, 224, 237)
    } else {
        Color32::from_rgb(43, 54, 67)
    }
}
fn field_color() -> Color32 {
    if graphite::active(){return graphite::rgb(0x252526);}
    if IS_LIGHT.get() {
        Color32::from_rgb(235, 241, 248)
    } else {
        Color32::from_rgb(36, 45, 58)
    }
}
fn txt_color() -> Color32 {
    if graphite::active(){return graphite::rgb(0xf5f5f5);}
    if IS_LIGHT.get() {
        Color32::from_rgb(27, 42, 61)
    } else {
        Color32::from_rgb(236, 241, 248)
    }
}
fn dim_color() -> Color32 {
    if graphite::active(){return graphite::rgb(0xaeaeaf);}
    if IS_LIGHT.get() {
        Color32::from_rgb(72, 93, 118)
    } else {
        Color32::from_rgb(165, 181, 202)
    }
}
fn acc_color() -> Color32 {
    if let Some(i)=graphite::current(){return graphite::link(i)}
    if IS_LIGHT.get() {
        Color32::from_rgb(9, 83, 156)
    } else {
        Color32::from_rgb(124, 188, 255)
    }
}
const BLUE: Color32 = Color32::from_rgb(38, 104, 210);
fn selected_color() -> Color32 {
    if let Some(i)=graphite::current(){return graphite::tinted(i,false)}
    if IS_LIGHT.get() {
        Color32::from_rgb(207, 228, 254)
    } else {
        Color32::from_rgb(37, 67, 110)
    }
}
fn bad_color() -> Color32 {
    if IS_LIGHT.get() {
        Color32::from_rgb(184, 48, 54)
    } else {
        Color32::from_rgb(255, 154, 149)
    }
}
fn ok_color() -> Color32 {
    if IS_LIGHT.get() {
        Color32::from_rgb(10, 110, 78)
    } else {
        Color32::from_rgb(89, 208, 169)
    }
}
#[derive(Clone, Copy, Default)]
pub struct Lang(pub bool);
impl Lang {
    fn t(self, ru: &'static str, en: &'static str) -> &'static str {
        if self.0 { en } else { ru }
    }
    fn error(self, e: Error) -> String {
        let t = |r, a| self.t(r, a);
        match e {
            Error::Policy => t(
                "Подключение запрещено локальной политикой. Попросите ИТ проверить список разрешённых серверов и настройки доверия.",
                "Local policy blocked the connection. Ask IT to check allowed servers and trust settings.",
            ),
            Error::TlsHandshake => t(
                "Не удалось согласовать TLS. Уточните у ИТ настройки сервера и нужен ли клиентский сертификат.",
                "TLS handshake failed. Ask IT to check the server settings and whether a client certificate is required.",
            ),
            Error::Certificate(issue) => {
                let (title, help) = self.certificate_message(issue, false);
                return format!("{title}. {help}");
            }
            Error::Address => t(
                "Нужен адрес HTTPS без логина, параметров и #.",
                "Enter an HTTPS URL without user info, query or fragment.",
            ),
            Error::Timeout => t(
                "Сервер не ответил вовремя. Повторите позже.",
                "Server timed out. Try again later.",
            ),
            Error::Network => t(
                "Нет соединения. Проверьте сеть, VPN и сертификат.",
                "Connection failed. Check your network, VPN or certificate.",
            ),
            Error::Protocol => t(
                "Неожиданный ответ. Проверьте адрес Mattermost.",
                "Unexpected response. Check your Mattermost URL.",
            ),
            Error::LoginSso => t(
                "Сервер отклонил вход по паролю. Проверьте данные или используйте вход через SSO, если он предусмотрен.",
                "Password sign-in was rejected. Check your credentials or use SSO if available.",
            ),
            Error::LoginLocked => t(
                "Слишком много попыток входа. Подождите или обратитесь к администратору.",
                "Too many sign-in attempts. Wait or contact your administrator.",
            ),
            Error::ClientCertificate => t(
                "Сервер требует клиентский сертификат. Уточните способ входа у администратора.",
                "A client certificate is required. Ask your administrator how to sign in.",
            ),
            Error::AccountInactive => t(
                "Учётная запись неактивна или не подтверждена. Обратитесь к администратору.",
                "Account inactive or unverified. Contact your administrator.",
            ),
            Error::ProxyIpv6 => t(
                "Для подключения через прокси используйте DNS-имя сервера вместо IPv6-адреса.",
                "Use the server DNS name instead of an IPv6 address with this proxy.",
            ),
            Error::ProxyAuth => t(
                "Прокси требует входа. Проверьте параметры прокси Linux.",
                "Proxy sign-in required. Check Linux proxy settings.",
            ),
            Error::Login => t(
                "Проверьте логин, пароль и разрешённый способ входа.",
                "Check your credentials and available sign-in methods.",
            ),
            Error::Mfa => t(
                "Введите пароль и актуальный код подтверждения.",
                "Enter your password and current verification code.",
            ),
            Error::Expired => t(
                "Сессия истекла или отозвана. Войдите снова.",
                "Session expired or revoked. Sign in again.",
            ),
            Error::Unauthorized => t(
                "Требуется авторизация. Проверьте доступ и прокси.",
                "Authorization required. Check access and proxy.",
            ),
            Error::Forbidden => t(
                "Сервер запретил эту операцию.",
                "Permission denied by the server.",
            ),
            Error::Missing => t(
                "Ресурс не найден или недоступен.",
                "Resource missing or unavailable.",
            ),
            Error::Rate(s) => {
                return format!(
                    "{} {s} {}",
                    t(
                        "Лимит запросов. Повторите через",
                        "Rate limit. Try again in"
                    ),
                    t("с.", "s.")
                );
            }
            Error::Server(code) => {
                return format!("{} · {code}", t("Ошибка сервера", "Server error"));
            }
            Error::Rejected(code) => {
                return format!("{} · HTTP {code}", t("Запрос отклонён", "Request rejected"));
            }
            Error::DraftWrite => t(
                "Черновик не сохранён. Проверьте место и права на папку данных. Скопируйте текст до выхода.",
                "Draft not saved. Check free space and data folder permissions. Copy the text before quitting.",
            ),
            Error::AttachmentCount(n) => return format!("{} {n}.", t("Выберите исходное количество файлов —", "Select the original number of files —")),
            Error::FileChanged => t(
                "Файл изменился. Верните сообщение в черновик и прикрепите файл заново.",
                "File changed. Restore the draft and attach the file again.",
            ),
            Error::Vault => t(
                "Связка ключей недоступна. Разблокируйте её и повторите попытку.",
                "Keyring unavailable. Unlock it and try again.",
            ),
            Error::LocalFile => t(
                "Выберите локальный файл или новое имя для сохранения.",
                "Choose a local file or a new destination name.",
            ),
            Error::MessageTooLong { limit, excess } => {
                return if self.0 {
                    format!("Message exceeds the {limit} character limit. Remove {excess} more.")
                } else {
                    format!("Сообщение слишком длинное. Лимит символов — {limit}, лишних — {excess}.")
                };
            }
            Error::TooLarge => t(
                "Превышен допустимый размер файла или ответа.",
                "File or response exceeds the size limit.",
            ),
            Error::Terms => t(
                "Сначала примите условия в официальном клиенте.",
                "Accept the terms in the official client first.",
            ),
        }
        .to_owned()
    }
}
fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
fn title(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(semibold(size)).color(txt_color())
}
fn small(s: impl Into<String>) -> RichText {
    RichText::new(s).size(13.).color(dim_color())
}
fn place(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn text(ui: &Ui, at: Pos2, s: &str, f: FontId, color: Color32) {
    ui.painter().text(at, Align2::LEFT_CENTER, s, f, color);
}
fn truncated(ui: &Ui, at: Pos2, s: &str, f: FontId, color: Color32, w: f32) {
    truncated_rect(ui, at, s, f, color, w);
}
fn truncated_rect(ui: &Ui, at: Pos2, s: &str, f: FontId, color: Color32, w: f32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), f, color);
    job.wrap.max_width = w.max(8.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let shaped = shaping::prepare(ui, &mut job);
    let g = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let rect = Rect::from_min_size(at - vec2(0., g.size().y * 0.5), g.size());
    ui.painter().galley(rect.min, g, color);
    shaping::paint(ui, rect.min, shaped);
    rect
}
fn button(s: &str) -> Button<'static> {
    Button::new(RichText::new(s.to_owned()).size(14.).color(acc_color()))
        .min_size(vec2(24., 28.))
        .corner_radius(8)
}
fn primary(s: &str) -> Button<'static> {
    Button::new(title(s, 15.).color(Color32::WHITE))
        .fill(button_color())
        .stroke(Stroke::NONE)
        .corner_radius(10)
}
fn theme(ctx: &Context) {
    graphite::replace(None);
    IS_LIGHT.set(false);
    let mut defs = FontDefinitions::default();
    let mut strong = defs.families[&FontFamily::Proportional].clone();
    {
        for (name,file) in [("regular","DejaVu Sans"),("bold","DejaVu Sans:style=Bold"),("indic","sans:lang=hi"),("thai","sans:lang=th"),("georgian","sans:lang=ka"),("cjk","sans:lang=ja")] {
            let Some(path)=font_path(file) else { continue };
            if let Ok(data) = std::fs::read(path) && ab_glyph::FontRef::try_from_slice(&data).is_ok() {
                defs.font_data
                    .insert(name.into(), std::sync::Arc::new(FontData::from_owned(data)));
                let list = defs.families.get_mut(&FontFamily::Proportional).unwrap();
                match name {
                    "regular" => list.insert(0, name.into()),
                    "bold" => strong.insert(0, name.into()),
                    _ => {
                        list.push(name.into());
                        strong.push(name.into())
                    }
                }
            }
        }
    }
    defs.families
        .insert(FontFamily::Name("strong".into()), strong);
    ctx.set_fonts(defs);
    palette(ctx, false)
}
fn palette(ctx: &Context, light: bool) {
    let mut v = if light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    v.window_corner_radius = 12.into();
    v.menu_corner_radius = 12.into();
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if light { 28 } else { 60 }),
    };
    v.window_stroke = Stroke::new(1_f32, line_color());
    v.widgets.inactive.corner_radius = 8.into();
    v.widgets.hovered.corner_radius = 8.into();
    v.widgets.active.corner_radius = 8.into();
    v.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, dim_color());
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, acc_color());
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, acc_color());
    v.widgets.active.weak_bg_fill = selected_color();
    v.panel_fill = bg_color();
    v.window_fill = surface_color();
    v.override_text_color = Some(txt_color());
    v.extreme_bg_color = field_color();
    v.faint_bg_color = line_color();
    v.selection.bg_fill = selected_color();
    v.selection.stroke = Stroke::new(1_f32, acc_color());
    v.hyperlink_color = acc_color();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, line_color());
    v.widgets.inactive.bg_fill = field_color();
    v.widgets.inactive.weak_bg_fill = field_color();
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = line_color();
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.expansion = 0.;
    v.widgets.active.expansion = 0.;
    v.widgets.active.bg_stroke = Stroke::new(1_f32, acc_color());
    if graphite::active(){
        v.code_bg_color=graphite::rgb(0x202020);
        v.widgets.noninteractive.bg_fill=surface_color();
        v.widgets.noninteractive.fg_stroke.color=dim_color();
        v.widgets.hovered.bg_fill=graphite::rgb(0x303030);
        v.widgets.active.bg_fill=selected_color();
        v.widgets.open.weak_bg_fill=selected_color();
        v.widgets.open.bg_fill=field_color();
        v.widgets.open.fg_stroke.color=acc_color();
        v.widgets.open.bg_stroke.color=line_color();
    }
    ctx.set_visuals(v);
    let hint_width = (ctx.content_rect().width() - 36.).clamp(48., 360.);
    ctx.style_mut(|s| {
        s.text_styles.insert(TextStyle::Body, font(15.));
        s.text_styles.insert(TextStyle::Button, font(14.));
        s.spacing.item_spacing = vec2(6., 6.);
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.interact_size.y = 28.;
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.scroll.bar_width = 6.;
        s.interaction.tooltip_delay = 0.36;
        s.spacing.tooltip_width = hint_width;
        s.animation_time = 0.10;
    });
}
pub(super) fn qa_rect(ui: &Ui, s: &Controller, key: &'static str, rect: Rect) {
    if s.isolated {
        ui.ctx().data_mut(|d| d.insert_temp(Id::new(key), rect))
    }
}
pub struct App {
    wayland: wayland::Bridge,
    pub state: Controller,
    primary_epoch: u64,
    pending_uri: Option<std::time::Instant>,
    pub lang: Lang,
    pub(crate) upgrade: upgrade::Manager,
    viewer: Option<viewer::Viewer>,
    logo: TextureHandle,
    brand: Option<TextureHandle>,
    side_layout: feed::LayoutCache,
    side_pending: Option<(u64,feed::Action)>,
    layout: feed::LayoutCache,
    thread_layout: feed::LayoutCache,
    nav: nav::State,
    settings_page: usize,
    setup: settings::Setup,
    desktop: desktop::Desktop,
    pub dock: services::Services,
    focus: bool,
    media: media::Media,
    wall: wallpaper::Cache,
    uploads: uploads::Uploads,
    pub(crate) light: bool,
}
impl App {
    pub fn new(ctx: &Context, restore: bool) -> Self {
        theme(ctx);
        // A DPI change and reflow of composer accessories can each invalidate
        // a pass in the same frame. Extra passes run only on request_discard.
        ctx.options_mut(|o| o.max_passes = 3usize.try_into().unwrap());
        if restore {
            icons::load_brand(ctx);
        }
        let logo = ctx.load_texture(
            "MatterFlow",
            ColorImage::from_rgba_unmultiplied([128, 128], &crate::mark::rgba(128)),
            TextureOptions::LINEAR,
        );
        let desktop = desktop::Desktop::new(restore);
        let mut state = Controller::new(ctx.clone(), false);
        state.isolated = !restore;
        let cfg = desktop.prefs();
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // Apply the preferred zoom in fit_window once the actual size is known.
        if restore {
            state.slot = desktop.slot().min(7);
            if cfg.mm && cfg.mm_auto {
                state.restore()
            } else {
                state.paused = true
            }
        }
        let mut dock = services::Services::new(cfg, !restore);
        dock.restore_accounts(ctx, &state);
        Self {
            wayland: Default::default(),
            state,
            primary_epoch: 0,
            pending_uri: None,
            viewer: None,
            upgrade: upgrade::Manager::new(restore),
            lang: Lang(false),
            logo,
            brand: ctx.data(|d| d.get_temp::<TextureHandle>(Id::new("mm_brand"))),
            side_layout: Default::default(),
            side_pending: None,
            layout: Default::default(),
            thread_layout: Default::default(),
            nav: Default::default(),
            settings_page: 0,
            setup: settings::Setup::load(restore),
            desktop,
            dock,
            focus: true,
            media: Default::default(),
            wall: Default::default(),
            uploads: Default::default(),
            light: false,
        }
    }
    fn logo(&self, ui: &Ui, rect: Rect) {
        ui.painter().image(
            self.logo.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    pub fn render_native(&mut self, ctx: &Context, frame: &eframe::Frame) {
        self.wayland.tick(ctx, frame);
        self.render(ctx);
        paste::clear();
    }
    // Keep the requested zoom in preferences. Fit only the current window, so
    // reducing its size or changing monitors never overwrites that preference.
    fn fit_window(&self, ctx: &Context) {
        if ctx.viewport_id() != ViewportId::ROOT
            || ctx.input(|i| i.viewport().minimized == Some(true))
        {
            return;
        }
        let current = ctx.zoom_factor();
        let size = ctx.content_rect().size() * current;
        if !size.is_finite() || size.min_elem() < 100. {
            return;
        }
        let desired = self.dock.cfg.interface_zoom.clamp(60, 200) as f32 / 100.;
        let limit = (size.x / 650.).min(size.y / 490.).max(0.6);
        let effective = desired.min(limit);
        if (effective - current).abs() > 0.002 {
            ctx.set_zoom_factor(effective);
            // egui applies a new zoom at the start of the next pass. Skip
            // painting one clipped frame when the window shrinks abruptly.
            ctx.request_discard("fit window scale");
            ctx.request_repaint();
        }
    }
    fn keyboard_scale(&mut self, ctx: &Context) {
        if self.state.chat.extra.viewer.is_some() || self.uploads.editing() {
            return;
        }
        let old = self.dock.cfg.interface_zoom;
        let ctx_scale = ctx.zoom_factor();
        let next = ctx
            .input_mut(|i| {
                if !i.focused || i.modifiers.alt {
                    return old;
                }
                if i.consume_key(Modifiers::CTRL, Key::Num0) {
                    100
                } else if i.consume_key(Modifiers::CTRL, Key::Plus)
                    || i.consume_key(Modifiers::CTRL, Key::Equals)
                {
                    old + 10
                } else if i.consume_key(Modifiers::CTRL, Key::Minus) {
                    old.min((ctx_scale * 10.).ceil() as i32 * 10) - 10
                } else {
                    old
                }
            })
            .clamp(60, 200);
        if next != old {
            self.dock.cfg.interface_zoom = next;
            self.fit_window(ctx);
            self.desktop.persist(&self.dock.cfg);
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }
    pub fn render(&mut self, ctx: &Context) {
        self.fit_window(ctx);
        if self.dock.welcome || self.dock.page == services::Page::Settings {
            self.keyboard_scale(ctx);
        }
        if desktop::policy_changed() {
            let policy=matterflow::policy::Policy::read();
            self.state.restrict_site(&policy);
            for n in self.dock.natives.values_mut(){n.state.restrict_site(&policy)}
            self.upgrade.invalidate_policy()
        }
        self.upgrade.tick(ctx, &mut self.state, &mut self.dock);
        self.services_tick(ctx);
        protocol::pump(self, ctx);
        self.state.tick();
        self.dock.cfg.sync_quick(&mut self.state);
        if self.primary_epoch != self.state.serial_session {
            self.primary_epoch = self.state.serial_session;
            self.uploads = Default::default();
            self.wall = Default::default();
            self.viewer = None;
            self.nav = Default::default();
            self.media = Default::default();
            self.layout = Default::default();
            self.thread_layout = Default::default();
            if !self.state.isolated {
                ctx.data_mut(|d| d.clear());
            }
        }
        if !self.state.chat.dm_scope.is_empty() {
            let on = self.dock.cfg.inline_for(&self.state.chat.dm_scope);
            self.state.set_inline_dm(on);
        }
        let ex = &self.state.chat.extra;
        let (mode, local, full) = name_policy(
            &ex.cfg,
            ex.pref("display_settings", "name_format"),
            self.dock.cfg.names,
            self.dock.cfg.transliterate,
        );
        set_name_rules((mode, local, full),self.dock.cfg.rules_for_display());
        if !self.state.paused {
            self.media.poll(ctx, &self.state);
        }
        self.desktop.tick(
            ctx,
            &mut self.state,
            &mut self.light,
            &mut self.lang,
            &mut self.dock,
            &mut self.upgrade,
        );
        let cfg=&self.dock.cfg;
        if cfg.graphite {self.light=false;}
        let tone=cfg.graphite.then_some(cfg.graphite_tone);
        let changed=graphite::replace(tone)!=tone;
        if IS_LIGHT.replace(self.light) != self.light || changed || ctx.style().visuals.dark_mode == self.light
        {
            palette(ctx, self.light);
        }
        motion::begin(
            ctx,
            self.dock.cfg.animations,
            self.desktop.hidden
                && self.dock.detached.is_empty()
                && !self.state.chat.thread_ui.detached,
        );
        if let Some(texture) = &self.brand {
            ctx.data_mut(|d| {
                let key = Id::new("mm_brand");
                if d.get_temp::<TextureHandle>(key).is_none() {
                    d.insert_temp(key, texture.clone())
                }
            });
        }
        if self.state.api.is_none() || self.state.chat.extra.viewer.is_none() || self.state.paused {
            self.viewer = None;
        }
        if self.state.paused
            || self.state.api.is_none()
            || (self.dock.page != services::Page::Mattermost
                && !self.dock.detached.contains(&services::Page::Mattermost))
            || self.state.chat.extra.viewer.is_some()
        {
            self.media.poster = None;self.media.movie = None;
        }
        self.setup_start(ctx);
        self.surface(ctx);
        self.first_chat(ctx);
        self.desktop.persist_appearance(&self.dock.cfg,self.light);
    }
    fn native_panel(&mut self, ctx: &Context) {
        if self.state.api.is_none() {
            self.keyboard_scale(ctx);
            self.layout = Default::default();
            self.thread_layout = Default::default();
            self.nav = Default::default();
            self.auth(ctx)
        } else {
            self.video_overlay(ctx);
            relay::pre(ctx,&mut self.state);
            if self.state.relay.drag.is_none(){self.photos(ctx);}
            self.keyboard_scale(ctx);
            self.uploads.cleanup(&self.state);
            let scope=Id::new((&self.state.chat.dm_scope,self.state.serial_session,self.state.slot));
            if let Some(w)=spell::configure(ctx,scope,self.dock.cfg.spell,self.state.chat.dictionary.clone()) && self.state.chat.dictionary.len()<4096{
                std::sync::Arc::make_mut(&mut self.state.chat.dictionary).insert(w);
                self.state.chat.dict_dirty=true;
            }
            self.workspace(ctx);
            self.uploads.dialog(ctx, &mut self.state, self.lang);
            if !self.state.chat.thread_ui.detached || self.state.chat.extra.picker.is_none() {
                self.state.chat.extra.thread_picker = false;
            }
            if !self.state.chat.extra.thread_picker {
                self.popups(ctx);
            }
            self.scheduled_dialogs(ctx, false);
            self.reminder_dialog(ctx);
            self.preferences(ctx);
            self.dock.cfg.sync_quick(&mut self.state);
            self.choice_sheet(ctx);
            if self.state.chat.extra.invite.is_some() {
                self.invite_sheet(ctx);
            } else if self.state.chat.forward.is_some() {
                self.forward_sheet(ctx);
            } else {
                self.channel_invite(ctx);
            }
            if relay::finish(ctx,&mut self.state,self.lang){
                if self.viewer.as_ref().is_some_and(|v|v.full){ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false))}
                self.state.chat.extra.viewer=None;
                self.viewer=None;
                self.focus=true;
            }

        }
    }
}
impl App {
    fn check_drafts_before_close(&mut self, ctx: &Context) {
        let volatile = |s: &Controller| s.chat.volatile_work()
            || !s.saved_ok && s.chat.has_local_text();
        let prompt=Id::new("draft-close-question");
        let confirmed=prompt.with("explicit-discard");
        if ctx.input(|i|i.viewport().close_requested()) && !self.desktop.hidden {
            if ctx.data_mut(|d| d.remove_temp::<bool>(confirmed)).unwrap_or(false) {
                return;
            }
            self.state.store_drafts();
            for native in self.dock.natives.values_mut() { native.state.store_drafts(); }
            if self.state.draft_error || volatile(&self.state) || self.dock.natives.values().any(|n|n.state.draft_error || volatile(&n.state)) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.data_mut(|d| d.insert_temp(prompt,true));
            }
        }
        if !ctx.data(|d| d.get_temp::<bool>(prompt).unwrap_or(false)) { return; }
        // A periodic retry can succeed while the confirmation is still open.
        // Leave the user in the chat and never turn that retry into a quit.
        let failed = self.state.draft_error || self.dock.natives.values().any(|n| n.state.draft_error);
        if !failed && !volatile(&self.state) && !self.dock.natives.values().any(|n|volatile(&n.state)) {
            ctx.data_mut(|d| d.remove::<bool>(prompt));
            self.dock.quit = false;
            return;
        }
        let t=|ru,en| self.lang.t(ru,en);
        kit::modal("unsaved-drafts").show(ctx,|ui|{
            kit::sheet(ctx,ui,410.);
            ui.heading(t("Есть несохранённые данные","Unsaved changes"));
            if failed {
                ui.label(self.lang.error(Error::DraftWrite));
            } else {
                ui.label(t("После выхода файлы нужно будет выбрать заново. Предыдущие варианты черновиков, изменения в планировщике и текст временного сеанса могут быть потеряны.",
                    "Files must be reselected after restart. Alternative drafts, unsaved schedule edits and temporary session text may be lost."));
            }
            ui.horizontal_wrapped(|ui|{
                if ui.button(t("Вернуться","Go back")).clicked() {
                    ctx.data_mut(|d|d.remove::<bool>(prompt));
                    self.dock.quit = false;
                }
                if ui.button(t("Всё равно выйти","Quit anyway")).clicked() {
                    ctx.data_mut(|d|{
                        d.remove::<bool>(prompt);
                        d.insert_temp(confirmed,true);
                    });
                    self.dock.quit=true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
        });
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        // Drain queued compositor input before Drop flushes the last draft.
        self.render_native(ctx, frame);
        if !crate::TERMINATE.load(std::sync::atomic::Ordering::Relaxed) {
            self.check_drafts_before_close(ctx);
        }
        if crate::TERMINATE.load(std::sync::atomic::Ordering::Relaxed) {
            let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(
                Id::new("terminate-start"), std::time::Instant::now));
            if since.elapsed() >= std::time::Duration::from_millis(150) {
                self.dock.quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                ctx.request_repaint();
            }
        }
    }
}
fn name_policy(
    cfg: &serde_json::Value,
    pref: Option<&str>,
    choice: u8,
    local: bool,
) -> (u8, bool, bool) {
    // Do not expose names while the server's display restrictions are still loading.
    if cfg.is_null() {
        return (3, false, false);
    }
    let locked = cfg["LockTeammateNameDisplay"] == "true" || cfg["LockTeammateNameDisplay"] == true;
    let full = cfg["ShowFullName"] != "false" && cfg["ShowFullName"] != false;
    let server = cfg["TeammateNameDisplay"].as_str().unwrap_or("username");
    let requested = if locked {
        server
    } else {
        pref.filter(|s| !s.is_empty()).unwrap_or(server)
    };
    let mode = if choice > 0 && !locked {
        choice
    } else {
        match requested {
            "full_name" => 1,
            "nickname_full_name" | "nickname" => 2,
            _ => 3,
        }
    };
    (mode, local && !locked && full && mode != 3, full)
}
#[test]
fn display_priority() {
    use serde_json::json;
    assert_eq!(name_policy(&json!(null), None, 1, true), (3, false, false));
    let mut c = json!({"TeammateNameDisplay":"username"});
    assert_eq!(name_policy(&c, Some("username"), 1, false).0, 1);
    assert_eq!(name_policy(&c, Some("nickname_full_name"), 0, false).0, 2);
    c["LockTeammateNameDisplay"] = json!("true");
    assert_eq!(
        name_policy(&c, Some("full_name"), 1, true),
        (3, false, true)
    );
    c["ShowFullName"] = json!(false);
    assert!(!name_policy(&c, None, 2, true).2);
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beta21_channel_header_and_actions(){
        for width in [720.,1120.,1640.]{
            let ctx=Context::default();
            let mut app=App::new(&ctx,false);
            app.state.api=Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
            let c=&mut app.state.chat;c.me.id="self".into();c.current="a".repeat(26);
            c.channels.push(Channel{id:c.current.clone(),kind:"O".into(),display_name:"Проект с длинным названием".repeat(4),..Default::default()});
            c.members.insert(c.current.clone(),Membership::default());
            c.room_stats.insert(c.current.clone(),(2712,Some(12),std::time::Instant::now()));
            let mut draw=|events|{let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,width,710.)),events,..Default::default()},|ctx|app.workspace(ctx));};
            for _ in 0..3{draw(vec![])}
            let get=|key|ctx.data(|d|d.get_temp::<Rect>(Id::new(key))).unwrap();
            let people=get("qa_header_people");
            let menu=get("qa_chat_actions");
            assert!(people.right()<=menu.left()+1. && menu.right()<width);
            for pressed in [true,false]{
                let pos=people.center();
                draw(vec![Event::PointerMoved(pos),Event::PointerButton{pos,pressed,button:PointerButton::Primary,modifiers:Modifiers::NONE}]);
            }
            assert!(matches!(app.state.chat.panel,Panel::Info));
        }
    }
    #[test]
    fn header_pin_opens_list_and_locates_post() {
        fn find(s: &Shape, caption: &str) -> Option<Pos2> {
            match s {
                Shape::Text(t) if t.galley.text().contains(caption) => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                Shape::Vec(v) => v.iter().find_map(|s| find(s, caption)),
                _ => None,
            }
        }
        for (width, light, dpi) in [(720., false, 1.5), (1200., true, 1.25)] {
            let ctx = Context::default();
            let mut app = App::new(&ctx, false);
            app.light = light;
            palette(&ctx, light);
            let c = &mut app.state.chat;
            c.me.id = "self".into();
            c.current = "a".repeat(26);
            c.desk.last_channels.push("prior".into());
            c.channels.push(Channel {
                id: c.current.clone(),
                kind: "O".into(),
                display_name: "Проект".into(),
                ..Default::default()
            });
            let p = Post {
                id: "p".repeat(26),
                channel_id: c.current.clone(),
                user_id: "self".into(),
                message: "Инструкция".into(),
                is_pinned: true,
                create_at: 1_766_000_000_000,
                ..Default::default()
            };
            c.feed.upsert(p.clone());
            let frame = |app: &mut App, pointer: Option<(Pos2, bool)>| {
                let mut raw = RawInput {
                    screen_rect: Some(place(0., 0., width, 710.)),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                if let Some((pos, pressed)) = pointer {
                    raw.events = vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ];
                }
                ctx.run(raw, |ctx| app.workspace(ctx))
            };
            for _ in 0..3 {
                frame(&mut app, None);
            }
            let pin = ctx
                .data(|d| d.get_temp::<Rect>(Id::new("qa_chat_pins")))
                .unwrap();
            assert!(pin.right() < width - 30. && pin.left() > 0.);
            for down in [true, false] {
                frame(&mut app, Some((pin.center(), down)));
            }
            assert!(matches!(app.state.chat.panel, Panel::Pinned));
            frame(&mut app, None);
            let empty = frame(&mut app, None);
            assert!(
                empty
                    .shapes
                    .iter()
                    .any(|s| find(&s.shape, "Нет закреплённых").is_some())
            );
            app.state.chat.results.push(p.clone());
            frame(&mut app, None);
            let list = frame(&mut app, None);
            let target = list
                .shapes
                .iter()
                .find_map(|s| find(&s.shape, "К сообщению"))
                .unwrap();
            for down in [true, false] {
                frame(&mut app, Some((target, down)));
            }
            assert!(matches!(app.state.chat.panel, Panel::Closed));
            frame(&mut app, None);
            assert_eq!(
                app.state.chat.quotes.highlight.as_ref().map(|(id, _)| id),
                Some(&p.id)
            );
        }
    }
    #[test]
    fn sidebar_context_read_keeps_open_chat_and_draft() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        app.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        let c = &mut app.state.chat;
        c.me.id = "self".into();
        c.current = "a".repeat(26);
        for id in ["a", "b"] {
            let key = id.repeat(26);
            c.channels.push(Channel {
                id: key.clone(),
                kind: "O".into(),
                name: id.into(),
                display_name: id.into(),
                total_msg_count: i64::from(id == "b"),
                total_msg_count_root: i64::from(id == "b"),
                ..Default::default()
            });
            c.members.insert(
                key.clone(),
                Membership {
                    channel_id: key,
                    ..Default::default()
                },
            );
        }
        *c.drafts.text(&c.current) = "draft".into();
        ctx.data_mut(|d| d.insert_temp(Id::new("qa_name"), "b".to_string()));
        let target = |key: &str| {
            ctx.data(|d| d.get_temp::<Rect>(Id::new(key)))
                .unwrap_or_else(|| panic!("missing {key}"))
                .center()
        };
        for (key, button) in [
            ("qa_channel", PointerButton::Secondary),
            ("qa_sidebar_read", PointerButton::Primary),
        ] {
            for _ in 0..5 {
                frame(&ctx, &mut app, vec![], Modifiers::NONE);
            }
            let pos = target(key);
            for pressed in [true, false] {
                frame(
                    &ctx,
                    &mut app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    Modifiers::NONE,
                );
            }
        }
        assert!(app.state.running("sidebar-read"));
        assert_eq!(app.state.chat.current, "a".repeat(26));
        assert_eq!(app.state.chat.drafts.get(&app.state.chat.current), "draft");
    }
    #[test]
    fn typing_footer_geometry() {
        fn locate(s: &egui::Shape, what: &str) -> Option<egui::Pos2> {
            match s {
                egui::Shape::Text(t) if t.galley.text().contains(what) => Some(t.pos),
                egui::Shape::Vec(v) => v.iter().find_map(|s| locate(s, what)),
                _ => None,
            }
        }
        for (light, width, scale) in [(false, 1100., 1.25), (true, 940., 1.5)] {
            let ctx = Context::default();
            let mut app = App::new(&ctx, false);
            app.light = light;
            app.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
            let c = &mut app.state.chat;
            c.me.id = "self".into();
            c.current = "a".repeat(26);
            c.channels.push(Channel {
                id: c.current.clone(),
                kind: "O".into(),
                name: "project".into(),
                display_name: "Проект".into(),
                ..Default::default()
            });
            c.feed.upsert(Post {
                id: "p1".into(),
                user_id: "self".into(),
                channel_id: c.current.clone(),
                create_at: 1_765_800_000_000,
                message: "Путь\n```\n\\\\host\\share\n```".into(),
                ..Default::default()
            });
            let mut previous = None;
            for i in 0..8 {
                app.state.chat.online = true;
                if i == 4 {
                    app.state.qa_download();
                }
                if i >= 4 {
                    app.state
                        .chat
                        .extra
                        .typing
                        .insert("peer".into(), (std::time::Instant::now(), String::new()));
                }
                let mut input = RawInput {
                    screen_rect: Some(place(0., 0., width, 710.)),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let out = ctx.run(input, |ctx| app.render(ctx));
                if i == 3 || i == 7 {
                    let at = |what: &str| out.shapes.iter().find_map(|v| locate(&v.shape, what));
                    let code = at("Копировать код").expect("copy");
                    let input = at("Написать сообщение").expect("editor");
                    println!(
                        "light={light} width={width} scale={scale} copy={code:?} editor={input:?}"
                    );
                    assert!(code.x > width - 260. && code.x < width - 30.);
                    if let Some(y) = previous {
                        assert_eq!(input.y, y);
                        assert!(app.state.running("download"));
                        let y = at("печатает").unwrap().y;
                        let history = ctx
                            .data(|d| d.get_temp::<Rect>(Id::new("qa_main_scroll")))
                            .unwrap();
                        assert!(
                            y >= history.bottom() - 30.
                                && y + 15. <= history.bottom() + 1.
                                && history.bottom() > input.y - 44.
                                && y + 17. <= input.y
                                && y > input.y - 85.,
                            "{y} vs {input:?}, {history:?}"
                        )
                    }
                    previous = Some(input.y)
                }
            }
        }
    }

    #[test]
    fn mention_member_opens_card() {
        fn locate(s: &egui::Shape, what: &str) -> Option<egui::Pos2> {
            match s {
                egui::Shape::Text(t) if t.galley.text().contains(what) => Some(t.pos),
                egui::Shape::Vec(v) => v.iter().find_map(|s| locate(s, what)),
                _ => None,
            }
        }

        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        app.state.chat.navigator.group = Some("team".into());
        app.state.chat.navigator.people = (0..8)
            .map(|i| User {
                id: format!("p{i}"),
                username: format!("member{i}"),
                ..Default::default()
            })
            .collect();
        let mut pos = Pos2::ZERO;
        for i in 0..6 {
            let mut input = RawInput {
                screen_rect: Some(place(0., 0., 850., 675.)),
                ..Default::default()
            };
            if i >= 4 {
                input.events = vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: i == 4,
                        modifiers: Modifiers::NONE,
                    },
                ];
            }
            let out = ctx.run(input, |ctx| app.popups(ctx));
            if i == 3 {
                pos = out
                    .shapes
                    .iter()
                    .find_map(|v| locate(&v.shape, "@member2"))
                    .unwrap()
                    + vec2(4., 4.)
            }
        }
        assert!(matches!(&app.state.chat.panel,Panel::Profile(id) if id=="p2"));
        assert!(app.state.chat.navigator.group.is_none());
    }
    fn frame(ctx: &Context, app: &mut App, events: Vec<Event>, mods: Modifiers) {
        let input = RawInput {
            screen_rect: Some(place(0., 0., 1040., 710.)),
            modifiers: mods,
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.render(ctx));
    }
    fn key(modifiers: Modifiers) -> Event {
        Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    #[test]
    fn zoom_fits_and_recovers_without_changing_preferences() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        app.dock.cfg.interface_zoom = 200;
        for (w, h, dpi) in [
            (1600., 1100., 1.),
            (700., 510., 1.5),
            (1040., 710., 2.),
            (1920., 1080., 1.25),
        ] {
            let mut last = 0.;
            for frame in 0..6 {
                let zoom = ctx.zoom_factor();
                let mut raw = RawInput {
                    screen_rect: Some(place(0., 0., w / zoom, h / zoom)),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                let _ = ctx.run(raw, |ctx| app.fit_window(ctx));
                let painted = ctx.content_rect();
                assert!(painted.width() >= 649. && painted.height() >= 489.,
                    "first visible frame: {w} {h} {zoom} {painted:?}");
                if frame >= 3 {
                    assert!(w / zoom >= 649. && h / zoom >= 489., "{w} {h} {zoom}");
                    assert_eq!(zoom, last);
                }
                last = zoom;
            }
            assert_eq!(app.dock.cfg.interface_zoom, 200);
        }
        assert_eq!(ctx.zoom_factor(), 2.);
    }

    #[test]
    fn keyboard_scale_roundtrip() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        for (k, expected) in [
            (Key::Equals, 110),
            (Key::Plus, 120),
            (Key::Minus, 110),
            (Key::Num0, 100),
        ] {
            let m = Modifiers::CTRL;
            let event = Event::Key {
                key: k,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: m,
            };
            let _ = ctx.run(
                RawInput {
                    events: vec![event],
                    modifiers: m,
                    ..Default::default()
                },
                |ctx| app.keyboard_scale(ctx),
            );
            let _ = ctx.run(RawInput::default(), |_| {});
            let restored: services::Prefs =
                serde_json::from_slice(&serde_json::to_vec(&app.dock.cfg).unwrap()).unwrap();
            assert_eq!(restored.interface_zoom, expected);
            assert_eq!((ctx.zoom_factor() * 100.).round() as i32, expected);
            assert_eq!(restored.zoom, 100);
        }
    }
    #[test]
    fn timed_notice_and_profile_selection() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let s = &mut app.state;
        let start = std::time::Instant::now();
        s.chat.saved_file = Some(("file".into(), start));
        assert!(
            s.chat
                .download_notice(start + Duration::from_secs(2))
                .is_some()
        );
        assert!(
            s.chat
                .download_notice(start + Duration::from_secs(3))
                .is_none()
        );
        s.profile_user(User {
            id: "person".into(),
            username: "alice".into(),
            ..Default::default()
        });
        assert!(matches!(&s.chat.panel,Panel::Profile(id) if id=="person"));
        assert_eq!(s.chat.users["person"].username, "alice");
    }
    #[test]
    fn thread_typing_is_scoped() {
        let mut chat = crate::controller::Chat::default();
        chat.extra
            .typing
            .insert("peer".into(), (std::time::Instant::now(), "root".into()));
        assert!(chat.typing_names("").is_none());
        assert!(chat.typing_names("other").is_none());
        assert!(chat.typing_names("root").is_some());
    }
    #[test]
    fn first_character_and_paste_after_focus_loss() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let ch = "a".repeat(26);
        app.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        app.state.chat.channels.push(Channel {
            id: ch.clone(),
            ..Default::default()
        });
        app.state.chat.current = ch.clone();
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![], Modifiers::NONE)
        }
        for e in [Event::Text("Я".into()), Event::Paste(" здесь".into())] {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id)
                }
            });
            app.focus = false;
            frame(&ctx, &mut app, vec![e], Modifiers::NONE)
        }
        assert_eq!(app.state.chat.drafts.text(&ch), "Я здесь");
    }
    #[test]
    fn enter_and_shift_enter() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let ch = "a".repeat(26);
        app.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        app.state.chat.channels.push(Channel {
            id: ch.clone(),
            ..Default::default()
        });
        app.state.chat.current = ch.clone();
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![], Modifiers::NONE)
        }
        frame(
            &ctx,
            &mut app,
            vec![Event::Text("Первый".into())],
            Modifiers::NONE,
        );
        frame(
            &ctx,
            &mut app,
            vec![
                key(Modifiers::SHIFT),
                Event::Key {
                    key: Key::Enter,
                    pressed: false,
                    physical_key: None,
                    repeat: false,
                    modifiers: Modifiers::SHIFT,
                },
            ],
            Modifiers::SHIFT,
        );
        assert!(app.state.chat.outbox.is_empty());
        assert_eq!(app.state.chat.drafts.text(&ch), "Первый\n");
        frame(
            &ctx,
            &mut app,
            vec![Event::Text("Второй".into())],
            Modifiers::NONE,
        );
        frame(&ctx, &mut app, vec![key(Modifiers::NONE)], Modifiers::NONE);
        assert_eq!(app.state.chat.outbox[&ch].text, "Первый\nВторой");
    }
    #[test]
    fn editable_server_address() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        frame(&ctx, &mut app, vec![], Modifiers::NONE);
        frame(
            &ctx,
            &mut app,
            vec![Event::Paste("chat.example/path".into())],
            Modifiers::NONE,
        );
        assert_eq!(app.state.form.address, "chat.example/path");
    }
}

fn font_path(name:&str)->Option<std::path::PathBuf>{
 let r=std::process::Command::new("fc-match").args(["-f","%{file}",name]).output().ok()?;
 Some(String::from_utf8(r.stdout).ok()?.into())
}
