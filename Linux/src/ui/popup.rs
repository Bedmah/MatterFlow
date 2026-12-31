use super::*;
use crate::controller::Chat;
pub(super) fn pin_menu(b: &Response, c: &Chat, name: &str, l: Lang) -> bool {
    let pinned = c.quick.favorite(name);
    let full = !pinned && c.quick.favorites.len() >= 6;
    let mut change = false;
    let id = b.id.with(("pin-item", name, &c.drag_nonce));
    let frame = b.ctx.cumulative_frame_nr();
    let mut open = b.secondary_clicked()
        || b.ctx
            .data(|d| d.get_temp::<u64>(id))
            .is_some_and(|last| last + 1 >= frame);
    if open {
        Popup::from_response(b)
            .id(id)
            .kind(PopupKind::Menu)
            .open_bool(&mut open)
            .show(|ui| {
                let item = ui.add_enabled(
                    !full,
                    button(if pinned {
                        l.t("Убрать из избранного", "Remove from favorites")
                    } else if full {
                        l.t("Избранное заполнено · 6", "Favorites full · 6")
                    } else {
                        l.t("В избранное", "Add to favorites")
                    }),
                );
                if cfg!(feature = "lab") {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(Id::new("qa_pin"), item.rect));
                }
                if item.clicked() {
                    change = true;
                    ui.close();
                }
            });
        b.ctx.data_mut(|d| {
            if open && !change {
                d.insert_temp(id, frame)
            } else {
                d.remove::<u64>(id)
            }
        });
    }
    change
}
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
    let unavailable=m.failed(&key);
    if let Some((id, dims)) = m.texture(ui.ctx(), key) {
        let rect = Rect::from_center_size(at, dims * (size / dims.max_elem().max(1.)));
        let clip = ui
            .clip_rect()
            .intersect(Rect::from_center_size(at, Vec2::splat(size + 2.)));
        ui.painter().with_clip_rect(clip).image(
            id,
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        if name == "heart" {
            let pts = (0..=48)
                .map(|k| {
                    let a = k as f32 * std::f32::consts::TAU / 48.;
                    let y =
                        13. * a.cos() - 5. * (2. * a).cos() - 2. * (3. * a).cos() - (4. * a).cos();
                    at + vec2(16. * a.sin().powi(3), -y - 2.) * (size / 32.)
                })
                .collect::<Vec<_>>();
            let mut mesh = Mesh::default();
            for pair in pts.windows(2) {
                let i = mesh.vertices.len() as u32;
                for p in [at, pair[0], pair[1]] {
                    mesh.colored_vertex(p, Color32::from_rgb(242, 84, 108));
                }
                mesh.add_triangle(i, i + 1, i + 2);
            }
            ui.painter().add(mesh);
            return;
        }
        if unavailable && !symbol.starts_with(':')
            && let Some(local) = shaping::emoji_texture(ui, &symbol) {
            let dims = local.size_vec2();
            let rect = Rect::from_center_size(at, dims * (size / dims.max_elem().max(1.)));
            ui.painter().image(local.id(), rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
            return;
        }
        // Do not show three arbitrary characters while server emoji load.
        if symbol.starts_with(':') || !ui.fonts_mut(|f| f.has_glyphs(&font(size * 0.8), symbol.trim_end_matches('\u{fe0f}'))) {
            let placeholder=if neutral{"message-circle"}else if unavailable && symbol!="🙂"{"circle-help"}else{"smile"};
            mark(ui,at,placeholder,size,dim_color());
            return;
        }
        let (label,scale)=(symbol,0.8);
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
        if let Some(name) = s.chat.navigator.group.clone() {
            let mut profile = None;
            let mut more = false;
            let mut close = false;
            let loading = s.running("reference-members");
            let nav = &mut s.chat.navigator;
            let modal = kit::modal("mention-group").show(ctx, |ui| {
                kit::sheet(ctx, ui, 388.);
                let group = nav.groups.get(&name);
                let label = group.map(|v| v.display_name.trim()).filter(|v| {
                    !v.is_empty() && !v.trim_start_matches('@').eq_ignore_ascii_case(&name)
                });
                let (header, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
                kit::tile(ui, header.left_center() + vec2(19., 0.), "users-round");
                let handle = format!("@{name}");
                let title = label.unwrap_or(&handle);
                let sum = group
                    .and_then(|g| g.member_count)
                    .map(|v| format!("{} · {v}", t("Участники", "Members")))
                    .unwrap_or_else(|| t("Участники группы", "Group members").into());
                truncated(
                    ui,
                    header.left_top() + vec2(48., 13.),
                    title,
                    semibold(17.),
                    txt_color(),
                    header.width() - 88.,
                );
                let info = if label.is_some() {
                    format!("{handle}   ·   {sum}")
                } else {
                    sum
                };
                truncated(
                    ui,
                    header.left_top() + vec2(48., 34.),
                    &info,
                    font(13.),
                    dim_color(),
                    header.width() - 88.,
                );
                ui.scope_builder(
                    UiBuilder::new().max_rect(Rect::from_center_size(
                        header.right_center() - vec2(15., 0.),
                        Vec2::splat(30.),
                    )),
                    |ui| {
                        close = tool(ui, "x", t("Закрыть", "Close"), 30.).clicked();
                    },
                );
                if nav.people.len() > 6 || nav.group_more || !nav.group_filter.is_empty() {
                    kit::search(
                        ui,
                        &mut nav.group_filter,
                        t("Поиск по списку", "Search loaded members"),
                    );
                }
                ui.separator();
                let query = nav
                    .group_filter
                    .trim()
                    .trim_start_matches('@')
                    .to_lowercase();
                let matches = nav
                    .people
                    .iter()
                    .filter(|u| {
                        query.is_empty()
                            || u.title().to_lowercase().contains(&query)
                            || u.username.to_lowercase().contains(&query)
                    })
                    .collect::<Vec<_>>();
                let height = (ctx.content_rect().height() - 246.).clamp(70., 390.);
                ScrollArea::vertical()
                    .id_salt(("group-members", &s.chat.dm_scope, &name, &query))
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show_rows(ui, 50., matches.len(), |ui, range| {
                        for i in range {
                            let user = matches[i];
                            let (rect, btn) = kit::line(ui, 50.);
                            let at = rect.left_center();
                            self.media.face(
                                ui,
                                at + vec2(23., 0.),
                                18.,
                                user,
                                s.chat.extra.presence.get(&user.id),
                            );
                            let w = (rect.width() - 84.).max(40.);
                            truncated(
                                ui,
                                at + vec2(52., -9.),
                                &user.title(),
                                semibold(15.),
                                txt_color(),
                                w,
                            );
                            truncated(
                                ui,
                                at + vec2(52., 10.),
                                &format!("@{}", user.username),
                                font(13.),
                                dim_color(),
                                w,
                            );
                            mark(
                                ui,
                                rect.right_center() - vec2(14., 0.),
                                "chevron-right",
                                15.,
                                if btn.hovered() {
                                    acc_color()
                                } else {
                                    dim_color()
                                },
                            );
                            if btn
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(t("Открыть профиль", "Open profile"))
                                .clicked()
                            {
                                profile = Some(user.clone())
                            }
                        }
                    });
                if loading {
                    ui.spinner();
                } else if nav.group_denied {
                    ui.label(small(t(
                        "Список участников недоступен",
                        "Member list unavailable",
                    )));
                } else {
                    if matches.is_empty() {
                        ui.label(small(if query.is_empty() {
                            t("Нет доступных участников", "No visible members")
                        } else {
                            t("Совпадений нет", "No matches")
                        }));
                    }
                    if nav.group_more {
                        more = ui.button(t("Загрузить ещё", "Load more")).clicked()
                    } else if group
                        .and_then(|v| v.member_count)
                        .is_some_and(|n| n > nav.people.len())
                    {
                        ui.label(small(format!(
                            "{} · {}",
                            t("Доступно в списке", "Visible members"),
                            nav.people.len()
                        )));
                    }
                }
            });
            if close || modal.should_close() || profile.is_some() {
                s.chat.navigator.group = None;
                s.chat.navigator.people.clear();
                s.chat.navigator.group_filter.clear();
            } else if more {
                s.show_group(name, true);
            }
            if let Some(user) = profile {
                s.profile_user(user)
            }
            return;
        }
        if let Some(target) = s.chat.extra.picker.clone() {
            let status = target == "status/";
            let favorite = target == "favorite/";
            let mut pin = None;
            let mut over_limit = false;
            let mut choice = None;
            let mut next = false;
            let loading = s.running("custom");
            let mut close = false;
            let response = kit::modal("pickemoji").show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 52.).clamp(220., 407.);
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.label(title(
                        if favorite {
                            t("Избранные реакции", "Favorite reactions")
                        } else if status {
                            t("Эмодзи статуса", "Status emoji")
                        } else if target.is_empty() || target.starts_with("draft/") {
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
                let now = ui.input(|i| i.time);
                if ui
                    .data(|d| d.get_temp::<f64>(Id::new("favorites-limit")))
                    .is_some_and(|t| t > now)
                {
                    ui.ctx()
                        .layer_painter(LayerId::new(Order::Tooltip, Id::new("fav-tip")))
                        .text(
                            ui.min_rect().center_top() + vec2(0., -33.),
                            Align2::CENTER_CENTER,
                            t("В избранном уже 6 реакций", "Favorites full · 6"),
                            font(13.),
                            acc_color(),
                        );
                    ui.ctx().request_repaint_after(Duration::from_millis(1500));
                }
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
                let (tabs, tones) = picker_controls(ui, l, &mut ex.picker_group, &mut ex.tone);
                let stacked = tones.top() >= tabs.bottom();
                ui.label(small(t("Категории","Categories")));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x=2.;
                    let cell=(ui.available_width()/9.-2.).clamp(16.,40.);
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
                        let (r, out) = ui.allocate_exact_size(vec2(cell, 28.), Sense::click());
                        if out.hovered() || ex.picker_group == i + 3 {
                            ui.painter().rect_filled(r, 8, selected_color());
                        }
                        draw_glyph(ui, &mut self.media, &[], symbol, r.center(), 15.);
                        if ex.picker_group==i+3 {ui.painter().rect_filled(Rect::from_center_size(r.center_bottom()-vec2(0.,1.),vec2(cell*0.6,2.)),1,acc_color());}
                        if out.on_hover_text(*label).clicked() {
                            ex.picker_group = i + 3;
                        }
                    }
                });
                ui.separator();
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
                            && let Some(n) =
                                e.shortcode().and_then(crate::controller::quick::standard)
                        {
                            if ex.tone != 0
                                && crate::controller::quick::tones(n)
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
                // A mouse press may share a frame with a long pointer move.
                // Drag-to-scroll would apply that pre-press delta to the emoji grid.
                let source = if ui.input(|i| i.any_touches()) {
                    egui::scroll_area::ScrollSource::ALL
                } else {
                    egui::scroll_area::ScrollSource::SCROLL_BAR
                        | egui::scroll_area::ScrollSource::MOUSE_WHEEL
                };
                ScrollArea::vertical()
                    .scroll_source(source)
                    .id_salt(("emojis", ex.picker_group, query))
                    .max_height((ctx.content_rect().height() - if stacked { 294. } else { 268. }).clamp(66., 276.))
                    .show_rows(ui, 36., names.len().div_ceil(10), |ui, range| {
                        for row in range {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x =
                                    ((width - 340.) / 9.).clamp(0., 6.);
                                for name in names.iter().skip(row * 10).take(10) {
                                    let (rect, r) = ui.allocate_exact_size(
                                        Vec2::splat((width / 10.).min(34.)),
                                        Sense::click(),
                                    );
                                    if s.isolated && row == 0 && name == &names[0] {
                                        ui.ctx()
                                            .data_mut(|d| d.insert_temp(Id::new("qa_emoji"), rect));
                                    }
                                    let pinned = s.chat.quick.favorite(name);
                                    let own = s
                                        .chat
                                        .feed
                                        .posts
                                        .iter()
                                        .chain(&s.chat.results)
                                        .chain(s.chat.extra.cache.get(&s.chat.split.id).into_iter().flat_map(|t| &t.posts))
                                        .find(|p| p.id == target)
                                        .is_some_and(|p| {
                                            p.reactions().iter().any(|r| {
                                                r.user_id == s.chat.me.id && r.emoji_name == *name
                                            })
                                        });
                                    if pinned {
                                        mark(
                                            ui,
                                            rect.right_top() + vec2(-4., 5.),
                                            "star",
                                            10.,
                                            acc_color(),
                                        );
                                    }
                                    if pin_menu(&r, &s.chat, name, l) || favorite && r.clicked() {
                                        pin = Some(name.clone());
                                    }
                                    if own || r.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            7,
                                            if own { selected_color() } else { field_color() },
                                        );
                                    }
                                    glyph(ui, &mut self.media, &s.chat, name, rect.center(), 22.);

                                    if !favorite
                                        && r.on_hover_cursor(CursorIcon::PointingHand).clicked()
                                    {
                                        choice = Some(name.clone());
                                        close = true
                                    }
                                }
                            });
                        }
                    });
            });
            if let Some(n) = pin {
                over_limit = !s.chat.quick.favorite(&n) && s.chat.quick.favorites.len() >= 6;
                s.chat.quick.toggle(n);
            }
            if over_limit {
                let time = ctx.input(|i| i.time);
                ctx.data_mut(|v| v.insert_temp(Id::new("favorites-limit"), time + 1.4));
            }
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
                        if !s.chat.extra.emoji.iter().any(|e| e.name == name)
                            && let Some(e) = s
                                .chat
                                .desk
                                .more_emoji
                                .iter()
                                .find(|e| e.name == name)
                                .cloned()
                        {
                            s.chat.extra.emoji.push(e)
                        }
                        let id = Id::new(("compose", &s.chat.dm_scope, key));
                        editor::insert(ctx, id, s.chat.drafts.text(key), &format!(":{name}:"));
                        if key == s.chat.split.id && key != s.chat.current && s.chat.pinned(key) {
                            self.focus = false;
                            s.chat.split.focus = true;
                        } else if key.contains(':') {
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
                        .chain(s.chat.extra.cache.get(&s.chat.split.id).into_iter().flat_map(|t| &t.posts))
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
            let focus = std::mem::take(&mut s.chat.extra.folder_focus);
            let busy = s.running("command");
            let partial = s.chat.extra.folder_partial;
            if cat.id.is_empty() && focus {
                let base = t("Новая папка", "New folder");
                cat.display_name = (1..)
                    .map(|i| {
                        if i == 1 {
                            base.into()
                        } else {
                            format!("{base} {i}")
                        }
                    })
                    .find(|v| {
                        !s.chat
                            .extra
                            .categories
                            .iter()
                            .any(|a| a.display_name.to_lowercase() == v.to_lowercase())
                    })
                    .unwrap();
            }
            let r = kit::modal("category").show(ctx, |ui| {
                ui.set_width(316.);
                ui.label(title(
                    if cat.id.is_empty() {
                        t("Создать папку", "New folder")
                    } else {
                        t("Папка", "Folder")
                    },
                    18.,
                ));
                let mut out = ui
                    .add_enabled_ui(!partial && !busy, |ui| {
                        TextEdit::singleline(&mut cat.display_name)
                            .hint_text(t("Название", "Name"))
                            .char_limit(64)
                            .margin(9)
                            .desired_width(f32::INFINITY)
                            .show(ui)
                    })
                    .inner;
                if focus {
                    out.response.request_focus();
                    out.state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(cat.display_name.chars().count()),
                        )));
                    out.state.store(ctx, out.response.id);
                }
                if partial {
                    let saved = s
                        .chat
                        .extra
                        .categories
                        .iter()
                        .find(|f| f.id == cat.id)
                        .map_or(0, |f| f.channel_ids.len());
                    ui.label(format!(
                        "{} {saved}",
                        t(
                            "Папка создана. Не все изменения подтверждены. Чатов сохранено —",
                            "Folder created. Changes not fully confirmed. Saved chats —"
                        )
                    ));
                } else if let Some(u) = &s.chat.extra.folder_person {
                    ui.label(small(u.title()));
                }
                ui.horizontal(|ui| {
                    cancel = ui.add(button(t("Отмена", "Cancel"))).clicked();
                    if ui
                        .add_enabled(
                            !cat.display_name.trim().is_empty() && !s.running("command"),
                            primary(if partial {
                                t("Повторить", "Retry")
                            } else {
                                t("Сохранить", "Save")
                            }),
                        )
                        .clicked()
                        || !busy
                            && !cat.display_name.trim().is_empty()
                            && ctx.input(|i| i.key_pressed(Key::Enter))
                    {
                        cmd = Some(Command::Category(cat.clone()))
                    }
                });
                if let Some(e) = s.error {
                    ui.colored_label(bad_color(), l.error(e));
                }
            });
            if !busy && (cancel || r.should_close() || ctx.input(|i| i.key_pressed(Key::Escape))) {
                s.chat.extra.category = None;
                s.chat.extra.folder_person = None;
                s.chat.extra.folder_partial = false;
            } else {
                s.chat.extra.category = Some(cat.clone());
                if let Some(Command::Category(cat)) = cmd {
                    s.save_folder(cat);
                } else if let Some(command) = cmd {
                    s.command(command);
                }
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

// Keep the tone palette together. In a detached thread the translated tabs can
// leave less than 6 × 21 pt plus five gaps, even at the default text size.
fn picker_controls(ui: &mut Ui, l: Lang, group: &mut usize, tone: &mut usize) -> (Rect, Rect) {
    let t = |a, b| l.t(a, b);
    let mut palette = |ui: &mut Ui| {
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
                if *tone == i || out.hovered() {
                    ui.painter().circle_stroke(
                        rect.center(),
                        9.,
                        Stroke::new(1.5_f32, acc_color()),
                    );
                }
                if out.on_hover_text(t("Оттенок кожи", "Skin tone")).clicked()
                {
                    *tone = i
                }
            }
        }).response.rect
    };
    let mut inline = None;
    let tabs = ui.horizontal(|ui| {
        let tabs = ui.horizontal(|ui| {
            for (i, label) in [t("Все", "All"), t("Недавние", "Recent"), t("Свои", "Custom")]
                .into_iter().enumerate()
            {
                ui.selectable_value(group, i, label);
            }
        }).response.rect;
        if ui.available_width() >= 126. + 5. * ui.spacing().item_spacing.x {
            inline = Some(palette(ui));
        }
        tabs
    }).inner;
    (tabs, inline.unwrap_or_else(|| ui.horizontal(palette).inner))
}

#[test]
fn detached_emoji_controls_do_not_overlap() {
    for width in [288., 338., 407.] {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                ui.spacing_mut().button_padding = vec2(5., 4.);
                let (tabs, tones) = picker_controls(ui, Lang(false), &mut 0, &mut 0);
                assert!(!tabs.intersects(tones), "{width} {tabs:?} {tones:?}");
                assert!(tones.right() <= ui.max_rect().right() + 1.);
                if width > 400. { assert!(tones.top() < tabs.bottom()); }
            });
        });
    }
}
