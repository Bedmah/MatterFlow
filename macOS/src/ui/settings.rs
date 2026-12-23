use super::*;

fn local_names(ui: &mut Ui, cfg: &mut services::Prefs, l: Lang) {
    kit::toggle(ui, &mut cfg.transliterate,
        l.t("Показывать русские ФИО кириллицей", "Show Russian names in Cyrillic"));
    ui.label(small(l.t(
        "Обработка на устройстве. В обоих режимах возможны ошибки. Оригинал можно сверить в профиле.",
        "Processed locally. Both modes can make spelling mistakes. Check the original in the profile.")));
    if cfg.transliterate {
        kit::toggle(ui, &mut cfg.force_transliteration,
            l.t("Принудительная транслитерация", "Force transliteration"));
        ui.label(small(l.t(
            "Незнакомые имена тоже записываются кириллицей. Риск ошибок выше.",
            "Unrecognized names also appear in Cyrillic. Errors are more likely.")));
        if cfg.force_transliteration && cfg.names != 1 {
            ui.label(small(l.t("Для всех доступных ФИО выберите «Имя и фамилия».",
                "Select Full name to apply this to all visible names.")));
        }
        ui.collapsing(l.t("Проверить написание", "Preview a name"), |ui| {
            let id = ui.id().with("name-preview");
            let mut input = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_default();
            if ui.add(TextEdit::singleline(&mut input).hint_text("Alexey Petrov")
                .char_limit(180).desired_width(ui.available_width())).changed() {
                ui.data_mut(|d| d.insert_temp(id, input.clone()));
            }
            if input.trim().is_empty() {
                ui.label(small(l.t("Введите имя и фамилию латиницей", "Enter a full name in Latin letters")));
            } else if let Some(name) = localized_name(&input, "", cfg.force_transliteration) {
                ui.label(title(name, 15.));
            } else {
                ui.label(small(l.t("Останется исходное написание", "The original spelling will be kept")));
            }
        });
    }
}

fn event_labels(l:Lang)->[&'static str;3]{
    [l.t("Показывать все","Show all"),l.t("Скрыть изменения состава","Hide membership changes"),l.t("Скрыть все","Hide all")]
}
fn event_options(ui:&mut Ui, joins:&mut bool, all:&mut bool,l:Lang){
    ui.set_width(234.);
    ui.label(small(l.t("Во всех чатах","Across all chats")));
    for (i,label) in event_labels(l).into_iter().enumerate(){
        let selected=if *all{2}else{usize::from(*joins)};
        if kit::choice(ui,i==selected,label).clicked(){
            *all=i==2;
            *joins=i==1;
            ui.ctx().request_repaint();
            ui.close();
        }
    }
}
pub(super) fn event_menu(ui:&mut Ui, joins:&mut bool, all:&mut bool,l:Lang){
    kit::submenu(ui,"eye-off",l.t("Служебные сообщения","Service messages"),|ui|event_options(ui,joins,all,l));
}
fn event_setting(ui:&mut Ui, joins:&mut bool, all:&mut bool,l:Lang){
    ui.horizontal_wrapped(|ui|{
        ui.label(l.t("Служебные сообщения","Service messages"));
        let i=if *all{2}else{usize::from(*joins)};
        ComboBox::from_id_salt("notice_visibility").selected_text(event_labels(l)[i])
            .show_ui(ui,|ui|event_options(ui,joins,all,l));
    });
}


fn deferred_zoom(ui:&mut Ui, current:&mut i32)->Response{
    let id=ui.id().with(("zoom-draft",ui.ctx().viewport_id()));
    let frame=ui.ctx().cumulative_frame_nr();
    let draft=ui.data_mut(|d|d.remove_temp::<(u64,i32)>(id))
        .filter(|(stamp,_)|stamp.saturating_add(1)>=frame);
    let mut value=draft.map_or(*current,|(_,v)|v);
    let r=ui.add(Slider::new(&mut value,60..=200).step_by(5.).suffix("%"));
    let (down,released,focus)=ui.input(|i|(i.pointer.primary_down(),i.pointer.primary_released(),i.focused));
    if focus && down && (r.changed() || draft.is_some() || r.is_pointer_button_down_on()){
        ui.data_mut(|d|d.insert_temp(id,(frame,value)));
    }else if focus && (r.changed() || draft.is_some() && released){
        *current=value;
    }
    r
}

