use super::*;
use crate::controller::Chat;
pub(super) fn glyph(ui: &Ui, m: &mut media::Media, c: &Chat, name: &str, at: Pos2, size: f32) {
    draw_glyph(ui, m, &c.extra.emoji, name, at, size)
}
pub(super) fn draw_glyph(
    ui: &Ui,
    m: &mut media::Media,
    list: &[Emoji],
    name: &str,
    at: Pos2,
    size: f32,
) {
    paint_emoji(ui, m, list, name, at, size, false)
}
pub(super) fn paint_emoji(
    ui: &Ui,
    m: &mut media::Media,
    list: &[Emoji],
    name: &str,
    at: Pos2,
    size: f32,
    neutral: bool,
) {
    let symbol = rich::emoji(name);
    let key = if !symbol.starts_with(':') {
        let file = symbol
            .chars()
            .filter(|v| *v != '\u{fe0f}' || symbol.contains('\u{200d}'))
            .map(|c| format!("{:x}", c as u32))
            .collect::<Vec<_>>()
            .join("-");
        MediaKey::Standard(file)
    } else if let Some(e) = list.iter().find(|e| e.name == name) {
        MediaKey::Emoji(e.id.clone())
    } else {
        MediaKey::Named(name.into())
    };
    if let Some((id, dims)) = m.texture(ui.ctx(), key) {
        let rect = Rect::from_center_size(at, dims * (size / dims.max_elem().max(1.)));
        Image::new((id, rect.size())).paint_at(ui, rect);
    } else {
        if neutral && symbol.starts_with(':') {
            mark(ui, at, "message-circle", size, dim_color());
            return;
        }
        let short = if symbol.starts_with(':') {
            name.chars().take(3).collect::<String>()
        } else if symbol.chars().count() > 2
            || !ui
                .fonts_mut(|f| f.has_glyphs(&font(size * 0.8), symbol.trim_end_matches('\u{fe0f}')))
        {
            emojis::get(&symbol)
                .and_then(|e| e.shortcode())
                .unwrap_or("…")
                .chars()
                .take(3)
                .collect()
        } else {
            String::new()
        };
        let (label, scale) = if short.is_empty() {
            (symbol, 0.8)
        } else {
            (short, 0.48)
        };
        ui.painter().text(
            at,
            Align2::CENTER_CENTER,
            label,
            font(size * scale),
            txt_color(),
        );
    }
}
impl App {
    pub(super) fn popups(&mut self, ctx: &Context) {
        let s = &mut self.state;
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        if s.chat.extra.form.is_some() {
            integration(ctx, s, l);
            return;
        }
        if let Some(target) = s.chat.extra.picker.clone() {
            let status = target == "status/";
            let mut choice = None;
            let mut next = false;
            let loading = s.running("custom");
            let mut close = false;
            let response = kit::modal("pickemoji").show(ctx, |ui| {
                ui.set_width(407.);
                ui.horizontal(|ui| {
                    ui.label(title(
                        if status {
                            t("Эмодзи статуса", "Status emoji")
                        } else if target.is_empty() {
                            t("Эмодзи", "Emoji")
                        } else {
                            t("Реакция", "Reaction")
                        },
                        18.,
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = tool(ui, "x", t("Закрыть", "Close"), 32.).clicked()
                    });
                });
                let ex = &mut s.chat.extra;
                if status {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(40.), Sense::hover());
                        let icon = if ex.editor.icon.is_empty() {
                            "speech_balloon"
                        } else {
                            &ex.editor.icon
                        };
                        paint_emoji(ui, &mut self.media, &ex.emoji, icon, r.center(), 32., true);
                        if ui.button(t("Убрать эмодзи", "Clear emoji")).clicked() {
                            choice = Some(String::new());
                            close = true;
                        }
                    });
                }
                let r = ui.add(
                    TextEdit::singleline(&mut ex.picker_query)
                        .desired_width(f32::INFINITY)
                        .margin(8)
                        .hint_text(t("Поиск по названию", "Search by name")),
                );
                if !r.has_focus() {
                    r.request_focus()
                }
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                ui.spacing_mut().button_padding = vec2(5., 4.);
                ui.horizontal(|ui| {
                    for (i, label) in [
                        t("Все", "All"),
                        t("Недавние", "Recent"),
                        t("Свои", "Custom"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.selectable_value(&mut ex.picker_group, i, *label);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for i in (0..6).rev() {
                            let (rect, out) =
                                ui.allocate_exact_size(Vec2::splat(21.), Sense::click());
                            let color =
                                [0xffd35a, 0xffdbb0, 0xecc298, 0xc89068, 0x966744, 0x66442f][i];
                            ui.painter().circle_filled(
                                rect.center(),
                                7.,
                                Color32::from_rgb(
                                    (color >> 16) as u8,
                                    (color >> 8) as u8,
                                    color as u8,
                                ),
                            );
                            if ex.tone == i || out.hovered() {
                                ui.painter().circle_stroke(
                                    rect.center(),
                                    9.,
                                    Stroke::new(1.5_f32, acc_color()),
                                );
                            }
                            if out.on_hover_text(t("Оттенок кожи", "Skin tone")).clicked()
                            {
                                ex.tone = i
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    for (i, (symbol, label)) in [
                        ("grinning", t("Эмоции", "Smileys")),
                        ("wave", t("Люди", "People")),
                        ("dog", t("Животные", "Animals")),
                        ("apple", t("Еда", "Food")),
                        ("earth_africa", t("Путешествия", "Travel")),
                        ("soccer", t("Спорт", "Activities")),
                        ("bulb", t("Предметы", "Objects")),
                        ("heart", t("Символы", "Symbols")),
                        ("checkered_flag", t("Флаги", "Flags")),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let (r, out) = ui.allocate_exact_size(vec2(38., 32.), Sense::click());
                        if out.hovered() || ex.picker_group == i + 3 {
                            ui.painter().rect_filled(r, 8, selected_color());
                        }
                        draw_glyph(ui, &mut self.media, &[], symbol, r.center(), 18.);
                        if out.on_hover_text(*label).clicked() {
                            ex.picker_group = i + 3;
                        }
                    }
                });
                let query = ex.picker_query.trim_matches(':').to_lowercase();
                let desk = &mut s.chat.desk;
                if query != desk.emoji_term {
                    desk.emoji_term = query.clone();
                    desk.more_emoji.clear();
                    desk.emoji_at = (!query.is_empty() && query.len() <= 64)
                        .then(|| std::time::Instant::now() + Duration::from_millis(250));
                    ctx.request_repaint_after(Duration::from_millis(255));
                }
                if ex.picker_group == 2 && ex.more_custom.is_some() && query.is_empty() {
                    next = ui
                        .add_enabled(!loading, button(t("Загрузить ещё", "Load more")))
                        .clicked();
                }
                let mut names = Vec::new();
                if ex.picker_group == 1 {
                    names.extend(ex.recent.iter().filter(|n| n.contains(&query)).cloned());
                }
                if ex.picker_group == 2 || ex.picker_group == 0 {
                    names.extend(
                        ex.emoji
                            .iter()
                            .chain(&desk.more_emoji)
                            .filter(|e| e.name.contains(&query))
                            .map(|e| e.name.clone()),
                    )
                }
                if !matches!(ex.picker_group, 1 | 2) {
                    for e in emojis::iter() {
                        let group = match e.group() {
                            emojis::Group::SmileysAndEmotion => 3,
                            emojis::Group::PeopleAndBody => 4,
                            emojis::Group::AnimalsAndNature => 5,
                            emojis::Group::FoodAndDrink => 6,
                            emojis::Group::TravelAndPlaces => 7,
                            emojis::Group::Activities => 8,
                            emojis::Group::Objects => 9,
                            emojis::Group::Symbols => 10,
                            _ => 11,
                        };
                        if (ex.picker_group == 0 || ex.picker_group == group)
                            && (query.is_empty()
                                || e.shortcodes().any(|v| v.contains(&query))
                                || e.name().contains(&query))
                            && let Some(n) = e.shortcode()
                        {
                            if ex.tone != 0
                                && e.skin_tones().and_then(|mut it| it.nth(ex.tone)).is_some()
                            {
                                names.push(format!("{n}{}", rich::TONES[ex.tone]));
                            } else {
                                names.push(n.to_owned())
                            }
                        }
                    }
                }
                let mut seen = std::collections::HashSet::new();
                names.retain(|v| seen.insert(v.clone()));
                if names.is_empty() {
                    ui.label(small(t("Нет подходящих эмодзи", "No matching emoji")));
                }
                ScrollArea::vertical()
                    .id_salt(("emojis", ex.picker_group, query))
                    .max_height(276.)
                    .show_rows(ui, 36., names.len().div_ceil(10), |ui, range| {
                        for row in range {
                            ui.horizontal(|ui| {
                                for name in names.iter().skip(row * 10).take(10) {
                                    let (rect, r) =
                                        ui.allocate_exact_size(Vec2::splat(34.), Sense::click());
                                    if r.hovered() {
                                        ui.painter().rect_filled(rect, 7, selected_color());
                                    }
                                    glyph(ui, &mut self.media, &s.chat, name, rect.center(), 22.);
                                    if r.on_hover_text(format!(":{name}:"))
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        choice = Some(name.clone());
                                        close = true
                                    }
                                }
                            });
                        }
                    });
            });
            if next {
                s.next_custom()
            }
            if close || response.should_close() {
                s.chat.extra.picker = None
            }
            if let Some(name) = choice {
                if status {
                    if matterflow::status::enabled(&s.chat.extra.cfg) {
                        s.chat.extra.editor.icon = name;
                        s.chat.extra.editor.dirty = true;
                    }
                    s.chat.extra.picker_query.clear();
                } else if let Some(key) = target.strip_prefix("draft/") {
                    if s.chat.valid_slot(key) {
                        s.chat.drafts.text(key).push_str(&format!(":{name}: "));
                        if key.contains(':') {
                            s.chat.thread_ui.editor_focus = true
                        } else {
                            self.focus = true
                        }
                    }
                } else {
                    let own = s
                        .chat
                        .feed
                        .posts
                        .iter()
                        .chain(&s.chat.results)
                        .find(|p| p.id == target)
                        .is_some_and(|p| {
                            p.reactions()
                                .iter()
                                .any(|r| r.user_id == s.chat.me.id && r.emoji_name == name)
                        });
                    s.react(target, name, own)
                }
            }
        }
        if let Some(mut cat) = s.chat.extra.category.clone() {
            let mut cmd = None;
            let mut cancel = false;
            let r = kit::modal("category").show(ctx, |ui| {
                ui.set_width(310.);
                ui.label(title(t("Категория", "Category"), 18.));
                ui.add(
                    TextEdit::singleline(&mut cat.display_name)
                        .hint_text(t("Название", "Name"))
                        .char_limit(64)
                        .margin(9)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    if cat.kind == "custom" {
                        ui.menu_button(t("Удалить", "Delete"), |ui| {
                            ui.label(t(
                                "Каналы останутся доступны",
                                "Channels will remain available",
                            ));
                            if ui
                                .add_enabled(
                                    !s.running("command"),
                                    button(t("Удалить папку", "Delete folder")),
                                )
                                .clicked()
                            {
                                cmd = Some(Command::RemoveCategory(cat.id.clone()));
                                ui.close()
                            }
                        });
                    }
                    cancel = ui.add(button(t("Отмена", "Cancel"))).clicked();
                    if ui
                        .add_enabled(
                            !cat.display_name.trim().is_empty() && !s.running("command"),
                            primary(t("Сохранить", "Save")),
                        )
                        .clicked()
                    {
                        cmd = Some(Command::Category(cat.clone()))
                    }
                });
                if let Some(e) = s.error {
                    ui.colored_label(bad_color(), l.error(e));
                }
            });
            s.chat.extra.category = if cancel || r.should_close() {
                None
            } else {
                Some(cat)
            };
            if let Some(command) = cmd {
                s.command(command)
            }
        }
        if let Some(url) = s.chat.extra.link.clone() {
            let mut close = false;
            let r = kit::modal("external").show(ctx, |ui| {
                ui.set_width(380.);
                ui.label(title(t("Открыть в браузере?", "Open in browser?"), 17.));
                ui.label(&url);
                ui.horizontal(|ui| {
                    close = ui.add(button(t("Отмена", "Cancel"))).clicked();
                    if ui.add(primary(t("Открыть", "Open"))).clicked() && rich::safe(&url) {
                        ctx.open_url(OpenUrl::new_tab(url));
                        close = true
                    }
                });
            });
            if close || r.should_close() {
                s.chat.extra.link = None
            }
        }
    }
}

