use super::*;
pub(super) fn last_composer(ctx: &Context, chat: &crate::controller::Chat) -> Id {
    Id::new(("last-composer", ctx.viewport_id(), &chat.dm_scope, chat.drag_nonce, chat.epoch))
}

pub(super) fn jira_header_width(available: f32) -> f32 {
    if available > 235. { 124. } else { 30. }
}
pub(super) fn avatar(ui: &Ui, center: Pos2, r: f32, name: &str, id: &str) {
    let palette = [
        (68, 125, 175),
        (69, 144, 139),
        (136, 109, 184),
        (176, 107, 117),
        (56, 132, 164),
        (180, 128, 73),
    ];
    let index = id
        .bytes()
        .fold(0usize, |x, b| x.wrapping_mul(37).wrapping_add(b as usize))
        % palette.len();
    let (a, b, c) = palette[index];
    ui.painter()
        .circle_filled(center, r, Color32::from_rgb(a, b, c));
    let initials: String = name
        .split_whitespace()
        .take(2)
        .filter_map(|s| s.chars().next())
        .collect::<String>()
        .to_uppercase();
    ui.painter().text(
        center - vec2(0., 1.),
        Align2::CENTER_CENTER,
        initials,
        semibold(r * 0.78),
        Color32::WHITE,
    );
}
pub(super) fn stamp(ms: i64, date: bool) -> String {
    let Ok(t) = jiff::Timestamp::from_millisecond(ms) else {
        return String::new();
    };
    let z = t.to_zoned(jiff::tz::TimeZone::system());
    z.strftime(if date { planner::DATE } else { planner::TIME })
        .to_string()
}
fn icon(ui: &mut Ui, kind: &str, hint: &str) -> bool {
    tool(
        ui,
        match kind {
            "search" => "search",
            "reload" => "refresh-cw",
            _ => "log-out",
        },
        hint,
        34.,
    )
    .clicked()
}
pub(super) fn error_banner(ui: &mut Ui, message: &str, l: Lang) -> bool {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x - 28.).max(1.);
        ui.add_sized(
            [width, 26.],
            Label::new(RichText::new(message).color(bad_color())).truncate(),
        )
        .on_hover_text(message);
        tool(ui, "x", l.t("Закрыть", "Dismiss"), 26.).clicked()
    })
    .inner
}
impl App {
    fn escape(&mut self) {
        let s = &mut self.state;
        let c = &mut s.chat;
        if s.confirm_logout {
            s.confirm_logout = false;
            return;
        }
        if c.delete.take().is_some()
            || c.extra.picker.take().is_some()
            || c.extra.viewer.take().is_some()
            || c.extra.category.take().is_some()
        {
            return;
        }
        if c.edit.is_some() {
            c.pending_edit = c.edit.take();
            return;
        }
        if self.nav.drag.take().is_some() {
            return;
        }
        if c.lookup.active {
            s.close_lookup();
            return;
        }
        if c.thread_ui.search {
            c.thread_ui.search = false;
            return;
        }
        if self.nav.clear_selection() || !std::mem::take(&mut c.filter).is_empty() {
            return;
        }
        if c.desk.page == Shelf::Discussion && matches!(c.panel, Panel::Thread(_)) {
            s.dismiss();
            s.chat.panel = Panel::Tracked;
            s.chat.desk.page = Shelf::Discussion;
            return;
        }
        if !matches!(c.panel, Panel::Closed) {
            s.dismiss();
            return;
        }
        if c.desk.page != Shelf::Chat {
            if c.desk.filter.is_empty() {
                s.dismiss()
            } else {
                c.desk.filter.clear()
            }
            return;
        }
        if !c.parked_chat && !c.current.is_empty() {
            c.parked_chat = true;
            c.list_focus = true;
            self.focus = false
        }
    }
    pub(super) fn route_typing(&self, ctx: &Context, blocked: bool, side: bool) {
        let c = &self.state.chat;
        if !blocked
            && !c.parked_chat
            && !c.lookup.active
            && !c.list_focus
            && matches!(c.panel, Panel::Closed | Panel::Thread(_))
            && matches!(c.desk.page, Shelf::Chat | Shelf::Discussion)
            && c.active().is_some()
            && ctx.memory(|m| m.focused().is_none())
            && ctx.input(|i| {
                i.focused
                    && (i.events.iter().any(|e| {
                        matches!(e,Event::Text(v) if !v.is_empty()) || matches!(e, Event::Paste(_))
                    }) || paste::requested())
            })
        {
            // Route the first keystroke back to the last visible editor in this conversation.
            let root = match &c.panel {
                Panel::Thread(id)
                    if !c.thread_ui.detached
                        && (c.desk.page == Shelf::Discussion
                            || c.thread_ui.expanded
                            || ctx.available_rect().width() < 660.
                            || c.thread_ui.editor_focus) =>
                {
                    id.as_str()
                }
                _ => "",
            };
            let previous = ctx.data(|d| d.get_temp::<String>(last_composer(ctx, c)));
            let slot = previous.filter(|key| {
                if self.focus || c.thread_ui.editor_focus || !root.is_empty() || !c.valid_slot(key) {
                    return false;
                }
                if key.contains(':') { return !c.thread_ui.detached; }
                key == &c.current || (!c.split.closing && !c.split.reconnecting
                    && ctx.data(|d| d.get_temp::<(u64,u64)>(Id::new("visible-side")))
                        .is_some_and(|(token, frame)| token == c.split.token && frame == ctx.cumulative_frame_nr()))
            }).unwrap_or_else(|| crate::controller::slot(&c.current, root));
            let pinned = slot != c.current && slot == c.split.id;
            if side == pinned && c.valid_slot(&slot) {
                ctx.memory_mut(|m| m.request_focus(Id::new(("compose", &c.dm_scope, &slot))));
            }
        }
    }
    pub(super) fn workspace(&mut self, ctx: &Context) {
        // Both pickers queue the switch. Finish the previous frame before changing
        // channel indices, panels and scroll state, including in a detached window.
        if let Some((scope, from, id)) = self.nav.pending_team.take()
            && scope == self.state.chat.dm_scope && from == self.state.chat.team
            && id != from && self.state.chat.teams.iter().any(|t|t.id==id) {
            Popup::close_all(ctx);
            DragAndDrop::clear_payload(ctx);
            ctx.memory_mut(|m|if let Some(f)=m.focused(){m.surrender_focus(f)});
            self.layout=Default::default();
            self.thread_layout=Default::default();
            self.nav=Default::default();
            self.focus=false;
            self.state.relay.drag=None;
            self.state.team(id);
        }
        self.process_side(ctx);
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let blocked = self.state.chat.peek.is_some() || self.state.chat.extra.meeting.is_some() || choices::showing(ctx, &self.state.chat)
            || self.state.chat.navigator.group.is_some()
            || self.state.chat.forward.is_some()
            || self.state.chat.extra.invite.is_some()
            || self.uploads.editing()
            || self.initial_choices()
            || self.state.chat.extra.viewer.is_some()
            || self.media.movie.as_ref().is_some_and(|v| v.expanded)
            || self.nav.modal()
            || self.state.chat.extra.form.is_some()
            || self.state.chat.desk.dialog.is_some()
            || self.state.chat.reminder.is_some()
            || matches!(self.state.chat.panel, Panel::Settings)
            || Popup::is_any_open(ctx);
        if !blocked
            && matches!(self.state.chat.panel, Panel::Thread(_))
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::F))
        {
            self.state.chat.thread_ui.search = true;
            self.state.chat.thread_ui.focus = true;
        } else if !blocked && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.escape();
            ctx.request_repaint();
        } else if !blocked
            && let Some(channel) = ctx.input_mut(|i| {
                if i.consume_key(Modifiers::CTRL, Key::F) {
                    Some(true)
                } else if !i.modifiers.alt && i.consume_key(Modifiers::CTRL, Key::K) {
                    Some(false)
                } else {
                    None
                }
            })
        {
            self.focus = false;
            self.nav.clear_selection();
            if matches!(self.state.chat.desk.page, Shelf::Scheduled | Shelf::Drafts) {
                self.state.dismiss()
            }
            let c=&self.state.chat;
            let right=channel && c.pinned(&c.split.id) && ctx.memory(|m|m.has_focus(Id::new(("compose",&c.dm_scope,&c.split.id))));
            self.state.global(channel);
            if right {self.state.chat.lookup.scope=Some(self.state.chat.split.id.clone());self.state.chat.lookup.kind=4;}
        } else if !blocked
            && ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft))
            && let Some(ch) = self.state.chat.desk.last_channels.pop()
        {
            self.state.open(ch);
            self.state.chat.desk.last_channels.pop();
        }
        let w = ctx.content_rect().width();
        let full = self.state.chat.desk.page != Shelf::Chat;
        let panel = !full && !matches!(self.state.chat.panel, Panel::Closed | Panel::Settings);
        if self.dock.cfg.classic_nav {
            SidePanel::left("teams")
                .exact_width(64.)
                .resizable(false)
                .frame(Frame::NONE.fill(rail_color()))
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(13.);
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(35.), Sense::hover());
                        self.logo(ui, rect);
                        ui.add_space(13.);
                        let mut picked = None;
                        ScrollArea::vertical()
                            .max_height((ui.available_height() - 184.).max(40.))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.vertical_centered(|ui| {
                                    for team in &self.state.chat.teams {
                                        let (rect, r) =
                                            ui.allocate_exact_size(vec2(62., 48.), Sense::click());
                                        let c = rect.center();
                                        if team.id == self.state.chat.team {
                                            ui.painter().rect_filled(
                                                place(rect.left(), c.y - 14., 3., 28.),
                                                2,
                                                acc_color(),
                                            );
                                        }
                                        if r.hovered() {
                                            ui.painter().rect_filled(
                                                rect.shrink(2.),
                                                12,
                                                field_color(),
                                            );
                                        }
                                        avatar(ui, c, 19., &team.display_name, &team.id);
                                        if r.on_hover_text(&team.display_name)
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            picked = Some(team.id.clone())
                                        }
                                    }
                                });
                            });
                        if let Some(id) = picked {
                            self.nav.pending_team=Some((self.state.chat.dm_scope.clone(),self.state.chat.team.clone(),id));
                            ctx.request_repaint();
                        }
                        if ui.add(button(t("EN", "RU"))).clicked() {
                            self.lang.0 = !lang.0
                        }
                        let settings = tool(ui, "settings", t("Настройки MatterFlow", "MatterFlow settings"), 36.);
                        qa_rect(ui, &self.state, "qa_settings", settings.rect);
                        if settings.clicked() {
                            self.state.collection(Panel::Settings)
                        }
                        let (rect, r) = ui.allocate_exact_size(Vec2::splat(36.), Sense::click());
                        let me = &self.state.chat.me;
                        self.media.face(
                            ui,
                            rect.center(),
                            18.,
                            me,
                            self.state.chat.extra.presence.get(&me.id),
                        );
                        let me_id = me.id.clone();
                        let show = r.clicked();
                        r.on_hover_text(format!(
                            "@{}\n{}",
                            me.username,
                            self.state.api.as_ref().unwrap().base
                        ));
                        if show {
                            self.state.profile(&me_id)
                        }
                        if icon(ui, "exit", t("Выйти", "Sign out")) {
                            self.state.confirm_logout = true
                        }
                    });
                });
            if self.state.chat.desk.page != Shelf::Discussion
                && (!panel || w > 1060. || self.state.chat.lookup.active || self.state.relay.drag.is_some())
            {
                self.sidebar(ctx, w);
            }
        } else {
            self.navigation(ctx, w, panel);
        }
        self.preview_chat(ctx);
        if !full && !panel {self.side_panel(ctx,blocked || self.state.chat.peek.is_some());}
        self.route_typing(ctx, blocked, false);
        if self.state.chat.desk.page == Shelf::Discussion {
            self.discussions(ctx);
            return;
        }
        if self.state.chat.desk.page != Shelf::Chat {
            self.shelf_ui(ctx);
            return;
        }
        if panel && matches!(self.state.chat.panel, Panel::Thread(_)) {
            if self.discussion_side(ctx, w) {
                return;
            }
        } else if panel {
            self.panel(ctx, w)
        }
        if self.state.chat.parked_chat {
            CentralPanel::default()
                .frame(Frame::NONE.fill(bg_color()))
                .show(ctx, |ui| {
                    ui.add_space((ui.available_height() * 0.43).max(0.));
                    kit::empty(
                        ui,
                        "messages-square",
                        t(
                            "Выберите чат или нажмите Ctrl+K",
                            "Choose a chat or press Ctrl+K",
                        ),
                    );
                });
            self.dialogs(ctx);
            return;
        }
        TopBottomPanel::top("chat-head")
            .exact_height(65.)
            .frame(
                Frame::NONE
                    .fill(surface_color())
                    .inner_margin(Margin::symmetric(17, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let chat = &self.state.chat;
                    let name = chat
                        .active()
                        .map(|c| c.title(&chat.me.id, &chat.users))
                        .unwrap_or_else(|| "MatterFlow".into());
                    let can_meet = self.state.meeting_target(false).is_some();
                    let compact = ui.available_width() < if can_meet {396.}else{360.};
                    let mut meeting = false;
                    let back = !chat.desk.last_channels.is_empty();
                    let camera = can_meet && ui.available_width() >= if back {326.}else{294.};
                    let gap = ui.spacing().item_spacing.x;
                    let tools = 34.
                        + 34.
                        + 30.
                        + 3. * gap
                        + if back { 32. + gap } else { 0. }
                        + if compact { 0. } else { 34. + gap }
                        + if camera {34. + gap} else {0.};
                    let width = (ui.available_width() - tools).max(1.);
                    let contact = chat
                        .active()
                        .and_then(|ch| ch.peer(&chat.me.id))
                        .and_then(|id| chat.users.get(id));
                    let jira_w = if contact.is_some_and(|u| !self.dock.jira.linked(&self.state,&u.username).is_empty()) {
                        jira_header_width(width)
                    } else { 0. };
                    let width = (width-if jira_w>0. {jira_w+gap} else {0.}).max(1.);
                    let room=chat.active().is_some_and(|ch|matches!(ch.kind.as_str(),"G"|"P"|"O"));
                    let stats=chat.room_stats.get(&chat.current);
                    let pins=stats.and_then(|v|v.1);
                    let count=stats.map(|v|v.0.to_string()).unwrap_or_default();
                    let people_w=if room && width>95. {if width>=160. {36.+count.len() as f32*8.}else{30.}}else{0.};
                    let title_width=(width-people_w).max(1.);
                    let note = contact
                        .filter(|_| matterflow::status::enabled(&chat.extra.cfg))
                        .and_then(|u| matterflow::status::Status::read(u, jiff::Timestamp::now()))
                        .map(|s| s.text.split_whitespace().collect::<Vec<_>>().join(" "))
                        .filter(|s| !s.is_empty());
                    let (r, head) = ui.allocate_exact_size(vec2(width, 47.), Sense::click());
                    let online = chat.online;
                    // A room has a topic, never a personal presence indicator.
                    let topic = chat.active().filter(|_|room).map_or("",|ch|ch.header.trim());
                    let title_y = if room && online && topic.is_empty() { r.height()*0.5 } else {12.};
                    let muted = chat.members.get(&chat.current).is_some_and(|m| {
                        m.notify_props["mark_unread"] == "mention"
                            || m.notify_props["desktop"] == "none"
                    });
                    let indent = if muted {
                        mark(
                            ui,
                            r.left_top() + vec2(9., title_y),
                            "bell-off",
                            16.,
                            dim_color(),
                        );
                        23.
                    } else {
                        0.
                    };
                    super::status::name(
                        ui,
                        &mut self.media,
                        chat,
                        contact,
                        lang,
                        r.left_top() + vec2(indent, title_y),
                        &name,
                        semibold(17.),
                        txt_color(),
                        (title_width - indent).max(0.),
                    );
                    let head = if let Some(stamp) =
                        contact.and_then(|u| super::status::line(chat, u, lang).1)
                    {
                        head.on_hover_text(stamp)
                    } else {
                        head
                    };
                    let (status, color) = if let Some(peer) = chat
                        .active()
                        .and_then(|c| c.peer(&chat.me.id))
                        .filter(|_| online)
                    {
                        if let Some(p) = chat.extra.presence.get(peer) {
                            (
                                contact
                                    .map(|u| super::status::line(chat, u, lang).0)
                                    .unwrap_or_else(|| super::panel::status(lang, p).into()),
                                super::status::color(p),
                            )
                        } else {
                            (
                                t("Статус неизвестен", "Presence unknown").to_string(),
                                dim_color(),
                            )
                        }
                    } else if online {
                        (topic.to_owned(),dim_color())
                    } else if let Some((e, d)) = chat.ws_error {
                        (
                            retry_status(lang, e, d),
                            bad_color(),
                        )
                    } else {
                        (t("Подключение…", "Connecting…").into(), dim_color())
                    };
                    let (status, head) = if let Some(note) = note {
                        let full = format!("{status}  ·  {note}");
                        let text = if online && width < 215. {
                            note
                        } else {
                            full.clone()
                        };
                        (text, head.on_hover_text(full))
                    } else {
                        (status, head)
                    };
                    let head = if !online && chat.ws_error.is_some() {
                        head.on_hover_text(&status)
                    } else {
                        head
                    };
                    let header_link = if room && online {
                        if topic.is_empty() {None} else {
                            rich::channel_header(ui, &head, topic, width, &mut self.media, &chat.extra.emoji)
                        }
                    } else {
                        if !status.is_empty() {
                            ui.painter().circle_filled(r.left_top()+vec2(4.,35.),3.5,color);
                            truncated(ui,r.left_top()+vec2(15.,34.),&status,font(13.),dim_color(),width-15.);
                        }
                        None
                    };
                    if jira_w > 0. && let Some(u) = contact {
                        self.dock.jira.related(ui,self.dock.jira.linked(&self.state,&u.username),&u.username,lang,jira_w);
                    }
                    let mut show_members=false;
                    if people_w>0. {
                        let natural=ui.painter().layout_no_wrap(name.clone(),semibold(17.),txt_color()).size().x;
                        let start=(indent+natural).min(title_width);
                        let rect=place(r.left()+start+4.,r.top()+title_y-12.,people_w-4.,24.);
                        let b=ui.interact(rect,head.id.with("member-count"),Sense::click());
                        let color=if b.hovered(){acc_color()}else{dim_color()};
                        if b.hovered(){ui.painter().rect_filled(rect,7,field_color());}
                        mark(ui,rect.left_center()+vec2(11.,0.),"users-round",17.,color);
                        if people_w>30. {ui.painter().text(rect.left_center()+vec2(23.,0.),Align2::LEFT_CENTER,&count,font(13.),color);}
                        qa_rect(ui,&self.state,"qa_header_people",rect);
                        show_members=b.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{} {}",t("Участники","Members"),count)).clicked();
                    }
                    if let Some(url) = header_link { self.state.open_link(url) } else if (show_members || head.on_hover_cursor(CursorIcon::PointingHand).clicked())
                        && let Some(c) = chat.active()
                    {
                        if let Some(peer) = c.peer(&chat.me.id) {
                            let id = peer.to_owned();
                            self.state.profile(&id)
                        } else {
                            self.state.members(false)
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon(
                            ui,
                            "search",
                            t("Поиск в чате · Ctrl+F", "Search chat · Ctrl+F"),
                        ) {
                            self.focus = false;
                            self.state.global(true)
                        }
                        let pinned = matches!(self.state.chat.panel, Panel::Pinned);
                        let pin = tool(
                            ui,
                            "pin",
                            if pinned {
                                t("Закрыть закреплённые", "Close pinned messages")
                            } else {
                                t("Закреплённые сообщения", "Pinned messages")
                            },
                            34.,
                        );
                        qa_rect(ui, &self.state, "qa_chat_pins", pin.rect);
                        if let Some(n)=pins.filter(|n|*n>0){
                            let label=if n>99{"99+".to_string()}else{n.to_string()};
                            let at=pin.rect.right_top()+vec2(-5.,3.);
                            ui.painter().rect_filled(Rect::from_center_size(at,vec2(9.+label.len() as f32*6.,15.)),7,acc_color());
                            ui.painter().text(at,Align2::CENTER_CENTER,label,semibold(10.),bg_color());
                        }
                        if pinned {
                            ui.painter().circle_filled(
                                pin.rect.center_bottom() - vec2(0., 3.),
                                2.,
                                acc_color(),
                            );
                        }
                        if pin.clicked() {
                            self.focus = false;
                            if pinned {
                                self.state.dismiss()
                            } else {
                                self.state.collection(Panel::Pinned)
                            }
                        }
                        if back
                            && tool(
                                ui,
                                "arrow-left",
                                t("Предыдущий чат · Alt+←", "Previous chat · Alt+Left"),
                                32.,
                            )
                            .clicked()
                            && let Some(ch) = self.state.chat.desk.last_channels.pop()
                        {
                            self.state.open(ch);
                            self.state.chat.desk.last_channels.pop();
                        }
                        if camera {
                            let b=tool(ui,"ktalk",t("Начать встречу в Толке","Start Kontur Talk meeting"),34.);
                            qa_rect(ui,&self.state,"qa_ktalk_chat",b.rect);
                            meeting=b.clicked();
                        }
                        let mut refresh = !compact && icon(ui, "reload", t("Обновить", "Refresh"));
                        if let Some(ch) = self.state.chat.active() {
                            let (_, r) = ui.allocate_exact_size(Vec2::splat(30.), Sense::click());
                            mark(
                                ui,
                                r.rect.center(),
                                "ellipsis",
                                19.,
                                if r.hovered() {
                                    acc_color()
                                } else {
                                    dim_color()
                                },
                            );
                            let mut choice = None;
                            Popup::menu(&r).width(248.).show(|ui| {
                                ui.set_width(248_f32.min((ui.ctx().content_rect().width()-30.).max(156.)));
                                if can_meet && !camera && kit::command(ui,"ktalk",t("Встреча в Толке","Kontur Talk meeting"),false,false).clicked(){meeting=true;ui.close();}
                                if compact
                                    && kit::command(
                                        ui,
                                        "refresh-cw",
                                        t("Обновить", "Refresh"),
                                        false,
                                        false,
                                    )
                                    .clicked()
                                {
                                    refresh = true;
                                    ui.close();
                                }
                                let cfg=&mut self.dock.cfg;
                    super::settings::event_menu(ui,&mut cfg.hide_joins,&mut cfg.hide_events,lang);
                    choice = leave_menu(ui, &self.state.chat, ch, lang, self.state.api.as_ref().map(|a|a.base.as_str()));
                            });
                            qa_rect(ui, &self.state, "qa_chat_actions", r.rect);
                            r.on_hover_text(t("Действия с чатом", "Chat actions"));
                            if let Some(cmd) = choice {
                                self.state.command(cmd);
                            }
                        }
                        if meeting { self.state.ask_meeting(false); }
                        if refresh {
                            self.state.error = None;
                            self.state.teams();
                            self.state.page(false)
                        }
                    });
                });
            });
        if self.state.drafts_unreadable || self.state.draft_error {
            TopBottomPanel::top("draft-write-error")
                .frame(Frame::NONE.fill(field_color()).inner_margin(8))
                .show(ctx, |ui| {
                    if self.state.drafts_unreadable {
                        let message = if self.state.draft_conflict {
                            t("Есть два черновика для одного чата. Скопируйте и очистите новый черновик, затем повторите загрузку. Автосохранение отключено.",
                              "Two drafts exist for the same chat. Copy and clear the new draft, then retry. Autosave is paused.")
                        } else {
                            t("Не удалось прочитать черновики. Автосохранение отключено. Проверьте аккаунт, права на файл и доступ к связке ключей.",
                              "Cannot read drafts. Autosave is paused. Check your account, file permissions and keyring access.")
                        };
                        ui.colored_label(bad_color(), message);
                        ui.label(format!("{} drafts-{}.dat.",
                            t("Выход из аккаунта удалит и непрочитанные черновики. Сначала сохраните копию файла",
                              "Signing out deletes unread drafts too. First back up"),
                            self.state.slot));
                        if ui.button(t("Загрузить снова", "Retry loading")).clicked() {
                            self.state.read_drafts();
                            self.state.store_drafts();
                        }
                    } else {
                        ui.colored_label(bad_color(), lang.error(Error::DraftWrite));
                    }
                });
        }
        let download = self.state.error.is_none() && self.state.chat.download_error.is_some();
        if let Some(e) = self.state.error.or(self.state.chat.download_error).or(self.state.chat.history_error) {
            TopBottomPanel::top("error")
                .frame(Frame::NONE.fill(field_color()).inner_margin(8))
                .show(ctx, |ui| {
                    let message = if download && e == Error::Protocol {
                        t("Файл загружен не полностью. Повторите скачивание.",
                          "File download incomplete. Please try again.").to_owned()
                    } else {
                        lang.error(e)
                    };
                    if error_banner(ui, &message, lang) && self.state.error.take().is_none() {
                        if download {
                            self.state.chat.download_error = None;
                        } else {
                            self.state.chat.history_error = None;
                        }
                    }
                });
        }
        if self.state.chat.active().is_some() {
            self.composer(ctx);
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()))
            .show(ctx, |ui| {
                if self.state.chat.active().is_none() {
                    let busy = self.state.chat.listing || self.state.running("teams");
                    ui.centered_and_justified(|ui| {
                        if busy {
                            ui.spinner();
                        } else {
                            ui.label(small(t(
                                "Нет доступных чатов. Обновите список.",
                                "No accessible chats. Refresh the list.",
                            )));
                        }
                    });
                } else {
                    self.feed(ui)
                }
            });
        self.dialogs(ctx);
    }
    fn sidebar(&mut self, ctx: &Context, w: f32) {
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let mut carry=s.relay.drag.take();
        let mut receipt_rows=Vec::new();
        list_panel("sidebar", self.dock.cfg.list_width, w, true)
            .show_separator_line(false)
            .resizable(false)
            .show(ctx, |ui| {
                divider(ui, &mut self.dock.cfg.list_width, w, true);
                ui.horizontal(|ui| {
                    let team = s
                        .chat
                        .teams
                        .iter()
                        .find(|t| t.id == s.chat.team)
                        .map(|v| v.display_name.as_str())
                        .unwrap_or("MatterFlow");
                    let (rect, _) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 45., 28.), Sense::hover());
                    truncated(
                        ui,
                        rect.left_center() + vec2(4., 0.),
                        team,
                        semibold(18.),
                        txt_color(),
                        rect.width() - 4.,
                    );
                    let add = tool(
                        ui,
                        "plus",
                        t(
                            "Новый чат, канал или категория",
                            "New conversation, channel or category",
                        ),
                        30.,
                    );
                    Popup::menu(&add).show(|ui| {
                        if ui
                            .button(t("Личный или групповой чат", "New conversation"))
                            .clicked()
                        {
                            s.collection(Panel::People);
                            ui.close()
                        }
                        if ui
                            .button(t("Найти или создать канал", "Find or create channel"))
                            .clicked()
                        {
                            s.collection(Panel::Directory);
                            ui.close()
                        }
                        if ui.button(t("Создать категорию", "New category")).clicked()
                        {
                            s.chat.extra.folder_focus = true;
                            s.chat.extra.folder_person = None;
                            s.chat.extra.folder_partial = false;
                            s.chat.extra.category = Some(Category::default());
                            ui.close()
                        }
                        if ui.button(t("Настройки", "Settings")).clicked() {
                            s.collection(Panel::Settings);
                            ui.close()
                        }
                    });
                });
                lookup::field(ui, s, l, &mut self.focus);
                if s.chat.lookup.active {
                    lookup::results(ui, s, l, &mut self.media, self.dock.cfg.link_cards);
                    return;
                }

                ui.add_space(2.);
                ui.spacing_mut().item_spacing.y = 2.;
                if s.chat.extra.crt {
                    let res = icons::nav(
                        ui,
                        "messages-square",
                        t("Обсуждения", "Threads"),
                        s.chat.desk.page == Shelf::Discussion,
                        s.chat.topic_count(),
                    );
                    qa_rect(ui, s, "qa_discussions", res.rect);
                    if res.clicked() {
                        s.shelf(Shelf::Discussion)
                    }
                }
                let drafts = icons::nav(
                    ui,
                    "square-pen",
                    t("Черновики", "Drafts"),
                    matches!(s.chat.desk.page, Shelf::Drafts | Shelf::Scheduled),
                    s.chat.drafts.entries().count() as i64,
                );
                qa_rect(ui, s, "qa_drafts", drafts.rect);
                if drafts.clicked() {
                    s.shelf(Shelf::Drafts)
                }
                if icons::nav(
                    ui,
                    "bookmark",
                    t("Сохранённые", "Saved"),
                    matches!(s.chat.panel, Panel::Saved),
                    0,
                )
                .clicked()
                {
                    s.collection(Panel::Saved)
                }
                if icons::nav(
                    ui,
                    "users-round",
                    t("Сотрудники", "People"),
                    matches!(s.chat.panel, Panel::People),
                    0,
                )
                .clicked()
                {
                    s.collection(Panel::People);
                    ctx.data_mut(|d| d.insert_temp(Id::new("search_focus"), true));
                }
                ui.add_space(6.);
                ui.separator();
                ui.add_space(4.);
                let mut open = None;
                let mut action = None;
                let mut mark_read = None;
                let mut edit = None;
                let mut profile = None;
                let c = &s.chat;
                let key = format!("{}-{}-{}", s.slot, c.dm_scope, c.team);
                let prefs = self.desktop.folders().entry(key).or_default();
                prefs.migrate(c);
                let mut sequences = Vec::new();
                let term = c.filter.to_lowercase();
                let cats = &c.extra.categories;
                let by: std::collections::HashMap<_, _> = c
                    .channels
                    .iter()
                    .enumerate()
                    .map(|(i, ch)| (ch.id.as_str(), i))
                    .collect();
                let mut used = std::collections::HashSet::new();
                let mut rows = Vec::new();
                let mut push = |cat: Option<usize>, list: Vec<usize>, collapsed: bool| {
                    if let Some(k) = cat
                        && term.is_empty()
                    {
                        rows.push((Some(k), None))
                    }
                    for idx in list {
                        if !used.insert(idx) && (cat.is_none() || !term.is_empty() || !prefs.pinned_here("all",&c.channels[idx].id)) {
                            continue;
                        }
                        let ch = &c.channels[idx];
                        let dm = ch.peer(&c.me.id);
                        let hidden = if let Some(u) = dm {
                            c.extra.pref("direct_channel_show", u) == Some("false")
                        } else {
                            ch.kind == "G"
                                && c.extra.pref("group_channel_show", &ch.id) == Some("false")
                        };
                        if term.is_empty()
                            && (hidden || collapsed)
                            && ch.id != c.current
                            && !unread(c, ch)
                        {
                            continue;
                        }
                        if !term.is_empty()
                            && !dm
                                .and_then(|id| c.users.get(id))
                                .is_some_and(|u| u.matches_local(&term))
                            && !ch.title(&c.me.id, &c.users).to_lowercase().contains(&term)
                            && !ch.name.contains(&term)
                        {
                            continue;
                        }
                        rows.push((cat, Some(idx)))
                    }
                };
                for (k, cat) in cats.iter().enumerate() {
                    let mut list: Vec<_> = cat
                        .channel_ids
                        .iter().chain(prefs.projected(cat))
                        .filter_map(|id| by.get(id.as_str()).copied())
                        .collect();
                    nav::sort_key(&cat.id, Some(k), c, prefs, &mut list);
                    sequences.push(list.clone());
                    if list.is_empty()
                        && (cat.kind == "favorites"
                            || self.dock.cfg.hide_empty && cat.kind != "custom")
                    {
                        continue;
                    }
                    push(Some(k), list, cat.collapsed)
                }
                let mut remaining: Vec<_> = (0..c.channels.len()).collect();
                nav::sort_key("all", None, c, prefs, &mut remaining);
                push(None, remaining, false);
                let row = if self.dock.cfg.compact_rows { 32. } else { 38. };
                ui.spacing_mut().item_spacing.y = 1.;
                let mut area=ScrollArea::vertical().id_salt(("side", &c.team));
                if let Some(d)=&mut carry{area=d.scroll_area(ui,area,ui.make_persistent_id(Id::new(("side",&c.team))));}
                area
                    .auto_shrink([false, false])
                    .show_rows(ui, row, rows.len(), |ui, range| {
                        for i in range {
                            let (k, entry) = rows[i];
                            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), row));
                            let r = if let Some(idx) = entry {
                                ui.interact(
                                    rect,
                                    ui.make_persistent_id(("channel",k.map(|i|&cats[i].id), &c.channels[idx].id)),
                                    Sense::click_and_drag(),
                                )
                            } else {
                                ui.interact(
                                    rect,
                                    ui.make_persistent_id(("category", k.map(|idx| &cats[idx].id))),
                                    Sense::click(),
                                )
                            };
                            let mid = rect.center().y;
                            let x = rect.left();
                            let cat = k.map(|k| &cats[k]);
                            if let Some(idx) = entry {
                                let ch = &c.channels[idx];
                                let active = !c.parked_chat
                                    && ch.id == c.current
                                    && c.desk.page == Shelf::Chat;
                                let name = ch.title(&c.me.id, &c.users);
                                let info=c.signals_for(ch);
 let muted=info.muted;
 let new = unread(c, ch);
                                if active || r.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        7,
                                        if active {
                                            selected_color()
                                        } else {
                                            field_color()
                                        },
                                    );
                                }
                                let center = pos2(x + 19., mid);
                                let peer = ch.peer(&c.me.id);
                                if peer.is_some() {
                                    qa_rect(ui, s, "qa_dm", rect)
                                }
                                if s.isolated
                                    && ui
                                        .ctx()
                                        .data(|d| d.get_temp::<String>(Id::new("qa_name")))
                                        .as_ref()
                                        == Some(&ch.name)
                                {
                                    qa_rect(ui, s, "qa_channel", rect)
                                }
                                if let Some(u) = peer.and_then(|id| c.users.get(id)) {
                                    self.media.face(
                                        ui,
                                        center,
                                        14.,
                                        u,
                                        c.extra.presence.get(&u.id),
                                    );
                                } else if ch.kind=="D" {
                                    avatar(ui,center,14.,&name,&ch.id)
                                } else {
                                    ui.painter().rect_filled(Rect::from_center_size(center,Vec2::splat(28.)),7,if active{surface_color()}else{field_color()});
                                    mark(ui,center,match ch.kind.as_str(){"G"=>"users-round","P"=>"lock",_=>"hash"},17.,if active{acc_color()}else{dim_color()});
                                }
                                let fg = if muted && !active {
                                    dim_color()
                                } else {
                                    txt_color()
                                };
                                if let Some(user) = peer.and_then(|id|c.users.get(id)) {
                                    self.dock.jira.avatar_button(ui,s,user,center,14.,l);
                                }
                                let bw=if !c.policy(&ch.id).hide_badge{nav::pair(ui,pos2(rect.right()-6.,mid),info,&c.signals,None)}else{0.};
 let mut reserved=if muted {98.}else{79.}+bw;
                            let folder=cat.map_or("all",|v|v.id.as_str());
 
                                if rect.width()>reserved+50. && nav::receipt_at(ui,&r,
                                    pos2(rect.right()-bw-if muted{60.}else{41.},mid),s,ch,c.preview_post(ch),l) {
                                    reserved+=19.;
                                }
                                if prefs.pinned_here(folder,&ch.id){
                                    mark(ui,pos2(rect.right()-reserved+31.,mid),"pin",14.,dim_color());
                                    reserved+=17.;
                                }
                                super::status::list_name(
                                    ui,
                                    &mut self.media,
                                    c,
                                    peer.and_then(|id| c.users.get(id)),
                                    l,
                                    pos2(x + 41., mid),
                                    &name,
                                    if new || active {
                                        semibold(15.)
                                    } else {
                                        font(15.)
                                    },
                                    fg,
                                    (rect.width() - reserved).max(0.),
                                );
                                if muted {
                                    mark(
                                        ui,
                                        pos2(rect.right() - 20.-bw, mid),
                                        "bell-off",
                                        15.,
                                        dim_color(),
                                    );
                                }
                                let end = pos2(rect.right() - 17., mid);
                                if active {
                                    ui.painter().rect_filled(
                                        place(rect.left(), mid - 9., 3., 18.),
                                        2,
                                        acc_color(),
                                    );
                                }
                                if bw==0. && (c.drafts.has(&ch.id) || c.attached.get(&ch.id).is_some_and(|v| !v.is_empty())){mark(ui,end,"pencil",16.,bad_color());}
 if ch.kind=="D" && ui.is_rect_visible(rect){receipt_rows.push(idx)}
                                if let Some(d)=&mut carry{d.chat(ui,&r,s,&ch.id);}
                                let peeking=peek::hold(&r,c,ch,center,14.);
                                if !peeking && r.clicked() && carry.is_none() {
                                    if let Some(uid) = peer
                                        && r.interact_pointer_pos().is_some_and(|p| p.x < x + 36.)
                                    {
                                        profile = Some(uid.to_owned())
                                    } else {
                                        open = Some(ch.id.clone())
                                    }
                                }
                                if !peeking {nav::Chats::begin(&r,c,vec![ch.id.clone()],None);}
                                if r.dragged()
                                    && let Some(pos) = ctx.pointer_interact_pos()
                                {
                                    ctx.debug_painter().text(
                                        pos + vec2(12., 0.),
                                        Align2::LEFT_CENTER,
                                        name,
                                        font(15.),
                                        acc_color(),
                                    );
                                }
                                r.context_menu(|ui| {
                                    ui.set_width(
                                        234_f32
                                            .min((ui.ctx().content_rect().width() - 28.).max(156.)),
                                    );
                                    ui.spacing_mut().item_spacing.y = 2.;
                                    peek::entry(ui,c,ch,l);
                                    if let Some(read)=read_menu(ui, l, c, ch) {
                                        mark_read = Some((ch.id.clone(),read));
                                        ui.close();
                                    }
                                    prefs.pin_menu(ui,l,c,folder,ch,s.running("command")||s.running("categories"),&mut action);
                                    kit::submenu(
                                        ui,
                                        "folder-open",
                                        t("Переместить", "Move to"),
                                        |ui| {
                                            for cat in cats.iter().filter(|v| allowed(v, ch)) {
                                                if ui.button(category_title(l, cat)).clicked() {
                                                    action =
                                                        Some(c.extra.moved(&ch.id, &cat.id, None));
                                                    ui.close()
                                                }
                                            }
                                        },
                                    );
                                    if let Some(a) = leave_menu(ui, c, ch, l, s.api.as_ref().map(|a|a.base.as_str())) {
                                        action = Some(a);
                                    }
                                });
                            } else if let Some(cat) = cat {
                                let k = k.unwrap();
                                if r.hovered() {
                                    ui.painter().rect_filled(rect, 6, field_color());
                                }
                                mark(
                                    ui,
                                    pos2(x + 12., mid),
                                    if cat.collapsed {
                                        "chevron-right"
                                    } else {
                                        "chevron-down"
                                    },
                                    16.,
                                    dim_color(),
                                );
                                truncated(
                                    ui,
                                    pos2(x + 26., mid),
                                    &category_title(l, cat),
                                    semibold(13.),
                                    dim_color(),
                                    rect.width() - 64.,
                                );
                                let count = cat
                                    .channel_ids
                                    .iter()
                                    .filter_map(|id| by.get(id.as_str()))
                                    .filter(|i| unread(c, &c.channels[**i]))
                                    .count();
                                if count > 0 {
                                    ui.painter().text(
                                        pos2(rect.right() - 12., mid),
                                        Align2::RIGHT_CENTER,
                                        count.to_string(),
                                        semibold(12.),
                                        acc_color(),
                                    );
                                }
                                if r.clicked() && cat.kind != "managed" {
                                    let mut v = cat.clone();
                                    v.collapsed = !v.collapsed;
                                    action = Some(Command::Category(v))
                                }
                                r.context_menu(|ui| {
                                    if cat.kind == "custom"
                                        && ui.button(t("Изменить…", "Edit…")).clicked()
                                    {
                                        edit = Some(cat.clone());
                                        ui.close()
                                    }
                                    if cat.kind != "managed" {
                                        kit::submenu(
                                            ui,
                                            "list",
                                            t("Сортировка", "Sort"),
                                            |ui| {
                                                nav::sort_choices(
                                                    ui,
                                                    l,
                                                    &cat.id,
                                                    Some(k),
                                                    &sequences[k],
                                                    c,
                                                    prefs,
                                                )
                                            },
                                        );
                                    }
                                    ui.separator();
                                    for (i, label) in [
                                        (k.wrapping_sub(1), t("Выше", "Up")),
                                        (k + 1, t("Ниже", "Down")),
                                    ] {
                                        if i < cats.len() && ui.button(label).clicked() {
                                            let mut ids: Vec<_> =
                                                cats.iter().map(|c| c.id.clone()).collect();
                                            ids.swap(i, k);
                                            action = Some(Command::Order(ids));
                                            ui.close()
                                        }
                                    }
                                });
                            }
                            if let Some(target) = cat
                                && let Some(payload) = r.dnd_hover_payload::<nav::Chats>()
                                && nav::Chats::current(ctx,c).is_some()
                                && let Some(id) = payload.single().map(|id|std::sync::Arc::new(id.to_owned()))
                                && let Some(ch) = by.get(id.as_str()).map(|i| &c.channels[*i])
                                && term.is_empty()
                                && allowed(target, ch)
                            {
                                let same = target.channel_ids.contains(&id) || prefs.projected(target).any(|x|x==id.as_ref());
                                let to = entry.map(|i| c.channels[i].id.as_str());
                                if !same
                                    || to.is_some_and(|dest| {
                                        prefs.can_move(&target.id, std::slice::from_ref(&id), dest)
                                    })
                                {
                                    let below = same
                                        && ctx
                                            .pointer_interact_pos()
                                            .is_some_and(|p| p.y > rect.center().y);
                                    ui.painter().hline(
                                        rect.x_range(),
                                        if below { rect.bottom() } else { rect.top() },
                                        Stroke::new(2_f32, acc_color()),
                                    );
                                    if r.dnd_release_payload::<nav::Chats>().is_some() {
                                        if !same {
                                            action = Some(c.extra.moved(&id, &target.id, None))
                                        } else if let Some(to) = to
                                            && let Some(k) =
                                                cats.iter().position(|v| v.id == target.id)
                                        {
                                            prefs.move_rows(
                                                &target.id,
                                                c,
                                                &sequences[k],
                                                std::slice::from_ref(&id),
                                                to,
                                                below,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    });

                if let Some(id) = open {
                        if split::focus_pinned(ctx,s,&id){self.focus=false;}else{self.focus=true;s.open(id)}
                    }
                if let Some(id) = profile {
                    s.profile(&id)
                }
                if let Some(cat) = edit {
                    s.chat.extra.folder_focus = true;
                    s.chat.extra.folder_person = None;
                    s.chat.extra.folder_partial = false;
                    s.chat.extra.category = Some(cat)
                }
                if let Some((id,read)) = mark_read {s.set_read(&id,read);
                }
                if let Some(cmd) = action {
                    s.command(cmd)
                }
            });
        s.relay.drag=carry;
        s.sidebar_receipts(&receipt_rows);
    }
}
pub(super) fn read_menu(ui: &mut Ui, l: Lang, c: &crate::controller::Chat, ch: &Channel) -> Option<bool> {
    let pending = c.unread_count(ch) > 0
        || c.extra
            .unread_topics()
            .any(|t| t.post.as_ref().is_some_and(|p| p.channel_id == ch.id))
        || (ch.id == c.current && c.navigator.counts() != (0, 0));
    if !pending {
        return kit::command(ui,"inbox",l.t("Пометить непрочитанным","Mark as unread"),false,false)
            .on_hover_text(l.t("Начиная с последнего сообщения","From the last message")).clicked().then_some(false);
    }
    let button = kit::command(
        ui,
        "check-check",
        l.t("Прочитал", "Mark as read"),
        false,
        false,
    )
    .on_hover_text(l.t(
        "Прочитать чат и его непрочитанные обсуждения",
        "Mark this chat and its unread threads as read",
    ));
    #[cfg(any(test, feature = "lab"))]
    ui.ctx()
        .data_mut(|d| d.insert_temp(Id::new("qa_sidebar_read"), button.rect));
    button.clicked().then_some(true)
}
// Reserve the right edge for the divider: list items, DnD and the scroll
// thumb must never compete for the same pointer press.
pub(super) fn list_panel(id: &'static str, width: f32, window: f32, classic: bool) -> SidePanel {
    let (min, default, max) = list_limits(window, classic);
    let preferred = if width > 0. { width } else { default };
    let margin = if classic {
        Margin::same(12)
    } else {
        Margin {
            right: 8,
            ..Default::default()
        }
    };
    SidePanel::left(id)
        .exact_width(preferred.clamp(min, max))
        .frame(Frame::NONE.fill(surface_color()).inner_margin(margin))
}
fn list_limits(window: f32, classic: bool) -> (f32, f32, f32) {
    if classic {
        (190., 272., (window * 0.36).clamp(204., 440.))
    } else {
        (210., 292., (window * 0.36).clamp(218., 450.))
    }
}
pub(super) fn list_handle(ui:&mut Ui, width:&mut f32, folded:&mut bool, window:f32){
    let (min,default,max)=list_limits(window,false);
    let id=ui.make_persistent_id("chat_divider");
    let hold=id.with("fold_transition");
    let mut next=if *folded {66.}else{*width};
    grip(ui,&mut next,66.,max,0.,false);
    if next==0. && *folded {return}
    if ui.ctx().is_being_dragged(id){
        let began_folded=ui.data_mut(|d|*d.get_temp_mut_or_insert_with(hold,||*folded));
        if began_folded {
            if next>82. {*folded=false;*width=if next<min{if *width>0.{*width}else{default}}else{next.min(max)};}
            else {*folded=true;}
        } else {
            *folded=next<min-30.;
            if !*folded {*width=next.clamp(min,max);}
        }
    }else{
        ui.data_mut(|d|d.remove::<bool>(hold));
        if !*folded {*width=next;}
    }
}
pub(super) fn divider(ui: &mut Ui, width: &mut f32, window: f32, classic: bool) {
    let (min, _, max) = list_limits(window, classic);
    grip(ui, width, min, max, 0., false);
}
pub(super) fn grip(
    ui: &mut Ui,
    width: &mut f32,
    min: f32,
    max: f32,
    reset: f32,
    right_panel: bool,
) {
    let area = ui.clip_rect();
    let scale = ui.ctx().pixels_per_point();
    let edge = (if right_panel {
        area.left()
    } else {
        area.right()
    } * scale)
        .round()
        / scale;
    let rect = place(
        if right_panel {
            area.left()
        } else {
            area.right() - 8.
        },
        area.top(),
        8.,
        area.height(),
    );
    if cfg!(feature = "lab") && right_panel {
        ui.ctx().data_mut(|d| d.insert_temp(Id::new("qa_rg"), rect));
    }
    let id = ui.make_persistent_id("chat_divider");
    let b = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let dragging = b.dragged_by(PointerButton::Primary);
    if b.double_clicked() {
        *width = reset;
        ui.ctx().request_repaint();
    } else if dragging {
        // Absolute distance from the initial press avoids drift and a jump when
        // pressing a few pixels away from the line on a fractional DPI display.
        let start = id.with("initial_width");
        if b.drag_started() {
            ui.data_mut(|d| d.insert_temp(start, area.width()));
        }
        let initial = ui
            .data(|d| d.get_temp::<f32>(start))
            .unwrap_or(area.width());

        let dx = ui.input(|i| {
            i.pointer
                .press_origin()
                .zip(i.pointer.interact_pos())
                .map_or(0., |(a, b)| b.x - a.x)
        });
        let next = ((initial + if right_panel { -dx } else { dx }) * scale).round() / scale;
        *width = next.clamp(min, max);
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        ui.ctx().request_repaint();
    }
    let hot = b.hovered() || dragging || b.is_pointer_button_down_on();
    let glow = motion::level(ui.ctx(), id.with("grip"), hot, true);
    let px = scale.round().max(1.) / scale;
    ui.painter().rect_filled(
        place(
            if right_panel { edge } else { edge - px },
            area.top(),
            px,
            area.height(),
        ),
        0,
        line_color(),
    );
    if glow > 0. {
        let color = if dragging { acc_color() } else { dim_color() };
        ui.painter().rect_filled(
            place(
                if right_panel { edge + 3. } else { edge - 6. },
                area.center().y - 21.,
                3.,
                42.,
            ),
            2,
            color.gamma_multiply(glow),
        );
    }
}
pub(super) fn allowed(cat: &Category, ch: &Channel) -> bool {
    match cat.kind.as_str() {
        "managed" => false,
        "direct_messages" => matches!(ch.kind.as_str(), "D" | "G"),
        "channels" => matches!(ch.kind.as_str(), "O" | "P"),
        "custom" | "favorites" => true,
        _ => false,
    }
}
pub(super) fn category_title(l: Lang, c: &Category) -> String {
    match c.kind.as_str() {
        "channels" => l.t("Каналы", "Channels").into(),
        "favorites" => l.t("Избранное", "Favorites").into(),
        "direct_messages" => l.t("Личные сообщения", "Direct messages").into(),
        _ => c.display_name.clone(),
    }
}
pub(super) fn unread(c: &crate::controller::Chat, ch: &Channel) -> bool {
    c.unread_count(ch) > 0
}