// The preview is local and never displays real names or messages.
fn sample(ui: &mut Ui, l: Lang, classic: bool, flat: bool, quotes: bool) {
    let t = |a, b| l.t(a, b);

    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 12, bg_color());
    let left = r.left() + 14.;
    let right = r.right() - 14.;
    let top = r.top() + 12.;

    let question = t("Во сколько встреча?", "What time is the meeting?");
    let answer = t("В 11:00. До встречи!", "At 11:00. See you there!");
    if !classic {
        painter.rect_filled(
            place(left, top, 186., 32.),
            CornerRadius {
                sw: 3,
                ..CornerRadius::same(12)
            },
            feed::incoming(),
        );
    }
    text(
        ui,
        pos2(left + 10., top + 16.),
        question,
        font(14.),
        txt_color(),
    );
    let x = if classic { left } else { right - 196. };
    let y = top + 40.;
    if !classic {
        painter.rect_filled(
            place(x, y, 196., 54.),
            CornerRadius {
                se: 3,
                ..CornerRadius::same(12)
            },
            feed::outgoing(),
        );
    }
    if flat && quotes {
        painter.rect_filled(place(x + 10., y + 7., 3., 15.), 2, acc_color());
        text(
            ui,
            pos2(x + 19., y + 14.),
            question,
            semibold(12.),
            acc_color(),
        );
    } else if !quotes {
        text(
            ui,
            pos2(x + 10., y + 14.),
            "…/pl/8f9c2e…",
            font(12.),
            acc_color(),
        );
    } else {
        mark(
            ui,
            pos2(x + 18., y + 15.),
            "messages-square",
            14.,
            acc_color(),
        );
        text(
            ui,
            pos2(x + 33., y + 14.),
            t("1 ответ", "1 reply"),
            semibold(12.),
            acc_color(),
        );
    }
    text(ui, pos2(x + 10., y + 36.), answer, font(14.), txt_color());
    ui.add_space(4.);
}
fn chat_choices(ui: &mut Ui, s: &mut Controller, cfg: &mut services::Prefs, l: Lang) {
    let t = |a, b| l.t(a, b);
    let mut flat = s.chat.inline_dm;
    kit::setting(
        ui,
        "messages-square",
        t("Личные сообщения без обсуждений", "Inline replies in DMs"),
        t(
            "Ответы остаются в личной переписке",
            "Replies stay in the conversation",
        ),
        &mut flat,
    );
    if flat != s.chat.inline_dm {
        let key = s.chat.dm_scope.clone();
        cfg.flat_chosen.insert(key.clone());
        if flat {
            cfg.flat_dms.insert(key);
        } else {
            cfg.flat_dms.remove(&key);
        }
        s.set_inline_dm(flat)
    }
    kit::setting(
        ui,
        "layout-grid",
        t(
            "Классический вид без пузырьков",
            "Classic view without bubbles",
        ),
        "",
        &mut cfg.classic,
    );
    kit::setting(
        ui,
        "quote",
        t("Ссылки на сообщения как цитаты", "Message links as quotes"),
        t(
            "Нажмите на цитату, чтобы перейти к оригиналу",
            "Click a quote to see the original",
        ),
        &mut cfg.link_cards,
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
        &mut cfg.wheel_zoom,
    );
    sample(ui, l, cfg.classic, flat, cfg.link_cards);
}
use services::Page;
include!("guide.rs");
pub(super) struct Setup {
    stamp: Option<String>,
    defer: bool,
    request: bool,
    draft: Option<Guide>,
    resume: Option<Page>,
}
struct Guide {
    intro: Intro,
    skipped:[bool;5],
    integration:usize,
    dismissed:[bool;2],
    animations:bool,
    wheel:bool,
    joins:bool,
    hide_events:bool,
    ctrl:bool,
    spell:spell::Options,
    quick:bool,
    recent:bool,
    standard:bool,
    page: Page,
    identity: String,
    scope: String,
    step: usize,
    folders_only: bool,
    light: bool,
    graphite:bool,graphite_tone:u8,
    compact: bool,
    classic: bool,
    flat: bool,
    quotes: bool,
    flags: [bool; 5],
    hide: bool,
    level: u8,
    sound: bool,
    manual: bool,
}
impl Setup {
    pub(super) fn integration(&self,id:usize)->bool{self.draft.as_ref().is_some_and(|g|g.step==3 && g.integration==id)}
    pub(super) fn load(restore: bool) -> Self {
        let defer = std::env::args_os()
            .skip(1)
            .any(|s| s == "--autostart" || s == "--open-uri");
        Self {
            stamp: if restore && !defer {
                protocol::install_stamp()
            } else {
                None
            },
            defer,
            request: false,
            draft: None,
            resume: None,
        }
    }
}
fn account_key(v: &Controller) -> String {
    if v.chat.dm_scope.is_empty() || v.chat.team.is_empty() {
        String::new()
    } else {
        format!("{}-{}-{}", v.slot, v.chat.dm_scope, v.chat.team)
    }
}
impl App {
    pub(super) fn initial_choices(&self) -> bool {
        self.setup.draft.is_some() || self.setup.request
    }
    fn guide_seed(&mut self, page: Page, manual: bool, folders_only: bool) -> Guide {
        let cfg = &self.dock.cfg;
        let v = self.dock.controller(&self.state, page);
        let scope = v.map_or_else(String::new, account_key);
        let identity = v.map_or_else(String::new, |v| v.chat.dm_scope.clone());
        let pref = self
            .desktop
            .folders()
            .get(&scope)
            .cloned()
            .unwrap_or_default();
        Guide {
            intro:Intro::Full,skipped:[false;5],integration:0,dismissed:[false;2],
            animations:cfg.animations,wheel:cfg.wheel_zoom,joins:cfg.hide_joins,hide_events:cfg.hide_events,ctrl:cfg.ctrl_enter,
            spell:cfg.spell,quick:!cfg.hide_quick,recent:pref.mode("all")=="recent",standard:false,
            page,
            identity,
            scope,
            manual,
            step: if folders_only{2}else{0},
            folders_only,
            light: self.light,graphite:cfg.graphite,graphite_tone:cfg.graphite_tone,
            compact: cfg.strip == 2,
            classic: cfg.classic,
            flat: v.filter(|v|!v.chat.dm_scope.is_empty()).map_or(cfg.flat_default,|v|cfg.inline_for(&v.chat.dm_scope)),
            quotes: cfg.link_cards,
            flags: pref.guide_flags(),
            hide: pref.hide_filed,
            level: cfg.level(false),
            sound: self.desktop.setup_audio(),
        }
    }
    pub(super) fn setup_start(&mut self, ctx: &Context) {
        if self.setup.draft.is_some() || self.desktop.hidden || self.pending_uri.is_some() {
            return;
        }
        let cfg = &self.dock.cfg;
        let page = self.dock.page;
        let queued = self
            .setup
            .stamp
            .as_ref()
            .is_some_and(|v| *v != cfg.setup_stamp);
        let manual = self.setup.request;
        let upgrade=queued && self.setup.stamp.as_deref().is_some_and(|s|s.starts_with("update-"));
        if upgrade && !manual && cfg.news_seen==env!("MF_VERSION"){
            self.dock.cfg.setup_stamp=self.setup.stamp.take().unwrap();
            self.desktop.persist(&self.dock.cfg);
            return
        }
        let signed = self.dock.controller(&self.state, page).is_some_and(|s| {
            !account_key(s).is_empty()
                && cfg.deferred_folders && !cfg.chat_setup.contains(&s.chat.dm_scope)
                && matches!(s.chat.panel, Panel::Closed)
                && s.chat.extra.viewer.is_none()
                && s.chat.reminder.is_none()
                && s.chat.desk.dialog.is_none()
        });
        if !manual
            && (self.setup.defer
                || self.state.isolated
                || self.state.form.busy
                || self.nav.modal()
                || choices::showing(ctx, &self.state.chat)
                || (!queued && (!signed || cfg.setup_skip)))
        {
            return;
        }
        if page.web() {
            self.setup.resume = Some(page);
            self.dock.select(ctx, &mut self.state, Page::Settings);
        }
        let p = if matches!(page,Page::Settings|Page::Jira) {
            self.dock
                .cfg
                .order
                .iter()
                .copied()
                .find(|p| {
                    self.dock
                        .controller(&self.state, *p)
                        .is_some_and(|s| s.api.is_some())
                })
                .or_else(|| {
                    self.dock.cfg.order.iter().copied().find(|p| {
                        p.web()
                            && !self.dock.cfg.mm
                            && self
                                .dock
                                .cfg
                                .accounts
                                .iter()
                                .any(|a| a.enabled && a.id == *p)
                    })
                })
                .unwrap_or(Page::Mattermost)
        } else {
            page
        };
        self.setup.draft = Some(self.guide_seed(
            p,
            manual,
            !manual && !queued && self.dock.cfg.deferred_folders && signed,
        ));
        if !manual && queued && let Some(g)=self.setup.draft.as_mut(){
            if upgrade{g.intro=Intro::News}
            else if self.setup.stamp.as_deref().is_some_and(|s|s.starts_with("again-"))||!self.dock.cfg.setup_stamp.is_empty(){g.intro=Intro::Again;}
        }
        self.setup.request = false;
    }
    fn jira_folder_offer(&mut self,ctx:&Context){
        if !self.dock.jira.suggest_folder||self.desktop.hidden||self.dock.page.web(){return}
        let page=jira::owner(&self.state,&self.dock.cfg.jira);
        let Some(s)=self.dock.controller(&self.state,page).filter(|s|self.dock.jira.for_user(s).is_some())else{return};
        let key=account_key(s);if key.is_empty(){return}
        let pref=self.desktop.folders().entry(key).or_default();
        pref.enable_jira_default();
        self.dock.jira.suggest_folder=false;
        self.desktop.persist(&self.dock.cfg);
        ctx.request_repaint();
    }
    fn ad_offer(&mut self,ctx:&Context){
        let page=self.dock.page;
        if self.desktop.hidden||!matches!(page,Page::Mattermost|Page::Native(_))||self.dock.cfg.ad.enabled{return}
        let Some(ctrl)=self.dock.controller(&self.state,page)else{return};
        let key=ctrl.chat.dm_scope.clone();
        if key.is_empty()||ctrl.api.is_none()||!self.dock.cfg.chat_setup.contains(&key)||self.dock.cfg.ad_seen.contains(&key){return}
        let slot=ctrl.slot;
        let mut open=false;let mut skip=false;
        let result=kit::modal("ad-intro").show(ctx,|ui|{
            kit::sheet(ctx,ui,410.);
            ui.label(small("Дополнительно  ·  Active Directory"));
            ui.label(title("Привычные имена коллег",20.));
            ui.label("Показывайте ФИО и должность из справочника Windows в чатах и заявках Jira.");
            Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(12).corner_radius(10).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(small("Пример  ·  Ivan Ivanov"));
                ui.label(title("Иванов Иван",17.));
                ui.label(small("Инженер  ·  Отдел разработки"));
            });
            ui.label(small("Подключение необязательно. До включения в настройках запросов к домену не будет."));
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui|{
                skip=ui.add(button("Пропустить")).clicked();
                open=ui.add(primary("Настроить")).clicked();
            });
        });
        if skip||open||result.should_close(){
            self.dock.cfg.ad_seen.insert(key.clone());
            if open{
                self.dock.cfg.ad.scope=key;self.dock.cfg.ad.slot=slot;
                self.dock.select(ctx,&mut self.state,Page::Settings);self.dock.settings_section=7;
            }
            self.desktop.persist(&self.dock.cfg)
        }
    }
    pub(super) fn first_chat(&mut self, ctx: &Context) {
        let Some(mut g) = self.setup.draft.take() else {
            if self.dock.jira.suggest_folder {self.jira_folder_offer(ctx);}else if cfg!(windows){self.ad_offer(ctx);}
            return;
        };
        let mut skip = false;
        let mut commit = false;
        let mut pick = None;
        let v = self.dock.controller(&self.state, g.page);
        if !g.scope.is_empty() && v.map_or_else(String::new, account_key) != g.scope {
            self.setup.resume = None;
            ctx.request_repaint();
            return;
        }
        if v.map_or_else(String::new, account_key) != g.scope {
            let tmp = self.guide_seed(g.page, g.manual, false);
            g.identity = tmp.identity;
            g.scope = tmp.scope;
            g.flags = tmp.flags;
            g.recent=tmp.recent;
            g.hide = tmp.hide;
            g.flat = tmp.flat;
        }
        let web = g.page.web();
        let active = !web && !g.scope.is_empty();
        if web {
            g.step = 0;
            g.folders_only = false;
        }
        let res=kit::modal("first_chat").show(ctx,|ui|{
            self.guide_ui(ctx,ui,&mut g,&mut pick,&mut skip,&mut commit,active);
        });
        if let Some(page)=pick{
            let tmp=self.guide_seed(page,g.manual,false);
            g.page=page;g.scope=tmp.scope;g.identity=tmp.identity;g.flags=tmp.flags;g.hide=tmp.hide;g.flat=tmp.flat;
            g.recent=tmp.recent;g.standard=false;
        }
        if !skip && !commit && !res.should_close() {
            self.setup.draft = Some(g);
            return;
        }
        let apply = commit && !skip && !res.should_close();
        if let Some(stamp) = self.setup.stamp.take() {
            if stamp.starts_with("update-"){self.dock.cfg.news_seen=env!("MF_VERSION").into();}
            self.dock.cfg.setup_stamp = stamp;
        }
        let step=|i:usize|apply && !g.skipped[i] && (!g.folders_only||i==2||i==3);
        if !g.manual && !web {
            self.dock.cfg.deferred_folders = !active && (step(2)||step(3));
            self.dock.cfg.setup_skip = !active && !apply;
        }
        if active {
            // Marking setup complete must not change the default for this identity.
            let flat=if step(1){g.flat}else{self.dock.cfg.inline_for(&g.identity)};
            if flat {self.dock.cfg.flat_dms.insert(g.identity.clone());}else{self.dock.cfg.flat_dms.remove(&g.identity);}
            if step(1){
                self.dock.cfg.flat_chosen.insert(g.identity.clone());
                if let Some(s)=self.dock.controller_mut(&mut self.state,g.page){s.set_inline_dm(flat);}
            }
            self.dock.cfg.chat_setup.insert(g.identity.clone());
            self.dock.cfg.jira_seen.insert(g.identity.clone());
            self.dock.cfg.ad_seen.insert(g.identity.clone());
            if step(2){
                let pref=self.desktop.folders().entry(g.scope).or_default();
                pref.apply_flags(g.flags);pref.hide_filed=g.hide;
                if g.recent{pref.use_recent();}
            }
            if step(0)&&g.standard && let Some(s)=self.dock.controller(&self.state,g.page){
                for key in [false,true].map(|light|wallpaper::scope(s,light)){
                self.dock.cfg.wallpapers.remove(&key);self.dock.cfg.local_overlays.remove(&key);}
            }
        }else if step(1)&&!web{self.dock.cfg.flat_default=g.flat;}
        let cfg=&mut self.dock.cfg;
        if step(0){
            self.light=g.light;cfg.graphite=g.graphite;cfg.graphite_tone=g.graphite_tone;cfg.animations=g.animations;
            if g.compact!=(cfg.strip==2){cfg.strip=if g.compact{2}else{0};}
            if !web{cfg.classic=g.classic;}
        }
        if !web && step(1){cfg.link_cards=g.quotes;cfg.wheel_zoom=g.wheel;cfg.hide_joins=g.joins;cfg.hide_events=g.hide_events;cfg.ctrl_enter=g.ctrl;}
        if !web && step(2) && g.level!=cfg.level(false){cfg.preview_mode=Some(g.level);cfg.private=g.level>=2;}
        if !web && step(4){cfg.spell=g.spell;cfg.hide_quick=!g.quick;}
        let sound=if !web && step(2){g.sound}else{self.desktop.setup_audio()};
        self.desktop.finish_setup(&self.dock.cfg, self.light, sound);
        let resume = self.setup.resume.take();
        if let Some(p) = if apply
            && (resume.is_some() || g.page != self.dock.page)
            && self.dock.cfg.order.contains(&g.page)
            && (!self.dock.welcome || active || g.page != Page::Mattermost)
        {
            Some(g.page)
        } else {
            resume
        } {
            self.dock.select(ctx, &mut self.state, p)
        }
        ctx.request_repaint();
    }
    pub(super) fn preferences(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.state.chat.conveniences){self.settings_page=5;}
        if std::mem::take(&mut self.state.chat.quick.setup) {
            self.settings_page = 18;
        }
        if self.state.chat.extra.picker.as_deref() == Some("favorite/") {
            return;
        }
        if !matches!(self.state.chat.panel, Panel::Settings) {
            self.settings_page = 0;
            self.wall.cancel();
            return;
        }
        let s = &mut self.state;
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let rows = [
            ("settings", t("Основные", "General")),
            ("layout-grid", t("Внешний вид", "Appearance")),
            (
                "folder-open",
                t("Папки и навигация", "Folders and navigation"),
            ),
            ("message-circle", t("Чаты", "Chats")),
            ("messages-square", t("Удобства", "Convenience")),
            ("bell", t("Уведомления и звуки", "Notifications and sounds")),
            ("users-round", t("Аккаунты", "Accounts")),
            (
                "panels-top-left",
                t("Подключённые сервисы", "Connected services"),
            ),
            ("lock", t("Конфиденциальность", "Privacy")),
            (
                "corner-down-left",
                t("Горячие клавиши", "Keyboard shortcuts"),
            ),
            ("sliders-horizontal", t("Дополнительно", "Advanced")),
            ("circle-help", t("О программе", "About")),
        ];
        let page = self.settings_page;
        let mut back = false;
        let mut close = false;
        let mut services = false;
        let groups=[
 ("folder-open",t("Папки и навигация","Folders and navigation"),t("Список чатов и фильтры","Chat list and filters")),
 ("users-round",t("Имена и сотрудники","People and names"),t("ФИО, поиск и кэш","Names, search and cache")),
 ("panels-top-left",t("Интеграции","Integrations"),desktop_text!("Jira и Active Directory","Jira")),
 ("messages-square",t("Сообщения и переписки","Conversations"),t("Ответы, цитаты и фото","Replies, quotes and photos")),
 ("smile",t("Реакции","Reactions"),t("Избранное и частые","Favorites and history")),
 ("check",t("Орфография","Spelling"),t("Языки и личный словарь","Languages and personal dictionary"))];
        let jira_status=self.dock.jira.summary();
        let jira_link=self.dock.jira.for_user(s).is_some();
        let ad_status=if s.ad.blocked{"Ограничено политикой"}else if s.ad.fail>0{"Нет связи"}else if s.ad.active()&&s.ad.last>0{"Подключено"}else if s.ad.active(){"Включено"}else{"Не подключено"};
        let mut section=None;
        let cfg = &mut self.dock.cfg;
        let modal=kit::modal("preferences").show(ctx,|ui|{
  kit::sheet(ctx,ui,480.);
  (back,close)=kit::heading(ui,l,if page==0{t("Настройки","Settings")}else if page==13{t("Фон чата","Chat background")}else if page>=14{groups[page-14].1}else{rows[page-1].1},page!=0);
  kit::scroll(ctx,("settings",page),120.).show(ui,|ui|{
   let me=&s.chat.me;
   match page{
   0=>{
    let profile=s.chat.users.get(&me.id).unwrap_or(me);
let presence=s.chat.extra.presence.get(&me.id);
let custom=matterflow::status::enabled(&s.chat.extra.cfg).then(||matterflow::status::Status::read(profile,jiff::Timestamp::now())).flatten();
let (r,b)=ui.allocate_exact_size(vec2(ui.available_width(),if custom.is_some(){110.}else{88.}),Sense::click());
let p=ui.painter();p.rect_filled(r,14,if b.hovered(){selected_color()}else{field_color()});
self.media.face(ui,r.left_center()+vec2(41.,0.),28.,profile,presence);
let at=r.left_top()+vec2(84.,21.);let w=r.width()-117.;
truncated(ui,at,&profile.title(),semibold(17.),txt_color(),w);
truncated(ui,at+vec2(0.,22.),&format!("@{}",profile.username),font(14.),acc_color(),w);
let state=presence.map_or(t("Статус неизвестен","Unknown status"),|v|super::panel::status(l,v));
truncated(ui,at+vec2(0.,44.),state,font(13.),if presence.is_some_and(|p|p=="online"){ok_color()}else{dim_color()},w);
if let Some(custom)=custom{
 let pos=at+vec2(0.,66.);
 popup::paint_emoji(ui,&mut self.media,&s.chat.extra.emoji,&custom.emoji,pos+vec2(9.,0.),18.,true);
 let mut label=custom.text.clone();if let Some(end)=custom.end{let now=jiff::Timestamp::now();let secs=(end.as_second()-now.as_second()).clamp(1,60) as u64;ctx.request_repaint_after(Duration::from_secs(secs));if !label.is_empty(){label.push_str(" · ")} label.push_str(&matterflow::status::until(end,&jiff::Zoned::now(),l.0));}
 truncated(ui,pos+vec2(24.,0.),&label,font(13.),txt_color(),w-24.);
}
mark(ui,r.right_center()-vec2(17.,0.),"chevron-right",15.,dim_color());
if b.on_hover_cursor(CursorIcon::PointingHand).clicked(){s.profile(&me.id.clone())}
    ui.add_space(6.);
    for (i,(icon,label)) in rows.iter().enumerate(){
    if matches!(i,3|6|9){ui.separator();}
    let b=kit::row(ui,icon,label,"");
    if i==4{qa_rect(ui,s,"qa_comfort",b.rect)}
 if i==1{qa_rect(ui,s,"qa_appearance",b.rect)}
    if i==11{qa_rect(ui,s,"qa_about",b.rect)}
    if i==5{qa_rect(ui,s,"qa_alerts",b.rect)}
    if b.clicked(){if i==7{services=true}else{self.settings_page=i+1}}
    }
    ui.separator();ui.vertical_centered(|ui|{ui.label(small(concat!("MatterFlow  ",env!("MF_VERSION"))));});
   }
   1=>{
    kit::section(ui,t("Язык","Language"));
    ui.horizontal(|ui|{ui.selectable_value(&mut self.lang.0,false,"Русский");ui.selectable_value(&mut self.lang.0,true,"English");});
    kit::section(ui,t("Интерфейс","Interface"));
    motion::setting(ui,l,&mut cfg.animations);
    kit::section(ui,t("При запуске и закрытии","Startup and closing"));
    self.desktop.general(ui,l,s.isolated);
    kit::toggle(ui,cfg.native.get_mut(&s.slot).map(|a| &mut a.auto).unwrap_or(&mut cfg.mm_auto),t("Запускать Mattermost","Start Mattermost"));
   }
   13=>{if self.wall.settings(ui,s,cfg,self.light,l){self.settings_page=2;}}
   2=>{
    kit::section(ui,t("Тема","Theme"));
    graphite::picker(ui,s,l,&mut self.light,&mut cfg.graphite,&mut cfg.graphite_tone);
let wall=kit::row(ui,"image",t("Фон чата","Chat background"),"");
qa_rect(ui,s,"qa_background",wall.rect);if wall.clicked(){self.wall.cancel();self.settings_page=13;}
    kit::toggle(ui,&mut cfg.compact_rows,t("Компактный список чатов","Compact chat list"));
    kit::section(ui,t("Масштаб интерфейса","Interface zoom"));
    ui.horizontal_wrapped(|ui|{
        ui.spacing_mut().slider_width=(ui.available_width()-174.).clamp(92.,340.);
        let old=cfg.interface_zoom;
        deferred_zoom(ui,&mut cfg.interface_zoom);
        if ui.button(t("Сбросить","Reset")).clicked(){cfg.interface_zoom=100}
        if old!=cfg.interface_zoom{ctx.set_zoom_factor(cfg.interface_zoom as f32/100.);}
    });
    kit::section(ui,t("Размер текста сообщений","Message text size"));
    ui.horizontal_wrapped(|ui|{
        ui.spacing_mut().slider_width=(ui.available_width()-174.).clamp(92.,340.);
        ui.add(Slider::new(&mut cfg.text_size,13..=20));
    });
    ui.add_space(6.);
    Frame::NONE.fill(bg_color()).inner_margin(14).corner_radius(12).show(ui,|ui|{
        ui.set_width(ui.available_width());
        Frame::NONE.fill(field_color()).inner_margin(Margin::symmetric(12,8)).corner_radius(10).show(ui,|ui|{
            ui.set_max_width(ui.available_width().min(336.));
            ui.label(RichText::new(t("Так выглядит текст переписки","A preview of the message text")).size(cfg.text_size as f32));
        });
    });
   }
   3=>{
    kit::toggle(ui,&mut cfg.classic_nav,t("Классические категории","Classic categories"));
    if !cfg.classic_nav {
     if kit::row(ui,"folder-open",t("Управление папками","Manage folders"),"").clicked(){self.nav.show_folders(false,Some(page));close=true;}
     kit::toggle(ui,&mut cfg.narrow_folders,t("Папки без подписей","Folder icons only"));
     kit::toggle(ui,&mut cfg.avatars,t("Только аватары чатов","Chat avatars only"));
    }
    kit::toggle(ui,&mut cfg.hide_empty,t("Скрывать пустые категории","Hide empty categories"));
   }
   4=>{
    if kit::row(ui,"messages-square",t("Удобства","Convenience"),t("Ответы и вид чата","Replies and layout")).clicked(){self.settings_page=5;}
    ui.separator();
    event_setting(ui,&mut cfg.hide_joins,&mut cfg.hide_events,l);
    kit::toggle(ui,&mut cfg.ctrl_enter,t(desktop_text!("Отправлять по Ctrl+Enter","Отправлять по ⌘Enter"),desktop_text!("Send with Ctrl+Enter","Send with ⌘Enter")));
    kit::section(ui,t("Отображение имён","Display names"));
    for (i,v) in [t("Согласно Mattermost","Mattermost default"),t("Имя и фамилия","Full name"),t("Никнейм","Nickname"),t("Логин","Username")].iter().enumerate(){
     if kit::choice(ui,cfg.names==i as u8,v).clicked(){cfg.names=i as u8;}}
    local_names(ui, cfg, l);
   }
   5=>{
for(i,(icon,label,sub))in groups.iter().enumerate(){
 if i==3{ui.separator();}
 let (r,b)=kit::line(ui,61.);
 let level=motion::level(ctx,b.id,b.hovered(),true);
 let pos=r.left_center()+vec2(23.,0.);
 ui.painter().rect_filled(Rect::from_center_size(pos,Vec2::splat(35.)),11,acc_color().gamma_multiply(0.13+0.12*level));
 mark(ui,pos,icon,18.,acc_color());
 let width=(r.width()-84.).max(28.);
 truncated(ui,r.left_center()+vec2(52.,-10.),label,semibold(15.),txt_color(),width);
 truncated(ui,r.left_center()+vec2(52.,11.),sub,font(13.),dim_color(),width);
 mark(ui,r.right_center()-vec2(18.-level*2.,0.),"chevron-right",16.,motion::mix(dim_color(),acc_color(),level));
 if b.clicked(){self.settings_page=14+i;}
}
ui.separator();
let run=kit::row(ui,"sliders-horizontal",t("Пройти быструю настройку","Run quick setup"),"");
qa_rect(ui,s,"qa_restart_setup",run.rect);
if run.clicked(){self.setup.request=true;close=true;}
   }
   19=>spell::spelling(ui,s,&mut cfg.spell,l),
   14=>{
 kit::toggle(ui,&mut cfg.classic_nav,t("Классические категории","Classic categories"));
    if !cfg.classic_nav{
 for (flag,name) in [(false,t("Управление папками","Manage folders")),(true,t("Рекомендуемые папки","Recommended folders"))]{
 let entry=kit::row(ui,if flag{"list-filter"}else{"folder-open"},name,"");
 qa_rect(ui,s,if flag{"qa_rec_link"}else{"qa_mine_link"},entry.rect);
 if entry.clicked(){self.nav.show_folders(flag,Some(page));close=true;}
 }
}
let scope=format!("{}-{}-{}",s.slot,s.chat.dm_scope,s.chat.team);
let folder=self.desktop.folders().entry(scope).or_default();
if !cfg.classic_nav{
 kit::toggle(ui,&mut cfg.narrow_folders,t("Папки без подписей","Folder icons only"));
 kit::toggle(ui,&mut cfg.avatars,t("Только аватары чатов","Chat avatars only"));
}
kit::toggle(ui,&mut cfg.hide_empty,t("Скрывать пустые категории","Hide empty categories"));
nav::filed_switch(ui,folder,l);
if jira_link&&!cfg.classic_nav{
 kit::section(ui,"Jira");let mut on=folder.has_jira();
 kit::setting(ui,"folder-open","Папка Jira","Сотрудники из активных заявок",&mut on);
 if on!=folder.has_jira(){folder.toggle_jira(on)}
 if on{let mut grouped=folder.grouped();kit::setting(ui,"list","Группировать по заявкам","Объединять заявки с одинаковыми участниками",&mut grouped);if grouped!=folder.grouped(){folder.jira_by_issue=Some(grouped);}}
}
   }
   15=>{
 if cfg!(windows) && kit::row(ui,"users-round","Active Directory",ad_status).clicked(){section=Some(7)}
 if s.ad.active(){
 ad::names(ui,&mut cfg.ad,l);ad::retention(ui,&mut cfg.ad,Some(&s.ad));
 if ui.add(button("Очистить кэш имён")).clicked(){s.ad.erase()}
 }else{
 #[cfg(windows)] ui.label(small("Для русских ФИО и поиска по каталогу подключите справочник Windows."));
 }
 kit::section(ui,"Отображение в Mattermost");
 for (i,v) in ["Согласно Mattermost","Имя и фамилия","Никнейм","Логин"].iter().enumerate(){if kit::choice(ui,cfg.names==i as u8,v).clicked(){cfg.names=i as u8;}}
 local_names(ui, cfg, l);
   }
   16=>{
 if kit::row(ui,"panels-top-left","Jira",jira_status).clicked(){section=Some(6)}
 if cfg!(windows) && kit::row(ui,"users-round","Active Directory",ad_status).clicked(){section=Some(7)}
 if !cfg.jira.base.is_empty(){kit::setting(ui,"panels-top-left","Синхронизация Jira","Выключение приостановит обмен, сохранив подключение.",&mut cfg.jira.enabled);}
 super::jira::preferences(ui,cfg);
 if jira_link&&kit::row(ui,"folder-open","Настроить папку Jira","").clicked(){self.settings_page=14;}
   }
   17=>{
chat_choices(ui,s,cfg,l);
event_setting(ui,&mut cfg.hide_joins,&mut cfg.hide_events,l);
kit::toggle(ui,&mut cfg.ctrl_enter,t(desktop_text!("Отправлять по Ctrl+Enter","Отправлять по ⌘Enter"),desktop_text!("Send with Ctrl+Enter","Send with ⌘Enter")));
   }
   18=>{
let mut quick=!cfg.hide_quick;kit::toggle(ui,&mut quick,t("Быстрые реакции в меню сообщения","Quick reactions in the message menu"));cfg.hide_quick=!quick;
kit::section(ui,&format!("{}   {} / 6",t("Быстрые реакции","Quick reactions"),s.chat.quick.favorites.len()));
ui.label(small(t("До шести избранных. Перетащите для сортировки или нажмите, чтобы убрать.","Pick up to six. Drag to reorder, click to remove.")));
let favorites=s.chat.quick.favorites.clone();
let mut remove=None;let mut move_to=None;
ui.horizontal_wrapped(|ui|{
  let drag=ui.make_persistent_id(("quick-sort",s.slot,&s.chat.dm_scope));
  for (i,key) in favorites.iter().enumerate(){
    let (r,b)=ui.allocate_exact_size(Vec2::splat(35.),Sense::click_and_drag());
    ui.painter().rect_filled(r,9,if b.hovered(){selected_color()}else{field_color()});
    popup::glyph(ui,&mut self.media,&s.chat,key,r.center(),22.);
    if b.drag_started(){ui.data_mut(|d|d.insert_temp(drag,i));}
    if b.dragged() && let Some(at)=b.interact_pointer_pos(){ui.ctx().set_cursor_icon(CursorIcon::Grabbing);let n=ui.ctx().layer_painter(LayerId::new(Order::Tooltip,drag));n.circle_filled(at,18.,selected_color());n.text(at,Align2::CENTER_CENTER,rich::emoji(key).chars().take(3).collect::<String>(),font(16.),txt_color());}
    if b.contains_pointer()&&let Some(from)=ui.data(|d|d.get_temp::<usize>(drag)){
      ui.painter().rect_stroke(r,9,Stroke::new(1.5_f32,acc_color()),StrokeKind::Inside);
      if ui.input(|v|v.pointer.primary_released()){move_to=Some((from,i))}
    }
    if b.on_hover_cursor(CursorIcon::Grab).on_hover_text(format!("{} :{key}:",t("Убрать","Remove"))).clicked(){remove=Some(key.clone());}
  }
  if !ui.input(|v|v.pointer.primary_down()){ui.data_mut(|d|d.remove::<usize>(drag));}
  if favorites.len()<6 && ui.add(primary(t("+ Добавить","+ Add"))).clicked(){s.chat.extra.picker_query.clear();s.chat.extra.picker_group=0;s.chat.extra.picker=Some("favorite/".into());}
});
let q=&mut s.chat.quick;
if let Some(n)=remove{q.toggle(n)}
if let Some((from,to))=move_to&&from!=to&&from<q.favorites.len(){let n=q.favorites.remove(from);q.favorites.insert(to,n);q.dirty=true;}
if ui.add_enabled(!q.history.is_empty()||!s.chat.extra.recent.is_empty(),button(t("Очистить историю частых реакций","Clear frequent reactions"))).clicked(){q.history.clear();s.chat.extra.recent.clear();q.dirty=true;}
   }

   6|9=>{
    self.desktop.alert_settings(ui,l,cfg,&self.dock.webs,s.chat.online,page==9);
    if page==6{
    ui.collapsing(t("Какие сообщения присылает Mattermost","Mattermost delivery preferences"),|ui|{
    let mode=s.chat.me.notify_props["desktop"].as_str().unwrap_or("").to_owned();
    for (key,label) in [("all",t("Все сообщения","All messages")),("mention",t("Личные и упоминания","DMs and mentions")),("none",t("Выключены","Off"))]{
    if kit::choice(ui,mode==key,label).clicked() && mode!=key{s.command(Command::Notify(key.to_owned()))}
    }});
    }
   }
   7=>{
    if kit::person(ui,&me.title(),&format!("@{}",me.username),&me.id,true).clicked(){s.profile(&me.id.clone());}
    ui.label(small(&s.api.as_ref().unwrap().base));
    if kit::row(ui,"settings-2",t("Управление аккаунтами","Manage accounts"),"Mattermost").clicked(){services=true;}
    if kit::command(ui,"log-out",t("Выйти из аккаунта","Sign out"),true,false).clicked(){s.confirm_logout=true;close=true;}
   }
   10=>{
    kit::toggle(ui,&mut cfg.shortcuts,t(desktop_text!("Переключать сервисы по Ctrl+1…9","Переключать сервисы по ⌘1…9"),desktop_text!("Switch services with Ctrl+1…9","Switch services with ⌘1…9")));
    for (key,caption) in [(desktop_text!("Ctrl+K","⌘K"),t("Глобальный поиск","Global search")),(desktop_text!("Ctrl+F","⌘F"),t("Поиск по чату","Search chat")),(desktop_text!("Ctrl+Shift+F","⇧⌘F"),t("Поиск в обсуждении","Search thread")),(desktop_text!("Alt+↑ / ↓","⌥↑ / ↓"),t("Сменить папку","Switch folder")),(desktop_text!("Alt+←","⌥←"),t("Вернуться в чат","Previous chat")),("Shift+Enter",t("Новая строка","Line break")),("Esc",t("На уровень назад","Go back")),(desktop_text!("Ctrl+± / 0","⌘± / 0"),t("Масштаб активного окна","Zoom active window"))]{kit::shortcut(ui,caption,key);}
   }
   11=>{
    if s.chat.extra.plugins.iter().any(|p|p=="playbooks")&&kit::row(ui,"list","Playbooks","").clicked(){s.playbooks(true,0,None)}
    kit::section(ui,t("Плагины сервера","Server plugins"));
    if s.chat.extra.plugins.is_empty(){ui.label(small(t("Нет доступных плагинов","No available plugins")));}
    for plugin in &s.chat.extra.plugins{ui.label(plugin);}
    if kit::row(ui,"settings-2",t("Параметры сервисов и диагностика","Service options and diagnostics"),"").clicked(){services=true;}
   }
   _=>{ui.vertical_centered(|ui|{ui.image((self.logo.id(),Vec2::splat(56.)));});self.upgrade.controls(ui,l,s);
contact(ui,l);}
   }
   if let Some(e)=s.error{kit::error(ui,&l.error(e))}
  });});
        let exit = modal.should_close();
        if services||section.is_some() {
            s.dismiss();
            self.dock.native_settings(s.slot);
            self.dock.select(ctx, s, services::Page::Settings);
            if let Some(selected)=section{self.dock.settings_section=selected}
        } else if close || exit && page == 0 {
            s.leave_preferences()
        } else if back || exit {
            if page>=14{self.settings_page=5;}else if page == 13 {
                self.wall.cancel();
                self.settings_page = 2;
            } else {
                self.settings_page = 0;
            }
        }
    }
}

