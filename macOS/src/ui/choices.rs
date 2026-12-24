//! Context actions bound to the exact account, team and resource clicked.
use super::*;
use crate::controller::Chat;
#[derive(Clone)]
enum Choice {
    Leave(String),
    Remove(String, bool),
    Notify(String),
}
fn token(c: &Chat) -> Id {
    Id::new(("action-sheet", nav::scope(c)))
}
pub(super) fn showing(ctx: &Context, c: &Chat) -> bool {
    ctx.data(|d| d.get_temp::<(Choice, bool)>(token(c)).is_some())
}
fn show(ui: &Ui, c: &Chat, v: Choice) {
    ui.ctx().data_mut(|d| d.insert_temp(token(c), (v, true)));
    ui.close();
    ui.ctx().request_repaint();
}
pub(super) fn remove(ui: &Ui, c: &Chat, key: &str, local: bool) {
    show(ui, c, Choice::Remove(key.into(), local))
}
pub(super) fn leave(ui: &Ui, c: &Chat, ch: &Channel) {
    show(ui, c, Choice::Leave(ch.id.clone()))
}
pub(super) fn notifications(ui: &mut Ui, c: &Chat, ch: &Channel, l: Lang, popup: bool) {
    if !c.members.contains_key(&ch.id) {
        return;
    }
    let name = l.t("Уведомления чата", "Chat notifications");
    let r = if popup {
        kit::command(ui, "bell", name, false, false)
    } else {
        kit::row(ui, "bell", name, "")
    };
    #[cfg(feature = "lab")]
    ui.ctx()
        .data_mut(|d| d.insert_temp(Id::new("qa_alerts"), r.rect));
    if r.clicked() {
        if popup {
            show(ui, c, Choice::Notify(ch.id.clone()))
        } else {
            ui.ctx()
                .data_mut(|d| d.insert_temp(token(c), (Choice::Notify(ch.id.clone()), true)));
        }
    }
}
#[cfg(test)]
pub(super) fn qa_alert_sheet(ctx:&Context,c:&Chat,ch:&str,expanded:bool){
    let id=token(c);
    ctx.data_mut(|d|{
        d.insert_temp(id,(Choice::Notify(ch.into()),false));
        if expanded{d.insert_temp(id.with(ch).with("server"),true);}
    });
}
impl App {
    pub(super) fn choice_sheet(&mut self, ctx: &Context) {
        let s = &mut self.state;
        let c = &s.chat;
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let id = token(c);
        let Some((choice, fresh)) = ctx.data_mut(|d| {
            let v = d.get_temp::<(Choice, bool)>(id);
            d.remove::<(Choice, bool)>(id);
            v
        }) else {
            return;
        };
        let mut close = false;
        let mut go = false;
        let mut cmd = None;
        let busy = s.running("command") || s.running("categories");
        let key = format!("{}-{}-{}", s.slot, c.dm_scope, c.team);
        let (heading, body, name, ico) = match &choice {
            Choice::Remove(k, local) => {
                let title = if *local {
                    self.desktop
                        .folders()
                        .get(&key)
                        .and_then(|p| p.local_title(k))
                } else {
                    c.extra
                        .categories
                        .iter()
                        .find(|f| {
                            f.id == *k
                                && f.kind == "custom"
                                && f.team_id == c.team
                                && f.user_id == c.me.id
                        })
                        .map(|f| f.display_name.clone())
                };
                let Some(title) = title else { return };
                (
                    if l.0 {
                        format!("Delete folder “{title}”?")
                    } else {
                        format!("Удалить папку «{title}»?")
                    },
                    if *local {
                        t(
                            "Фильтр исчезнет с этого устройства. Чаты и сообщения сохранятся.",
                            "This device will lose the filter. Chats and messages will stay.",
                        )
                    } else {
                        t(
                            "Папка исчезнет из Mattermost на всех устройствах. Чаты и сообщения сохранятся.",
                            "The folder will be removed from Mattermost on all devices. Chats and messages will stay.",
                        )
                    },
                    t("Удалить папку", "Delete folder"),
                    "trash-2",
                )
            }
            Choice::Leave(k) => {
                let Some(ch) = c
                    .channels
                    .iter()
                    .find(|f| f.id == *k && matches!(f.kind.as_str(), "O" | "P"))
                else {
                    return;
                };
                let title = ch.title(&c.me.id, &c.users);
                (
                    if l.0 {
                        format!("Leave “{title}”?")
                    } else {
                        format!("Выйти из «{title}»?")
                    },
                    if ch.kind == "O" {
                        t(
                            "История останется в канале. Вы сможете снова вступить в него.",
                            "History will stay in the channel. You can rejoin it later.",
                        )
                    } else {
                        t(
                            "Сообщения сохранятся у участников. Для возвращения понадобится приглашение.",
                            "Other members keep the messages. You will need an invitation to return.",
                        )
                    },
                    t("Выйти", "Leave"),
                    "log-out",
                )
            }
            Choice::Notify(k) => {
                let Some(ch) = c.channels.iter().find(|v| v.id == *k) else {
                    return;
                };
                (ch.title(&c.me.id, &c.users), "", "", "bell")
            }
        };
        let refresh = matches!(choice, Choice::Remove(_, false)) && c.extra.category_stale;
        let res = kit::modal("account-action").show(ctx, |ui| {
            kit::sheet(ctx, ui, 410.);
            if let Choice::Notify(ch) = &choice {
                close = kit::heading(ui, l, t("Уведомления чата", "Chat notifications"), false).1;
                ui.add(Label::new(small(&heading)).truncate())
                    .on_hover_text(&heading);
                let Some(m) = c.members.get(ch) else {
                    close = true;
                    return;
                };
                kit::scroll(ctx, "chat-alerts", 143.).show(ui, |ui| {
                    super::notify::chat(ui,l,&mut self.dock.cfg.signals,&c.dm_scope,ch);
                    let mut mute=m.notify_props["mark_unread"]=="mention";
                    let active = m.notify_props["desktop"].as_str().filter(|v|!v.is_empty()).unwrap_or("default");
                    let server_sound=m.notify_props["desktop_sound"].as_str().unwrap_or("default");
                    let disabled=mute||active=="none";
                    let current=self.dock.cfg.signals.get(&c.dm_scope,ch);
                    let mut sound=self.desktop.chat_sound(&c.dm_scope,ch);
                    let sound_hint=if disabled{t("Уведомления отключены в Mattermost","Disabled in Mattermost")}
                        else if server_sound=="off"{t("Звук выключен в Mattermost","Sound disabled in Mattermost")}
                        else if current.mode==3 || current.paused(crate::controller::alerts::now()){t("Сейчас уведомления без звука","Notifications are currently silent")}
                        else{""};
                    if ui.add_enabled_ui(!disabled && server_sound!="off" && !busy,|ui|{
                        kit::setting(ui,"volume-2",t("Звук","Sound"),sound_hint,&mut sound)
                    }).inner.clicked(){
                        self.desktop.set_chat_sound(&c.dm_scope,ch,sound);
                    }
                    let pref=self.desktop.folders().entry(key.clone()).or_default();
                    let mut show=!pref.skip_new.contains(ch);
                        let all=pref.inbox_in_all();
 if kit::setting(ui,"inbox",if all{t("Учитывать в счётчике «Все»","Count in All")}else{t("Показывать в «Новых»","Show in Unread")},
 if pref.suppress_all(){t("Счётчик скрыт. Включить его можно через ПКМ по «Все».","The counter is hidden. Right-click All to enable it.")}else if all{t("Пока «Новые» скрыты, их счётчик находится на «Все».","All carries the Unread counter while Unread is hidden.")}else{""},&mut show).clicked(){
                            if show {pref.skip_new.remove(ch);} else {pref.skip_new.insert(ch.clone());}
                        }
                        ui.separator();
                        let base=id.with(ch);
                    super::notify::exceptions(ui,l,&mut self.dock.cfg.signals,&c.dm_scope,ch,base.with("exceptions"));
                    let state=if mute{t("Заглушён","Muted")}else{match active{
                        "all"=>t("Все сообщения","All messages"),
                        "none"=>t("Выкл.","Off"),
                        "mention"=>t("Упоминания","Mentions"),
                        _=>t("По умолчанию","Default")
                    }};
                    if super::notify::disclosure(ui,base.with("server"),"settings-2","Mattermost",state){
                    ui.label(small(t("Синхронизируется с другими клиентами Mattermost.","Synced with your other Mattermost clients.")));
                    ui.add_enabled_ui(!busy,|ui|{
                        if kit::setting(ui,"bell-off",t("Заглушить в Mattermost","Mute in Mattermost"),
                            t("В непрочитанных — только упоминания","Only mentions count as unread"), &mut mute).clicked(){
                            cmd=Some(Command::Mute(ch.clone(),mute))
                        }
                    });
                    ui.add_enabled_ui(!busy && !mute,|ui|{
                        ui.label(small(t("Уведомления на компьютере","Desktop notifications")));
                        egui::ComboBox::from_id_salt(("desktop-mode",base)).width((ui.available_width()-8.).max(90.)).selected_text(match active{
                            "all"=>t("Все сообщения","All messages"),"mention"=>t("Только упоминания","Mentions only"),"none"=>t("Отключены","Off"),_=>t("По умолчанию","Default")
                        }).show_ui(ui,|ui|{
                        for (mode, ico, caption) in [
                            (
                                "default",
                                "settings-2",
                                t("По умолчанию", "Use account default"),
                            ),
                            ("all", "bell", t("Все сообщения", "All messages")),
                            (
                                "mention",
                                "at-sign",
                                t("Только упоминания", "Mentions only"),
                            ),
                            (
                                "none",
                                "bell-off",
                                t(desktop_text!("Без уведомлений Windows","Без уведомлений macOS"), desktop_text!("No Windows alerts","No macOS alerts")),
                            ),
                        ] {
                            let b = kit::command(ui, ico, caption, false, active == mode);
                            qa_rect(
                                ui,
                                s,
                                match mode {
                                    "all" => "qa_notify_all",
                                    "mention" => "qa_notify_mention",
                                    "none" => "qa_notify_none",
                                    _ => "qa_notify_default",
                                },
                                b.rect,
                            );
                            if b.clicked() {
                                ui.close();
                                cmd = Some(Command::ChatAlerts(ch.clone(), mode.into()))
                            }
                        }
                        });
                        ui.label(small(t("Звук в Mattermost","Mattermost sound")));
                        let sound_mode = m.notify_props["desktop_sound"]
                            .as_str()
                            .filter(|v| matches!(*v, "off" | "on"))
                            .unwrap_or("default");
                        ui.horizontal_wrapped(|ui| {
                            for (mode, caption) in [
                                ("default", t("По умолчанию", "Default")),
                                ("on", t("Вкл.", "On")),
                                ("off", t("Выкл.", "Off")),
                            ] {
                                let button = ui.selectable_label(sound_mode == mode, caption);
                                qa_rect(
                                    ui,
                                    s,
                                    match mode {
                                        "on" => "qa_snd_on",
                                        "off" => "qa_snd_off",
                                        _ => "qa_snd_default",
                                    },
                                    button.rect,
                                );
                                if button.clicked() {
                                    cmd = Some(Command::ChatSound(ch.clone(), mode.into()))
                                }
                            }
                        });
                    });
                    }
                    if self.dock.cfg.signals.get(&c.dm_scope,ch)!=Default::default() || !show || !sound{
                        ui.separator();
                        let reset=ui.button(t("Сбросить настройки на этом устройстве","Reset local settings"))
                            .on_hover_text(t("Настройки Mattermost сохранятся.","Mattermost settings are unchanged."));
                        qa_rect(ui,s,"qa_local_reset",reset.rect);
                        if reset.clicked(){
                            self.dock.cfg.signals.set(&c.dm_scope,ch,Default::default());
                            pref.skip_new.remove(ch);
                            self.desktop.set_chat_sound(&c.dm_scope,ch,true);
                        }
                    }
                    if busy {
                        ui.spinner();
                    } else if let Some(e) = s.error {
                        ui.colored_label(bad_color(), l.error(e));
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(40.), Sense::hover());
                ui.painter()
                    .rect_filled(r, 12, bad_color().gamma_multiply(0.13));
                mark(ui, r.center(), ico, 22., bad_color());
                ui.add(Label::new(title(&heading, 18.)).wrap());
            });
            ui.add_space(7.);
            ui.label(small(body));
            ui.add_space(12.);
            if refresh {
                ui.label(small(t(
                    "Сначала сверим список папок с сервером.",
                    "Refresh folders from the server before retrying.",
                )));
            }
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = ui.add_enabled(
                        !busy,
                        if refresh {
                            primary(t("Обновить", "Refresh"))
                        } else {
                            primary(name).fill(Color32::from_rgb(193, 48, 66))
                        },
                    );
                    qa_rect(ui, s, "qa_confirm_action", b.rect);
                    go = b.clicked();
                    let b = ui.add(button(t("Отмена", "Cancel")));
                    if fresh {
                        b.request_focus();
                    }
                    close = b.clicked();
                });
            });
        });
        let reload = go && refresh;
        if reload {
            go = false;
        }
        if go && !close && !res.should_close() {
            match &choice {
                Choice::Remove(k, true) => {
                    if let Some(p) = self.desktop.folders().get_mut(&key) {
                        p.remove_local(k)
                    }
                }
                Choice::Remove(k, false) => cmd = Some(Command::RemoveCategory(k.clone())),
                Choice::Leave(ch) => cmd = Some(Command::Join(ch.clone(), c.me.id.clone(), false)),
                _ => {}
            }
            close = true;
        }
        if !close && !res.should_close() {
            ctx.data_mut(|d| d.insert_temp(id, (choice, false)))
        }
        if reload {
            s.categories();
        }
        if let Some(cmd) = cmd {
            s.error = None;
            s.command(cmd);
        }
    }
}

