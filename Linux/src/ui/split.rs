use super::*;
use feed::Action;

use crate::controller::split::Next;
const MIN: f32 = 610.;

pub(super) fn handle_side(s: &mut Controller, a: Action, pending: &mut Option<(u64, Action)>) {
    match a {
        Action::View(files, i) => {
            feed::handle(s, Action::View(files, i));
            s.chat.extra.viewer_lane=Some(crate::controller::ViewerLane::Pinned(s.chat.split.token));
        }
        Action::DragFiles(files, ctx) => {
            super::relay::begin_from(s, files, &ctx, s.chat.split.id.clone())
        }
        Action::Quote(id) => {
            s.chat.drafts.1.insert(s.chat.split.id.clone(), id);
            s.chat.split.focus = true;
        }
        // These workflows need the full channel. Switch before opening their UI,
        // never while egui is iterating the side timeline.
        Action::Thread(_)
        | Action::Edit(..)
        | Action::Forward(_)
        | Action::Delete(_)
        | Action::Jump(_)
        | Action::Quoted(_)
        | Action::Remind(..)
        | Action::Call(_)
        | Action::Link(_)
        | Action::Mention(_, true) => {
            *pending = Some((s.chat.split.token, a));
        }
        _ => feed::handle(s, a),
    }
}
pub(super) fn focus_pinned(ctx: &Context, s: &mut Controller, id: &str) -> bool {
    let c = &mut s.chat;
    if c.current != id
        && !c.split.closing
        && c.pinned(id)
        && c.desk.page == Shelf::Chat
        && ctx
            .data(|d| d.get_temp::<(u64, u64)>(Id::new("visible-side")))
            .is_some_and(|(token, frame)| {
                token == c.split.token && ctx.cumulative_frame_nr().saturating_sub(frame) <= 1
            })
    {
        c.split.focus = true;
        ctx.request_repaint();
        true
    } else {
        false
    }
}
impl App {
    pub(super) fn process_side(&mut self, ctx: &Context) {
        let s = &mut self.state;
        if s.chat.split.reconnecting { return; }
        if !s.chat.split.id.is_empty() && !s.chat.pinned(&s.chat.split.id) {
            s.unpin_side();
            self.side_layout = Default::default();
        }
        if s.chat.split.restore_panel && matches!(s.chat.panel, Panel::Closed) {
            s.chat.split.restore_panel = false;
            if s.chat.current == s.chat.split.id
                && let Some(ch) = s
                    .chat
                    .split
                    .return_to
                    .take()
                    .filter(|v| s.chat.side_candidate(v))
            {
                s.open(ch);
            }
        }
        if let Some(next) = s.chat.split.next.take()
            && s.chat.pinned(&s.chat.split.id)
            && !s.chat.split.closing
        {
            let old = s.chat.current.clone();
            let id = s.chat.split.id.clone();
            if old != id {
                s.open(id);
                match next {
                    Next::Swap => s.pin_side(old),
                    Next::Pins => {
                        s.chat.split.restore_panel = true;
                        s.collection(Panel::Pinned)
                    }
                    Next::Members => {
                        s.chat.split.restore_panel = true;
                        s.members(false)
                    }
                }
            }
        }
        if let Some((token, a)) = self.side_pending.take()
            && s.chat.split.token == token
            && s.chat.pinned(&s.chat.split.id)
            && !s.chat.split.closing
        {
            if !matches!(
                a,
                Action::Link(_)
                    | Action::Mention(_, true)
                    | Action::Call(Command::Pin(..) | Command::Preference(..))
            ) {
                s.open(s.chat.split.id.clone());
            }
            let thread = matches!(a, Action::Thread(_));
            feed::handle(s, a);
            if thread && matches!(s.chat.panel, Panel::Thread(_)) {
                s.chat.split.restore_panel = true;
            }
            ctx.request_repaint();
        }
        if nav::Chats::current(ctx, &s.chat).is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            DragAndDrop::clear_payload(ctx);
        }
    }

    fn side_drop(&mut self, ctx: &Context, r: Rect) {
        let c = &self.state.chat;
        let Some(g) = nav::Chats::current(ctx, c) else {
            return;
        };
        let Some(id) = g.single().filter(|id| c.side_candidate(id)) else {
            return;
        };
        if !ctx.input(|i| i.focused && i.pointer.interact_pos().is_some_and(|p| r.contains(p))) {
            return;
        }
        let l = self.lang;
        let p = ctx
            .layer_painter(LayerId::new(Order::Foreground, Id::new("split-drop")))
            .with_clip_rect(r);
        let zone = r.shrink(8.);
        let ink = acc_color();
        p.rect_filled(zone, 14, ink.gamma_multiply(0.13));
        p.rect_stroke(zone, 14, Stroke::new(1.5_f32, ink), StrokeKind::Inside);
        let text = if id == c.split.id {
            l.t("Уже закреплено", "Already pinned")
        } else if id == c.current {
            l.t("Закрепить текущий чат", "Pin current chat")
        } else if r.width() < MIN {
            if c.split.id.is_empty() {
                l.t("Закрепить второй чат", "Pin second chat")
            } else {
                l.t("Заменить второй чат", "Replace second chat")
            }
        } else if c.split.id.is_empty() {
            l.t("Открыть справа", "Open on the right")
        } else {
            l.t("Заменить чат справа", "Replace right chat")
        };
        let pill = Rect::from_center_size(zone.center(), vec2(zone.width().min(244.), 46.));
        p.rect_filled(pill, 16, button_color());
        p.text(
            pill.center(),
            Align2::CENTER_CENTER,
            text,
            font(16.),
            Color32::WHITE,
        );
        ctx.set_cursor_icon(CursorIcon::Copy);
        if ctx.input(|i| i.pointer.primary_released()) {
            DragAndDrop::clear_payload(ctx);
            self.state.pin_side(id.to_owned());
            self.side_layout = Default::default();
            if id == self.state.chat.current {
                self.state.chat.parked_chat = false;
            }
            ctx.request_repaint();
        }
    }

    // Both lanes need room for one line of editable text, the action row and
    // visible history. The rest of a long draft scrolls inside the editor.
    fn stacked_limits(&self, ctx: &Context, height: f32) -> [f32; 2] {
        let c = &self.state.chat;
        let line = ctx.fonts_mut(|f| f.row_height(&font(self.dock.cfg.text_size.into()))).ceil();
        let required = |channel: &str, side: bool| {
            let id = Id::new(("compose", &c.dm_scope, channel));
            let formatting = ctx.data(|d| d.get_temp::<bool>(id.with("format")).unwrap_or_default());
            let preview = if side { c.split.preview } else { c.desk.preview };
            let mut height = 70. + line + 22. + feed::MIN_LANE_HISTORY;
            if formatting {
                height += 32.;
            }
            if c.drafts.1.contains_key(channel) {
                height += 56.;
            }
            if c.drafts.2.contains_key(channel) { height += 86.; }
            if c.attached.contains_key(channel) {
                height += 80.;
            }
            let draft = c.drafts.get(channel);
            if preview && !draft.trim().is_empty() {
                height += 40.;
            }
            if draft.rsplit(char::is_whitespace).next().is_some_and(|s| s.starts_with(['@', '#'])) {
                height += 42.;
            }
            if c.desk.queue(channel, "").next().is_some() {
                height += 38.;
            }
            if let Some(p) = c.outbox.get(channel) {
                height += match p.state {
                    Delivery::Failed(_)
                    | Delivery::Unknown
                    | Delivery::Reselect(_)
                    | Delivery::Recovered(_)
                    | Delivery::Cancelled => 130.,
                    Delivery::Uploading => 42.,
                    _ => 0.,
                };
            }
            height
        };
        let primary = 65. + required(&c.current, false)
            + if self.state.error.is_some() { 64. } else { 0. };
        let secondary = 9. + 50. + required(&c.split.id, true)
            + if c.split.error.is_some() { 56. } else { 0. };
        [secondary.ceil(), (height - primary).floor()]
    }

    pub(super) fn side_panel(&mut self, ctx: &Context, blocked: bool) {
        if self.state.chat.split.reconnecting { return; }
        let r = ctx.available_rect();
        if !blocked && ctx.memory(|m| m.top_modal_layer().is_none()) {
            self.side_drop(ctx, r);
        }
        let c = &self.state.chat;
        let id = c.split.id.clone();
        let same = id == c.current;
        let stack = r.width() < MIN;
        let limits = if stack && !same && !id.is_empty() {
            self.stacked_limits(ctx, r.height())
        } else {
            [295., r.width() - 295.]
        };
        let wide = limits[0] <= limits[1] && !same;
        let open = !id.is_empty() && !c.split.closing;
        let k = motion::level(
            ctx,
            Id::new(("pinned-side", &c.dm_scope, &c.team, c.drag_nonce)),
            open && wide,
            false,
        );
        if id.is_empty() {
            return;
        }
        if !open && (k <= 0. || !wide) {
            self.state.unpin_side();
            self.side_layout = Default::default();
            return;
        }
        let Some(channel) = c.channels.iter().find(|ch| ch.id == id) else {
            return;
        };
        let name = channel.title(&c.me.id, &c.users);
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let close = t("Закрыть второй чат", "Close second chat");
        if !wide {
            // A hidden editor must never keep receiving input or divert clicks
            // from the conversation list. Keep the active draft on screen.
            let was_visible = ctx.data_mut(|d| {
                let key = Id::new("visible-side");
                let last = d.get_temp::<(u64, u64)>(key);
                d.remove::<(u64, u64)>(key);
                last
            }).is_some_and(|(token, frame)| {
                token == c.split.token && ctx.cumulative_frame_nr().saturating_sub(frame) <= 1
            });
            let editor = Id::new(("compose", &c.dm_scope, &id));
            let picking = c.extra.picker.as_deref().and_then(|v| v.strip_prefix("draft/"))
                == Some(id.as_str());
            if was_visible && !same && (picking || (!blocked &&
                (c.split.focus || ctx.memory(|m| m.has_focus(editor))))) {
                self.state.chat.split.focus = false;
                self.state.open(id);
                self.focus = !picking;
                ctx.request_discard("Keep focused conversation visible");
                return;
            }
            let other = if same {
                c.split.return_to.clone().filter(|v| c.side_candidate(v))
            } else {
                Some(id.clone())
            };
            let label = other
                .as_ref()
                .and_then(|v| c.channels.iter().find(|ch| &ch.id == v))
                .map(|ch| ch.title(&c.me.id, &c.users))
                .unwrap_or_else(|| t("Выберите второй чат слева", "Choose another chat").into());
            TopBottomPanel::top("pin-strip")
                .exact_height(38.)
                .frame(
                    Frame::NONE
                        .fill(surface_color())
                        .inner_margin(Margin::symmetric(10, 2)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        let width = (ui.available_width() - 42.).max(1.);
                        let (rect, b) = ui.allocate_exact_size(vec2(width, 32.), Sense::click());
                        mark(
                            ui,
                            rect.left_center() + vec2(12., 0.),
                            if same { "arrow-left" } else { "pin" },
                            16.,
                            acc_color(),
                        );
                        truncated(
                            ui,
                            rect.left_center() + vec2(28., 0.),
                            &label,
                            font(14.),
                            acc_color(),
                            width - 30.,
                        );
                        qa_rect(ui, &self.state, "qa_split_return", rect);
                        if let Some(other) = other
                            && b.on_hover_cursor(CursorIcon::PointingHand).clicked()
                        {
                            self.state.open(other);
                        }
                        if tool(ui, "x", close, 30.).clicked() {
                            self.state.unpin_side();
                            self.side_layout = Default::default();
                        }
                    });
                });
            return;
        }
        if open
            && self.state.chat.split.error.is_none()
            && (!self.state.chat.split.loaded || !self.state.chat.extra.cache.contains_key(&id))
        {
            self.state.side_page(false);
        }
        let extent = self.side_size(ctx, r, stack, limits);
        let shown = (extent * k).round();
        if shown < 10. {
            return;
        }
        let mut render = |ui: &mut Ui| {
            let bounds = ui.available_rect_before_wrap();
            ui.shrink_clip_rect(bounds);
            self.side_handle(ui, r, bounds, stack, k, limits);
            let area = if stack {
                Rect::from_min_size(bounds.min + vec2(0., 9.), vec2(bounds.width(), extent - 9.))
            } else {
                Rect::from_min_size(
                    bounds.min + vec2(9., 0.),
                    vec2(extent - 9., bounds.height()),
                )
            };
            let mut child = ui.new_child(UiBuilder::new().id_salt(("side", &id)).max_rect(area));
            let ui = &mut child;
            ui.shrink_clip_rect(area);
            ui.spacing_mut().item_spacing.y = 0.;
            if !open {
                ui.disable();
            }
            qa_rect(ui, &self.state, "qa_split_bounds", bounds);
            self.side_header(ui, &name, &id, stack);
            if self.state.chat.split.id != id {
                return;
            }
            if self.state.chat.split.error.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.);
                    ui.label(small(t(
                        "Не удалось загрузить сообщения",
                        "Could not load messages",
                    )));
                    if ui.button(t("Повторить", "Retry")).clicked() {
                        if self.state.chat.split.advancing { self.state.side_newer(); }
                        else { self.state.side_page(self.state.chat.split.loaded); }
                    }
                });
            }
            let frame = ctx.cumulative_frame_nr();
            self.state.chat.split.last_visible_frame = Some(ctx.cumulative_frame_nr_for(ViewportId::ROOT));
            ctx.data_mut(|d| {
                d.insert_temp(
                    Id::new("visible-side"),
                    (self.state.chat.split.token, frame),
                )
            });
            self.route_typing(ctx, blocked || !open, true);
            self.compose_lane(ctx, Some(ui), "", true);
            if self.state.chat.extra.cache.contains_key(&id) && self.state.chat.current != id {
                self.feed_lane(ui, false, true);
            }
        };
        if stack {
            TopBottomPanel::bottom("split-bottom")
                .resizable(false)
                .exact_height(shown)
                .frame(Frame::NONE.fill(bg_color()))
                .show(ctx, &mut render);
        } else {
            SidePanel::right("split-right")
                .resizable(false)
                .exact_width(shown)
                .frame(Frame::NONE.fill(bg_color()))
                .show(ctx, &mut render);
        }
    }
    fn side_header(&mut self, ui: &mut Ui, name: &str, id: &str, stack: bool) {
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let c = &self.state.chat;
        let Some(ch) = c.channels.iter().find(|ch| ch.id == id) else {
            return;
        };
        let room = ch.peer(&c.me.id).is_none();
        let peer = ch.peer(&c.me.id).map(str::to_owned);
        let status = peer.as_ref().and_then(|p| c.extra.presence.get(p));
        let can_meet = self.state.meeting_lane(false, true).is_some();
        let previous = c.split.previous.iter().any(|id| c.side_candidate(id));
        let compact = stack && ui.available_height() < 225.;
        let h = if compact { 36. } else if stack { 50. } else { 65. };
        let width = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        ui.painter().rect_filled(r, 0, surface_color());
        ui.painter()
            .hline(r.x_range(), r.bottom(), Stroke::new(1_f32, line_color()));
        let mut x = r.right() - 6.;
        let mut button = |key: &str, hint: &str, qa: &'static str| {
            x -= 32.;
            let mut u = ui.new_child(UiBuilder::new().id_salt(qa).max_rect(place(
                x,
                r.center().y - 16.,
                32.,
                32.,
            )));
            let b = tool(&mut u, key, hint, 32.);
            qa_rect(ui, &self.state, qa, b.rect);
            b
        };
        let close = button(
            "x",
            t("Закрыть второй чат", "Close second chat"),
            "qa_split_close",
        )
        .clicked();
        let search = width >= 290.;
        let pins = width >= 346.;
        let meet = can_meet && width >= 385.;
        let reload = width >= 426.;
        let back = previous && width >= 470.;
        let mut find = search
            && button(
                "search",
                t("Поиск в этом чате", "Search this chat"),
                "qa_side_search",
            )
            .clicked();
        let mut pinned = pins
            && button(
                "pin",
                t("Закреплённые сообщения", "Pinned messages"),
                "qa_side_pins",
            )
            .clicked();
        let mut prev = back
            && button(
                "arrow-left",
                t("Предыдущий закреплённый чат", "Previous pinned chat"),
                "qa_side_back",
            )
            .clicked();
        let mut talk = meet
            && button(
                "ktalk",
                t("Начать встречу в Толке", "Start Kontur Talk meeting"),
                "qa_side_meet",
            )
            .clicked();
        let mut refresh =
            reload && button("refresh-cw", t("Обновить", "Refresh"), "qa_side_reload").clicked();
        let more = button(
            "ellipsis",
            t("Действия с чатом", "Chat actions"),
            "qa_side_more",
        );
        let mut choice = None;
        let mut swap = false;
        let mut info = false;
        Popup::menu(&more).width(249.).show(|ui| {
            ui.set_width(249.);
            for (show, ico, label, selected) in [
                (!search, "search", t("Поиск", "Search"), &mut find),
                (
                    !pins,
                    "pin",
                    t("Закреплённые сообщения", "Pinned messages"),
                    &mut pinned,
                ),
                (
                    can_meet && !meet,
                    "ktalk",
                    t("Встреча в Толке", "Kontur Talk meeting"),
                    &mut talk,
                ),
                (
                    !reload,
                    "refresh-cw",
                    t("Обновить", "Refresh"),
                    &mut refresh,
                ),
                (
                    previous && !back,
                    "arrow-left",
                    t("Предыдущий закреплённый чат", "Previous pinned chat"),
                    &mut prev,
                ),
                (
                    true,
                    "users-round",
                    if room {
                        t("Участники", "Members")
                    } else {
                        t("Профиль", "Profile")
                    },
                    &mut info,
                ),
                (
                    c.side_candidate(&c.current),
                    "panels-top-left",
                    t("Поменять чаты местами", "Swap chats"),
                    &mut swap,
                ),
            ] {
                if show && kit::command(ui, ico, label, false, false).clicked() {
                    *selected = true;
                    ui.close();
                }
            }
            ui.separator();
            let cfg = &mut self.dock.cfg;
            settings::event_menu(ui, &mut cfg.hide_joins, &mut cfg.hide_events, l);
            choice = chats::leave_menu(ui, c, ch, l, self.state.api.as_ref().map(|a|a.base.as_str()));
        });
        // Resolve against the pinned peer and the active account, never the
        // main conversation. The same popup handles both author and User links.
        if let Some(user) = peer.as_ref().and_then(|uid| c.users.get(uid)) {
            let rows = self.dock.jira.linked(&self.state, &user.username);
            if !rows.is_empty() {
                let w = chats::jira_header_width(x - r.left());
                x -= w + 4.;
                let rect = place(x, r.center().y - 15., w, 30.);
                let mut lane = ui.new_child(
                    UiBuilder::new().id_salt(("side-jira", id)).max_rect(rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                self.dock.jira.related(&mut lane, rows, &user.username, l, w);
                qa_rect(ui, &self.state, "qa_side_jira", rect);
            }
        }
        let title = Rect::from_min_max(r.min, pos2(x - 2., r.bottom()));
        let hit = ui
            .interact(title, ui.id().with("pin-title"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let tx = r.left() + 14.;
        let color = if hit.hovered() {
            acc_color()
        } else {
            txt_color()
        };
        truncated(
            ui,
            if compact { pos2(tx + 16., r.center().y) } else { pos2(tx, r.center().y - 10.) },
            name,
            semibold(16.),
            color,
            (title.width() - if compact { 32. } else { 16. }).max(1.),
        );
        let y = r.center().y + if compact { 0. } else { 11. };
        if let Some(s) = status {
            ui.painter()
                .circle_filled(pos2(tx + 4., y), 3.5, super::status::color(s));
        } else {
            mark(ui, pos2(tx + 6., y), "pin", 13., acc_color());
        }
        let note = status
            .map(|s| super::panel::status(l, s))
            .unwrap_or_else(|| t("Закреплено", "Pinned"));
        if compact {
            info |= hit.on_hover_text(format!("{name} · {note}")).clicked();
        } else {
            truncated(ui, pos2(tx + 16., y), note, font(12.), dim_color(), (title.width() - 32.).max(1.));
            info |= hit.on_hover_text(name).clicked();
        }
        let s = &mut self.state;
        if close {
            s.chat.split.closing = true;
            ui.ctx()
                .memory_mut(|m| m.surrender_focus(Id::new(("compose", &s.chat.dm_scope, id))));
        } else if prev {
            s.previous_side();
            self.side_layout = Default::default();
        } else if swap {
            s.chat.split.next = Some(super::split::Next::Swap);
        } else if find {
            self.focus = false;
            s.global(true);
            s.chat.lookup.scope = Some(id.to_owned());
            s.chat.lookup.kind = 4;
        } else if pinned {
            s.chat.split.next = Some(Next::Pins);
        } else if info {
            if let Some(peer) = peer {
                s.profile(&peer)
            } else {
                s.chat.split.next = Some(Next::Members)
            }
        } else if talk {
            s.ask_meeting_lane(false, true)
        } else if refresh {
            s.side_page(false)
        } else if let Some(cmd) = choice {
            s.command(cmd)
        } else {
            return;
        }
        ui.ctx().request_repaint();
    }
    fn side_size(&self, ctx: &Context, r: Rect, stack: bool, [min, max]: [f32; 2]) -> f32 {
        let extent = if stack { r.height() } else { r.width() };
        let key = Id::new(("split-ratio", stack));
        let ratio = ctx.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.5);
        (extent * ratio).round().clamp(min, max)
    }
    fn side_handle(&self, ui: &mut Ui, area: Rect, bounds: Rect, stack: bool, k: f32, [min, max]: [f32; 2]) {
        let key = Id::new(("split-ratio", stack));
        let bar = Rect::from_min_size(
            bounds.min,
            if stack {
                vec2(bounds.width(), 9.)
            } else {
                vec2(9., bounds.height())
            },
        );
        let cursor = if stack {
            CursorIcon::ResizeVertical
        } else {
            CursorIcon::ResizeHorizontal
        };
        let b = ui
            .interact(bar, key, Sense::click_and_drag())
            .on_hover_cursor(cursor);
        qa_rect(ui, &self.state, "qa_divide", bar);
        if k >= 1. && (b.dragged() || b.double_clicked()) {
            let extent = if stack { area.height() } else { area.width() };
            let delta = ui.input(|i| {
                i.pointer
                    .press_origin()
                    .zip(i.pointer.interact_pos())
                    .map_or(0., |(a, b)| if stack { b.y - a.y } else { b.x - a.x })
            });
            let start = key.with("start");
            if b.drag_started() {
                ui.data_mut(|d| {
                    d.insert_temp(
                        start,
                        if stack {
                            bounds.height()
                        } else {
                            bounds.width()
                        },
                    )
                });
            }
            let initial = ui
                .data(|d| d.get_temp::<f32>(start))
                .unwrap_or(extent * 0.5);
            let ratio = if b.double_clicked() {
                0.5
            } else {
                (initial - delta).clamp(min, max) / extent
            };
            ui.data_mut(|d| d.insert_temp(key, ratio));
            ui.ctx().request_repaint();
        }
        let glow = motion::level(ui.ctx(), key.with("lit"), b.hovered() || b.dragged(), true);
        ui.painter().rect_filled(
            bar,
            0,
            motion::mix(line_color(), acc_color().gamma_multiply(0.35), glow),
        );
        let grip = Rect::from_center_size(
            bar.center(),
            if stack { vec2(42., 3.) } else { vec2(3., 42.) },
        );
        ui.painter()
            .rect_filled(grip, 2, motion::mix(dim_color(), acc_color(), glow));
        b.on_hover_text(self.lang.t(
            "Потяните границу · Двойной щелчок — поровну",
            "Drag to resize · Double-click to reset",
        ));
    }
}