pub(super) const SUPPORT_URL: &str = "https://t.me/bebmah";
pub(super) fn telegram(ui: &Ui, center: Pos2) {
    let p = ui.painter();
    p.circle_filled(center, 14., Color32::from_rgb(35, 157, 220));
    let points = [
        (-9., -0.1),
        (8.2, -6.8),
        (5.4, 7.2),
        (-2.2, 1.9),
        (4.5, -3.9),
        (-4.2, 1.5),
    ];
    for tri in [[0, 1, 5], [1, 4, 5], [1, 2, 4], [4, 2, 3]] {
        p.add(Shape::convex_polygon(
            tri.into_iter()
                .map(|i| center + vec2(points[i].0, points[i].1))
                .collect(),
            Color32::WHITE,
            Stroke::NONE,
        ));
    }
}
pub(super) fn contact(ui: &mut Ui, l: Lang) -> (Rect, Rect) {
    let t = |a, b| l.t(a, b);
    ui.separator();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.), Sense::hover());
        telegram(ui, r.center());
        let link = ui.hyperlink_to(
            t(
                "Разработчик · Telegram @bebmah",
                "Developer · Telegram @bebmah",
            ),
            SUPPORT_URL,
        );
        let copy = tool(ui, "copy", t("Скопировать контакт", "Copy contact"), 30.);
        if copy.clicked() {
            ui.ctx().copy_text("@bebmah".into());
        }
        (link.rect, copy.rect)
    })
    .inner
}
#[cfg(test)]
mod contact_tests {
    use super::*;
    #[test]
    fn deferred_zoom_commits_on_release(){
        let ctx=Context::default();
        let mut current=100;
        let mut pos=Pos2::ZERO;
        for i in 0..8{
            if i>=3 && i<=5{pos.x+=42.;}
            let mut events=vec![Event::PointerMoved(pos)];
            if matches!(i,2|6){events.push(Event::PointerButton{pos,button:PointerButton::Primary,pressed:i==2,modifiers:Default::default()});}
            let _=ctx.run(RawInput{events,..Default::default()},|ctx|{
                CentralPanel::default().show(ctx,|ui|{
                    ui.spacing_mut().slider_width=250.;
                    let r=deferred_zoom(ui,&mut current);
                    if i==0{pos=r.rect.left_center()+vec2(61.,0.);}
                });
            });
            if i<6 {assert_eq!(current,100)}else{assert!(current>140)}
        }
    }
    #[test]
    fn telegram_is_click_only() {
        for lang in [Lang(false), Lang(true)] {
            let ctx = Context::default();
            let mut loc = (Rect::NOTHING, Rect::NOTHING);
            let draw = |events, loc: &mut (Rect, Rect)| {
                ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            *loc = contact(ui, lang);
                        });
                    },
                )
                .platform_output
                .commands
            };
            for _ in 0..2 {
                assert!(draw(vec![], &mut loc).is_empty());
            }
            for (pos, link) in [(loc.1.center(), false), (loc.0.center(), true)] {
                for pressed in [true, false] {
                    let result = draw(
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        &mut loc,
                    );
                    if pressed {
                        assert!(result.is_empty());
                        continue;
                    }
                    if link {
                        assert!(
                            matches!(&result[..],[OutputCommand::OpenUrl(u)] if u.url=="https://t.me/bebmah")
                        )
                    } else {
                        assert!(matches!(&result[..],[OutputCommand::CopyText(t)] if t=="@bebmah"))
                    }
                }
            }
        }
    }
}