#[test]
fn notify23_change_disclose_reset(){
    let ctx=Context::default();
    let mut a=App::new(&ctx,false);
    let ch="a".repeat(26);
    let c=&mut a.state.chat;
    c.dm_scope="sample".into();
    c.channels.push(Channel{id:ch.clone(),kind:"O".into(),display_name:"Demo".into(),..Default::default()});
    c.members.insert(ch.clone(),Membership{channel_id:ch.clone(),notify_props:serde_json::json!({"desktop":"mention"}),..Default::default()});
    let server=token(c).with(&ch).with("server");
    qa_alert_sheet(&ctx,c,&ch,false);
    let frame=|a:&mut App,events:Vec<Event>|{
        let _=ctx.run(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(640.,850.))),events,..Default::default()},|ctx|a.choice_sheet(ctx));
    };
    let click=|a:&mut App,key:Id|{
        for _ in 0..6{frame(a,vec![]);}
        let p=ctx.data(|d|d.get_temp::<Rect>(key).unwrap().center());
        for pressed in [true,false]{frame(a,vec![Event::PointerMoved(p),Event::PointerButton{pos:p,button:PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    };
    click(&mut a,Id::new(("qa_local_alert",2usize)));
    assert_eq!(a.dock.cfg.signals.get("sample",&ch).mode,2);
    click(&mut a,server.with("rect"));
    assert_eq!(ctx.data(|d|d.get_temp::<bool>(server)),Some(true));
    click(&mut a,server.with("rect"));
    click(&mut a,Id::new("qa_local_reset"));
    assert_eq!(a.dock.cfg.signals.get("sample",&ch).mode,0);
    assert_eq!(a.state.chat.members[&ch].notify_props["desktop"],"mention");
}
