//! Same post list, scroll model, media and reactions as a channel. CRT owns read state.
use super::nav::{post_snippet, time};
use super::*;
impl App {
    pub(super) fn discussion_side(&mut self, ctx: &Context, w: f32) -> bool {
        if self.state.chat.thread_ui.detached {
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of(("thread-window", self.state.slot)),
                ViewportBuilder::default()
                    .with_title(
                        self.lang
                            .t("Обсуждение · MatterFlow", "Thread · MatterFlow"),
                    )
                    .with_inner_size([530., 690.])
                    .with_min_inner_size([340., 410.]),
                |sub, class| {
                    if class == ViewportClass::Embedded
                        || sub.input(|i| i.viewport().close_requested())
                    {
                        self.state.chat.thread_ui.detached = false;
                        sub.request_repaint_of(ViewportId::ROOT);
                        return;
                    }
                    if self.state.chat.extra.meeting.is_none() && self.state.chat.desk.queue_view.is_none()
                        && self.state.chat.desk.dialog.is_none()
                        && !self.state.chat.extra.thread_picker
                        && !self.uploads.editing()
                        && !Popup::is_any_open(sub)
                        && sub.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                    {
                        if self.state.chat.thread_ui.search {
                            self.state.chat.thread_ui.search = false
                        } else {
                            self.state.chat.thread_ui.detached = false;
                        }
                        sub.request_repaint_of(ViewportId::ROOT);
                    }
                    let opening = self.state.chat.extra.picker.is_none();
                    CentralPanel::default()
                        .frame(Frame::NONE.fill(bg_color()))
                        .show(sub, |ui| self.thread_content(ui, false));
                    ktalk::dialog(sub,&mut self.state,self.lang,true);
                    self.uploads.dialog(sub, &mut self.state, self.lang);
                    self.scheduled_dialogs(sub, true);
                    if opening && self.state.chat.extra.picker.is_some() {
                        self.state.chat.extra.thread_picker = true;
                    }
                    if self.state.chat.extra.thread_picker {
                        self.popups(sub);
                        if self.state.chat.extra.picker.is_none() {
                            self.state.chat.extra.thread_picker = false;
                        }
                    }
                },
            );
            return false;
        }
        let width = ctx.available_rect().width();
        if self.state.chat.thread_ui.expanded || width < 660. {
            CentralPanel::default()
                .frame(Frame::NONE.fill(bg_color()))
                .show(ctx, |ui| self.thread_content(ui, false));
            self.dialogs(ctx);
            return true;
        }
        let max = (width - 324.).min(w * 0.61).max(325.);
        let size = self.dock.cfg.thread_width.clamp(320., max);
        let out = SidePanel::right("discussion-side")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(size)
            .frame(Frame::NONE.fill(bg_color()).inner_margin(Margin {
                left: 8,
                ..Default::default()
            }))
            .show(ctx, |ui| {
                chats::grip(ui, &mut self.dock.cfg.thread_width, 320., max, 400., true);
                self.thread_content(ui, false);
            });
        if self.state.isolated {
            ctx.data_mut(|d| d.insert_temp(Id::new("qa_side"), out.response.rect));
        }
        false
    }
    fn thread_content(&mut self, ui: &mut Ui, inbox: bool) {
        let Panel::Thread(id) = self.state.chat.panel.clone() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let quiet = self.dock.cfg.signals.thread_quiet(&s.chat.dm_scope, &id);
        let mut toggle_quiet = false;
        let can_follow = !s.running("command");
        let following = s.chat.extra.topic(&id).is_some()
            || s.chat
                .results
                .iter()
                .any(|p| p.id == id && p.is_following == Some(true));
        let name = s.chat.results.iter().find(|p|p.id==id)
            .and_then(|root|s.chat.channels.iter().find(|ch|ch.id==root.channel_id))
            .or_else(||s.chat.active())
            .map(|ch| ch.title(&s.chat.me.id, &s.chat.users))
            .unwrap_or_default();
        let mut jump = false;
        let mut close = false;
        let mut follow = false;
        // A detached discussion can be as short as 410 points.
        let short_search = s.chat.thread_ui.search && ui.available_height() < 444.;
        Frame::NONE
            .fill(surface_color())
            .inner_margin(if short_search { 4 } else { 7 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(2., 2.);
                ui.horizontal(|ui| {
                    let can_meet=s.meeting_target(true).is_some();
                    let w = (ui.available_width() - if s.chat.extra.crt { 158. } else { 127. } - if can_meet {31.} else {0.})
                        .max(12.);
                    let h = if short_search { 29. } else { 51. };
                    let (r, b) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                    truncated(
                        ui,
                        r.min + vec2(6., if short_search { h * 0.5 } else { 11. }),
                        if short_search && !name.is_empty() { &name } else { t("Обсуждение", "Thread") },
                        semibold(16.),
                        txt_color(),
                        w - 8.,
                    );
                    if !short_search {
                        truncated(
                            ui,
                            r.min + vec2(6., 31.),
                            &name,
                            font(13.),
                            dim_color(),
                            w - 8.,
                        );
                    }
                    jump = b
                        .on_hover_text(t("К исходному сообщению", "Go to original"))
                        .clicked();
                    if can_meet {
                        let b=tool(ui,"ktalk",t("Встреча в Толке · Обсуждение","Kontur Talk meeting in thread"),29.);
                        qa_rect(ui,s,"qa_ktalk_thread",b.rect);
                        if b.clicked(){s.ask_meeting(true);}
                    }
                    let q = tool(
                        ui,
                        "search",
                        t(
                            desktop_text!("Поиск в обсуждении · Ctrl+Shift+F","Поиск в обсуждении · ⌘Shift+F"),
                            desktop_text!("Search thread · Ctrl+Shift+F","Search thread · ⌘Shift+F"),
                        ),
                        29.,
                    );
                    qa_rect(ui, s, "qa_thread_search", q.rect);
                    let u = &mut s.chat.thread_ui;
                    if q.clicked()
                        || u.detached && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))
                    {
                        u.search = !u.search;
                        u.focus = u.search;
                    }
                    if s.chat.extra.crt {
                        let bell = tool(ui, if quiet || !following { "bell-off" } else { "bell" },
                            if quiet { t("Обсуждение заглушено на этом устройстве", "Muted on this device") }
                            else { t("Уведомления обсуждения", "Thread notifications") }, 29.);
                        Popup::menu(&bell).width(258.).show(|ui| {
                            if ui.button(if quiet { t("Включить уведомления здесь", "Unmute on this device") }
                                else { t("Заглушить на этом устройстве", "Mute on this device") }).clicked() {
                                toggle_quiet = true;
                                ui.close();
                            }
                            ui.label(small(t("Баннеры и звук, включая @. Счётчики остаются.", "Banners and sound, including @. Badges stay visible.")));
                            ui.separator();
                            if ui.add_enabled(can_follow, Button::new(if following {
                                t("Отписаться в Mattermost", "Unfollow in Mattermost")
                            } else { t("Подписаться в Mattermost", "Follow in Mattermost") })).clicked() {
                                follow = true;
                                ui.close();
                            }
                        });
                    }
                    jump |= tool(
                        ui,
                        "external-link",
                        t("К исходному сообщению", "Go to original"),
                        29.,
                    )
                    .clicked();
                    if !inbox {
                        let b = tool(
                            ui,
                            if u.expanded || u.detached {
                                "panel-top-close"
                            } else {
                                "panels-top-left"
                            },
                            if u.expanded || u.detached {
                                t("Вернуть панель", "Restore panel")
                            } else {
                                t(
                                    "Развернуть · ПКМ для отделения",
                                    "Expand · right-click to detach",
                                )
                            },
                            29.,
                        );
                        if b.clicked() {
                            if u.detached {
                                u.detached = false;
                                u.expanded = false;
                            } else {
                                u.expanded = !u.expanded;
                            }
                        }
                        b.context_menu(|ui| {
                            if ui
                                .button(if u.detached {
                                    t("Вернуть", "Dock")
                                } else {
                                    t("Открыть в отдельном окне", "Open in separate window")
                                })
                                .clicked()
                            {
                                u.detached = !u.detached;
                                ui.close()
                            }
                        });
                    }
                    close = tool(ui, "x", t("Закрыть", "Close"), 29.).clicked();
                });
            });
        if close || jump {
            s.dismiss();
            if jump {
                s.jump(id)
            } else if inbox {
                s.chat.panel = Panel::Tracked;
                s.chat.desk.page = Shelf::Discussion
            }
            return;
        }
        if toggle_quiet {
            self.dock.cfg.signals.toggle_thread(&s.chat.dm_scope, &id);
            s.chat.signals.clone_from(&self.dock.cfg.signals);
        }
        if follow {
            s.command(Command::Follow(id.clone(), !following))
        }
        if s.chat.thread_ui.search {
            thread_search(ui, s, l);
        }
        // Let the composer measure the space left by the actual search controls,
        // including wrapped messages and the search result counter.
        self.compose(&ctx, Some(ui), &id);
        let s = &mut self.state;
        let mut action = None;
        let mut toggle = false;
        let root_jump = s.chat.thread_ui.jump.as_deref() == Some(id.as_str());
        if root_jump {
            s.chat.thread_ui.jump = None;
            s.chat.quotes.highlight = Some((id.clone(), std::time::Instant::now()));
        }
        let c = &s.chat;
        let root = c.results.iter().find(|p| p.id == id);
        if let Some(p) = root {
            let active = c.thread_ui.search && c.thread_ui.hits.contains(&id);
            let n = c.results.len().saturating_sub(1);
            let total = p
                .reply_count
                .max(
                    c.extra
                        .tracked
                        .iter()
                        .find(|v| v.id == id)
                        .map_or(0, |v| v.reply_count),
                )
                .max(n as i64);

            let count = format!(
                "{}   {total}{}",
                t("Ответы", "Replies"),
                if (c.extra.more_thread || c.thread_ui.limited) && total == n as i64 {
                    "+"
                } else {
                    ""
                }
            );
            // With a tall editor or search controls, keep a compact root visible
            // and show the full post in a popup without displacing the replies.
            let room = ui.available_height();
            let compact = room < 300.;
            let full = c.thread_ui.full_root || compact;
            let cap = if compact {
                (ctx.content_rect().height() - 146.).clamp(100., 510.)
            } else {
                (room * if full { 0.6 } else { 0.35 })
                    .clamp(54., if full { 510. } else { 206. })
                    .min(room - 168.)
            };
            let (glow, pulse) = feed::highlight_strength(&ctx, c, &id).unwrap_or_default();
            let surface = if active {
                selected_color()
            } else {
                surface_color()
            };
            let open = if compact {
                let single_line = room < 106.;
                let height = if single_line { 28. } else { 48. };
                let (bounds, b) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
                qa_rect(ui, s, "qa_thread_root", bounds);
                let r = bounds.shrink2(vec2(8., 1.));
                ui.painter().rect_filled(
                    r,
                    9,
                    if b.hovered() {
                        field_color()
                    } else {
                        surface.lerp_to_gamma(acc_color(), glow * (0.25 + pulse * 0.3))
                    },
                );
                if glow > 0. {
                    ui.painter().rect_stroke(
                        r,
                        9,
                        Stroke::new(1.5 + pulse * 3., acc_color().gamma_multiply(glow)),
                        StrokeKind::Inside,
                    );
                }
                let at = r.left_top() + vec2(11., 13.);
                truncated(
                    ui,
                    at,
                    &c.name(&p.user_id),
                    semibold(13.),
                    acc_color(),
                    r.width() - 152.,
                );
                ui.painter().text(
                    r.right_top() + vec2(-34., 13.),
                    Align2::RIGHT_CENTER,
                    &count,
                    font(12.),
                    dim_color(),
                );
                mark(
                    ui,
                    r.right_center() - vec2(16., 0.),
                    "chevron-down",
                    16.,
                    dim_color(),
                );
                if !single_line {
                    let preview = post_snippet(s, p, l, self.dock.cfg.link_cards);
                    nav::preview_line(ui,&mut self.media,c,
                        at + vec2(0., 19.),
                        &preview,
                        font(14.),
                        txt_color(),
                        r.width() - 48.,
                    );
                }
                Popup::context_menu(&b)
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        feed::menu(
                            ui,
                            c,
                            s.api.as_ref().map_or("", |a| &a.base),
                            p,
                            l,
                            &mut action,
                            &mut self.media,
                        )
                    });
                Some(
                    b.on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(t("Показать полностью", "Show more")),
                )
            } else {
                None
            };
            let mut draw_header = |ui: &mut Ui| {
                let header = Frame::NONE
                    .fill(surface.lerp_to_gamma(
                        acc_color(),
                        glow * (if IS_LIGHT.get() { 0.17 } else { 0.28 } + pulse * 0.3),
                    ))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(10, 6))
                    .outer_margin(Margin::symmetric(8, 1))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let width = ui.available_width();
                        let (r, b) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
                        mark(
                            ui,
                            r.left_center() + vec2(9., 0.),
                            "message-square-text",
                            16.,
                            acc_color(),
                        );
                        truncated(
                            ui,
                            r.left_center() + vec2(25., 0.),
                            &c.name(&p.user_id),
                            semibold(14.),
                            acc_color(),
                            width - 171.,
                        );
                        truncated(
                            ui,
                            r.right_center() - vec2(139., 0.),
                            &format!(
                                "{}  {}",
                                chats::stamp(p.create_at, true),
                                chats::stamp(p.create_at, false)
                            ),
                            font(12.),
                            dim_color(),
                            111.,
                        );
                        let more = ui.interact(
                            Rect::from_center_size(
                                r.right_center() - vec2(11., 0.),
                                Vec2::splat(22.),
                            ),
                            b.id.with("more"),
                            Sense::click(),
                        );
                        mark(ui, more.rect.center(), "ellipsis", 17., dim_color());
                        let base = s.api.as_ref().map(|a| a.base.as_str()).unwrap_or_default();
                        Popup::menu(&more)
                            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| feed::menu(ui, c, base, p, l, &mut action, &mut self.media));
                        Popup::context_menu(&b)
                            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| feed::menu(ui, c, base, p, l, &mut action, &mut self.media));
                        let mut area = ScrollArea::vertical().id_salt(("origin", &id));
                        if root_jump {
                            area = area.vertical_scroll_offset(0.);
                        }
                        let mut clipped=false;
                        let mut content=|ui:&mut Ui| {
                                let limit=ui.cursor().top()+cap;
                                let mut body = feed::detail_body(
                                    ui, &mut self.media,
                                    c,
                                    base,
                                    p,
                                    l,
                                    &self.dock.cfg,
                                    &mut action,
                                );
                                if !body.job.text.is_empty() {
                                    if active {
                                        rich::highlight(&mut body.job, &c.thread_ui.query)
                                    }
                                    if !full {
                                        // Limit by actual line bottoms. A clipped ScrollArea used
                                        // to cut through text, attachments and reaction buttons.
                                        body.job.wrap.max_width=ui.available_width();
                                        let galley=ui.fonts_mut(|f| f.layout_job(body.job.clone()));
                                        let room=limit-ui.cursor().top();
                                        let rows=galley.rows.iter().take_while(|r|r.pos.y+r.size.y<=room).count().max(1);
                                        if rows<galley.rows.len(){
                                            clipped=true;
                                            body.job.wrap.max_rows=rows;
                                            let end:usize=galley.rows.iter().take(rows).map(|r|r.char_count_including_newline()).sum();
                                            body.icons.retain(|(pos,_)|pos+1<end);
                                        }
                                    }
                                    let r = feed::message_label(
                                        ui,
                                        Label::new(body.job.clone()).wrap(),
                                        base,
                                        c,
                                        p,
                                    );
                                    Popup::context_menu(&r)
                                        .gap(16.)
                                        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                                        .show(|ui| {
                                            feed::menu(
                                                ui,
                                                c,
                                                base,
                                                p,
                                                l,
                                                &mut action,
                                                &mut self.media,
                                            )
                                        });
                                    rich::paint(ui, &r, &body, &mut self.media, &c.extra.emoji);
                                    if let Some(link) = rich::link_at(ui, &r, &body) {
                                        action = Some(feed::Action::Link(link))
                                    }
                                }
                                if full {
                                    feed::files(ui, &mut self.media, c, p, l, &mut action)
                                } else {
                                    for f in p.files().iter().take(2) {
                                        if clipped || ui.cursor().top()+ui.spacing().interact_size.y.max(32.)>limit {clipped=true;break}
                                        let saved = c.downloads.get(&f.id).is_some();
                                        let what = if saved {
                                            t("Открыть папку", "Show in folder")
                                        } else {
                                            t("Скачать", "Download")
                                        };
                                        if ui
                                            .add(
                                                Button::new(format!("{what} · {}", f.name))
                                                    .truncate(),
                                            )
                                            .on_hover_text(what)
                                            .clicked()
                                        {
                                            action = Some(if saved {
                                                feed::Action::Reveal(f.id.clone())
                                            } else {
                                                feed::Action::Download(f.clone())
                                            })
                                        }
                                    }
                                }
                                if !p.reactions().is_empty() && (!clipped || full) {
                                    let per_row=((ui.available_width()+ui.spacing().item_spacing.x)/(53.+ui.spacing().item_spacing.x)).floor().max(1.) as usize;
                                    let slots=if full{usize::MAX}else{((limit-ui.cursor().top()+ui.spacing().item_spacing.y)/(27.+ui.spacing().item_spacing.y)).floor() as usize * per_row};
                                    if slots==0 {clipped=true;return;}
                                    ui.horizontal_wrapped(|ui| {
                                        let mut seen = std::collections::HashSet::new();
                                        for r in p.reactions() {
                                            let key = &r.emoji_name;
                                            if !seen.insert(key) {
                                                continue;
                                            }
                                            if seen.len()>slots {clipped=true;break}
                                            let count = p
                                                .reactions()
                                                .iter()
                                                .filter(|v| &v.emoji_name == key)
                                                .count();
                                            let own = p.reactions().iter().any(|v| {
                                                &v.emoji_name == key && v.user_id == c.me.id
                                            });
                                            let (r, b) = ui.allocate_exact_size(
                                                vec2(53., 27.),
                                                Sense::click(),
                                            );
                                            ui.painter().rect_filled(
                                                r,
                                                13,
                                                if own || b.hovered() {
                                                    selected_color()
                                                } else {
                                                    field_color()
                                                },
                                            );
                                            popup::glyph(
                                                ui,
                                                &mut self.media,
                                                c,
                                                key,
                                                r.left_center() + vec2(15., 0.),
                                                18.,
                                            );
                                            text(
                                                ui,
                                                r.left_center() + vec2(30., 0.),
                                                &count.to_string(),
                                                semibold(13.),
                                                txt_color(),
                                            );
                                            if b.on_hover_text(format!(":{key}:")).clicked() {
                                                action = Some(feed::Action::React(
                                                    id.clone(),
                                                    key.clone(),
                                                    own,
                                                ))
                                            }
                                        }
                                    });
                                }
                            };
                        if full {
                            area.max_height(cap).auto_shrink([false,true]).show(ui,content);
                        } else {content(ui);}
                        if !compact && (full || clipped || !p.files().is_empty()) {
                            toggle = ui
                                .link(if full {
                                    t("Свернуть", "Collapse")
                                } else {
                                    t("Показать полностью", "Show more")
                                })
                                .clicked();
                        }
                    });
                if glow > 0. {
                    ui.painter().rect_stroke(
                        header.response.rect.shrink2(vec2(8., 1.)),
                        10,
                        Stroke::new(1.5 + pulse * 3., acc_color().gamma_multiply(glow)),
                        StrokeKind::Inside,
                    );
                }
            };
            if let Some(b) = open {
                let width = ui
                    .available_width()
                    .clamp(260., 510.)
                    .min(ctx.content_rect().width() - 36.);
                Popup::from_toggle_button_response(&b)
                    .id(b.id.with((&c.dm_scope, &id)))
                    .width(width)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_width(width);
                        draw_header(ui);
                    });
            } else {
                draw_header(ui);
                ui.horizontal(|ui| {
                    ui.add_space(12.);
                    ui.label(small(count));
                    ui.add(Separator::default().horizontal());
                });
            }
        }
        if toggle {
            s.chat.thread_ui.full_root = !s.chat.thread_ui.full_root
        }
        if let Some(a) = action {
            feed::thread_action(s, a, &id)
        }
        if matches!(&s.chat.panel,Panel::Thread(key) if key==&id) {
            if s.chat.results.len() == 1
                && s.chat.results[0].id == id
                && s.chat.feed.markers(Some(&id), false).next().is_none()
                && !s.running("panel")
                && !s.chat.thread_ui.failed
            {
                self.wall.feed(ui, s, &self.dock.cfg, self.light);
                ui.centered_and_justified(|ui| {
                    ui.label(small(t("Начните обсуждение", "Start the discussion")))
                });
            } else {
                self.feed_view(ui, true)
            }
        }
    }
    pub(super) fn discussions(&mut self, ctx: &Context) {
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let mut pick = None;
        let mut jump = None;
        let mut preview = None;
        let mut change_saved = None;
        let confirm = Id::new(("read-all-topics", &s.chat.dm_scope, &s.chat.team));
        let mut leave = false;
        let mut more = false;
        let mut mute = None;
        let mut un = None;
        let mut read = None;
        let filter = &mut self.nav.discussion_filter;
        let available = ctx.available_rect().width();
        let single = available < 590.;
        let show_list =
            !single || !matches!(s.chat.panel, Panel::Thread(_)) || s.chat.lookup.active;
        let max = (available * 0.43).clamp(255., 450.);
        if show_list {
            SidePanel::left("discussion-list")
                .resizable(false)
                .show_separator_line(false)
                .exact_width(if single {
                    available
                } else {
                    self.dock.cfg.topics_width.clamp(244., max)
                })
                .frame(Frame::NONE.fill(surface_color()).inner_margin(Margin {
                    right: 8,
                    ..Default::default()
                }))
                .show(ctx, |ui| {
                    if !single {
                        chats::grip(ui, &mut self.dock.cfg.topics_width, 244., max, 320., false);
                    }
                    if s.chat.lookup.active {
                        lookup::field(ui, s, l, &mut self.focus);
                        lookup::results(ui, s, l, &mut self.media, self.dock.cfg.link_cards);
                        return;
                    }
                    Frame::NONE
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                leave = tool(ui, "arrow-left", t("Назад", "Back"), 28.).clicked();
                                ui.label(title(t("Обсуждения", "Threads"), 17.));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if tool(
                                        ui,
                                        "check-check",
                                        t("Прочитать все обсуждения", "Mark all threads read"),
                                        28.,
                                    )
                                    .clicked()
                                    {
                                        ctx.data_mut(|d| d.insert_temp(confirm, true))
                                    }
                                    if tool(ui, "refresh-cw", t("Обновить", "Refresh"), 28.)
                                        .clicked()
                                    {
                                        s.tracked()
                                    }
                                });
                            });
                            ui.add_space(4.);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.;
                                ui.selectable_value(filter, 0, t("Все", "All"));
                                ui.selectable_value(
                                    filter,
                                    1,
                                    format!("{}  {}", t("Новые", "Unread"), s.chat.topic_count()),
                                );
                                ui.selectable_value(filter, 2, "@")
                                    .on_hover_text(t("Упоминания", "Mentions"));
                            });
                            ui.add_space(4.);
                            ui.add(
                                TextEdit::singleline(&mut s.chat.desk.filter)
                                    .hint_text(t(
                                        "Канал, автор или текст",
                                        "Channel, author or text",
                                    ))
                                    .margin(Margin::symmetric(9, 6))
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    if ctx.data(|d| d.get_temp::<bool>(confirm)).unwrap_or(false) {
                        ui.label(t(
                            "Прочитать все обсуждения команды?",
                            "Read all team threads?",
                        ));
                        ui.horizontal_wrapped(|ui| {
                            let yes = ui.button(t("Прочитать все", "Mark all read")).clicked();
                            if yes || ui.button(t("Отмена", "Cancel")).clicked() {
                                ctx.data_mut(|d| d.remove::<bool>(confirm));
                            }
                            if yes {
                                s.read_all()
                            }
                        });
                    }
                    let c = &s.chat;
                    let q = c.desk.filter.trim().to_lowercase();
                    let mut seen = std::collections::HashSet::new();
                    let mut rows: Vec<_> = c
                        .extra
                        .tracked
                        .iter()
                        .chain(c.extra.older_unread.iter())
                        .filter(|v| seen.insert(&v.id))
                        .filter_map(|v| {
                            let post = v.post.as_ref()?;
                            let active = matches!(&c.panel,Panel::Thread(id) if *id==v.id);
                            if !active
                                && (*filter == 1
                                    && c.thread_signals(v).visible(&c.signals).total() == 0
                                    || *filter == 2 && c.thread_signals(v).at == 0)
                            {
                                return None;
                            }
                            let ch = c.channels.iter().find(|a| a.id == post.channel_id)?;
                            if c.inline_channel(ch)
                                || !c.members.contains_key(&ch.id)
                                || c.removals.contains(&v.id)
                                || post.delete_at != 0
                            {
                                return None;
                            }
                            let label = ch.title(&c.me.id, &c.users);
                            let who = if post.user_id.is_empty() {
                                t("Обсуждение", "Thread").into()
                            } else {
                                c.name(&post.user_id)
                            };
                            let last = c.desk.previews.get(&v.id).and_then(Option::as_ref);
                            (q.is_empty()
                                || label.to_lowercase().contains(&q)
                                || who.to_lowercase().contains(&q)
                                || post.message.to_lowercase().contains(&q)
                                || last.is_some_and(|p| p.message.to_lowercase().contains(&q)))
                            .then_some((v, post, label, who, active, last))
                        })
                        .collect();
                    rows.sort_by_key(|(v, p, ..)| {
                        std::cmp::Reverse(v.last_reply_at.max(p.create_at))
                    });
                    if c.extra.more_tracked
                        && (!q.is_empty() || *filter != 0 || rows.is_empty())
                        && ui.button(t("Загрузить ещё", "Load more")).clicked()
                    {
                        more = true
                    }
                    if rows.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(32.);
                            if s.running("tracked") {
                                ui.spinner();
                            } else {
                                ui.label(small(t(
                                    "Нет обсуждений по этому фильтру",
                                    "No matching threads",
                                )));
                            }
                        });
                    }
                    ui.spacing_mut().item_spacing.y = 0.;
                    ScrollArea::vertical()
                        .id_salt(("thread-list", &c.dm_scope, &c.team, *filter))
                        .show_rows(ui, 96., rows.len(), |ui, range| {
                            if range.end >= rows.len()
                                && !rows.is_empty()
                                && q.is_empty()
                                && *filter == 0
                                && c.extra.more_tracked
                                && !s.running("more_discussions")
                                && s.error.is_none()
                            {
                                more = true;
                            }

                            for i in range {
                                let (v, p, label, who, active, last) = &rows[i];
                                let (_, r) = ui.allocate_space(vec2(ui.available_width(), 96.));
                                let b = ui
                                    .interact(
                                        r,
                                        ui.make_persistent_id(("thread-row", &v.id)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                motion::selection(
                                    ui,
                                    b.id,
                                    r.shrink2(vec2(5., 1.)),
                                    8,
                                    *active,
                                    b.hovered(),
                                );
                                let x = r.left() + 15.;
                                let end = r.right() - 14.;
                                let y = r.top() + 17.;
                                let unread = v.unread_replies>0 || v.unread_mentions>0;
                                let clock = ui.painter().text(
                                    pos2(end, y),
                                    Align2::RIGHT_CENTER,
                                    time(v.last_reply_at.max(p.create_at)),
                                    font(12.),
                                    if unread { acc_color() } else { dim_color() },
                                );
                                truncated(
                                    ui,
                                    pos2(x, y),
                                    label,
                                    semibold(14.5),
                                    if unread { acc_color() } else { txt_color() },
                                    clock.left() - x - 8.,
                                );
                                let counts = c.thread_signals(v);
                                let w = if !c.policy(&p.channel_id).hide_badge {
                                    super::nav::pair(
                                        ui,
                                        pos2(end, y + 60.),
                                        counts,
                                        &c.signals,
                                        None,
                                    )
                                } else {
                                    0.
                                };
                                let snippet = post_snippet(s, p, l, self.dock.cfg.link_cards);
                                let root = if snippet.is_empty() {
                                    who.clone()
                                } else {
                                    format!("{who} · {snippet}")
                                };
                                nav::preview_line(ui,&mut self.media,c,
                                    pos2(x, y + 20.),
                                    &root,
                                    semibold(13.),
                                    txt_color(),
                                    end - x,
                                );
                                let line = if let Some(latest) = last {
                                    format!(
                                        "{} · {}",
                                        c.name(&latest.user_id),
                                        post_snippet(s, latest, l, self.dock.cfg.link_cards)
                                    )
                                } else if v.reply_count > 0 {
                                    t("Открыть обсуждение", "View discussion").to_owned()
                                } else {
                                    t("Нет ответов", "No replies").to_owned()
                                };
                                nav::preview_line(ui,&mut self.media,c,
                                    pos2(x, y + 39.),
                                    &line,
                                    font(13.),
                                    dim_color(),
                                    end - x,
                                );
                                let mut left = x;
                                if let Some(users) = &v.participants {
                                    for user in users
                                        .iter()
                                        .filter(|u| !u.id.is_empty())
                                        .take(if r.width() < 280. { 2 } else { 3 })
                                    {
                                        self.media.face(
                                            ui,
                                            pos2(left + 8., y + 60.),
                                            8.,
                                            user,
                                            None,
                                        );
                                        left += 21.;
                                    }
                                }
                                truncated(
                                    ui,
                                    pos2(left, y + 60.),
                                    &format!("{} · {}", t("Ответы", "Replies"), v.reply_count),
                                    font(12.),
                                    if unread { acc_color() } else { dim_color() },
                                    (end - left - w - 5.).max(1.),
                                );
                                ui.painter().line_segment(
                                    [pos2(x, r.bottom() - 1.), pos2(end, r.bottom() - 1.)],
                                    Stroke::new(0.7_f32, line_color()),
                                );
                                if i == 0 {
                                    qa_rect(ui, s, "qa_discussion_row", r)
                                }
                                if b.clicked() {
                                    pick = Some((p.channel_id.clone(), v.id.clone()))
                                }
                                b.context_menu(|ui| {
                                    if ui
                                        .button(t("К сообщению в канале", "Open original"))
                                        .clicked()
                                    {
                                        jump = Some(v.id.clone());
                                        ui.close()
                                    }
                                    if unread
                                        && ui
                                            .button(t("Отметить прочитанным", "Mark read"))
                                            .clicked()
                                    {
                                        read =
                                            Some((v.id.clone(), v.last_reply_at.max(p.create_at), false));
                                        ui.close()
                                    }
                                    if !unread
                                        && v.last_reply_at > 0
                                        && ui
                                            .button(t("Пометить непрочитанным", "Mark unread"))
                                            .clicked()
                                    {
                                        read =
                                            Some((v.id.clone(), v.last_reply_at, true));
                                        ui.close()
                                    }
                                    let saved = c.extra.pref("flagged_post", &v.id).is_some();
                                    if ui
                                        .button(if saved {
                                            t("Убрать из сохранённых", "Unsave")
                                        } else {
                                            t("Сохранить", "Save")
                                        })
                                        .clicked()
                                    {
                                        change_saved = Some(Command::Preference(
                                            "flagged_post".into(),
                                            v.id.clone(),
                                            (!saved).then(|| "true".into()),
                                        ));
                                        ui.close();
                                    }
                                    if let Some(link) =
                                        s.api.as_ref().and_then(|a| c.permalink(&a.base, &v.id))
                                        && ui.button(t("Копировать ссылку", "Copy link")).clicked()
                                    {
                                        ui.ctx().copy_text(link);
                                        ui.close();
                                    }
                                    ui.separator();
                                    let quiet = c.signals.thread_quiet(&c.dm_scope, &v.id);
                                    if ui.button(if quiet { t("Включить уведомления здесь", "Unmute on this device") }
                                        else { t("Заглушить на этом устройстве", "Mute on this device") }).clicked() {
                                        mute = Some(v.id.clone());
                                        ui.close()
                                    }
                                    if ui.add_enabled(!s.running("command"), Button::new(t("Отписаться в Mattermost", "Unfollow in Mattermost"))).clicked() {
                                        un = Some(v.id.clone());
                                        ui.close()
                                    }
                                });
                                if (b.hovered() || preview.is_none() && ui.is_rect_visible(r))
                                    && v.reply_count > 0
                                    && !c.desk.previews.contains_key(&v.id)
                                {
                                    preview = Some(v.id.clone())
                                }
                                kit::detail_hint(&b, |ui| {
                                    ui.set_max_width(ui.available_width().min(320.));
                                    ui.label(label);
                                    if let Some(last) = last {
                                        ui.label(format!(
                                            "{}   {}",
                                            c.name(&last.user_id),
                                            post_snippet(s, last, l, self.dock.cfg.link_cards)
                                        ));
                                    }
                                });
                            }
                        });
                });
        }
        if leave {
            s.dismiss();
            return;
        }
        if let Some(id) = jump {
            s.dismiss();
            s.jump(id);
            return;
        }
        if let Some(id) = mute {
            self.dock.cfg.signals.toggle_thread(&s.chat.dm_scope, &id);
            s.chat.signals.clone_from(&self.dock.cfg.signals);
        }
        if let Some((id, at, unread)) = read {
            s.read_discussion(id, at, unread)
        }
        if let Some(id) = un {
            s.command(Command::Follow(id, false))
        }
        if let Some(command) = change_saved {
            s.command(command)
        }
        if let Some(id) = preview {
            s.latest(id)
        }
        if more {
            s.more_discussions()
        }
        if let Some((ch, id)) = pick {
            s.discussion(ch, id);
            self.focus = true;
        }
        if single && show_list {
            self.dialogs(ctx);
            return;
        }
        if let Some(e) = s.error {
            TopBottomPanel::top("discussion-error").show(ctx, |ui| {
                if chats::error_banner(ui, &l.error(e), l) {
                    s.error = None
                }
            });
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()))
            .show(ctx, |ui| {
                if matches!(self.state.chat.panel, Panel::Thread(_)) {
                    self.thread_content(ui, true)
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label(small(t(
                            "Выберите обсуждение слева",
                            "Select a thread on the left",
                        )));
                    });
                }
            });
        self.dialogs(ctx);
    }
}