fn integration(ctx: &Context, s: &mut Controller, l: Lang) {
    let t = |a, b| l.t(a, b);
    let busy = s.running("submit");
    let mut submit = None;
    let ex = &mut s.chat.extra;
    let Some(open) = ex.form.as_ref() else { return };
    let d = &open["dialog"];
    let modal = kit::modal("plugin-form").show(ctx, |ui| {
        ui.set_width(390.);
        ui.label(small(t(
            "Форма интеграции · Mattermost",
            "Integration form · Mattermost",
        )));
        ui.label(title(d["title"].as_str().unwrap_or_default(), 18.));
        let mut supported = true;
        ScrollArea::vertical()
            .max_height(ctx.content_rect().height() * 0.55)
            .show(ui, |ui| {
                if let Some(intro) = d["introduction_text"].as_str() {
                    ui.label(intro);
                }
                if let Some(elements) = d["elements"].as_array() {
                    if elements.len() > 50 {
                        supported = false
                    }
                    for e in elements.iter().take(50) {
                        let Some(name) = e["name"].as_str() else {
                            supported = false;
                            continue;
                        };
                        let get = |key: &str| e[key].as_str().unwrap_or_default();
                        let kind = get("type");
                        ui.label(get("display_name"));
                        let val = &mut ex.submission[name];
                        if val.is_null() {
                            *val = if kind == "bool" {
                                (get("default") == "true").into()
                            } else {
                                get("default").into()
                            }
                        }
                        if !get("data_source").is_empty()
                            || e["multiselect"] == true
                            || get("subtype") == "password"
                        {
                            supported = false;
                            continue;
                        }
                        match kind {
                            "text" | "textarea" => {
                                let mut buf = val.as_str().unwrap_or_default().to_owned();
                                let limit = e["max_length"]
                                    .as_u64()
                                    .filter(|n| *n > 0)
                                    .unwrap_or(4096)
                                    .min(65535)
                                    as usize;
                                let edit = if kind == "text" {
                                    TextEdit::singleline(&mut buf)
                                } else {
                                    TextEdit::multiline(&mut buf).desired_rows(3)
                                };
                                ui.add(
                                    edit.desired_width(f32::INFINITY)
                                        .char_limit(limit)
                                        .hint_text(get("placeholder")),
                                );
                                *val = buf.into()
                            }
                            "bool" => {
                                let mut yes = val.as_bool().unwrap_or(false);
                                ui.checkbox(&mut yes, get("placeholder"));
                                *val = yes.into()
                            }
                            "select" | "radio" => {
                                if let Some(options) = e["options"].as_array() {
                                    for o in options {
                                        if let Some(v) = o["value"].as_str() {
                                            ui.radio_value(
                                                val,
                                                serde_json::Value::String(v.into()),
                                                o["text"].as_str().unwrap_or(v),
                                            );
                                        }
                                    }
                                } else {
                                    supported = false
                                }
                            }
                            _ => supported = false,
                        }
                        if !get("help_text").is_empty() {
                            ui.label(small(get("help_text")));
                        }
                        if let Some(msg) = ex.form_errors["errors"][name].as_str() {
                            ui.colored_label(bad_color(), msg);
                        }
                    }
                }
            });
        if !supported {
            ui.colored_label(
                bad_color(),
                t(
                    "Для этой формы требуется официальный клиент.",
                    "This form needs the official client.",
                ),
            );
        }
        if let Some(msg) = ex.form_errors["error"].as_str() {
            ui.colored_label(bad_color(), msg);
        }
        if let Some(err) = s.error {
            ui.colored_label(bad_color(), l.error(err));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, button(t("Отмена", "Cancel")))
                .clicked()
            {
                submit = Some(true)
            }
            if ui
                .add_enabled(!busy && supported, primary(t("Отправить", "Submit")))
                .clicked()
            {
                submit = Some(false)
            }
        });
    });
    if !busy && modal.should_close() {
        submit = Some(true)
    }
    if let Some(cancel) = submit {
        s.submit_form(cancel)
    }
}