#[test]
fn guide_defaults_and_migration(){
 let mut p=services::Prefs::default();assert!(p.inline_for("a"));
 p.flat_chosen.insert("a".into());assert!(!p.inline_for("a")&&p.inline_for("b"));
 let old:services::Prefs=serde_json::from_str(r#"{"flat_dms":["b"],"chat_setup":["a","b"]}"#).unwrap();
 assert!(!old.inline_for("a")&&old.inline_for("b"));
 let restored:services::Prefs=serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();assert!(!restored.inline_for("a"));
}
#[test]
fn guide_upgrade_only_once_and_preferences_preserved(){
    let ctx=Context::default();
    let mut app=App::new(&ctx,false);
    app.state.isolated=false;
    app.setup.stamp=Some("update-1".into());
    app.dock.cfg.strip=0;app.dock.cfg.ctrl_enter=true;app.dock.cfg.hide_quick=true;app.dock.cfg.spell.tech=true;
    app.setup_start(&ctx);
    let g=app.setup.draft.take().unwrap();
    assert!(g.intro==Intro::News && !g.compact&&g.ctrl&&!g.quick&&g.spell.tech);
    app.dock.cfg.news_seen=env!("MF_VERSION").into();
    app.setup.stamp=Some("update-2".into());
    app.state.isolated=true;
    app.setup_start(&ctx);
    assert!(!app.initial_choices());
    app.setup.request=true;app.setup_start(&ctx);
    assert!(app.setup.draft.take().unwrap().intro==Intro::Full);
    let cfg=services::Prefs::default();
    assert!(cfg.strip==2&&cfg.animations&&cfg.link_cards&&cfg.flat_default&&!cfg.classic&&!cfg.ctrl_enter&&!cfg.wheel_zoom&&!cfg.hide_joins);
    assert!(cfg.spell.enabled&&cfg.spell.ru&&cfg.spell.en&&!cfg.spell.tech&&!cfg.hide_quick&&!cfg.ad.enabled&&!cfg.jira.enabled);
}
#[test]
fn setup_only_on_interactive_install_and_reinstall() {
    let ctx = Context::default();
    let mut app = App::new(&ctx, false);
    app.state.isolated = false;
    app.setup.stamp = Some("install".into());
    app.setup.defer = true;
    app.setup_start(&ctx);
    assert!(!app.initial_choices());
    app.setup.defer = false;
    app.setup_start(&ctx);
    assert!(app.initial_choices());
    let draft = app.setup.draft.take().unwrap();
    assert!(draft.scope.is_empty());
    assert_eq!(draft.step, 0);
    app.dock.cfg.setup_stamp = "install".into();
    app.setup_start(&ctx);
    assert!(!app.initial_choices());
    app.setup.stamp = Some("reinstall".into());
    app.dock.cfg.classic = true;
    app.dock.cfg.preview_mode = Some(2);
    app.setup_start(&ctx);
    let guide = app.setup.draft.take().unwrap();
    assert!(guide.intro==Intro::Again);
    assert!(guide.classic);
    assert_eq!(guide.level, 2);
    app.state.isolated = true;
}