#[test]
fn beta21_divider_gesture(){
    let ctx=Context::default();
    let mut width=292.;
    let mut folded=false;
    let mut frame=|x:f32,pressed:Option<bool>|{
        let pos=pos2(x,200.);
        let mut events=vec![Event::PointerMoved(pos)];
        if let Some(pressed)=pressed{events.push(Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE});}
        let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,1100.,640.)),events,..Default::default()},|ctx|{
            let side=if folded{SidePanel::left("test").exact_width(66.).frame(Frame::NONE)}else{list_panel("test",width,1100.,false)};
            side.resizable(false).show(ctx,|ui|list_handle(ui,&mut width,&mut folded,1100.));
        });
        folded
    };
    frame(290.,None);frame(290.,Some(true));frame(315.,None);
    assert!(!frame(450.,None));assert!(!frame(910.,None));assert!(!frame(910.,Some(false)));
    frame(394.,None);frame(394.,Some(true));
    assert!(!frame(251.,None));assert!(frame(142.,None));assert!(frame(142.,Some(false)));
    frame(64.,None);frame(64.,Some(true));frame(100.,None);
    assert!(!frame(242.,None));assert!(!frame(242.,Some(false)));
}
#[test]
fn stable_divider() {
    for zoom in [1., 1.25, 1.5, 2.] {
        for classic in [false, true] {
            let ctx = Context::default();
            let mut last_width = None;
            let mut width = 0.;
            let expected = if classic { 272. } else { 292. };
            for i in 0..28 {
                let x = expected - 1. - (i % 7) as f32;
                let mut input = RawInput {
                    screen_rect: Some(place(0., 0., 1100., 640.)),
                    events: vec![Event::PointerMoved(pos2(x, 50. + 18. * i as f32))],
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(zoom);
                let out = ctx.run(input, |ctx| {
                    let panel = list_panel("test_list", width, 1100., classic)
                        .show_separator_line(false)
                        .resizable(false)
                        .show(ctx, |ui| {
                            divider(ui, &mut width, 1100., classic);
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show_rows(ui, 46., 80, |ui, range| {
                                    for n in range {
                                        let (_, r) =
                                            ui.allocate_space(vec2(ui.available_width(), 46.));
                                        ui.interact(r, ui.id().with(n), Sense::click_and_drag());
                                    }
                                });
                        });
                    assert!(
                        (panel.response.rect.width() - expected).abs() < 0.1,
                        "{zoom} {classic} {i} {:?} expected {expected}",
                        panel.response.rect
                    );
                    let pixels = panel.response.rect.width() * zoom;
                    assert_eq!(*last_width.get_or_insert(pixels), pixels);
                    CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                });
                if i >= 2 {
                    assert_eq!(
                        out.platform_output.cursor_icon,
                        CursorIcon::ResizeHorizontal,
                        "scale {zoom}, classic {classic}, frame {i}"
                    );
                }
                assert_eq!(width, 0.);
            }
        }
    }
}

pub(super) fn channel_url(c:&crate::controller::Chat,ch:&Channel,base:&str)->Option<String>{
    if !matches!(ch.kind.as_str(),"O"|"P") || ch.delete_at!=0 || !rich::safe(base){return None}
    let team_id=if ch.team_id.is_empty(){&c.team}else{&ch.team_id};
    let team=&c.teams.iter().find(|t| t.id==*team_id)?.name;
    if [team,&ch.name].iter().any(|s|s.is_empty() || matches!(s.as_str(),"."|"..") ||
        !s.chars().all(|v|v.is_alphanumeric() || matches!(v,'-'|'_'|'.'))){return None}
    let mut url=url::Url::parse(base).ok()?;
    url.set_query(None);url.set_fragment(None);
    url.path_segments_mut().ok()?.pop_if_empty().extend([team.as_str(),"channels",&ch.name]);
    Some(url.into())
}
pub(super) fn leave_menu(
    ui: &mut Ui,
    c: &crate::controller::Chat,
    ch: &Channel,
    l: Lang,
    base:Option<&str>,
) -> Option<Command> {
    let t = |a, b| l.t(a, b);
    ui.set_width(
        ui.available_width()
            .max(234.)
            .min((ui.ctx().content_rect().width() - 28.).max(156.)),
    );
    if let Some(link)=base.and_then(|b|channel_url(c,ch,b)) {
        let copy=kit::command(ui,"link",t("Скопировать ссылку на канал","Copy channel link"),false,false);
        if cfg!(test){ui.ctx().data_mut(|d|d.insert_temp(Id::new("qa_channel_copy"),copy.rect));}
        if copy.clicked(){ ui.ctx().copy_text(link); ui.close(); }
    }
    choices::notifications(ui, c, ch, l, true);
    if matches!(ch.kind.as_str(), "G" | "D") {
        let peer = ch.peer(&c.me.id);
        if kit::command(
            ui,
            "eye-off",
            t("Скрыть из списка", "Hide from list"),
            false,
            false,
        )
        .on_hover_text(t(
            "Новое сообщение может вернуть чат в список",
            "A new post can bring this conversation back",
        ))
        .clicked()
        {
            ui.close();
            return Some(Command::Preference(
                if peer.is_some() {
                    "direct_channel_show"
                } else {
                    "group_channel_show"
                }
                .into(),
                peer.unwrap_or(&ch.id).to_owned(),
                Some("false".into()),
            ));
        }
    } // The standard channel membership endpoint rejects direct and group conversations.
    if matches!(ch.kind.as_str(), "P" | "O") {
        if ch.name == "town-square" && !c.me.roles.split_whitespace().any(|r| r == "system_guest") {
            ui.add_enabled(false, button(t("Выйти из канала", "Leave channel")));
            ui.label(small(t(
                "Обязательный канал команды",
                "Required team channel",
            )));
            return None;
        }
        ui.separator();
        let label = t("Выйти из канала", "Leave channel");
        let exit = kit::command(ui, "log-out", label, true, false);
        #[cfg(feature = "lab")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("qa_exit"), exit.rect));
        if exit.clicked() {
            choices::leave(ui, c, ch)
        }
    }
    None
}

#[test]
fn team22_switch_from_sidebar(){
    for width in [820.,1350.] {
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        a.state.api=Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        a.dock.cfg.classic_nav=false;
        let c=&mut a.state.chat;
        c.me.id="u".repeat(26);
        c.dm_scope="fixture".into();
        c.team="a".repeat(26);
        c.teams=["a","b"].into_iter().map(|k|Team{id:k.repeat(26),name:k.into(),display_name:format!("Space-{k}")}).collect();
        c.current="p".repeat(26);
        c.channels.push(Channel{id:c.current.clone(),team_id:c.team.clone(),kind:"O".into(),display_name:"Проект".into(),..Default::default()});
        c.members.insert(c.current.clone(),Membership::default());
        c.panel=Panel::Thread("p".repeat(26));
        let frame=|a:&mut App,pointer:Option<(Pos2,bool)>|{
            let mut raw=RawInput{screen_rect:Some(place(0.,0.,width,710.)),..Default::default()};
            if let Some((pos,pressed))=pointer {
                raw.events=vec![Event::PointerMoved(pos),Event::PointerButton{pos,pressed,button:PointerButton::Primary,modifiers:Modifiers::NONE}];
            }
            ctx.run(raw,|ctx|a.workspace(ctx))
        };
        for (i, space) in ["b","a","b","a","b","a"].into_iter().enumerate(){
            let old=a.state.chat.team.clone();
            for _ in 0..3{frame(&mut a,None);}
            let pos=ctx.data(|m|m.get_temp::<Rect>(Id::new("qa_teams"))).unwrap().center();
            for pressed in [true,false]{frame(&mut a,Some((pos,pressed)));}
            for _ in 0..3{frame(&mut a,None);}
            let out=frame(&mut a,None);
            let pos=out.shapes.iter().find_map(|s|match &s.shape{
               Shape::Text(t) if t.galley.text()==format!("Space-{space}")=>Some(t.pos+t.galley.size()*0.5),
               _=>None,
            }).expect("team popup");
            for pressed in [true,false]{frame(&mut a,Some((pos,pressed)));}
            for _ in 0..3{frame(&mut a,None);}
            assert_eq!(a.state.chat.team,space.repeat(26));
            assert!(a.state.chat.current.is_empty() && matches!(a.state.chat.panel,Panel::Closed));
            a.state.fixture_team(old,100);
            assert!(a.state.chat.channels.is_empty());
            a.state.fixture_team(space.repeat(26),[43,1,0][i%3]);
            for _ in 0..3{frame(&mut a,None);}
            if i%3==2{assert!(a.state.chat.current.is_empty());}else{
                assert_eq!(a.state.chat.active().unwrap().team_id,a.state.chat.team);
            }
        }
    }
}

fn retry_status(lang: Lang, error: Error, seconds: u64) -> String {
    if let Error::Certificate(issue) = error {
        let (reason, help) = lang.certificate_message(issue, false);
        return format!("TLS · {reason} · {} {seconds} {}. {help}", lang.t("Повтор через", "Retry in"), lang.t("с", "s"));
    }
    format!("{} {seconds} {} · {}", lang.t("Повтор через", "Retry in"), lang.t("с", "s"), lang.error(error))
}

#[test]
fn narrow_offline_header_keeps_the_countdown_first() {
    let tls = retry_status(Lang(false), Error::Certificate(matterflow::api::CertificateIssue::Blocked), 12);
    assert!(tls.starts_with("TLS · Сертификат отозван"));
    let ru = retry_status(Lang(false), Error::Network, 12);
    assert!(ru.starts_with("Повтор через 12 с"));
    assert!(ru.ends_with(&Lang(false).error(Error::Network)));
    assert!(retry_status(Lang(true), Error::Timeout, 8).starts_with("Retry in 8 s"));
}
