//! Directory search shares the chat column, never the active panel's job or results.
use super::*;
pub(super) fn field(ui: &mut Ui, s: &mut Controller, l: Lang, focus: &mut bool) {
    let r = kit::search(ui, &mut s.chat.filter, l.t("Поиск", "Search"));
    if r.rect.width() >= 170. && s.chat.filter.is_empty() && !r.has_focus() {
        kit::keycap(ui, r.rect.right_center() - vec2(8., 0.), desktop_text!("Ctrl+K","⌘K"));
    }
    qa_rect(ui, s, "qa_lookup", r.rect);
    if std::mem::take(&mut s.chat.list_focus) | std::mem::take(&mut s.chat.lookup.focus) {
        r.request_focus();
        *focus = false
    }
    if r.clicked() || r.changed() {
        s.chat.lookup.active = true;
        *focus = false;
    }
    if r.changed() {
        s.lookup(0)
    }
    if r.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        let q = s.chat.filter.trim().to_owned();
        if let Some(path) = s
            .api
            .as_ref()
            .and_then(|a| q.strip_prefix(&a.base))
            .and_then(|s| s.strip_prefix('/'))
        {
            if let Some((_, id)) = path.rsplit_once("/pl/")
                && id.len() == 26
            {
                s.close_lookup();
                s.jump(id.into())
            } else if let Some((_, name)) = path.rsplit_once("/channels/")
                && let Some(ch) = s.chat.channels.iter().find(|c| c.name == name)
            {
                s.open(ch.id.clone())
            }
        }
    }
}
#[derive(Clone, Copy)]
enum Row {
    Heading(usize),
    Chat(usize),
    Person(usize),
    Join(usize),
    Post(usize),
    File(usize),
}
pub(super) fn results(ui: &mut Ui, s: &mut Controller, l: Lang, m: &mut media::Media, cards: bool) {
    let t = |a, b| l.t(a, b);
    let names = [
        t("Все", "All"),
        t("Мои чаты", "My chats"),
        t("Сотрудники", "People"),
        t("Каналы", "Channels"),
        t("Сообщения", "Messages"),
        t("Файлы", "Files"),
        t("Недавние", "Recent"),
    ];
    let loading = s.looking();
    let c = &mut s.chat;
    let v = &mut c.lookup;
    let q = c.filter.trim().to_lowercase();
    let mut close = false;
    ui.horizontal(|ui| {
        ui.add_space(5.);
        close = tool(
            ui,
            "arrow-left",
            t("Закрыть поиск · Esc", "Close search · Esc"),
            26.,
        )
        .clicked();
        if v.scope.is_some() {
            let ch = c
                .channels
                .iter()
                .find(|ch| Some(&ch.id) == v.scope.as_ref())
                .map(|ch| ch.title(&c.me.id, &c.users))
                .unwrap_or_default();
            ui.add(Label::new(small(format!("{} · {ch}", t("В чате", "In chat")))).truncate());
        } else if q.is_empty() {
            ui.label(title(names[6], 15.));
        } else {
            ComboBox::from_id_salt("lookup-filter")
                .selected_text(names[v.kind])
                .width((ui.available_width() - 32.).clamp(96., 185.))
                .show_ui(ui, |ui| {
                    for (i, n) in names.iter().take(6).enumerate() {
                        ui.selectable_value(&mut v.kind, i, *n);
                    }
                });
        }
        if loading {
            ui.spinner();
        }
    });
    if close {
        s.close_lookup();
        return;
    }
    let c = &s.chat;
    let v = &c.lookup;
    if v.scope.is_none()&&matches!(v.kind,0|2){ad::results(ui,s,&c.filter,&v.people,s.running("lookup-people"));}
    let mut rows = Vec::new();
    if q.is_empty() {
        if v.scope.is_some() {
            kit::empty(
                ui,
                "search",
                t("Введите текст сообщения", "Enter message text"),
            );
            return;
        }
        for key in std::iter::once(&c.current).chain(c.desk.last_channels.iter().rev()) {
            if let Some(i) = c.channels.iter().position(|ch| ch.id == *key)
                && !rows.iter().any(|r| matches!(r,Row::Chat(k) if *k==i))
            {
                rows.push(Row::Chat(i))
            }
        }
        if rows.is_empty() {
            rows.extend((0..c.channels.len().min(8)).map(Row::Chat))
        }
    } else {
        let mut group = |id: usize, list: &mut dyn Iterator<Item = Row>| {
            if v.kind == 0 || v.kind == id {
                let mut items = list
                    .take(if v.kind == 0 { 4 } else { usize::MAX })
                    .peekable();
                if items.peek().is_some() {
                    if v.kind!=2 {rows.push(Row::Heading(id));}
                    rows.extend(items)
                }
            }
        };
        if v.kind <= 1 {
            group(
                1,
                &mut c
                    .channels
                    .iter()
                    .enumerate()
                    .filter(|(_, ch)| {
                        ch.title(&c.me.id, &c.users).to_lowercase().contains(&q)
                            || ch.name.contains(&q)
                            || ch
                                .peer(&c.me.id)
                                .and_then(|id| c.users.get(id))
                                .is_some_and(|u| u.matches_local(&q))
                    })
                    .map(|(i, _)| Row::Chat(i)),
            );
        }
        group(2, &mut (0..v.people.len()).map(Row::Person));
        group(3, &mut (0..v.channels.len()).map(Row::Join));
        group(4, &mut (0..v.posts.len()).rev().map(Row::Post));
        group(5, &mut (0..v.files.len()).map(Row::File));
    }
    if v.failed && (v.scope.is_some() || !matches!(v.kind,0|2)) {
        ui.label(small(t(
            "Часть результатов недоступна",
            "Some results unavailable",
        )));
    }
    let mut page = None;
    if v.kind == 4 && (v.next || v.page > 0) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(v.page > 0 && !loading, button("‹"))
                .clicked()
            {
                page = Some(v.page.saturating_sub(1))
            }
            ui.label(small(format!("{} {}", t("Страница", "Page"), v.page + 1)));
            if ui.add_enabled(v.next && !loading, button("›")).clicked() {
                page = Some(v.page + 1)
            }
        });
    }
    if !loading && rows.is_empty() && (q.is_empty() || v.scope.is_some() || !matches!(v.kind,0|2)) {
        kit::empty(ui, "search", t("Нет совпадений", "No matches"))
    }
    let mut chosen = None;
    let mut profile = None;
    let mut download = None;
    let mut reveal = None;
    ui.spacing_mut().item_spacing.y = 0.;
    ScrollArea::vertical()
        .id_salt(("lookup-list", v.kind, v.page, &q))
        .auto_shrink([false, false])
        .show_rows(ui, 49., rows.len(), |ui, range| {
            for row in &rows[range] {
                let (r, b) = ui
                    .allocate_exact_size(vec2(ui.available_width(), 49.), Sense::click_and_drag());
                if b.hovered() {
                    ui.painter()
                        .rect_filled(r.shrink2(vec2(4., 2.)), 9, field_color());
                }
                let at = r.left_center() + vec2(25., 0.);
                let (label, hint) = match *row {
                    Row::Heading(k) => {
                        truncated(
                            ui,
                            r.left_center() + vec2(12., 4.),
                            names[k],
                            semibold(14.),
                            acc_color(),
                            r.width() - 45.,
                        );
                        if v.kind == 0 {
                            mark(
                                ui,
                                r.right_center() - vec2(17., -4.),
                                "chevron-right",
                                15.,
                                dim_color(),
                            )
                        }
                        if b.clicked() {
                            chosen = Some(*row)
                        }
                        continue;
                    }
                    Row::Chat(i) => {
                        let ch = &c.channels[i];
                        nav::Chats::begin(&b, c, vec![ch.id.clone()], None);
                        let name = ch.title(&c.me.id, &c.users);
                        if let Some(peer) = ch.peer(&c.me.id).and_then(|id| c.users.get(id)) {
                            m.face(ui, at, 16., peer, c.extra.presence.get(&peer.id))
                        } else {
                            chats::avatar(ui, at, 16., &name, &ch.id);
                        }
                        (
                            name,
                            ch.peer(&c.me.id)
                                .and_then(|id| c.users.get(id))
                                .map(|u| format!("@{}", u.username))
                                .unwrap_or_else(|| format!("#{}", ch.name)),
                        )
                    }
                    Row::Person(i) => {
                        let u = &v.people[i];
                        if ui.is_rect_visible(b.rect){c.view.seen(ui.ctx(),&u.id,0)}
                        if u.id != c.me.id {
                            nav::Chats::begin(&b, c, vec![], Some(u));
                        }
                        m.face(ui, at, 16., u, c.extra.presence.get(&u.id));
                        if s.isolated && i == 0 {
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(Id::new("qa_newuser"), b.rect));
                        }
                        b.context_menu(|ui| {
                            if ui.button(t("Профиль", "Profile")).clicked() {
                                profile = Some(u.id.clone());
                                ui.close()
                            }
                            if ui.button(t("Написать", "Message")).clicked() {
                                chosen = Some(*row);
                                ui.close()
                            }
                        });
                        (u.title(), format!("@{}", u.username))
                    }
                    Row::Join(i) => {
                        let ch = &v.channels[i];
                        let member = c.channels.iter().any(|a| a.id == ch.id);
                        mark(ui, at, "hash", 19., acc_color());
                        (
                            ch.display_name.clone(),
                            if member {
                                format!("~{}", ch.name)
                            } else {
                                t("Вступить в канал", "Join channel").into()
                            },
                        )
                    }
                    Row::Post(i) => {
                        let p = &v.posts[i];
                        mark(ui, at, "message-square-text", 18., acc_color());
                        (
                            if v.scope.is_some() {
                                format!(
                                    "{} · {} {}",
                                    c.users
                                        .get(&p.user_id)
                                        .map(User::title)
                                        .unwrap_or_else(|| "—".into()),
                                    chats::stamp(p.create_at, true),
                                    chats::stamp(p.create_at, false)
                                )
                            } else {
                                c.channels
                                    .iter()
                                    .find(|ch| ch.id == p.channel_id)
                                    .map(|ch| ch.title(&c.me.id, &c.users))
                                    .unwrap_or_else(|| chats::stamp(p.create_at, true))
                            },
                            nav::post_snippet(s, p, l, cards),
                        )
                    }
                    Row::File(i) => {
                        let f = &v.files[i];
                        mark(ui, at, "paperclip", 18., acc_color());
                        b.context_menu(|ui| {
                            if c.downloads.get(&f.id).is_some()
                                && ui.button(t("Открыть папку", "Show in folder")).clicked()
                            {
                                reveal = Some(f.id.clone());
                                ui.close()
                            }
                            if ui.button(t("Скачать", "Download")).clicked() {
                                download = Some(f.clone());
                                ui.close()
                            }
                        });
                        (
                            f.name.clone(),
                            format!(
                                "{} · {}",
                                feed::file_size(f, l),
                                if c.downloads.get(&f.id).is_some() {
                                    t("Скачано", "Downloaded")
                                } else {
                                    t("Не скачано", "Not downloaded")
                                }
                            ),
                        )
                    }
                };
                let width = r.width() - 56.;
                let who = match *row {
                    Row::Person(i) => v.people.get(i),
                    Row::Chat(i) => c.channels[i].peer(&c.me.id).and_then(|id| c.users.get(id)),
                    _ => None,
                };
                super::status::draw(
                    ui,
                    m,
                    &c.extra.cfg,
                    &c.extra.emoji,
                    who,
                    l,
                    r.left_center() + vec2(49., -9.),
                    &label,
                    semibold(14.),
                    txt_color(),
                    width,
                );
                nav::preview_line(
                    ui,m,c,
                    r.left_center() + vec2(49., 10.),
                    &hint,
                    font(12.5),
                    dim_color(),
                    width,
                );
                if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    chosen = Some(*row)
                }
            }
        });
    if let Some(id) = profile {
        s.close_lookup();
        s.profile(&id);
        return;
    }
    if let Some(id) = reveal {
        s.reveal(&id);
        return;
    }
    if let Some(f) = download {
        s.download(f);
        return;
    }
    if let Some(row) = chosen {
        match row {
            Row::Heading(k) => {
                s.chat.lookup.kind = k;
                return;
            }
            Row::Chat(i) => {
                let id = c.channels[i].id.clone();
                s.open(id)
            }
            Row::Person(i) => {
                let u = v.people[i].clone();
                s.direct(u)
            }
            Row::Join(i) => {
                let ch = v.channels[i].clone();
                if c.channels.iter().any(|v| v.id == ch.id) {
                    s.open(ch.id)
                } else {
                    let cmd = Command::Join(ch.id.clone(), c.me.id.clone(), true);
                    s.chat.extra.directory = vec![ch];
                    s.command(cmd)
                }
            }
            Row::Post(i) => {
                let pid = v.posts[i].id.clone();
                s.jump(pid)
            }
            Row::File(i) => {
                let f = v.files[i].clone();
                if f.post_id.is_empty() {
                    s.download(f)
                } else {
                    s.jump(f.post_id)
                }
            }
        }
        s.close_lookup()
    } else if let Some(i) = page {
        s.lookup(i)
    }
}
