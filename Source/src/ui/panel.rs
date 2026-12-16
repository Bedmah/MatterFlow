use super::feed::{self, Action};
use super::*;
use matterflow::api::PAGE;
pub(super) fn status(l: Lang, key: &str) -> &'static str {
    match key {
        "online" => l.t("В сети", "Online"),
        "away" => l.t("Отошёл", "Away"),
        "offline" => l.t("Не в сети", "Offline"),
        "dnd" => l.t("Не беспокоить", "Do not disturb"),
        "ooo" => l.t("Вне офиса", "Out of office"),
        _ => "",
    }
}
fn copy_field(ui: &mut Ui, l: Lang, raw: &str, login: bool) {
    let raw = raw.trim();
    let value = if login {
        raw.trim_start_matches('@')
    } else {
        raw
    };
    if value.is_empty()
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
        || (!login && (!value.contains('@') || value.contains('*')))
    {
        return;
    }
    let label = if login {
        format!("@{value}")
    } else {
        value.to_string()
    };
    let tip = if login {
        l.t("Скопировать логин", "Copy username")
    } else {
        l.t("Скопировать почту", "Copy email")
    };
    let painter = ui.painter().clone();
    let bg = painter.add(Shape::Noop);
    let b = ui
        .add(
            Label::new(
                RichText::new(&label)
                    .size(if login { 13. } else { 14. })
                    .color(acc_color()),
            )
            .wrap()
            .selectable(true)
            .sense(Sense::click_and_drag()),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let id = b.id.with("copied");
    if b.hovered() {
        painter.set(
            bg,
            Shape::rect_filled(b.rect.expand(2.), 4, acc_color().gamma_multiply(0.13)),
        );
    }
    if cfg!(feature = "lab") {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                Id::new(if login {
                    "qa_login_value"
                } else {
                    "qa_email_value"
                }),
                b.rect,
            )
        });
    }
    let mut copy = b.clicked_by(PointerButton::Primary).then_some(value);
    b.context_menu(|ui| {
        if ui.button(tip).clicked() {
            copy = Some(value);
            ui.close();
        }
        if login {
            let a = ui.button(l.t("Скопировать с @", "Copy with @"));
            if cfg!(feature = "lab") {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("qa_with_at"), a.rect));
            }
            if a.clicked() {
                copy = Some(label.as_str());
                ui.close();
            }
        }
    });
    let now = ui.input(|i| i.time);
    if let Some(v) = copy {
        let ok = arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(v.to_owned()))
            .is_ok();
        ui.data_mut(|d| d.insert_temp(id, (now + 1.5, ok)));
        ui.ctx().request_repaint();
    }
    if let Some((until, ok)) = ui
        .data(|d| d.get_temp::<(f64, bool)>(id))
        .filter(|v| v.0 > now)
    {
        let light = IS_LIGHT.get();
        let (bg, fg) = match (ok, light) {
            (true, true) => (
                Color32::from_rgb(194, 244, 218),
                Color32::from_rgb(9, 83, 56),
            ),
            (true, false) => (
                Color32::from_rgb(16, 81, 59),
                Color32::from_rgb(162, 248, 203),
            ),
            (false, _) => (bad_color(), Color32::WHITE),
        };
        let window = ui.ctx().content_rect().shrink(4.);
        let width = if ok { 129. } else { 170. };
        let at = b.rect.right_center() + vec2(width / 2. + 9., 0.);
        let at = if at.x + width / 2. > ui.clip_rect().right() {
            pos2(
                (ui.clip_rect().right() - width / 2.).max(window.left() + width / 2.),
                b.rect.top() - 16.,
            )
        } else {
            at
        };
        let badge = Rect::from_center_size(
            pos2(
                at.x.clamp(window.left() + width / 2., window.right() - width / 2.),
                at.y.max(window.top() + 14.),
            ),
            vec2(width, 28.),
        );
        let p = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, id));
        p.rect_filled(badge, 9, bg);
        if ok {
            let a = badge.left_center() + vec2(12., 0.);
            p.add(Shape::line(
                vec![a, a + vec2(4., 4.), a + vec2(12., -4.)],
                Stroke::new(1.9_f32, fg),
            ));
        }
        p.text(
            badge.center() + vec2(if ok { 10. } else { 0. }, 0.),
            Align2::CENTER_CENTER,
            if ok {
                l.t("Скопировано", "Copied")
            } else {
                l.t("Ошибка копирования", "Could not copy")
            },
            semibold(13.),
            fg,
        );
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(until - now));
    } else {
        b.on_hover_text(tip);
    }
}
fn contact(ui: &mut Ui, label: &str, value: &str, l: Lang) {
    if value.is_empty() {
        return;
    }
    ui.add_space(5.);
    ui.label(small(label));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(Label::new(value).sense(Sense::click()).selectable(true))
            .on_hover_text(l.t("Копировать", "Copy"))
            .clicked()
        {
            ui.ctx().copy_text(value.to_owned())
        }
    });
}
impl App {
    pub(super) fn panel(&mut self, ctx: &Context, w: f32) {
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let panel = s.chat.panel.clone();
        let mut action = None;
        let mut dm = None;

        let mut book = None;
        let mut check_call = false;
        let mut channel = None;
        let mut chosen_width = self.dock.cfg.details_width;
        let mut draw_panel = |ui: &mut Ui| {
            let caption = match &panel {
                Panel::Search => t("Поиск", "Search"),
                Panel::Thread(_) => t("Тред", "Thread"),
                Panel::Profile(_) => t("Профиль", "Profile"),
                Panel::People => t("Сотрудники", "People"),
                Panel::Info => t("О канале", "Channel info"),
                Panel::Directory => t("Каналы", "Channels"),
                Panel::Settings => t("Настройки", "Settings"),
                Panel::Books => "Playbooks",
                Panel::Tracked => t("Все треды", "Threads"),
                Panel::Pinned => t("Закреплённые", "Pinned"),
                Panel::Saved => t("Сохранённые", "Saved"),
                Panel::Files => t("Файлы", "Files"),
                Panel::Closed => return,
            };
            let mut close = false;
            ui.horizontal(|ui| {
                ui.label(title(caption, 18.));
                if s.running("panel") || s.running("command") {
                    ui.spinner();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = tool(ui, "x", t("Закрыть", "Close"), 30.).clicked()
                });
            });
            ui.separator();
            if close {
                s.dismiss();
                return;
            }
            if matches!(
                panel,
                Panel::Search | Panel::Directory | Panel::Files | Panel::People
            ) {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding = vec2(4., 4.);
                    for (label, to) in [
                        (t("Все", "All"), Panel::Search),
                        (t("Люди", "People"), Panel::People),
                        (t("Каналы", "Channels"), Panel::Directory),
                        (t("Файлы", "Files"), Panel::Files),
                    ] {
                        if ui
                            .selectable_label(
                                std::mem::discriminant(&panel) == std::mem::discriminant(&to),
                                label,
                            )
                            .clicked()
                        {
                            let query = s.chat.query.clone();
                            s.collection(to);
                            s.chat.query = query;
                            s.search();
                            return;
                        }
                    }
                });
                let r = kit::search(
                    ui,
                    &mut s.chat.query,
                    t("Чаты, люди и сообщения", "Chats, people and posts"),
                );
                if ctx.data_mut(|d| d.remove_temp::<bool>(Id::new("search_focus"))) == Some(true) {
                    r.request_focus()
                }
                let people = matches!(panel, Panel::People);
                if r.changed() {
                    s.people_changed()
                }
                if people && r.has_focus() && !s.chat.found.is_empty() {
                    let idx = &mut s.chat.desk.people_cursor;
                    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                        *idx = (*idx + 1) % s.chat.found.len();
                    }
                    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                        *idx = (*idx + s.chat.found.len() - 1) % s.chat.found.len();
                    }
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if people && let Some(u) = s.chat.found.get(s.chat.desk.people_cursor) {
                        dm = Some(u.clone());
                    } else {
                        s.search();
                        r.request_focus();
                    }
                }
                if matches!(panel, Panel::Search | Panel::Files) {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().button_padding = vec2(4., 3.);
                        if ui.add(button(t("В чате", "In chat"))).clicked()
                            && let Some(c) = s.chat.active()
                        {
                            let slug = c.name.clone();
                            s.chat.query.push_str(&format!(" in:{slug} "));
                            s.people_changed();
                            r.request_focus()
                        }
                        ui.menu_button(t("Фильтры", "Filters"), |ui| {
                            for prefix in ["from:", "on:", "before:", "after:", "has:file", "@"] {
                                if ui.button(prefix).clicked() {
                                    s.chat.query.push(' ');
                                    s.chat.query.push_str(prefix);
                                    s.people_changed();
                                    r.request_focus();
                                    ui.close()
                                }
                            }
                        });
                        if ui
                            .button(t("Найти", "Search"))
                            .on_hover_text(t(
                                "Для фильтров дат используйте ДД.ММ.ГГГГ",
                                "Date filters use DD.MM.YYYY",
                            ))
                            .clicked()
                        {
                            s.search()
                        }
                    });
                }
            }
            let page = s.chat.extra.result_page;
            let tracked = matches!(panel, Panel::Tracked);
            let next = if tracked {
                (page + 1) * PAGE < s.chat.extra.tracked.len() || s.chat.extra.more_tracked
            } else {
                s.chat.extra.result_next
            };
            let checking_call = s.running("callstate");
            let busy = s.running("panel") || tracked && s.running("tracked");
            let same_query = s
                .chat
                .extra
                .result_term
                .as_ref()
                .is_none_or(|q| q == s.chat.query.trim());
            if matches!(panel, Panel::Search | Panel::Tracked | Panel::Saved)
                && same_query
                && (page > 0 || next)
            {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!busy && page > 0, button(t("Назад", "Back")))
                        .clicked()
                    {
                        s.result_page(page.saturating_sub(1))
                    }
                    ui.label(small(format!("{} {}", t("Стр.", "Page"), page + 1)));
                    if ui
                        .add_enabled(!busy && next, button(t("Дальше", "Next")))
                        .clicked()
                    {
                        s.result_page(page + 1)
                    }
                });
            }
            if !busy
                && (matches!(panel, Panel::Saved) && s.chat.results.is_empty()
                    || tracked && s.chat.extra.tracked.is_empty())
                && s.error.is_none()
            {
                ui.label(small(t("Нет сообщений", "No messages")));
            }
            let scroll = ScrollArea::vertical()
                .id_salt(("panel", caption, &s.chat.current, s.chat.extra.result_page))
                .auto_shrink([false, false]);
            let draw_rows = |ui: &mut Ui| {
                let base = s.api.as_ref().map(|a| a.base.as_str()).unwrap_or_default();
                let pending = s.running("directory-people")
                    || s.running("directory-channels")
                    || s.running("directory-files")
                    || s.chat.desk.search_at.is_some();
                let c = &mut s.chat;
                if matches!(panel, Panel::Search) {
                    let term = c.query.trim().to_lowercase();
                    if term.is_empty() {
                        kit::empty(
                            ui,
                            "search",
                            t(
                                "Поиск по всем папкам и серверу",
                                "Search across all folders and the server",
                            ),
                        );
                        return;
                    }
                    if pending {
                        kit::loading(ui, t("Ищем на сервере…", "Searching…"));
                    }
                    if page == 0 {
                        let mut chats = c
                            .channels
                            .iter()
                            .filter(|ch| {
                                ch.title(&c.me.id, &c.users).to_lowercase().contains(&term)
                                    || ch.name.contains(&term)
                                    || ch
                                        .peer(&c.me.id)
                                        .and_then(|id| c.users.get(id))
                                        .is_some_and(|u| u.matches_local(&term))
                            })
                            .peekable();
                        if !pending
                            && !busy
                            && chats.peek().is_none()
                            && c.found.is_empty()
                            && c.extra.files.is_empty()
                            && c.extra.directory.is_empty()
                            && c.results.is_empty()
                            && s.error.is_none()
                        {
                            kit::empty(ui, "search", t("Ничего не найдено", "No matches"));
                        }
                        if chats.peek().is_some() {
                            kit::section(ui, t("Мои чаты", "My chats"));
                            for ch in chats.take(5) {
                                if kit::row(
                                    ui,
                                    if ch.kind == "D" {
                                        "message-circle"
                                    } else {
                                        "hash"
                                    },
                                    &ch.title(&c.me.id, &c.users),
                                    "",
                                )
                                .clicked()
                                {
                                    channel = Some(ch.id.clone())
                                }
                            }
                        }
                        if !c.found.is_empty() {
                            kit::section(ui, t("Сотрудники", "People"));
                            for (i, u) in c.found.iter().take(5).enumerate() {
                                let (r, b) = kit::line(ui, 54.);
                                self.media.face(
                                    ui,
                                    r.left_center() + vec2(24., 0.),
                                    17.,
                                    u,
                                    c.extra.presence.get(&u.id),
                                );
                                super::status::name(
                                    ui,
                                    &mut self.media,
                                    c,
                                    Some(u),
                                    l,
                                    r.left_center() + vec2(49., -10.),
                                    &u.title(),
                                    semibold(15.),
                                    txt_color(),
                                    r.width() - 55.,
                                );
                                truncated(
                                    ui,
                                    r.left_center() + vec2(49., 10.),
                                    &format!("@{}", u.username),
                                    font(13.),
                                    dim_color(),
                                    r.width() - 55.,
                                );
                                if s.isolated && i == 0 {
                                    ctx.data_mut(|d| d.insert_temp(Id::new("qa_newuser"), b.rect));
                                }
                                if b.clicked() {
                                    action = Some(Action::Profile(u.id.clone()))
                                }
                            }
                            if c.found.len() > 5 {
                                ui.label(small(t(
                                    "Больше результатов на вкладке «Люди»",
                                    "See People for more results",
                                )));
                            }
                        }
                        if !c.extra.directory.is_empty() {
                            kit::section(ui, t("Каналы", "Channels"));
                            for ch in c.extra.directory.iter().take(4) {
                                if c.channels.iter().any(|v| v.id == ch.id) {
                                    if kit::row(ui, "hash", &ch.display_name, "").clicked() {
                                        channel = Some(ch.id.clone())
                                    }
                                } else {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(&ch.display_name);
                                        if ui.add(button(t("Вступить", "Join"))).clicked() {
                                            action = Some(Action::Call(Command::Join(
                                                ch.id.clone(),
                                                c.me.id.clone(),
                                                true,
                                            )))
                                        }
                                    });
                                }
                            }
                        }
                        if !c.extra.files.is_empty() {
                            kit::section(ui, t("Файлы", "Files"));
                            for f in c.extra.files.iter().take(3) {
                                if kit::row(
                                    ui,
                                    "file-text",
                                    &f.name,
                                    &format!("{} KB", f.size / 1024),
                                )
                                .clicked()
                                {
                                    action = Some(if f.post_id.is_empty() {
                                        Action::Download(f.clone())
                                    } else {
                                        Action::Jump(f.post_id.clone())
                                    })
                                }
                            }
                        }
                    }
                    if !c.results.is_empty() {
                        kit::section(ui, t("Сообщения", "Messages"));
                    }
                }
                match &panel {
                    Panel::Books => {
                        ui.horizontal_wrapped(|ui| {
                            for (label, runs) in [
                                (t("Запуски", "Runs"), true),
                                (t("Шаблоны", "Templates"), false),
                            ] {
                                if ui.add(button(label)).clicked() {
                                    book = Some((runs, 0, None))
                                }
                            }
                        });
                        if let Some((runs, page, detail, data)) = &c.extra.books {
                            if *detail {
                                if ui.add(button(t("← К списку", "← Back to list"))).clicked()
                                {
                                    book = Some((*runs, *page, None))
                                }
                                if let Some(name) = data["name"].as_str().or(data["title"].as_str())
                                {
                                    ui.label(title(name, 17.));
                                }
                                if let Some(body) =
                                    data["summary"].as_str().or(data["description"].as_str())
                                {
                                    let b = rich::render(body, ui.available_width());
                                    let r = ui.label(b.job.clone());
                                    rich::paint(ui, &r, &b, &mut self.media, &c.extra.emoji);
                                }
                                if let Some(id) = data["channel_id"].as_str()
                                    && c.channels.iter().any(|ch| ch.id == id)
                                    && ui.add(button(t("Открыть канал", "Open channel"))).clicked()
                                {
                                    channel = Some(id.to_owned())
                                }
                                for list in data["checklists"].as_array().into_iter().flatten() {
                                    ui.separator();
                                    ui.label(title(
                                        list["title"].as_str().unwrap_or("Checklist"),
                                        15.,
                                    ));
                                    for item in list["items"].as_array().into_iter().flatten() {
                                        let status = match item["state"].as_str() {
                                            Some("closed") => "✓",
                                            Some("in_progress") => "◐",
                                            Some("skipped") => "–",
                                            _ => "○",
                                        };
                                        ui.label(format!(
                                            "{status}   {}",
                                            item["title"].as_str().unwrap_or_default()
                                        ));
                                        if let Some(description) =
                                            item["description"].as_str().filter(|s| !s.is_empty())
                                        {
                                            ui.label(small(description));
                                        }
                                    }
                                }
                            } else {
                                if let Some(items) = data["items"].as_array() {
                                    if items.is_empty() {
                                        ui.label(small(t("Список пуст", "No entries")));
                                    }
                                    for item in items {
                                        ui.separator();
                                        let name = item["name"]
                                            .as_str()
                                            .or(item["title"].as_str())
                                            .unwrap_or("Playbook");
                                        if ui.add(button(name).wrap()).clicked() {
                                            book = Some((
                                                *runs,
                                                *page,
                                                item["id"].as_str().map(String::from),
                                            ))
                                        }
                                        if let Some(status) = item["current_status"].as_str() {
                                            ui.label(small(status));
                                        }
                                    }
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if *page > 0 && ui.add(button(t("Назад", "Back"))).clicked()
                                    {
                                        book = Some((*runs, *page - 1, None))
                                    }
                                    if data["has_more"] == true
                                        && ui.add(button(t("Дальше", "Next"))).clicked()
                                    {
                                        book = Some((*runs, *page + 1, None))
                                    }
                                });
                            }
                        }
                    }
                    Panel::Settings => {}
                    Panel::Profile(id) => {
                        if let Some(u) = c.users.get(id) {
                            if let Some(ch) = c
                                .channels
                                .iter()
                                .find(|v| v.kind == "D" && v.peer(&c.me.id) == Some(id.as_str()))
                            {
                                choices::notifications(ui, c, ch, l, false)
                            }
                            ui.add_space(9.);
                            ui.vertical_centered(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(88.), Sense::hover());
                                self.media.face(ui, rect.center(), 44., u, None);
                                let label = u.title();
                                let width = (ui
                                    .painter()
                                    .layout_no_wrap(label.clone(), semibold(20.), txt_color())
                                    .size()
                                    .x
                                    + if matterflow::status::enabled(&c.extra.cfg)
                                        && matterflow::status::Status::read(
                                            u,
                                            jiff::Timestamp::now(),
                                        )
                                        .is_some()
                                    {
                                        20.
                                    } else {
                                        0.
                                    })
                                .min(ui.available_width());
                                let (heading, _) =
                                    ui.allocate_exact_size(vec2(width, 28.), Sense::hover());
                                super::status::name(
                                    ui,
                                    &mut self.media,
                                    c,
                                    Some(u),
                                    l,
                                    heading.left_center(),
                                    &label,
                                    semibold(20.),
                                    txt_color(),
                                    width,
                                );
                                if let Some(raw) = u.original_spelling() {
                                    ui.label(small(raw));
                                }
                                copy_field(ui, l, &u.username, true);
                                if let Some(key) = c.extra.presence.get(id) {
                                    let (caption, exact) = super::status::line(c, u, l);
                                    let r = ui.colored_label(super::status::color(key), caption);
                                    if let Some(stamp) = exact {
                                        r.on_hover_text(stamp);
                                    }
                                }
                                if id != &c.me.id && {
                                    let b = ui.add(primary(t("Написать", "Message")));
                                    if s.isolated {
                                        ctx.data_mut(|d| {
                                            d.insert_temp(Id::new("qa_write"), b.rect)
                                        });
                                    }
                                    b.clicked()
                                } {
                                    dm = Some(u.clone())
                                }
                            });
                            contact(ui, t("Должность", "Position"), &u.position, l);
                            if !u.email.trim().is_empty()
                                && u.email.contains('@')
                                && !u.email.contains('*')
                            {
                                ui.add_space(5.);
                                ui.label(small("Email"));
                                copy_field(ui, l, &u.email, false);
                            }
                            contact(ui, t("Никнейм", "Nickname"), &u.nickname, l);
                            let key = if u.timezone["useAutomaticTimezone"] == "true" {
                                "automaticTimezone"
                            } else {
                                "manualTimezone"
                            };
                            contact(
                                ui,
                                t("Часовой пояс", "Time zone"),
                                u.timezone[key].as_str().unwrap_or_default(),
                                l,
                            );
                            let contact_button =
                                ui.add(button(t("Копировать контакт", "Copy contact")));
                            if cfg!(feature = "lab") {
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(Id::new("qa_contact"), contact_button.rect)
                                });
                            }
                            if contact_button.clicked() {
                                ctx.copy_text(format!(
                                    "{}  @{}  {}",
                                    u.title(),
                                    u.username,
                                    u.email
                                ))
                            }
                            if id == &c.me.id {
                                if ui
                                    .add(button(t("Сменить фото…", "Change picture…")))
                                    .clicked()
                                {
                                    action = Some(Action::Photo)
                                }
                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    for v in ["online", "away", "dnd", "offline"] {
                                        if ui
                                            .selectable_label(
                                                c.extra.presence.get(id).is_some_and(|p| p == v),
                                                status(l, v),
                                            )
                                            .clicked()
                                        {
                                            action = Some(Action::Call(Command::Status(v.into())))
                                        }
                                    }
                                });
                                if matterflow::status::enabled(&c.extra.cfg)
                                    && let Some(cmd) = super::status::editor(
                                        ui,
                                        l,
                                        &mut c.extra.editor,
                                        u,
                                        &mut self.media,
                                        &c.extra.emoji,
                                        &mut c.extra.picker,
                                    )
                                {
                                    action = Some(Action::Call(cmd))
                                }
                                if let Some(v) = &mut c.extra.edit_user {
                                    for (label, val) in [
                                        (t("Имя", "First name"), &mut v.first_name),
                                        (t("Фамилия", "Last name"), &mut v.last_name),
                                        (t("Никнейм", "Nickname"), &mut v.nickname),
                                        (t("Должность", "Position"), &mut v.position),
                                    ] {
                                        ui.label(small(label));
                                        ui.text_edit_singleline(val);
                                    }
                                    if ui.add(primary(t("Сохранить", "Save"))).clicked() {
                                        action = Some(Action::Call(Command::Profile(Box::new(
                                            v.clone(),
                                        ))))
                                    }
                                } else if ui.button(t("Изменить профиль", "Edit profile")).clicked()
                                {
                                    c.extra.edit_user = Some(u.clone())
                                }
                            }
                        }
                    }
                    Panel::Directory => {
                        ui.collapsing(t("Создать канал", "Create channel"), |ui| {
                            ui.add(
                                TextEdit::singleline(&mut c.extra.new_title)
                                    .hint_text(t("Название", "Name")),
                            );
                            ui.add(
                                TextEdit::singleline(&mut c.extra.new_slug)
                                    .hint_text("channel-name"),
                            );
                            ui.checkbox(&mut c.extra.private, t("Приватный", "Private"));
                            if ui
                                .add_enabled(
                                    !c.extra.new_title.is_empty() && !c.extra.new_slug.is_empty(),
                                    primary(t("Создать", "Create")),
                                )
                                .clicked()
                            {
                                action = Some(Action::Call(Command::Create(
                                    c.extra.new_title.clone(),
                                    c.extra.new_slug.clone(),
                                    c.extra.private,
                                )))
                            }
                        });
                        for ch in &c.extra.directory {
                            ui.separator();
                            ui.label(title(&ch.display_name, 15.));
                            ui.label(small(&ch.purpose));
                            if c.channels.iter().any(|v| v.id == ch.id) {
                                if ui.add(button(t("Открыть", "Open"))).clicked() {
                                    action = Some(Action::Open(ch.id.clone()))
                                }
                            } else if ui.add(button(t("Вступить", "Join"))).clicked() {
                                action = Some(Action::Call(Command::Join(
                                    ch.id.clone(),
                                    c.me.id.clone(),
                                    true,
                                )))
                            }
                        }
                    }
                    Panel::People | Panel::Info => {
                        let info = matches!(panel, Panel::Info);
                        if info && let Some(ch) = c.active() {
                            choices::notifications(ui, c, ch, l, false);
                            ui.label(title(ch.title(&c.me.id, &c.users), 16.));
                            ui.label(&ch.header);
                            ui.label(small(&ch.purpose));
                            if c.extra.plugins.iter().any(|p| p == "com.mattermost.calls") {
                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(title("Mattermost Calls", 15.));
                                    if checking_call {
                                        ui.spinner();
                                    } else if ui
                                        .add(button(t("Проверить звонок", "Check call")))
                                        .clicked()
                                    {
                                        check_call = true;
                                    }
                                });
                                if let Some((channel, snapshot)) = &c.extra.call_state
                                    && channel == &ch.id
                                {
                                    if snapshot.active {
                                        ui.colored_label(
                                            ok_color(),
                                            t(
                                                "На момент проверки шёл звонок",
                                                "Call in progress at last check",
                                            ),
                                        );
                                        if let Some(n) = snapshot.participants {
                                            ui.label(format!(
                                                "{}  ·  {n}",
                                                t("Участники", "Participants")
                                            ));
                                        }
                                        if let Some(n) = snapshot.camera {
                                            ui.label(format!(
                                                "{}  ·  {n}",
                                                t("С камерой", "With video")
                                            ));
                                        }
                                        if snapshot.sharing == Some(true) {
                                            ui.label(t(
                                                "Демонстрация экрана включена",
                                                "Screen sharing active",
                                            ));
                                        }
                                        if let Some(id) = &snapshot.thread
                                            && ui
                                                .add(button(t(
                                                    "К сообщению звонка",
                                                    "Go to call post",
                                                )))
                                                .clicked()
                                        {
                                            action = Some(Action::Jump(id.clone()));
                                        }
                                    } else {
                                        ui.label(small(t(
                                            "При проверке активного звонка не было",
                                            "No call at last check",
                                        )));
                                    }
                                }
                                ui.separator();
                            }
                            if ui
                                .add(button(t("Закреплённые сообщения", "Pinned posts")))
                                .clicked()
                            {
                                action = Some(Action::Pins)
                            }
                            if !matches!(ch.kind.as_str(), "D" | "G") {
                                ui.menu_button(
                                    t("Выйти из канала…", "Leave channel…"),
                                    |ui| {
                                        if ui
                                            .button(t("Подтвердить выход", "Confirm leave"))
                                            .clicked()
                                        {
                                            action = Some(Action::Call(Command::Join(
                                                ch.id.clone(),
                                                c.me.id.clone(),
                                                false,
                                            )));
                                            ui.close()
                                        }
                                    },
                                );
                            }
                            ui.label(title(t("Участники", "Members"), 15.));
                            ui.separator();
                        }
                        if !info
                            && c.extra.group.len() >= 2
                            && ui
                                .add(primary(t("Создать групповой чат", "New group chat")))
                                .clicked()
                        {
                            action = Some(Action::Call(Command::Group(c.extra.group.clone())))
                        }
                        let current = c.active().cloned();
                        let owner = nav::scope(c);
                        for (idx, u) in c.found.iter().enumerate() {
                            let selected = !info && idx == c.desk.people_cursor;
                            if selected {
                                ui.painter().rect_filled(
                                    place(
                                        ui.cursor().left(),
                                        ui.cursor().top() - 2.,
                                        ui.available_width(),
                                        45.,
                                    ),
                                    8,
                                    selected_color(),
                                );
                                if ui.input(|i| {
                                    i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowDown)
                                }) {
                                    ui.scroll_to_cursor(Some(Align::Center));
                                }
                            }
                            ui.push_id(&u.id, |ui| {
                                let (r, row) = kit::line(ui, 48.);
                                let row = row.interact(Sense::click_and_drag());
                                if u.id != c.me.id {
                                    nav::Chats::person(&row, &owner, u);
                                }
                                self.media.face(
                                    ui,
                                    r.left_center() + vec2(20., 0.),
                                    16.,
                                    u,
                                    c.extra.presence.get(&u.id),
                                );
                                super::status::draw(
                                    ui,
                                    &mut self.media,
                                    &c.extra.cfg,
                                    &c.extra.emoji,
                                    Some(u),
                                    l,
                                    r.left_top() + vec2(44., 15.),
                                    &u.title(),
                                    semibold(14.),
                                    txt_color(),
                                    r.width() - 84.,
                                );
                                truncated(
                                    ui,
                                    r.left_top() + vec2(44., 33.),
                                    &format!("@{}", u.username),
                                    font(12.),
                                    dim_color(),
                                    r.width() - 84.,
                                );
                                let at = r.right_center() - vec2(17., 0.);
                                let more = ui.interact(
                                    Rect::from_center_size(at, Vec2::splat(28.)),
                                    row.id.with("more"),
                                    Sense::click(),
                                );
                                mark(
                                    ui,
                                    at,
                                    if c.extra.group.contains(&u.id) {
                                        "check"
                                    } else {
                                        "ellipsis"
                                    },
                                    18.,
                                    acc_color(),
                                );
                                let mut options = |ui: &mut Ui| {
                                    if ui.button(t("Профиль", "Profile")).clicked() {
                                        action = Some(Action::Profile(u.id.clone()));
                                        ui.close()
                                    }
                                    if u.id == c.me.id {
                                        return;
                                    }
                                    if ui.button(t("Написать", "Message")).clicked() {
                                        dm = Some(u.clone());
                                        ui.close()
                                    }
                                    if !info {
                                        let mut checked = c.extra.group.contains(&u.id);
                                        if ui
                                            .checkbox(&mut checked, t("В группу", "Group"))
                                            .changed()
                                        {
                                            if checked {
                                                c.extra.group.push(u.id.clone())
                                            } else {
                                                c.extra.group.retain(|v| v != &u.id)
                                            }
                                            ui.close()
                                        }
                                    }
                                    if let Some(ch) = current
                                        .as_ref()
                                        .filter(|v| matches!(v.kind.as_str(), "P" | "O"))
                                    {
                                        ui.menu_button(
                                            if info {
                                                t("Исключить…", "Remove…")
                                            } else {
                                                t("В канал…", "Add…")
                                            },
                                            |ui| {
                                                if ui.button(ch.title(&c.me.id, &c.users)).clicked()
                                                {
                                                    action = Some(Action::Call(Command::Join(
                                                        c.current.clone(),
                                                        u.id.clone(),
                                                        !info,
                                                    )));
                                                    ui.close()
                                                }
                                            },
                                        );
                                    }
                                };
                                Popup::menu(&more).show(&mut options);
                                row.context_menu(options);
                                if row.clicked() {
                                    if info || u.id == c.me.id {
                                        action = Some(Action::Profile(u.id.clone()))
                                    } else {
                                        dm = Some(u.clone())
                                    }
                                }
                            });
                        }
                        if info
                            && c.found.len() == (c.extra.members_page + 1) * 100
                            && ui.button(t("Ещё", "More")).clicked()
                        {
                            action = Some(Action::Members)
                        }
                    }
                    Panel::Files => {
                        for f in &c.extra.files {
                            ui.label(&f.name);
                            ui.label(small(format!("{} · {} KB", f.mime_type, f.size / 1024)));
                            ui.horizontal(|ui| {
                                if ui.add(button(t("Скачать", "Save"))).clicked() {
                                    action = Some(Action::Download(f.clone()))
                                }
                                if !f.post_id.is_empty()
                                    && ui.add(button(t("К сообщению", "View post"))).clicked()
                                {
                                    action = Some(Action::Jump(f.post_id.clone()))
                                }
                            });
                            ui.separator();
                        }
                    }
                    _ => {
                        let list: Vec<_> = if tracked {
                            c.extra
                                .tracked
                                .iter()
                                .skip(c.extra.result_page * PAGE)
                                .take(PAGE)
                                .filter_map(|v| v.post.as_ref())
                                .collect()
                        } else {
                            c.results.iter().collect()
                        };
                        for p in list {
                            ui.scope_builder(UiBuilder::new().id(("details-post", &p.id)), |ui| {
                                {
                                    if let Some(channel) =
                                        c.channels.iter().find(|ch| ch.id == p.channel_id)
                                    {
                                        ui.label(small(format!(
                                            "{}   ·   {}",
                                            channel.title(&c.me.id, &c.users),
                                            chats::stamp(p.create_at, true)
                                        )));
                                    }
                                    if let Some(v) = c.extra.tracked.iter().find(|v| v.id == p.id) {
                                        ui.colored_label(
                                            acc_color(),
                                            format!(
                                                "↳ {}    • {}    @ {}",
                                                v.reply_count, v.unread_replies, v.unread_mentions
                                            ),
                                        );
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if let Some(u) = c.users.get(&p.user_id) {
                                        let (rect, r) = ui
                                            .allocate_exact_size(Vec2::splat(28.), Sense::click());
                                        self.media.face(
                                            ui,
                                            rect.center(),
                                            14.,
                                            u,
                                            c.extra.presence.get(&u.id),
                                        );
                                        if r.clicked() {
                                            action = Some(Action::Profile(u.id.clone()))
                                        }
                                    }
                                    let w = (ui.available_width() - 50.).max(32.);
                                    let (bounds, r) =
                                        ui.allocate_exact_size(vec2(w, 24.), Sense::click());
                                    let name = c.name(&p.user_id);
                                    super::status::name(
                                        ui,
                                        &mut self.media,
                                        c,
                                        c.users.get(&p.user_id),
                                        l,
                                        bounds.left_center(),
                                        &name,
                                        semibold(14.),
                                        feed::author_color(&p.user_id),
                                        w,
                                    );
                                    if r.on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text(name)
                                        .clicked()
                                    {
                                        action = Some(Action::Profile(p.user_id.clone()));
                                    }
                                    ui.label(small(chats::stamp(p.create_at, false)));
                                });
                                let b = feed::detail_body(
                                    ui,
                                    c,
                                    base,
                                    p,
                                    l,
                                    &self.dock.cfg,
                                    &mut action,
                                );
                                if !b.job.text.is_empty() {
                                    let r = ui.add(
                                        Label::new(b.job.clone())
                                            .wrap()
                                            .selectable(true)
                                            .sense(Sense::click_and_drag()),
                                    );
                                    rich::paint(ui, &r, &b, &mut self.media, &c.extra.emoji);
                                    r.context_menu(|ui| {
                                        feed::menu(ui, c, base, p, l, &mut action, &mut self.media)
                                    });
                                    if let Some(url) = rich::link_at(ui, &r, &b) {
                                        action = Some(Action::Link(url))
                                    }
                                }
                                if !p.files().is_empty() {
                                    feed::files(ui, &mut self.media, c, p, l, &mut action)
                                }
                                if feed::foot(p, &b) {
                                    feed::footer(
                                        ui,
                                        &mut self.media,
                                        c,
                                        p,
                                        &b,
                                        l,
                                        &mut action,
                                        false,
                                        true,
                                    )
                                }
                                if tracked
                                    && ui.add(button(t("Открыть тред", "Open thread"))).clicked()
                                {
                                    action =
                                        Some(Action::Tracked(p.channel_id.clone(), p.id.clone()))
                                } else if ui
                                    .add(button(t("К сообщению  ↗", "View post  ↗")))
                                    .clicked()
                                {
                                    action = Some(Action::Jump(p.id.clone()))
                                }
                                ui.separator();
                            });
                        }
                    }
                }
            };
            scroll.show(ui, draw_rows);
        };
        let max = (w * 0.39)
            .clamp(245., 490.)
            .min((ctx.available_rect().width() - 270.).max(235.));
        let width = &mut chosen_width;
        let size = if *width <= 0. {
            (w * 0.285).clamp(298., 422.)
        } else {
            *width
        };
        SidePanel::right("details")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(size.clamp(235., max))
            .frame(Frame::NONE.fill(surface_color()).inner_margin(14))
            .show(ctx, |ui| {
                chats::grip(ui, width, 235., max, 0., true);
                draw_panel(ui);
            });
        self.dock.cfg.details_width = chosen_width;
        if check_call {
            s.check_call()
        }
        if let Some((runs, page, key)) = book {
            s.playbooks(runs, page, key)
        }
        if let Some(id) = channel {
            s.open(id)
        }
        if let Some(user) = dm {
            s.direct(user)
        }
        if let Some(a) = action {
            feed::handle(s, a)
        }
    }
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let s = &mut self.state;
        if s.confirm_logout {
            kit::modal("signout").show(ctx, |ui| {
                ui.set_width(325.);
                ui.label(title(t("Выйти из аккаунта?", "Sign out?"), 19.));
                ui.label(t(
                    "Локальная сессия и черновики будут удалены.",
                    "This clears your local session and drafts.",
                ));
                ui.horizontal(|ui| {
                    if ui.add(button(t("Отмена", "Cancel"))).clicked() {
                        s.confirm_logout = false
                    }
                    if ui.add(primary(t("Выйти", "Sign out"))).clicked() {
                        s.logout(None);
                        self.focus = true
                    }
                });
            });
        } else if let Some(id) = s.chat.delete.clone() {
            kit::modal("delete").show(ctx, |ui| {
                kit::sheet(ctx, ui, 380.);
                ui.label(title(t("Удалить сообщение?", "Delete message?"), 18.));
                if let Some(post) = s
                    .chat
                    .feed
                    .posts
                    .iter()
                    .chain(&s.chat.results)
                    .find(|p| p.id == id && !p.message.is_empty())
                {
                    kit::scroll(ctx, "delete_preview", 136.).show(ui, |ui| {
                        rich::preview(ui, &post.message, &mut self.media, &s.chat.extra.emoji)
                    });
                }
                ui.horizontal(|ui| {
                    if ui.add(button(t("Отмена", "Cancel"))).clicked() {
                        s.chat.delete = None
                    }
                    if ui
                        .add_enabled(!s.running("change"), primary(t("Удалить", "Delete")))
                        .clicked()
                    {
                        s.delete(id);
                        s.chat.delete = None
                    }
                });
            });
        } else if s.chat.edit.is_some() {
            let modal = kit::modal("edit").show(ctx, |ui| {
                kit::sheet(ctx, ui, 430.);
                ui.label(title(t("Изменить сообщение", "Edit message"), 18.));
                let busy = s.running("change");
                let (id, raw) = s.chat.edit.take().unwrap();
                let base = s.api.as_ref().map_or("", |a| &a.base);
                let (prefix, mut content) = if let Some((target, body)) =
                    crate::controller::quote::parse(&s.chat, base, &raw)
                {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
                    let clear = feed::quote_card(ui, &s.chat, base, target, lang, r, true).1;
                    (
                        if clear {
                            ""
                        } else {
                            &raw[..raw.len() - body.len()]
                        },
                        body.to_string(),
                    )
                } else {
                    ("", raw.clone())
                };
                let body = &mut content;
                let key = Id::new(("edit-existing", &id));
                editor::toggle(ui, key, lang);
                let out = editor::Field {
                    id: key,
                    lang,
                    hint: "",
                    size: self.dock.cfg.text_size,
                    focus: false,
                    images: false,
                    submit: Some(true),
                }
                .show(ui, body, &mut self.media, &s.chat.extra.emoji);
                if s.isolated {
                    ctx.data_mut(|d| d.insert_temp(Id::new("qa_edit_field"), out.response.rect));
                }
                let mut submit = !busy && out.submit && !body.trim().is_empty();
                let mut cancel = false;
                ui.horizontal(|ui| {
                    cancel = ui.add(button(t("Отмена", "Cancel"))).clicked();
                    submit |= ui
                        .add_enabled(
                            !busy && !body.trim().is_empty(),
                            primary(t("Сохранить", "Save")),
                        )
                        .clicked()
                });
                if let Some(e) = s.error {
                    ui.colored_label(bad_color(), lang.error(e));
                }
                if !cancel {
                    let gap = if !prefix.is_empty() && !prefix.ends_with('\n') && !body.is_empty() {
                        "\n\n"
                    } else {
                        ""
                    };
                    let text = format!("{prefix}{gap}{body}");
                    s.chat.edit = Some((id.clone(), text.clone()));
                    if submit {
                        match s.chat.outgoing(base, None, &text) {
                            Ok(v) => s.edit(id, v),
                            Err(e) => s.error = Some(e),
                        }
                    }
                }
            });
            if modal.should_close() && !s.running("change") {
                s.chat.edit = None
            }
        }
    }
}
