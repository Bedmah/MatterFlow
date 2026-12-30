use super::*;
use crate::controller::Chat;

pub(super) fn private_post(p: &Post) -> bool {
    p.props["is_sensitive"] == true
        || p.props["is_burn_on_read"] == true
        || p.kind.contains("burn_on_read")
}
fn request(ctx: &Context, c: &Chat, id: &str) {
    ctx.data_mut(|d| d.insert_temp(Id::new("peek-chat"), (nav::scope(c), id.to_owned())));
    ctx.request_repaint();
}
pub(super) fn hold(b: &Response, c: &Chat, ch: &Channel, center: Pos2, radius: f32) -> bool {
    let ctx = &b.ctx;
    if c.peek.is_some() {
        return true;
    }
    if !b.is_pointer_button_down_on()
        || Popup::is_any_open(ctx)
        || DragAndDrop::has_any_payload(ctx)
    {
        return false;
    }
    let elapsed = ctx.input(|i| {
        let p = &i.pointer;
        let start = p.press_origin()?;
        if !i.focused
            || !p.primary_down()
            || start.distance(center) > radius
            || p.interact_pos()?.distance(start) > 5.
        {
            return None;
        }
        Some(i.time - p.press_start_time()?)
    });
    let Some(t) = elapsed else { return false };
    if t < 0.44 {
        ctx.request_repaint_after(Duration::from_secs_f64(0.44 - t));
        return false;
    }
    ctx.stop_dragging();
    request(ctx, c, &ch.id);
    true
}
pub(super) fn entry(ui: &mut Ui, c: &Chat, ch: &Channel, l: Lang) {
    let b = kit::command(ui, "eye", l.t("Предпросмотр", "Preview"), false, false);
    if cfg!(test) {
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("qa_peek_entry"), b.rect));
    }
    if b.clicked() {
        ui.close();
        request(ui.ctx(), c, &ch.id)
    }
}
impl App {
    pub(super) fn preview_chat(&mut self, ctx: &Context) {
        let s = &mut self.state;
        if let Some((scope, id)) =
            ctx.data_mut(|d| d.remove_temp::<(String, String)>(Id::new("peek-chat")))
            && scope == nav::scope(&s.chat)
        {
            s.start_peek(id)
        }
        let c = &s.chat;
        let Some(peek) = &c.peek else { return };
        if peek.session != c.drag_nonce
            || !c.side_candidate(&peek.id)
            || (!ctx.input(|i| i.focused) && !s.running("download") && c.extra.viewer.is_none())
        {
            s.close_peek();
            return;
        }
        // Keep the preview behind the viewer without creating a competing modal.
        if c.extra.viewer.is_some() || self.media.movie.as_ref().is_some_and(|m| m.expanded) {
            return;
        }
        let token = peek.token;
        let mut action = None;
        let mut missing = None;
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let id = peek.id.clone();
        let name = c
            .channels
            .iter()
            .find(|ch| ch.id == id)
            .map(|ch| ch.title(&c.me.id, &c.users))
            .unwrap_or_default();
        let mut close = false;
        let mut open = false;
        let mut retry = false;
        let screen = ctx.content_rect();
        let media = &mut self.media;
        let modal = kit::modal("chat-preview")
            .backdrop_color(Color32::from_black_alpha(95))
            .show(ctx, |ui| {
                let width = (screen.width() - 66.).clamp(150., 406.);
                ui.set_width(width);
                close = kit::heading(ui, lang, &name, false).1;
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                    mark(ui, r.center(), "eye", 16., acc_color());
                    ui.label(small(t(
                        "Предпросмотр без отметки о прочтении",
                        "Preview without marking as read",
                    )));
                    if s.running("peek") {
                        ui.spinner();
                    }
                });
                ui.add_space(6.);
                // A failed refresh keeps cached messages and adds a retry row.
                let retry_space = if peek.failed {
                    ui.spacing().interact_size.y.max(28.) + ui.spacing().item_spacing.y
                } else {
                    0.
                };
                let height = (screen.height() - 208. - retry_space).clamp(48., 402.);
                Frame::NONE
                    .fill(bg_color())
                    .corner_radius(10)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        let view = ScrollArea::vertical()
                            .id_salt(("preview", peek.token))
                            .stick_to_bottom(true)
                            .max_height(height)
                            .min_scrolled_height(48.)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let mut shown = false;
                                for p in &peek.posts {
                                    if p.delete_at > 0 || c.removals.contains(&p.id) {
                                        continue;
                                    }
                                    let system = p.system_notice();
                                    if system
                                        && (self.dock.cfg.hide_events
                                            || self.dock.cfg.hide_joins
                                                && feed::membership(&p.kind))
                                    {
                                        continue;
                                    }
                                    shown = true;
                                    let own = p.user_id == c.me.id;
                                    let restricted = private_post(p);
                                    let mut text = if restricted {
                                        t("Содержимое скрыто", "Content hidden").into()
                                    } else if system {
                                        feed::event_text(p, c, lang)
                                    } else if matterflow::api::ktalk::card(p) {
                                        "Контур.Толк".to_owned()
                                    } else {
                                        p.message.chars().take(3000).collect::<String>()
                                    };
                                    if !restricted && p.message.chars().nth(3000).is_some() {
                                        text.push('…')
                                    }
                                    if text.is_empty() && p.files().is_empty() {
                                        text = t("Вложение", "Attachment").into()
                                    }
                                    ui.with_layout(
                                        Layout::top_down(if own { Align::Max } else { Align::Min }),
                                        |ui| {
                                            let cap = (width - 64.).max(60.);
                                            Frame::NONE
                                                .fill(if own {
                                                    feed::outgoing()
                                                } else {
                                                    feed::incoming()
                                                })
                                                .corner_radius(10)
                                                .inner_margin(9)
                                                .show(ui, |ui| {
                                                    ui.set_max_width(cap);
                                                    ui.with_layout(
                                                        Layout::top_down(Align::Min),
                                                        |ui| {
                                                            if !own
                                                                && !system
                                                                && let Some(u) =
                                                                    c.users.get(&p.user_id)
                                                            {
                                                                ui.label(
                                                                    title(&u.title(), 13.).color(
                                                                        feed::author_color(
                                                                            &p.user_id,
                                                                        ),
                                                                    ),
                                                                );
                                                            }
                                                            if !text.is_empty() {
                                                                rich::preview(
                                                                    ui,
                                                                    &text,
                                                                    media,
                                                                    &c.extra.emoji,
                                                                );
                                                            }
                                                            if missing.is_none()
                                                                && ui.is_rect_visible(ui.min_rect())
                                                                && c.needs_files(p)
                                                            {
                                                                missing = Some(p.id.clone());
                                                            }
                                                            if !restricted && !p.files().is_empty()
                                                            {
                                                                feed::files(
                                                                    ui,
                                                                    media,
                                                                    c,
                                                                    p,
                                                                    lang,
                                                                    &mut action,
                                                                );
                                                            }
                                                            ui.label(small(nav::time(p.create_at)));
                                                        },
                                                    );
                                                });
                                        },
                                    );
                                    ui.add_space(3.);
                                }
                                if !shown && !peek.failed && !s.running("peek") {
                                    ui.vertical_centered(|ui| {
                                        ui.label(small(t("Нет сообщений", "No messages")))
                                    });
                                }
                            });
                        qa_rect(ui, s, "qa_peek", view.inner_rect);
                    });
                if peek.failed {
                    retry = ui
                        .button(t(
                            "Не удалось обновить · Повторить",
                            "Refresh failed · Retry",
                        ))
                        .clicked();
                }
                ui.add_space(5.);
                let b = ui.add_sized(vec2(width, 34.), primary(t("Открыть чат", "Open chat")));
                qa_rect(ui, s, "qa_peek_open", b.rect);
                open = b.clicked();
            });
        if cfg!(test) {
            ctx.data_mut(|d| d.insert_temp(Id::new("qa_peek_modal"), modal.response.rect));
        }
        let dismiss = close || open || modal.should_close();
        if let Some(post) = missing
            && !dismiss
        {
            s.repair_files(id.clone(), post);
        }
        if dismiss {
            s.close_peek();
            if open {
                s.open(id);
                self.focus = true;
            }
        } else if let Some(action) = action {
            match action {
                feed::Action::DragFiles(files, drag_ctx) => {
                    // Release the modal so that the sidebar can receive the rest
                    // of the gesture. Keep the source channel, never open it.
                    s.close_peek();
                    super::relay::begin_from(s, files, &drag_ctx, id);
                }
                feed::Action::View(files, i) => {
                    feed::handle(s, feed::Action::View(files, i));
                    s.chat.extra.viewer_lane = Some(crate::controller::ViewerLane::Peek(token));
                    ctx.request_repaint();
                }
                feed::Action::Download(_) | feed::Action::Reveal(_) => feed::handle(s, action),
                _ => {}
            }
        } else if retry {
            s.start_peek(id)
        }
    }
}
