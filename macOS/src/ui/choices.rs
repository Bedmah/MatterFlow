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
                    let pref=self.desktop.folders().entry(key.clone()).or_default();
                        let mut show=!pref.skip_new.contains(ch);
                        if kit::setting(ui,"inbox",t("Показывать в «Непрочитанных»","Show in Unread"),
                            t("Уведомления не изменятся.","Only affects this folder, not notifications."),&mut show).clicked(){
                            if show {pref.skip_new.remove(ch);} else {pref.skip_new.insert(ch.clone());}
                        }
                        ui.separator();
                        let mut mute=m.muted();
                    ui.add_enabled_ui(!busy,|ui|{
                        if kit::setting(ui,"bell-off",t("Заглушить в Mattermost","Mute in Mattermost"),
                            t("В непрочитанных — только упоминания","Only mentions count as unread"), &mut mute).clicked(){
                            cmd=Some(Command::Mute(ch.clone(),mute))
                        }
                    });
                    ui.separator();
                    kit::section(ui, t(desktop_text!("Уведомления Windows","Уведомления macOS"), desktop_text!("Windows notifications","macOS notifications")));
                    if mute {ui.label(small(t("Чат заглушён. Настройки ниже снова заработают после включения уведомлений в Mattermost.",desktop_text!("Muted in Mattermost. Unmute to use your saved Windows alerts.","Muted in Mattermost. Unmute to use your saved macOS alerts."))));}
                    let active = m.notify_props["desktop"]
                        .as_str()
                        .filter(|v| !v.is_empty())
                        .unwrap_or("default");
                    ui.add_enabled_ui(!busy && !mute, |ui| {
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
                                cmd = Some(Command::ChatAlerts(ch.clone(), mode.into()))
                            }
                        }
                        ui.separator();
                        kit::section(ui, t("Звук в Mattermost", "Mattermost sound"));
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
                    let mut sound = self.desktop.chat_sound(&c.dm_scope, ch);
                    if ui.add_enabled_ui(!mute && active!="none" && !busy,|ui|kit::setting(
                        ui,
                        "volume-2",
                        t("Звук на этом устройстве", "Sound on this device"),
                        t(
                            "С учётом настроек Mattermost и режима тишины",
                            "Respects Mattermost sound and Do not disturb",
                        ),
                        &mut sound,
                    )).inner
                    .clicked()
                    {
                        self.desktop.set_chat_sound(&c.dm_scope, ch, sound)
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
