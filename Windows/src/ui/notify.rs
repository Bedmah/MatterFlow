//! Local settings, distinct from synchronized Mattermost channel preferences.
use super::*;
use crate::controller::alerts::{self, Config};
use eframe::egui::{ComboBox, DragValue};
fn choices(ui: &mut Ui, v: &mut u8, names: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(v, i as u8, *n);
        }
    });
}
fn flag(ui: &mut Ui, name: &str, v: &mut bool) {
    kit::toggle(ui, v, name);
}
fn clock(ui: &mut Ui, ms: &mut u16) {
    let (mut h, mut m) = (*ms / 60, *ms % 60);
    ui.add(DragValue::new(&mut h).range(0..=23));
    ui.label("∶");
    ui.add(
        DragValue::new(&mut m)
            .range(0..=59)
            .custom_formatter(|n, _| format!("{n:02}")),
    );
    *ms = h * 60 + m;
}
pub(super) fn windows_badges(ui:&mut Ui,l:Lang,c:&mut Config){
    let t=|a,b|l.t(a,b);
            ui.label(small(t("Значок на панели задач","Taskbar badge")));
            choices(ui,&mut c.taskbar,&[t("Чаты","Chats"),t("Сообщения","Messages"),t("Важные","Important"),"@",t("Точка","Dot"),t("Скрыть","Hide")]);
            ui.label(small(t("Значок в трее","Tray badge")));
            choices(
                ui,
                &mut c.tray,
            &[t("Чаты","Chats"),t("Сообщения","Messages"),t("Важные","Important"),"@",t("Точка","Dot"),t("Скрыть","Hide")],
        );
        flag(ui,t("Учитывать чаты вне «Новых»","Include chats outside Unread"),&mut c.shell_all);
        flag(ui,t("Добавлять число из eXpress","Add eXpress count"),&mut c.shell_web);
        ui.label(small(t("По умолчанию учитываем «Новые» всех аккаунтов Mattermost. Каждый чат считается один раз. Для eXpress доступно только общее число.","Unread across Mattermost accounts by default. Each chat counts once. eXpress only supplies a total.")));
}
pub(super) fn group(ui:&mut Ui, id:&str, icon:&str, label:&str, value:&str, body:impl FnOnce(&mut Ui)) {
    let key=ui.id().with(("notification-section",id));
    let open=disclosure(ui,key,icon,label,value);
    #[cfg(test)]
    if let Some(rect)=ui.ctx().data(|d|d.get_temp::<Rect>(key.with("rect"))) {
        ui.ctx().data_mut(|d| d.insert_temp(Id::new(("qa_notification",id)),rect));
    }
    let opacity=motion::level(ui.ctx(),key.with("fade"),open,true);
    if open {
        ui.push_id(id,|ui|{
            ui.set_opacity(0.65+0.35*opacity);
            Frame::NONE.inner_margin(Margin::symmetric(8,5)).show(ui,|ui|{
                ui.set_width(ui.available_width());
                body(ui);
            });
        });
        ui.separator();
    }
}
fn sample(ui:&mut Ui,l:Lang,c:&Config){
    let t=|a,b|l.t(a,b);
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),36.),Sense::hover());
    ui.painter().rect_filled(r,8,field_color());
    mark(ui,r.left_center()+vec2(18.,0.),"folder-open",17.,dim_color());
    truncated(ui,r.left_center()+vec2(36.,0.),t("Пример папки","Example folder"),font(14.),txt_color(),(r.width()-110.).max(20.));
    let p=r.right_center()-vec2(10.,0.);
    let ordinary=if c.messages{70}else{2};
    match c.style {
        0=>{let w=nav::pill(ui,p,ordinary,false,false,false,false);
            nav::pill(ui,p-vec2(w+2.,0.),1,true,false,false,false);},
        1=>{nav::pill(ui,p,if c.messages{71}else{2},true,false,false,false);},
        2=>{ui.painter().circle_filled(p-vec2(5.,0.),4.,Color32::from_rgb(193,53,80));},
        _=>{}
    }
    if c.style==0 && c.messages {
        ui.label(small(t("Считаем каждое сообщение один раз.","Each message counts once.")));
    } else if c.style==0 {
        ui.label(small(if c.direct_red {
            t("Красный — личные и @, синий — остальные. Один чат может попасть в оба счётчика.","Red for DMs and @, blue for other activity. A chat may count in both.")
        } else {
            t("Красный — упоминания, синий — остальные сообщения.","Red for mentions, blue for other messages.")
        }));
    }
}
pub(super) fn settings(ui: &mut Ui, l: Lang, c: &mut Config) {
    let t = |a, b| l.t(a, b);
    kit::section(ui,t("Счётчики","Badges"));
    let modes=[t("Раздельно","Split"),t("Вместе","Together"),t("Точка","Dot"),t("Скрыть","Hide")];
    group(ui,"folders","folder-open",t("Папки","Folders"),modes[c.style.min(3) as usize],|ui|{
            choices(ui,&mut c.style,&modes);
            sample(ui,l,c);
            flag(
                ui,
                t(
                    "Считать сообщения вместо чатов",
                    "Count messages instead of chats",
                ),
                &mut c.messages,
            );
            flag(
                ui,
                t(
                    "Показывать и во «Все», и в «Новых»",
                    "Count All when Unread is visible",
                ),
                &mut c.all,
            );
            flag(
                ui,
                t("Учитывать заглушённые чаты", "Include muted chats"),
                &mut c.muted,
            );
            flag(
                ui,
                t("Обсуждения в «Новых»", "Threads in Unread"),
                &mut c.thread_new,
            );
    });
    let enabled=|on|if on {t("Вкл.","On")}else{t("Выкл.","Off")};
    group(ui,"chats","messages-square",t("Список чатов","Chat list"),enabled(c.badges),|ui|{
            flag(
                ui,
                t("Показывать счётчики", "Show chat badges"),
                &mut c.badges,
            );
            if c.badges {
                flag(
                    ui,
                    t("Отдельный счётчик @", "Separate @ badge"),
                    &mut c.split,
                );
                flag(
                    ui,
                    t("Личные сообщения красным", "Direct messages in red"),
                    &mut c.direct_red,
                );
                flag(
                    ui,
                    t("Серые счётчики заглушённых", "Gray badges on muted chats"),
                    &mut c.gray,
                );
            }
            });
    group(ui,"shell","panels-top-left",t("Панель задач и трей","Taskbar and tray"),"Windows",|ui|{
        windows_badges(ui,l,c);
    });
    group(ui,"mentions","at-sign",t("Что считать упоминанием", "What counts as a mention"),"",
        |ui| {
            ui.label(small(t(
                "Прямое обращение @логин учитывается всегда. Остальные источники можно выбрать.",
                "Direct @username is included. Select additional sources.",
            )));
            flag(
                ui,
                t("Мои группы пользователей", "My user groups"),
                &mut c.group_at,
            );
            flag(
                ui,
                t(
                    "Обращения ко всему каналу · @here, @all, @channel",
                    "Channel-wide mentions",
                ),
                &mut c.wide_at,
            );
            flag(
                ui,
                t("Ключевые слова Mattermost", "Mattermost keywords"),
                &mut c.keywords_at,
            );
            flag(
                ui,
                t("Все личные сообщения", "All direct messages"),
                &mut c.dm_at,
            );
            flag(
                ui,
                t("Упоминания в обсуждениях", "Thread mentions"),
                &mut c.thread_at,
            );
            flag(
                ui,
                t(
                    "Выделять @ в заглушённых чатах",
                    "Highlight @ in muted chats",
                ),
                &mut c.muted_at,
            );
            ui.label(small(t(
                "Выделение @ не включает звук или баннер.",
                "Highlighting @ does not enable sound or banners.",
            )));
        },
    );
    kit::section(ui,t("Оповещения","Alerts"));
    group(ui,"events","volume-2",t("Баннеры и звук", "Banners and sounds"),t("По событиям","By event"),
        |ui| {
            ui.label(small(t(
                "Действуют в пределах разрешений сервера и Windows.",
                "Subject to server and Windows settings.",
            )));
            for (i, label) in [
                t("Личные сообщения", "Direct messages"),
                t("Групповые чаты", "Group messages"),
                t("Личное упоминание", "Personal mention"),
                t("Упоминание группы", "Group mention"),
                t("Упоминание в обсуждении", "Thread mention"),
                t("Сообщения каналов", "Channel messages"),
                t("Весь канал", "Channel mentions"),
                t("Ответы в обсуждениях", "Followed replies"),
                "Jira",
                t("Служебные сообщения", "System posts"),
                t("Реакции на мои сообщения", "Reactions to my posts"),
                t("Ключевые слова", "Keywords"),
            ]
            .into_iter()
            .enumerate()
            {
                ui.push_id(i, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(label);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let labels = [
                                t("Выкл.", "Off"),
                                t("Баннер", "Banner"),
                                t("Со звуком", "With sound"),
                            ];
                            ComboBox::from_id_salt("rule")
                                .width(110.)
                                .selected_text(labels[c.rules[i].min(2) as usize])
                                .show_ui(ui, |ui| {
                                    for (j, label) in labels.iter().enumerate() {
                                        ui.selectable_value(&mut c.rules[i], j as u8, *label);
                                    }
                                });
                        });
                    });
                });
            }
            flag(
                ui,
                t("Показывать аватары", "Show avatars"),
                &mut c.portraits,
            );
            flag(
                ui,
                t("Уведомлять в открытом чате", "Notify in active chat"),
                &mut c.active,
            );
            flag(
                ui,
                t("Группировать серию из одного чата", "Group bursts by chat"),
                &mut c.burst,
            );
        },
    );
    group(ui,"quiet","clock-3",t("Расписание тишины", "Quiet hours"),enabled(c.schedule), |ui| {
        flag(
            ui,
            t(
                "Тишина в режиме презентации Windows",
                "Silence in Windows presentation mode",
            ),
            &mut c.meeting,
        );
        flag(
            ui,
            t("Включить расписание", "Use schedule"),
            &mut c.schedule,
        );
        if c.schedule {
            ui.horizontal_wrapped(|ui| {
                for (i, n) in (if l.0 {
                    ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                } else {
                    ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
                })
                .into_iter()
                .enumerate()
                {
                    ui.toggle_value(&mut c.days[i], n);
                }
            });
            ui.horizontal_wrapped(|ui| {
                clock(ui, &mut c.start);
                ui.label("—");
                clock(ui, &mut c.end);
            });
            ui.label(small(t(
                "Местное время. День относится к началу периода. Пропускать через тишину",
                "Local time. Select start days. Allow during quiet hours",
            )));
            choices(
                ui,
                &mut c.exceptions,
                &[
                    t("Никого", "None"),
                    t("Упоминания", "Mentions"),
                    t("Личные и @", "DMs and @"),
                ],
            );
        }
    });
}
pub(super) fn reset_rules(ui:&mut Ui,l:Lang)->bool {
    let t=|a,b|l.t(a,b);
    let mut reset=false;
    ui.separator();
    let key = ui.id().with("reset-alerts");
    if ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        ui.label(t("Сбросить локальные правила всех аккаунтов, папок и чатов? Приватность и настройки сервера сохранятся.","Reset local rules for all accounts, folders and chats? Privacy and server settings will be kept."));
        ui.horizontal_wrapped(|ui| {
            reset = ui.button(t("Сбросить", "Reset")).clicked();
            if reset || ui.button(t("Отмена", "Cancel")).clicked() {
                ui.data_mut(|d| d.remove::<bool>(key));
            }
        });
    } else if ui.button(t("По умолчанию", "Defaults")).clicked() {
        ui.data_mut(|d| d.insert_temp(key, true));
    }
    reset
}
pub(super) fn overrides(ui: &mut Ui, l: Lang, c: &mut Config, chat: &crate::controller::Chat) {
    let scope = &chat.dm_scope;
    let Some(map) = c.chats.get(scope) else {
        return;
    };
    let mut names: Vec<_> = chat
        .channels
        .iter()
        .filter(|ch| map.contains_key(&ch.id))
        .map(|ch| (ch.title(&chat.me.id, &chat.users), ch.id.clone()))
        .collect();
    if names.is_empty() {
        return;
    }
    names.sort();
    ui.collapsing(
        format!(
            "{} · {}",
            l.t("Исключения чатов", "Chat exceptions"),
            names.len()
        ),
        |ui| {
            for (label, ch) in names {
                ui.push_id(&ch, |ui| {
                    ui.collapsing(label, |ui| {
                        self::chat(ui, l, c, scope, &ch);
                    });
                });
            }
        },
    );
}
fn morning(mon: bool) -> i64 {
    let now = jiff::Zoned::now();
    let mut day = now.date();
    for _ in 0..7 {
        let Ok(d) = day.tomorrow() else { return 0 };
        day = d;
        if !mon || day.weekday().to_monday_zero_offset() == 0 {
            break;
        }
    }
    day.at(9, 0, 0, 0)
        .to_zoned(now.time_zone().clone())
        .map_or(0, |z| z.timestamp().as_millisecond())
}
pub(super) fn disclosure(ui:&mut Ui, key:Id, icon:&str, label:&str, status:&str)->bool{
    let mut expanded=ui.data(|d|d.get_temp::<bool>(key).unwrap_or_default());
    let (r,response)=kit::line(ui,42.);
    if response.clicked(){expanded=!expanded;ui.data_mut(|d|d.insert_temp(key,expanded));}
    mark(ui,r.left_center()+vec2(14.,0.),icon,18.,acc_color());
    let end=r.right_center()-vec2(13.,0.);
    mark(ui,end,if expanded{"chevron-up"}else{"chevron-down"},16.,dim_color());
    let note=ui.painter().layout_no_wrap(status.into(),font(13.),dim_color());
    let room=(r.width()-68.).max(40.);
    let w=if !status.is_empty() && note.size().x<room*0.49{note.size().x+10.}else{0.};
    truncated(ui,r.left_center()+vec2(34.,0.),label,font(15.),txt_color(),room-w);
    if w>0.{ui.painter().galley(end-vec2(note.size().x+16.,note.size().y*0.5),note,dim_color());}
    #[cfg(test)]
    ui.ctx().data_mut(|d|d.insert_temp(key.with("rect"),r));
    expanded
}
pub(super) fn chat(ui: &mut Ui, l: Lang, c: &mut Config, scope: &str, ch: &str) {
    let t = |a, b| l.t(a, b);
    let mut v = c.get(scope, ch);
    let now = alerts::now();
    if v.until <= now {
        v.until = 0;
    }
    ui.add_space(7.);
    ui.label(title(t("На этом устройстве","On this device"),14.).color(acc_color()));
    let labels=[t("Общие","Default"),t("Все","All"),t("Только @","Only @"),t("Выкл.","Off")];
    let cols=if ui.available_width()>=333.{4}else{2};
    let (bar,_)=ui.allocate_exact_size(vec2(ui.available_width(),(4/cols) as f32*36.+4.),Sense::hover());
    ui.painter().rect_filled(bar,10,field_color());
    let width=(bar.width()-6.)/cols as f32;
    for (i,label) in labels.into_iter().enumerate(){
        let r=place(bar.left()+3.+(i%cols) as f32*width,bar.top()+3.+(i/cols) as f32*36.,width,34.);
        let b=ui.interact(r,ui.id().with(("local-alert",i)),Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if b.clicked(){v.mode=i as u8;}
        let on=v.mode==i as u8;
        if on || b.hovered(){ui.painter().rect_filled(r,8,if on{selected_color()}else{acc_color().gamma_multiply(0.10)});}
        ui.painter().text(r.center(),Align2::CENTER_CENTER,label,if on{semibold(14.)}else{font(14.)},if on{txt_color()}else{dim_color()});
        #[cfg(test)]
        ui.ctx().data_mut(|d|d.insert_temp(Id::new(("qa_local_alert",i)),r));
    }
    ui.label(small(match v.mode{
        1=>t("Все сообщения, разрешённые в Mattermost.","All messages allowed by Mattermost."),
        2=>t("Только явные упоминания, разрешённые в Mattermost.","Explicit mentions allowed by Mattermost."),
        3=>t("Баннеры и звук выключены. Счётчики остаются.","Banners and sound are off. Badges stay visible."),
        _=>t("По общим правилам уведомлений MatterFlow.","Use MatterFlow notification settings.")
    }));
    let status=if v.until==i64::MAX{t("Бессрочно","Indefinitely").into()}
        else if v.until>now{format!("{} {}",t("До","Until"),planner::local_time(v.until).strftime("%d.%m %H:%M"))}
        else{String::new()};
    let label=t("Пауза уведомлений","Pause notifications");
    let (row,pause)=kit::line(ui,if !status.is_empty() && ui.available_width()<370.{54.}else{40.});
    let left=row.left_center();
    mark(ui,left+vec2(14.,0.),"clock-3",18.,acc_color());
    mark(ui,row.right_center()-vec2(13.,0.),"chevron-down",16.,dim_color());
    let stacked=row.height()>48.;
    let note=ui.painter().layout_no_wrap(status,font(13.),acc_color());
    let size=note.size();
    truncated(ui,left+vec2(34.,if stacked{-9.}else{0.}),label,font(15.),txt_color(),(row.width()-70.-if stacked{0.}else{size.x}).max(32.));
    let at=if stacked{left+vec2(34.,10.)}else{row.right_center()-vec2(size.x+29.,0.)};
    ui.painter().galley(at-vec2(0.,size.y*0.5),note,acc_color());
    Popup::menu(&pause).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui|{
        ui.set_width(206.);
        if v.until>now{
            if kit::command(ui,"bell",t("Возобновить","Resume"),false,false).clicked(){v.until=0;ui.close();}
            ui.separator();
        }
            for (m, n) in [
                (15, t("15 минут", "15 minutes")),
                (60, t("1 час", "1 hour")),
                (180, t("3 часа", "3 hours")),
                (480, t("8 часов", "8 hours")),
                (0, t("До завтра, 09:00", "Tomorrow, 09:00")),
                (-1, t("До понедельника, 09:00", "Monday, 09:00")),
                (-2, t("Бессрочно", "Indefinitely")),
            ] {
                if ui.add_sized(vec2(ui.available_width(),28.),Button::new(n).frame(false)).clicked() {
                    v.until = match m {
                        -2 => i64::MAX,
                        -1 => morning(true),
                        0 => morning(false),
                        _ => now + m * 60000,
                    };
                    ui.close();
                }
            }
            ui.separator();
            ui.label(small(t("Дата и время", "Local date and time")));
            let key = ui.id().with((scope, ch));
            let mut raw = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| {
                planner::local_time(morning(false))
                    .strftime("%Y-%m-%d %H:%M")
                    .to_string()
            });
            if ui
                .add(TextEdit::singleline(&mut raw).desired_width(165.))
                .changed()
            {
                ui.data_mut(|d| d.insert_temp(key, raw.clone()));
            }
            if let Some(at) = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", &raw)
                .ok()
                .and_then(|d| d.to_zoned(jiff::Zoned::now().time_zone().clone()).ok())
                .map(|z| z.timestamp().as_millisecond())
                .filter(|at| *at > now)
            {
                if ui.button(t("Применить", "Apply")).clicked() {
                    v.until = at;
                    ui.close();
                }
            } else {
                ui.label(small(t("Укажите будущую дату", "Enter a future date")));
            }
        });
    c.set(scope,ch,v);
}
pub(super) fn exceptions(ui:&mut Ui,l:Lang,c:&mut Config,scope:&str,ch:&str,id:Id) {
    let t=|a,b|l.t(a,b);
    let mut v=c.get(scope,ch);
    let n=[v.hide_badge,v.skip_counts,v.bypass].into_iter().filter(|v|*v).count();
    let status=if n==0{String::new()}else{format!("{} {n}",t("Включено","Enabled"))};
    if disclosure(ui,id,"sliders-horizontal",t("Исключения чата","Chat exceptions"),&status){
        flag(
            ui,
            t("Скрыть счётчик чата", "Hide chat badge"),
            &mut v.hide_badge,
        );
        flag(
            ui,
            t(
                "Не учитывать в папках и значках Windows",
                "Exclude from folders and Windows badges",
            ),
            &mut v.skip_counts,
        );
        flag(
            ui,
            t(
                "Разрешать во время расписания тишины",
                "Allow during quiet hours",
            ),
            &mut v.bypass,
        );
    }
    c.set(scope, ch, v);
}
