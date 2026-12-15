use super::*;

// The preview is local and never displays real names or messages.
fn chat_choices(ui: &mut Ui, s: &mut Controller, cfg: &mut services::Prefs, l: Lang) {
    let t = |a, b| l.t(a, b);
    let mut flat = s.chat.inline_dm;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 12, bg_color());
    let left = r.left() + 14.;
    let right = r.right() - 14.;
    let top = r.top() + 12.;
    let classic = cfg.classic;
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
    if flat {
        painter.rect_filled(place(x + 10., y + 7., 3., 15.), 2, acc_color());
        text(
            ui,
            pos2(x + 19., y + 14.),
            question,
            semibold(12.),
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
    ui.add_space(6.);
    kit::toggle(
        ui,
        &mut flat,
        t(
            "Личные сообщения без обсуждений",
            "Show replies inline in direct messages",
        ),
    );
    ui.label(small(t(
        "Показывать ответы прямо в личной переписке, с цитатой исходного сообщения",
        "Show replies directly in one-to-one chats with a quote of the original post.",
    )));
    if flat != s.chat.inline_dm {
        let key = s.chat.dm_scope.clone();
        if flat {
            cfg.flat_dms.insert(key);
        } else {
            cfg.flat_dms.remove(&key);
        }
        s.set_inline_dm(flat);
    }
    ui.add_space(4.);
    kit::toggle(
        ui,
        &mut cfg.classic,
        t(
            "Классический вид без пузырьков",
            "Classic view without bubbles",
        ),
    );
    ui.label(small(t(
        "Все сообщения выровнены по левому краю.",
        "All messages are aligned to the left.",
    )));
}
impl App {
    pub(super) fn initial_choices(&self) -> bool {
        let s = &self.state;
        !s.isolated
            && !s.chat.dm_scope.is_empty()
            && !self.dock.cfg.chat_setup.contains(&s.chat.dm_scope)
            && matches!(s.chat.panel, Panel::Closed)
            && s.chat.extra.viewer.is_none()
            && s.chat.reminder.is_none()
            && s.chat.desk.dialog.is_none()
            && !self.nav.modal()
    }
    pub(super) fn first_chat(&mut self, ctx: &Context) {
        if !self.initial_choices() {
            return;
        }
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let mut done = false;
        let modal = kit::modal("first_chat").show(ctx, |ui| {
            kit::sheet(ctx, ui, 428.);
            done = kit::heading(ui, l, t("Настройте чаты", "Set up chats"), false).1;
            kit::scroll(ctx, "first_chat_choices", 156.).show(ui, |ui| {
                chat_choices(ui, &mut self.state, &mut self.dock.cfg, l);
                ui.add_space(6.);
                ui.separator();
                ui.label(small(t(
                    "Изменить выбор можно в «Настройки → Удобства».",
                    "You can change these options in Settings → Convenience.",
                )));
            });
            ui.add_space(6.);
            done |= ui
                .add_sized([ui.available_width(), 40.], primary(t("Готово", "Done")))
                .clicked();
        });
        if done || modal.should_close() {
            self.dock
                .cfg
                .chat_setup
                .insert(self.state.chat.dm_scope.clone());
            self.desktop.persist(&self.dock.cfg);
            ctx.request_repaint();
        }
    }

    pub(super) fn preferences(&mut self, ctx: &Context) {
        if !matches!(self.state.chat.panel, Panel::Settings) {
            self.settings_page = 0;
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
  (back,close)=kit::heading(ui,l,if page==0{t("Настройки","Settings")}else{rows[page-1].1},page!=0);
  kit::scroll(ctx,("settings",page),120.).show(ui,|ui|{
   let me=&s.chat.me;
   match page{
   0=>{
    if kit::person(ui,&me.title(),t("Мой профиль и статус","My profile and status"),&me.id,true).clicked(){s.profile(&me.id.clone())}
    ui.add_space(6.);
    for (i,(icon,label)) in rows.iter().enumerate(){
    let b=kit::row(ui,icon,label,"");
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
    kit::section(ui,t("При запуске и закрытии","Startup and closing"));
    self.desktop.general(ui,l,s.isolated);
    kit::toggle(ui,&mut cfg.mm_auto,t("Запускать Mattermost","Start Mattermost"));
   }
   2=>{
    kit::section(ui,t("Тема","Theme"));
    let b=kit::toggle(ui,&mut self.light,t("Светлая тема","Light theme"));
    qa_rect(ui,s,"qa_light",b.rect);
    kit::toggle(ui,&mut cfg.compact_rows,t("Компактный список чатов","Compact chat list"));
    kit::section(ui,t("Размер сообщения","Message size"));
    ui.add(Slider::new(&mut cfg.text_size,13..=20));
    Frame::NONE.fill(field_color()).inner_margin(12).corner_radius(12).show(ui,|ui|{ui.label(RichText::new(t("Так выглядит текст переписки","A preview of the message text")).size(cfg.text_size as f32));});
   }
   3=>{
    kit::toggle(ui,&mut cfg.classic_nav,t("Классические категории","Classic categories"));
    if !cfg.classic_nav {
     if kit::row(ui,"folder-open",t("Управление папками","Manage folders"),"").clicked(){self.nav.manage=true;close=true;}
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
     ui.radio_value(&mut cfg.names,i as u8,*v);}
    kit::toggle(ui,&mut cfg.transliterate,t("Кириллица для знакомых имён","Transliterate known Russian names"));
    ui.label(small(t("Только на этом устройстве. Сервер определяет видимость имён.","Only on this device. Name visibility depends on the server.")));
   }
   5=>{
    chat_choices(ui,s,cfg,l);
    ui.separator();
    kit::section(ui,t("Входящие сообщения","Incoming messages"));
    kit::toggle(ui,&mut cfg.link_cards,t("Показывать ссылки на сообщения как цитаты","Show message links as quotes"));
    ui.label(small(t("Вместо ссылки в начале ответа вы увидите автора и текст. Нажмите на цитату, чтобы перейти к оригиналу.","See the author and text instead of a link at the start of a reply. Click the quote to jump to the original.")));
   }
   6|9=>{
    self.desktop.alert_settings(ui,l,cfg,&self.dock.webs,s.chat.online,page==9);
    if page==6{
    ui.collapsing(t("Какие сообщения присылает Mattermost","Mattermost delivery preferences"),|ui|{
    let mut mode=s.chat.me.notify_props["desktop"].as_str().unwrap_or("").to_owned();
    for (key,label) in [("all",t("Все сообщения","All messages")),("mention",t("Личные и упоминания","DMs and mentions")),("none",t("Выключены","Off"))]{
    if ui.radio_value(&mut mode,key.to_owned(),label).changed(){s.command(Command::Notify(mode.clone()))}
    }});
    }
   }
   7=>{
    if kit::person(ui,&me.title(),&format!("@{}",me.username),&me.id,true).clicked(){s.profile(&me.id.clone());}
    ui.label(small(&s.api.as_ref().unwrap().base));
    kit::section(ui,t("Сменить аккаунт","Switch account"));
    ui.label(small(t("Смена аккаунта очищает черновики в памяти. Несохранённая сессия завершится.","Switching clears drafts and ends an unsaved session.")));
    ui.horizontal_wrapped(|ui|{for slot in 0..8{if ui.selectable_label(s.slot==slot,(slot+1).to_string()).clicked()&&s.slot!=slot{s.switch(slot);break}}});
    if ui.add(button(t("Выйти из аккаунта","Sign out"))).clicked(){s.confirm_logout=true;close=true;}
   }
   10=>{
    kit::toggle(ui,&mut cfg.shortcuts,t("Переключать сервисы по Ctrl+1…9","Switch services with Ctrl+1…9"));
    for (key,caption) in [("Ctrl+K",t("Глобальный поиск","Global search")),("Ctrl+F",t("Поиск по чату","Search chat")),("Ctrl+Shift+F",t("Поиск в обсуждении","Search thread")),("Alt+↑ / ↓",t("Сменить папку","Switch folder")),("Alt+←",t("Вернуться в чат","Previous chat")),("Shift+Enter",t("Новая строка","Line break")),("Esc",t("На уровень назад","Go back")),("Ctrl+± / 0",t("Масштаб eXpress","eXpress zoom"))]{ui.horizontal(|ui|{ui.add_sized([138.,30.],Label::new(title(key,14.)));ui.label(caption);});}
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
            self.dock.select(ctx, s, services::Page::Settings);
        } else if close || exit && page == 0 {
            s.leave_preferences()
        } else if back || exit {
            self.settings_page = 0;
        }
    }
}

pub(super) fn contact(ui: &mut Ui, l: Lang) -> (Rect, Rect) {
    let t = |a, b| l.t(a, b);
    ui.separator();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.), Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 14., Color32::from_rgb(35, 157, 220));
        let pts = [
            (-9., 0.),
            (8., -7.),
            (5., 7.),
            (-2., 2.),
            (4., -4.),
            (-4., 1.),
        ];
        let pt = |(x, y)| r.center() + vec2(x, y);
        for [i, j, k] in [[0, 1, 5], [1, 2, 3], [1, 3, 4]] {
            ui.painter().add(Shape::convex_polygon(
                vec![pt(pts[i]), pt(pts[j]), pt(pts[k])],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        let link = ui.hyperlink_to(
            t(
                "Разработчик · Telegram @bebmah",
                "Developer · Telegram @bebmah",
            ),
            "https://t.me/bebmah",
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
