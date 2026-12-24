use super::*;
use crate::controller::{
    Chat,
    contacts::{self, Directory},
};
use matterflow::directory::{self as ad, Settings};
use services::{Page, Services};
pub(super) fn tick(ctx: &Context, d: &mut Services, s: &mut Controller, hidden: bool) {if cfg!(target_os="macos"){return;}
    s.ad.work.paused = hidden;
    s.ad.work.hidden_search = d.page != Page::Mattermost && !d.detached.contains(&Page::Mattermost);
    let c = &d.cfg.ad;
    contacts::tick(s, c, ctx, d.cfg.mm);
    for (page, n) in &mut d.natives {
        n.state.ad.work.paused = hidden;
        n.state.ad.work.hidden_search = d.page != *page && !d.detached.contains(page);
        let enabled = d.cfg.native.get(&n.state.slot).is_some_and(|p| p.enabled);
        contacts::tick(&mut n.state, c, ctx, enabled)
    }
    if c.enabled && c.realm.is_empty() {
        let ctrl = if c.slot == s.slot {
            Some(&*s)
        } else {
            d.natives.get(&Page::Native(c.slot)).map(|n| &n.state)
        };
        if let Some(ctrl) = ctrl.filter(|v| v.chat.dm_scope == c.scope && !v.ad.domain.is_empty()) {
            d.cfg.ad.realm = ad::realm(&ctrl.ad.domain)
        }
    }
}
const LABELS: [&str; 8] = [
    "Должность",
    "Подразделение",
    "Организация",
    "Руководитель",
    "Город",
    "Офис",
    "Телефон",
    "Рабочая почта",
];
const SOURCES: [&str; 5] = [
    "ФИО · description",
    "Имя · displayName",
    "Общее имя · cn",
    "Логин",
    "Имя Mattermost",
];
const FORMATS: [&str; 6] = [
    "Иванов Иван",
    "Иванов Иван Иванович",
    "Иван Иванов",
    "Иванов И. И.",
    "Иван И.",
    "Иван Иванович",
];
fn choice(ui: &mut Ui, label: &str, v: &mut u8, opts: &[&str]) {
    *v = (*v).min((opts.len() - 1) as u8);
    ui.vertical(|ui| {
        ui.set_width(ui.available_width().min(285.));
        ui.label(small(label));
        ComboBox::from_id_salt(label)
            .width(ui.available_width().min(285.))
            .selected_text(opts[*v as usize])
            .show_ui(ui, |ui| {
                for (i, s) in opts.iter().enumerate() {
                    ui.selectable_value(v, i as u8, *s);
                }
            });
    });
}
pub(super) fn settings(ui: &mut Ui, d: &mut Services, s: &mut Controller, l: Lang) {if cfg!(target_os="macos"){kit::section(ui,"Active Directory");ui.label(small(l.t("В разработке","In development")));return;}
    ui.set_width(ui.available_width());
    let choices = jira::accounts(d, s);
    let c = &mut d.cfg.ad;
    if c.enabled {c.configured=true;}
    let old = c.clone();
    ui.horizontal(|ui|{let (r,_)=ui.allocate_exact_size(Vec2::splat(22.),Sense::hover());mark(ui,r.center(),"users-round",20.,acc_color());ui.label(title("Active Directory", 20.));});
    ui.label(small("Имена сотрудников из домена Windows. Только чтение через LDAPS."));
    if choices.is_empty() && !c.enabled {ui.label(small("Сначала войдите в Mattermost и выберите аккаунт."));return}
    if !c.enabled
        && !choices.iter().any(|o| o.0==c.slot && o.1 == c.scope)
        && let Some(a) = choices.first()
    {
        c.slot = a.0;
        c.scope = a.1.clone()
    }
    let owner = choices.iter().find(|x| x.0 == c.slot && x.1 == c.scope);
    ui.add_space(6.);
    ui.label(small("Связанный аккаунт Mattermost"));
    ComboBox::from_id_salt("ad-owner")
        .width(ui.available_width().min(540.))
        .truncate()
        .selected_text(owner.map_or("Нет подключения", |o| o.3.as_str()))
        .show_ui(ui, |ui| {
            for a in &choices {
                if ui
                    .selectable_label(a.1 == c.scope && a.0 == c.slot, &a.3)
                    .clicked()
                    && (a.1 != c.scope || a.0 != c.slot)
                {
                    *c = Settings {
                        slot: a.0,
                        scope: a.1.clone(),
                        ..Default::default()
                    }
                }
            }
        });
    let owner = choices.iter().find(|x| x.0 == c.slot && x.1 == c.scope);
    ui.add_space(6.);
    ui.add_enabled_ui(owner.is_some() || c.enabled, |ui| {
        let toggle=kit::setting(ui,"users-round","Использовать Active Directory",
            if !c.configured && c.days==0 {"После включения Windows определит домен. Имена будут храниться в защищённом кэше 30 дней. Срок можно изменить или отключить кэш."}else{"Домен определяется Windows только после включения."},
            &mut c.enabled,
        );
        qa_rect(ui,s,"qa_ad_enable",toggle.rect);
    });
    if old.enabled && (!c.enabled || c.scope != old.scope || c.slot != old.slot)
        || old.disk && !c.disk
    {
        if !ad::clear(old.slot) {
            ui.colored_label(bad_color(), "Не удалось удалить локальный кэш.");
        }
    }
    if owner.is_none() {
        ui.label(small("Сначала войдите в Mattermost."));
    }
    let current = if c.slot == s.slot {
        Some(&mut *s)
    } else {
        d.natives
            .get_mut(&Page::Native(c.slot))
            .map(|n| &mut n.state)
    };
    if let Some(ctrl) = current.filter(|v| v.chat.dm_scope == c.scope && !c.scope.is_empty()) {
        let a = &mut ctrl.ad;
        if !c.enabled {
            c.realm.clear()
        }
        if c.enabled && (!old.enabled || old.scope!=c.scope || old.slot!=c.slot) {
            if !c.configured && c.days==0 && !c.hide_names && c.format==0 && !c.search && !c.disk {
                c.disk=true;c.days=30;c.search=true;
            }
            c.configured=true;
            a.check = true
        }
        if c.enabled {
            let state = if a.blocked {
                "Ограничено политикой отображения имён"
            } else if a.fail > 0 {
                "Нет связи · повторим автоматически"
            } else if a.busy() {
                "Проверка…"
            } else if a.last == 0 {
                "Ожидание обращения"
            } else if a.own.is_none() {
                "Связь установлена · своя запись недоступна"
            } else {
                "Подключено"
            };
            let at = jiff::Timestamp::from_second(a.last as i64)
                .ok()
                .filter(|_| a.last > 0)
                .map(|v| {
                    format!(
                        " · {}",
                        v.to_zoned(jiff::tz::TimeZone::system())
                            .strftime("%d.%m %H:%M")
                    )
                })
                .unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(acc_color(), state);
                ui.label(small(format!("{}{at}", a.domain)));
            });
            if let Some(me) = &a.own {
                let preview = me.name(c);
                let name = if preview.is_empty() {
                    ctrl.chat.me.standard()
                } else {
                    preview
                };
                Frame::NONE
                    .fill(ui.visuals().faint_bg_color)
                    .corner_radius(10)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(small("Моя учётная запись"));
                        ui.label(title(name, 17.));
                        ui.label(small(format!("@{}  ·  {}", me.login, me.display)));
                        if me.russian.is_empty() && c.source == 0 {
                            ui.label(small("Нет подтверждённого ФИО. Оставим имя Mattermost."));
                        }
                    });
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!a.blocked && !a.busy(), button("Проверить связь"))
                    .clicked()
                {
                    a.check = true
                }
                if ui
                    .add_enabled(!a.blocked, button("Обновить"))
                    .on_hover_text("Проверить свою запись и обновлять контакты по мере обращения")
                    .clicked()
                {
                    a.refresh(&ctrl.chat)
                }
            });
        }
        if a.storage_error {
            ui.colored_label(
                bad_color(),
                "Не удалось сохранить или удалить защищённый кэш.",
            );
        }
        if a.notice {
            ui.label(small("Локальные записи очищены."));
        }
    }
    if !c.enabled {
        return;
    }
    names(ui, c, l);
    kit::section(ui, "Поля в профиле");
    let p = &mut c.preferences;
    let columns = if ui.available_width() > 660. {
        4
    } else if ui.available_width() > 330. {
        2
    } else {
        1
    };
    ui.columns(columns, |cols| {
        for (i, (name, v)) in LABELS
            .iter()
            .zip([
                &mut p.job,
                &mut p.department,
                &mut p.company,
                &mut p.manager,
                &mut p.city,
                &mut p.office,
                &mut p.phone,
                &mut p.mail,
            ])
            .enumerate()
        {
            cols[i % columns].checkbox(v, *name);
        }
    });
    let current = if c.slot == s.slot {
        Some(&s.ad)
    } else {
        d.natives.get(&Page::Native(c.slot)).map(|n| &n.state.ad)
    };
    retention(ui, c, current);
    ui.horizontal_wrapped(|ui| {
        if ui.add(button("Очистить кэш")).clicked() {
            let slot = c.slot;
            if slot == s.slot && s.ad.active() {
                s.ad.erase()
            } else if let Some(v) = d
                .natives
                .get_mut(&Page::Native(slot))
                .filter(|n| n.state.ad.active())
            {
                v.state.ad.erase()
            } else if !ad::clear(slot) {
                ui.colored_label(bad_color(), "Ошибка удаления");
            }
        }
        ui.menu_button("Сбросить AD…", |ui| {
            ui.set_max_width(280.);
            ui.label("Отключить справочник и удалить настройки, имена и ручные привязки?");
            if ui.button("Удалить данные AD").clicked() {
                if ad::forget(c) {
                    *c = Settings::default();
                    ui.close()
                } else {
                    ui.colored_label(bad_color(), "Не удалось удалить кэш.");
                }
            }
        });
    });
}
pub(super) fn names(ui: &mut Ui, c: &mut Settings, l: Lang) {if cfg!(target_os="macos"){return;}
    kit::section(ui, l.t("Как показывать имена", "Display names"));
    let controls = |ui: &mut Ui| {
        choice(ui, "Источник", &mut c.source, &SOURCES);
        if c.source == 0 {
            choice(ui, "Формат", &mut c.format, &FORMATS)
        }
    };
    if ui.available_width() >= 600. {
        ui.horizontal_top(controls);
    } else {
        let mut controls = controls;
        controls(ui);
    }
    let example = match c.source {
        0 => ad::formatted("Иванов Иван Иванович", c.format),
        1 => "Ivan Ivanov".into(),
        2 => "Ivanov Ivan".into(),
        3 => "i.ivanov".into(),
        _ => "Иван Иванов".into(),
    };
    Frame::NONE
        .fill(field_color())
        .corner_radius(10)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
                chats::avatar(ui, r.center(), 18., &example, "directory-example");
                ui.vertical(|ui| {
                    ui.label(title(&example, 16.));
                    ui.label(small("Пример  ·  @i.ivanov"));
                });
            });
        });
    kit::section(ui, "Имена и поиск");
    let mut display = !c.hide_names;
    kit::setting(
        ui,
        "users-round",
        "Отображать имена сотрудников из AD",
        "По точным логинам видимых сотрудников, без передачи поисковой строки.",
        &mut display,
    );
    c.hide_names = !display;
    kit::setting(
        ui,
        "search",
        "Использовать AD при поиске сотрудников",
        "Если локальный поиск и Mattermost не помогли. Найденные логины проверяются в Mattermost.",
        &mut c.search,
    );
    if c.search {
        kit::setting(
            ui,
            "search",
            "Расширенный поиск по ФИО",
            "Разрешить поиск без подтверждённого индекса.",
            &mut c.slow,
        );
        ui.add(Label::new(small("ФИО в description ищем от 4 символов. Индекс проверяется по схеме AD. Без индекса поиск может нагружать сервер. Включайте расширенный режим по согласованию с ИТ.")).wrap());
    }
    kit::setting(
        ui,
        "at-sign",
        "Сопоставлять по почте",
        "При отсутствии логина и однозначном адресе.",
        &mut c.by_mail,
    );
}
pub(super) fn retention(ui: &mut Ui, c: &mut Settings, d: Option<&Directory>) {if cfg!(target_os="macos"){return;}
    kit::section(ui, "Хранение имён");
    let date = d
        .filter(|v| v.last > 0)
        .and_then(|v| jiff::Timestamp::from_second(v.last as i64).ok())
        .map(|v| {
            v.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%d.%m %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "ещё не обновлялись".into());
    ui.label(small(format!(
        "Сотрудников: {}   ·   На диске: {:.1} КБ   ·   Обновление: {date}",
        d.map_or(0, Directory::count),
        d.map_or(0, Directory::space) as f64 / 1024.
    )));
    if let Some(d) = d.filter(|d| d.searching()) {
        let note = if d.work.capped {
            "Лимит поиска AD · 10 операций за минуту. Повторим автоматически."
        } else if d.work.partial {
            "Не удалось подтвердить часть профилей Mattermost."
        } else if d.work.matches.as_ref().is_some_and(Result::is_err) {
            "Нет ответа AD. Локальный поиск доступен."
        } else {
            ""
        };
        if !note.is_empty() {
            ui.label(small(note));
        }
    }
    let old = c.disk;
    let mut days = if c.disk { c.days() } else { 0 };
    let caption = |i| match i {
        0 => "Только оперативная память".into(),
        1 => "1 день".into(),
        3 => "3 дня".into(),
        _ => format!("{i} дней"),
    };
    ComboBox::from_id_salt("retention")
        .width(ui.available_width().min(310.))
        .selected_text(caption(days))
        .show_ui(ui, |ui| {
            for n in [0, 1, 3, 7, 14, 30] {
                ui.selectable_value(&mut days, n, caption(n));
            }
        });
    c.disk = days > 0;
    if c.disk {
        c.days = days
    }
    if old && !c.disk && !ad::clear(c.slot) {
        ui.colored_label(bad_color(), "Ошибка удаления кэша");
    }
    ui.label(small("Обновляем при использовании через 4 часа. Ручные имена хранятся отдельно под защитой Windows до сброса."));
}
pub(super) fn results(ui: &mut Ui, s: &Controller, q: &str, users: &[User], mm_busy: bool) {
    if q.trim().is_empty() {
        return;
    }
    let n = users.len();
    let w = &s.ad.work;
    let active = s.ad.searching() && s.ad.search_key(q).is_some();
    let r = w.result(q);
    let lookup=&s.chat.lookup;
    let incomplete=if lookup.active {lookup.people_partial || lookup.kind==0 && lookup.failed} else {s.chat.found_partial};
    let partial = incomplete && n<100
        || active && (w.partial || w.capped || s.ad.cooling() || r.is_some_and(Result::is_err));
    let limited = n >= 100 || active && r.is_some_and(|v| v.as_ref().is_ok_and(|v| v.limited));
    let label = if mm_busy || (active && !partial && (r.is_none() || w.verifying)) {
        "Поиск сотрудников…".to_owned()
    } else if partial || limited && n == 0 {
        "Поиск выполнен частично".into()
    } else if limited {
        format!("Найдено {n}+. Уточните запрос")
    } else if n == 0 {
        "Сотрудники не найдены".into()
    } else {
        format!("Найдено сотрудников: {n}")
    };
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(1.));
            ui.add(egui::Label::new(small(&label)).truncate())
                .on_hover_text(label);
        });
}
pub(super) fn organization(
    ui: &mut Ui,
    d: &mut Directory,
    c: &Chat,
    u: &User,
    l: Lang,
    dm: &mut Option<User>,
) {
    if !d.active() || u.is_bot || !ad::human_login(&u.username) || u.delete_at != 0 {
        return;
    }
    let item = d.rows.get(&u.id).filter(|e| e.mm == u.username).cloned();
    let entry = item.as_ref();
    ui.add_space(5.);
    ui.separator();
    kit::section(ui, "Организация");
    if let Some(p) = entry.and_then(|e| e.person.as_ref()) {
        let unique = |v: &str| {
            !v.is_empty()
                && v != u.email
                && v != u.position
                && v != u.nickname
                && v != u.title()
                && !c.extra.profile_fields.iter().any(|(_, x)| x == v)
        };
        if unique(&p.russian) {
            panel::contact(ui, "ФИО", &p.russian, l)
        }
        for (key, label) in ad::FIELDS.iter().zip(LABELS) {
            if let Some(val) = p.fields.get(*key).filter(|v| unique(v)) {
                panel::contact(ui, label, val, l)
            }
            if *key == "manager"
                && !p.supervisor.is_empty()
                && let Some(m) = c.users.values().find(|m| {
                    !m.is_bot && m.delete_at == 0 && m.username.eq_ignore_ascii_case(&p.supervisor)
                })
                && ui
                    .add(button(&format!("Написать @{}", m.username)))
                    .clicked()
            {
                *dm = Some(m.clone())
            }
        }
    } else {
        ui.label(small(if d.fail > 0 {
            "Справочник временно недоступен"
        } else if entry.is_some() {
            "Нет точного совпадения"
        } else {
            "Ожидаем данные справочника…"
        }));
    }
    ui.push_id(&u.id, |ui| {
        ui.collapsing(
            "Имя и привязка на этом устройстве",
            |ui| {
                if d.draft.0 != u.id {
                    d.draft = (
                        u.id.clone(),
                        entry.map(|e| e.alias.clone()).unwrap_or_default(),
                        entry.map(|e| e.binding.clone()).unwrap_or_default(),
                    )
                }
                ui.add(
                    TextEdit::singleline(&mut d.draft.1)
                        .hint_text("Локальное имя")
                        .char_limit(80),
                );
                ui.add(
                    TextEdit::singleline(&mut d.draft.2)
                        .hint_text("Логин AD · sAMAccountName")
                        .char_limit(64),
                );
                let valid = d.draft.2.is_empty() || ad::human_login(d.draft.2.trim());
                if !valid {
                    ui.label(small("Укажите логин без домена."));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(valid, primary("Применить")).clicked() {
                        d.edit(u, d.draft.1.trim().into(), d.draft.2.trim().into())
                    }
                    if ui.add(button("Сбросить")).clicked() {
                        d.draft = Default::default();
                        d.edit(u, String::new(), String::new())
                    }
                });
            },
        )
    });
}
