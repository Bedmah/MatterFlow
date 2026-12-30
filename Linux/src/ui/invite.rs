use super::*;

impl App {
    pub(super) fn invite_sheet(&mut self, ctx: &Context) {
        let s = &mut self.state;
        let pending = s.running("invite-search");
        let saving = s.running("invite-add");
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let c = &mut s.chat;
        let Some(ch) = c
            .active()
            .filter(|ch| matches!(ch.kind.as_str(), "O" | "P") && matches!(c.panel, Panel::Info))
        else {
            s.close_invite();
            return;
        };
        let name = ch.title(&c.me.id, &c.users);
        let Some(p) = &mut c.extra.invite else { return };
        let (mut close, mut search, mut submit) = (false, false, false);
        let modal = kit::modal("add-channel-members").show(ctx, |ui| {
            kit::sheet(ctx, ui, 416.);
            ui.add_enabled_ui(!saving, |ui| {
                close = kit::heading(ui, l, t("Добавить людей", "Add people"), false).1;
                ui.add(Label::new(small(&name)).truncate())
                    .on_hover_text(&name);
                ui.add_space(4.);
                let input = kit::search(ui, &mut p.query, t("Имя или логин", "Name or username"));
                if ctx.memory(|m| m.focused().is_none()) {
                    input.request_focus()
                }
                search = input.changed();
                if let Some(err) = p.error {
                    if p.added > 0 {
                        ui.label(small(format!(
                            "{} {}",
                            t("Уже добавлено", "Already added"),
                            p.added
                        )));
                    }
                    ui.colored_label(bad_color(), l.error(err));
                    if p.selected.is_empty() && ui.button(t("Повторить", "Retry")).clicked()
                    {
                        search = true;
                    }
                } else if pending || search {
                    ui.label(small(t("Поиск в команде…", "Searching team…")));
                } else if p.query.trim().is_empty() {
                    ui.label(small(t(
                        "Найдите коллег в этой команде",
                        "Find people in this team",
                    )));
                } else if p.hits.is_empty() {
                    ui.label(small(t(
                        "Новых участников не найдено",
                        "No new members found",
                    )));
                }
                let mut toggle = None;
                ScrollArea::vertical()
                    .id_salt(("invite", &c.current))
                    .max_height((ctx.content_rect().height() - 295.).clamp(64., 330.))
                    .show(ui, |ui| {
                        for u in p.selected.iter().chain(
                            p.hits
                                .iter()
                                .filter(|u| !p.selected.iter().any(|v| v.id == u.id) && !search),
                        ) {
                            let selected = p.selected.iter().any(|v| v.id == u.id);
                            let (r, button) = kit::line(ui, 48.);
                            if selected {
                                ui.painter()
                                    .rect_filled(r, 9, acc_color().gamma_multiply(0.13));
                            }
                            let at = r.left_center() + vec2(23., 0.);
                            self.media.face(ui, at, 17., u, None);
                            truncated(
                                ui,
                                at + vec2(26., -9.),
                                &u.title(),
                                semibold(14.),
                                txt_color(),
                                r.width() - 85.,
                            );
                            truncated(
                                ui,
                                at + vec2(26., 10.),
                                &format!("@{}", u.username),
                                font(13.),
                                dim_color(),
                                r.width() - 85.,
                            );
                            mark(
                                ui,
                                r.right_center() - vec2(17., 0.),
                                if selected { "check" } else { "plus" },
                                17.,
                                if selected { acc_color() } else { dim_color() },
                            );
                            if button.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                toggle = Some((u.clone(), selected))
                            }
                        }
                    });
                if let Some((u, selected)) = toggle {
                    if selected {
                        p.selected.retain(|v| v.id != u.id)
                    } else {
                        p.selected.push(u)
                    }
                }
                ui.separator();
                let label = if saving {
                    t("Добавление…", "Adding…").to_owned()
                } else if p.selected.is_empty() {
                    t("Добавить", "Add").to_owned()
                } else {
                    format!("{} · {}", t("Добавить", "Add"), p.selected.len())
                };
                submit = ui
                    .add_enabled(!p.selected.is_empty(), primary(&label))
                    .clicked();
            });
        });
        if saving {
            return;
        }
        if close || modal.should_close() {
            s.close_invite()
        } else if submit {
            s.add_selected()
        } else if search {
            s.invite_query()
        }
    }
}

#[test]
fn channel21_panel_to_multiselect() {
    fn find(shape: &Shape, label: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text().contains(label) => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            Shape::Vec(group) => group.iter().find_map(|s| find(s, label)),
            _ => None,
        }
    }
    for (width, kind, light) in [(760., "P", true), (1380., "O", false)] {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        palette(&ctx, light);
        let c = &mut app.state.chat;
        c.current = "a".repeat(26);
        c.me.id = "self".into();
        c.panel = Panel::Info;
        c.channels.push(Channel {
            id: c.current.clone(),
            kind: kind.into(),
            display_name: "Проект".into(),
            purpose: "Канал [проекта](https://example.test/one)".into(),
            header: "[Описание](https://example.test/two)".into(),
            ..Default::default()
        });
        let frame = |app: &mut App, pointer: Option<(Pos2, bool)>| {
            let mut raw = RawInput {
                screen_rect: Some(place(0., 0., width, 710.)),
                ..Default::default()
            };
            if let Some((pos, pressed)) = pointer {
                raw.events = vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ];
            }
            ctx.run(raw, |ctx| {
                app.workspace(ctx);
                if app.state.chat.extra.invite.is_some() {
                    app.invite_sheet(ctx)
                }
            })
        };
        let locate = |app: &mut App, label: &str| {
            for _ in 0..3 {
                frame(app, None);
            }
            let out = frame(app, None);
            out.shapes
                .iter()
                .find_map(|s| find(&s.shape, label))
                .unwrap_or_else(|| panic!("{label} at {width}"))
        };
        let click = |app: &mut App, label: &str| {
            let pos = locate(app, label);
            for pressed in [true, false] {
                frame(app, Some((pos, pressed)));
            }
        };
        assert!(locate(&mut app, "Канал проекта").y < locate(&mut app, "Описание").y);
        click(&mut app, "Добавить людей");
        let p = app.state.chat.extra.invite.as_mut().expect("dialog");
        p.query = "test".into();
        for name in ["test-one", "test-two"] {
            p.hits.push(User {
                id: name.into(),
                username: name.into(),
                ..Default::default()
            })
        }
        click(&mut app, "@test-one");
        click(&mut app, "@test-two");
        assert_eq!(
            app.state.chat.extra.invite.as_ref().unwrap().selected.len(),
            2
        );
        assert!(locate(&mut app, "Добавить · 2").y < 710.);
        click(&mut app, "@test-one");
        assert_eq!(
            app.state.chat.extra.invite.as_ref().unwrap().selected[0].username,
            "test-two"
        );
        assert!(!app.state.running("invite-add"));
    }
}