fn refresh_thread_hits(
    state: &mut crate::controller::ThreadUi,
    posts: &[Post],
    users: &std::collections::HashMap<String, User>,
) {
    use std::hash::{Hash, Hasher};
    let text = state.query.trim();
    let author = state.author.trim().trim_start_matches('@');
    let mut hash = egui::ahash::AHasher::default();
    text.hash(&mut hash);
    author.hash(&mut hash);

    // Replacements may keep both the profile count and the edit timestamp.
    // Hash only active inputs and visit each participant's profile once.
    let mut participants = egui::ahash::HashMap::<&str, bool>::default();
    if !text.is_empty() || !author.is_empty() {
        for p in posts.iter().filter(|p| p.delete_at == 0) {
            p.id.hash(&mut hash);
            if !text.is_empty() {
                p.message.hash(&mut hash);
            }
            if !author.is_empty() {
                p.user_id.hash(&mut hash);
                if participants.insert(&p.user_id, false).is_none() {
                    let profile = users.get(&p.user_id);
                    profile.is_some().hash(&mut hash);
                    if let Some(user) = profile {
                        user.hash_search_name(&mut hash);
                    }
                }
            }
        }
    }
    let signature = hash.finish();
    if state.signature == signature {
        return;
    }
    state.signature = signature;
    let q = text.to_lowercase();
    let who = author.to_lowercase();
    for (&id, matched) in &mut participants {
        *matched = users.get(id).is_some_and(|user| {
            user.matches_local(&who)
                || format!(
                    "{} {} {} {} {}",
                    user.title(),
                    user.username,
                    user.first_name,
                    user.last_name,
                    user.nickname
                )
                .to_lowercase()
                .contains(&who)
        });
    }
    state.hits.clear();
    if !q.is_empty() || !who.is_empty() {
        state.hits.extend(
            posts
                .iter()
                .filter(|p| {
                    p.delete_at == 0
                        && (who.is_empty() || participants.get(p.user_id.as_str()) == Some(&true))
                        && (q.is_empty() || p.message.to_lowercase().contains(&q))
                })
                .map(|p| p.id.clone()),
        );
    }
    if !state
        .selected
        .as_ref()
        .is_some_and(|v| state.hits.contains(v))
    {
        state.selected = state.hits.last().cloned();
        state.jump = state.selected.clone();
    }
}

