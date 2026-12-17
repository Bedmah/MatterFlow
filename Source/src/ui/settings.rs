use super::*;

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
            field_color(),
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
pub(super) struct Setup {
    stamp: Option<String>,
    defer: bool,
    request: bool,
    draft: Option<Guide>,
    resume: Option<Page>,
}
struct Guide {
    page: Page,
    identity: String,
    scope: String,
    step: usize,
    folders_only: bool,
    light: bool,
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
            page,
            identity,
            scope,
            manual,
            step: usize::from(folders_only),
            folders_only,
            light: self.light,
            compact: cfg.strip == 2,
            classic: cfg.classic,
            flat: v.is_some_and(|v| v.chat.inline_dm),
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
        let signed = self.dock.controller(&self.state, page).is_some_and(|s| {
            !account_key(s).is_empty()
                && !cfg.chat_setup.contains(&s.chat.dm_scope)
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
        let p = if page == Page::Settings {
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
        self.setup.request = false;
    }
    pub(super) fn first_chat(&mut self, ctx: &Context) {
        let Some(mut g) = self.setup.draft.take() else {
            return;
        };
        let l = self.lang;
        let t = |a, b| l.t(a, b);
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
            g.hide = tmp.hide;
            g.flat = tmp.flat;
        }
        let web = g.page.web();
        let active = !web && !g.scope.is_empty();
        if web {
            g.step = 0;
            g.folders_only = false;
        }
        let count = if web {
            1
        } else if active {
            3
        } else {
            2
        };
        let restore = !self.dock.cfg.chat_setup.is_empty()
            || g.manual
            || !self.dock.cfg.setup_stamp.is_empty();
        let res=kit::modal("first_chat").show(ctx,|ui|{
       kit::sheet(ctx,ui,480.);
       let (back,x)=kit::heading(ui,l,t("Быстрая настройка","Quick setup"),false);skip=x||back;
       if !g.folders_only{
        let(r,_)=ui.allocate_exact_size(vec2(ui.available_width(),5.),Sense::hover());
        let w=(r.width()-6.*(count-1) as f32)/count as f32;
        for j in 0..count{ui.painter().rect_filled(place(r.left()+j as f32*(w+6.),r.top(),w,4.),2,if j<=g.step{acc_color()}else{field_color()});}
       }
       let h=[t("Рабочее пространство","Workspace"),t("Папки","Folders"),t("Уведомления и переписка","Notifications and chats")][g.step];
       kit::section(ui,h);
       kit::scroll(ctx,("quick-step",g.step),216.).show(ui,|ui|{
       match g.step{
        0=>{
          ui.horizontal_wrapped(|ui|{
            for &page in &self.dock.cfg.order{
              let label=if let Some(v)=self.dock.controller(&self.state,page)&&v.api.is_some(){v.chat.me.title()}else{self.dock.label(page)};
              let b=ui.selectable_label(page==g.page,label);qa_rect(ui,&self.state,if page.web(){"qa_guide_web"}else{"qa_guide_native"},b.rect);
 if b.clicked(){pick=Some(page)}
            }
          });
          if !web && !active{ui.label(small(t("Войти можно после настройки. Папки предложим при подключении Mattermost.","Sign in after setup. Choose folders when you connect Mattermost.")));}
          ui.label(small(t("Общие настройки MatterFlow","Shared MatterFlow settings")));kit::setting(ui,"layout-grid",t("Светлая тема","Light theme"),"",&mut g.light);
          kit::setting(ui,"panel-left",t("Компактная панель сервисов","Compact service bar"),"",&mut g.compact);
          if !web{kit::setting(ui,"message-circle",t("Классический вид без пузырьков","Classic view without bubbles"),"",&mut g.classic);
          let old=IS_LIGHT.replace(g.light);sample(ui,l,g.classic,g.flat,g.quotes);IS_LIGHT.set(old);}else{ui.label(small(t("Оформление переписки и уведомлений меняется в eXpress.","Manage chat appearance and notifications in eXpress.")));}
        }
        1=>{
          for(i,(icon,label,hint))in [
            ("inbox",t("Непрочитанные","Unread"),t("Чаты с новыми сообщениями","Chats with new messages")),
            ("at-sign",t("Упоминания","Mentions"),t("Где вас упомянули","Where you were mentioned")),
            ("message-circle",t("Личные","Direct"),t("Один на один","One-to-one chats")),
            ("users-round",t("Группы","Groups"),t("Личные беседы с несколькими людьми","Group messages")),
            ("hash",t("Каналы","Channels"),t("Открытые и закрытые","Public and private"))
          ].into_iter().enumerate(){kit::setting(ui,icon,label,hint,&mut g.flags[i]);}
          ui.separator();kit::setting(ui,"list-filter",t("Скрывать чаты из папок в «Все»","Hide filed chats in All"),"",&mut g.hide);
        }
        _=>{
          for (i,name) in [t("Отправитель и сообщение","Sender and message"),t("Только отправитель","Sender only"),t("Скрывать содержимое","Hide content"),t("Отключить уведомления","Turn off notifications")].into_iter().enumerate(){
           if kit::choice(ui,g.level==i as u8,name).clicked(){g.level=i as u8}
          }
          Frame::NONE.fill(field_color()).corner_radius(10).inner_margin(10).show(ui,|ui|{
            ui.set_width(ui.available_width());ui.label(title(if g.level<2{t("Анна · Студия","Anna · Studio")}else if g.level==2{t("Новое сообщение","New message")}else{t("Показ выключен","Notifications off")},14.));
            if g.level==0{ui.label(small(t("Встречаемся в 11:00","See you at 11:00")));}
          });
          kit::setting(ui,"volume-2",t("Звуки Mattermost","Mattermost sounds"),"",&mut g.sound);
          if active{kit::setting(ui,"reply",t("Личные сообщения без обсуждений","Inline replies in DMs"),"",&mut g.flat);}
          kit::setting(ui,"quote",t("Ссылки на сообщения как цитаты","Message links as quotes"),"",&mut g.quotes);
          ui.label(small(t("Изменить выбор можно в «Настройки → Удобства».","You can revisit these choices in Settings → Convenience.")));
        }
       }});
       ui.separator();
       ui.horizontal_wrapped(|ui|{
        if g.step!=0&&!g.folders_only{
          let b=ui.add(button(t("Назад","Back")));qa_rect(ui,&self.state,"qa_guide_back",b.rect);
          if b.clicked(){g.step=if active{g.step-1}else{0}}
        }
        let b=ui.add(button(if restore{t("Оставить как есть","Keep current")}else{t("Пропустить","Skip")}));qa_rect(ui,&self.state,"qa_guide_skip",b.rect);skip|=b.clicked();
        let done=web||g.step==2||g.folders_only;
        let b=ui.add(primary(if done{t("Готово","Done")}else{t("Далее","Next")}));qa_rect(ui,&self.state,"qa_guide_next",b.rect);
        if b.clicked(){if done{commit=true}else{g.step=if active{g.step+1}else{2}}}
       });
    });
        if let Some(page) = pick {
            let tmp = self.guide_seed(page, g.manual, false);
            g.page = page;
            g.step = 0;
            g.classic = tmp.classic;
            g.quotes = tmp.quotes;
            g.level = tmp.level;
            g.sound = tmp.sound;
            g.identity = tmp.identity;
            g.scope = tmp.scope;
            g.flags = tmp.flags;
            g.hide = tmp.hide;
            g.flat = tmp.flat;
        }
        if !skip && !commit && !res.should_close() {
            self.setup.draft = Some(g);
            return;
        }
        let apply = commit && !skip && !res.should_close();
        if let Some(stamp) = self.setup.stamp.take() {
            self.dock.cfg.setup_stamp = stamp;
        }
        if !g.manual && !web {
            self.dock.cfg.deferred_folders = apply && !active;
            self.dock.cfg.setup_skip = !active && !apply;
        }
        if active {
            self.dock.cfg.chat_setup.insert(g.identity.clone());
        }
        if apply {
            if active {
                let pref = self.desktop.folders().entry(g.scope).or_default();
                pref.apply_flags(g.flags);
                pref.hide_filed = g.hide;
                if !g.folders_only
                    && let Some(s) = self.dock.controller_mut(&mut self.state, g.page)
                    && s.chat.inline_dm != g.flat
                {
                    s.set_inline_dm(g.flat);
                    if g.flat {
                        self.dock.cfg.flat_dms.insert(g.identity);
                    } else {
                        self.dock.cfg.flat_dms.remove(&g.identity);
                    }
                }
            }
            if !g.folders_only {
                let cfg = &mut self.dock.cfg;
                self.light = g.light;
                if g.compact != (cfg.strip == 2) {
                    cfg.strip = if g.compact { 2 } else { 0 }
                }
                if !web {
                    cfg.classic = g.classic;
                    cfg.link_cards = g.quotes;
                    if g.level != cfg.level(false) {
                        cfg.preview_mode = Some(g.level);
                        cfg.private = g.level >= 2
                    }
                }
            }
        }
        let sound = if apply && !web && !g.folders_only {
            g.sound
        } else {
            self.desktop.setup_audio()
        };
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
        if std::mem::take(&mut self.state.chat.quick.setup) {
            self.settings_page = 5;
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
        let cfg = &mut self.dock.cfg;
        let modal=kit::modal("preferences").show(ctx,|ui|{
  kit::sheet(ctx,ui,480.);
  (back,close)=kit::heading(ui,l,if page==0{t("Настройки","Settings")}else if page==13{t("Фон чата","Chat background")}else{rows[page-1].1},page!=0);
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
    ui.separator();ui.vertical_centered(|ui|{ui.label(small(concat!("MatterFlow  ",env!("CARGO_PKG_VERSION")," Beta")));});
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
    let b=kit::toggle(ui,&mut self.light,t("Светлая тема","Light theme"));
    qa_rect(ui,s,"qa_light",b.rect);
let wall=kit::row(ui,"image",t("Фон чата","Chat background"),"");
qa_rect(ui,s,"qa_background",wall.rect);if wall.clicked(){self.wall.cancel();self.settings_page=13;}
    kit::toggle(ui,&mut cfg.compact_rows,t("Компактный список чатов","Compact chat list"));
    kit::section(ui,t("Масштаб интерфейса","Interface zoom"));
    ui.horizontal_wrapped(|ui|{
        ui.spacing_mut().slider_width=(ui.available_width()-174.).clamp(92.,340.);
        let old=cfg.interface_zoom;
        ui.add(Slider::new(&mut cfg.interface_zoom,60..=200).step_by(5.).suffix("%"));
        if ui.button(t("Сбросить","Reset")).clicked(){cfg.interface_zoom=100}
        if old!=cfg.interface_zoom{ctx.set_zoom_factor(cfg.interface_zoom as f32/100.);}
    });
    kit::section(ui,t("Размер сообщения","Message size"));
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
    kit::toggle(ui,&mut cfg.hide_joins,t("Скрывать вход и выход участников","Hide channel joins and leaves"));
    kit::toggle(ui,&mut cfg.ctrl_enter,t("Отправлять по Ctrl+Enter","Send with Ctrl+Enter"));
    kit::section(ui,t("Отображение имён","Display names"));
    for (i,v) in [t("Согласно Mattermost","Mattermost default"),t("Имя и фамилия","Full name"),t("Никнейм","Nickname"),t("Логин","Username")].iter().enumerate(){
     if kit::choice(ui,cfg.names==i as u8,v).clicked(){cfg.names=i as u8;}}
    kit::toggle(ui,&mut cfg.transliterate,t("Кириллица для знакомых имён","Transliterate known Russian names"));
    ui.label(small(t("Только на этом устройстве. Сервер определяет видимость имён.","Only on this device. Name visibility depends on the server.")));
   }
   5=>{
let run=kit::row(ui,"sliders-horizontal",t("Пройти быструю настройку","Run quick setup"),"");
qa_rect(ui,s,"qa_restart_setup",run.rect);
if run.clicked(){self.setup.request=true;close=true;}
kit::section(ui,t("Папки","Folders"));
    if !cfg.classic_nav{
 for (flag,name) in [(false,t("Управление папками","Manage folders")),(true,t("Рекомендуемые папки","Recommended folders"))]{
 let entry=kit::row(ui,if flag{"list-filter"}else{"folder-open"},name,"");
 qa_rect(ui,s,if flag{"qa_rec_link"}else{"qa_mine_link"},entry.rect);
 if entry.clicked(){self.nav.show_folders(flag,Some(page));close=true;}
 }
}
let scope=format!("{}-{}-{}",s.slot,s.chat.dm_scope,s.chat.team);nav::filed_switch(ui,self.desktop.folders().entry(scope).or_default(),l);
kit::section(ui,t("Переписка","Conversations"));
chat_choices(ui,s,cfg,l);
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
    kit::toggle(ui,&mut cfg.shortcuts,t("Переключать сервисы по Ctrl+1…9","Switch services with Ctrl+1…9"));
    for (key,caption) in [("Ctrl+K",t("Глобальный поиск","Global search")),("Ctrl+F",t("Поиск по чату","Search chat")),("Ctrl+Shift+F",t("Поиск в обсуждении","Search thread")),("Alt+↑ / ↓",t("Сменить папку","Switch folder")),("Alt+←",t("Вернуться в чат","Previous chat")),("Shift+Enter",t("Новая строка","Line break")),("Esc",t("На уровень назад","Go back")),("Ctrl+± / 0",t("Масштаб активного окна","Zoom active window"))]{kit::shortcut(ui,caption,key);}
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
        if services {
            s.dismiss();
            self.dock.native_settings(s.slot);
            self.dock.select(ctx, s, services::Page::Settings);
        } else if close || exit && page == 0 {
            s.leave_preferences()
        } else if back || exit {
            if page == 13 {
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
    assert!(guide.classic);
    assert_eq!(guide.level, 2);
    app.state.isolated = true;
}