fn thread_search(ui: &mut Ui, s: &mut Controller, l: Lang) {
    let t = |a, b| l.t(a, b);
    let loading = s.running("panel");
    let mut more = false;
    let c = &mut s.chat;
    let u = &mut c.thread_ui;
    let compact = ui.available_height() < 460. || ui.available_width() < 325.;
    let edit_margin = Margin::symmetric(7, if compact { 4 } else { 7 });
    Frame::NONE
        .inner_margin(Margin::symmetric(10, if compact { 1 } else { 4 }))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(4., if compact { 2. } else { 4. });
            ui.horizontal(|ui| {
                let width = ui.available_width();
                let edit = ui.add(
                    TextEdit::singleline(&mut u.query)
                        .desired_width(width * 0.52 - 12.)
                        .margin(edit_margin)
                        .hint_text(t("Текст", "Text")),
                );
                if std::mem::take(&mut u.focus) {
                    edit.request_focus()
                }
                ui.add(
                    TextEdit::singleline(&mut u.author)
                        .desired_width((width * 0.48 - 28.).max(60.))
                        .margin(edit_margin)
                        .hint_text(t("Участник", "Participant")),
                );
            });
            refresh_thread_hits(u, &c.results, &c.users);
            let no_hits = !loading
                && u.hits.is_empty()
                && (!u.query.trim().is_empty() || !u.author.trim().is_empty());
            if !compact && !loading && u.failed {
                ui.colored_label(
                    bad_color(),
                    t("Не удалось загрузить страницу", "Page loading failed"),
                );
            } else if !compact && no_hits {
                ui.label(small(if c.extra.more_thread || u.limited {
                    t(
                        "В загруженных сообщениях совпадений нет",
                        "No matches in loaded messages",
                    )
                } else {
                    t("Совпадений нет", "No matches")
                }));
            }

            ui.horizontal(|ui| {
                let n = u.hits.len();
                if n > 0 {
                    let at = u.hits.iter().position(|v| Some(v) == u.selected.as_ref());
                    ui.label(small(format!("{}/{n}", at.map_or(0, |i| i + 1))));
                    let prev = tool(ui, "chevron-up", t("Назад", "Previous"), 25.).clicked();
                    let next = tool(ui, "chevron-down", t("Далее", "Next"), 25.).clicked();
                    if n > 0 && (prev || next) {
                        let i = (at.unwrap_or(0) + if next { 1 } else { n - 1 }) % n;
                        u.selected = Some(u.hits[i].clone());
                        u.jump = u.selected.clone();
                    }
                }
                // Use the navigation row for errors and empty results so that
                // a failed search cannot push the last visible reply off screen.
                let short_status = compact && !loading && (u.failed || no_hits);
                if short_status {
                    if u.failed {
                        ui.colored_label(bad_color(), t("Сбой загрузки", "Load failed"));
                    } else {
                        ui.label(small(if c.extra.more_thread || u.limited {
                            t("Пока не найдено", "No matches yet")
                        } else {
                            t("Совпадений нет", "No matches")
                        }));
                    }
                }
                if loading {
                    ui.spinner();
                } else if c.extra.more_thread {
                    let b = ui.link(if u.failed {
                        t("Повторить", "Retry")
                    } else {
                        t("Искать раньше", "Search earlier")
                    });
                    if s.isolated {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(Id::new("qa_more_thread"), b.rect));
                    }
                    more = b.clicked();
                } else if !short_status && u.limited {
                    ui.label(small(t(
                        "Достигнут предел истории",
                        "History limit reached",
                    )));
                } else if !short_status {
                    ui.label(small(t("Вся ветка", "All replies")));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if tool(ui, "x", t("Закрыть поиск", "Close search"), 24.).clicked()
                    {
                        u.search = false
                    }
                });
            });
        });
    if more {
        s.thread_page(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_search_tracks_profile_and_directory_changes_without_retyping() {
        let mut state = crate::controller::ThreadUi::default();
        state.author = "Примерова".into();
        let posts = [Post {
            id: "p".into(),
            user_id: "u".into(),
            ..Default::default()
        }];
        let mut users = std::collections::HashMap::from([("u".to_owned(), User::default())]);
        refresh_thread_hits(&mut state, &posts, &users);
        assert!(state.hits.is_empty());
        users.get_mut("u").unwrap().last_name = "Примерова".into();
        refresh_thread_hits(&mut state, &posts, &users);
        assert_eq!(state.hits, ["p"]);
        users.get_mut("u").unwrap().last_name.clear();
        refresh_thread_hits(&mut state, &posts, &users);
        assert!(state.hits.is_empty());
        let mut name = matterflow::directory::Identity::default();
        name.label = "Примерова".into();
        users.get_mut("u").unwrap().local = Some(name.into());
        with_name_rules((1, false, true), NameRules::default(), || {
            refresh_thread_hits(&mut state, &posts, &users);
            assert_eq!(state.hits, ["p"]);
        });
        with_name_rules((3, false, true), NameRules::default(), || {
            refresh_thread_hits(&mut state, &posts, &users);
            assert!(state.hits.is_empty());
        });
    }

    #[test]
    fn thread_search_tracks_edits_at_same_timestamp_and_removal() {
        let mut state = crate::controller::ThreadUi::default();
        state.query = "фраза".into();
        let mut posts = [Post {
            id: "p".into(),
            update_at: 20,
            ..Default::default()
        }];
        let users = Default::default();
        refresh_thread_hits(&mut state, &posts, &users);
        assert!(state.hits.is_empty());
        posts[0].message = "Фраза".into();
        refresh_thread_hits(&mut state, &posts, &users);
        assert_eq!(state.hits, ["p"]);
        assert_eq!(state.jump.take().as_deref(), Some("p"));
        refresh_thread_hits(&mut state, &posts, &users);
        assert!(state.jump.is_none());
        posts[0].delete_at = 21;
        refresh_thread_hits(&mut state, &posts, &users);
        assert!(state.hits.is_empty() && state.selected.is_none());
    }
}
