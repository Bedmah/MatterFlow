use super::*;
pub(super) fn open_channel(s: &mut Controller, team: &str, ctx: &Context) {
    let Some(api) = s.api.as_ref() else { return };
    let url = format!("{}/{team}/channels/matterflow", api.base);
    if s.chat
        .channels
        .iter()
        .any(|c| c.name == "matterflow" && c.team_id == s.chat.team)
    {
        s.open_link(url)
    } else {
        // Only a user click can enter the normal server join flow.
        ctx.open_url(OpenUrl::new_tab(url))
    }
}
pub(super) fn developer(ui: &mut Ui, l: Lang) -> Response {
    let (r, b) = kit::line(ui, 48.);
    let at = r.left_center();
    settings::telegram(ui, at + vec2(19., 0.));
    truncated(
        ui,
        at + vec2(46., -9.),
        l.t("Разработчик", "Developer"),
        font(15.),
        txt_color(),
        r.width() - 72.,
    );
    truncated(
        ui,
        at + vec2(46., 10.),
        "Telegram · @bebmah",
        font(13.),
        acc_color(),
        r.width() - 60.,
    );
    mark(
        ui,
        r.right_center() - vec2(13., 0.),
        "external-link",
        15.,
        dim_color(),
    );
    if b.clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(settings::SUPPORT_URL));
        ui.close()
    }
    b.on_hover_text(settings::SUPPORT_URL)
}
pub(super) fn support(ui: &mut Ui, l: Lang) -> bool {
    kit::section(ui, l.t("Поддержка MatterFlow", "MatterFlow support"));
    let open = kit::row(
        ui,
        "messages-square",
        l.t("Обсудить в канале", "Community channel"),
        "~matterflow",
    )
    .clicked();
    if open {
        ui.close()
    }
    developer(ui, l);
    open
}
impl App {
    pub(super) fn channel_invite(&mut self, ctx: &Context) {
        let s = &self.state;
        let Some(team) = self.wall.community(s) else {
            return;
        };
        if self.initial_choices()
            || s.chat.teams.is_empty()
            || s.chat.team.is_empty()
            || self.desktop.hidden
            || !ctx.input(|i| i.focused)
            || !matches!(s.chat.panel, Panel::Closed)
            || s.chat.desk.page != Shelf::Chat
            || self.uploads.editing()
            || s.chat.extra.viewer.is_some()
            || s.chat.navigator.group.is_some()
            || self.nav.modal()
            || s.chat.extra.picker.is_some()
            || Popup::is_any_open(ctx)
            || ctx.memory(|m| {
                m.top_modal_layer()
                    .is_some_and(|v| v.id != Id::new("channel-invite"))
            })
        {
            return;
        }
        let key = &s.chat.dm_scope;
        let stamp = format!(
            "{}-{}",
            env!("CARGO_PKG_VERSION"),
            self.dock.cfg.setup_stamp
        );
        if self.dock.cfg.channel_notice.get(key) == Some(&stamp) {
            return;
        }
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let mut open = false;
        let mut close = false;
        let mut decline = false;
        let modal=kit::modal("channel-invite").show(ctx,|ui|{
            kit::sheet(ctx,ui,370.);
            close=kit::heading(ui,l,t("Сообщество MatterFlow","MatterFlow community"),false).1;
            ui.add_space(6.);
            ui.label(t("В канале ~matterflow можно обсудить обновления, предложить улучшения и сообщить об ошибке.","Discuss updates, suggest improvements and report bugs in ~matterflow."));
            ui.add_space(10.);
            open=ui.add_sized([ui.available_width(),38.],primary(t("Открыть канал","Open channel"))).clicked();
            if self.wall.offer_default(s, &self.dock.cfg, self.light) {
                decline = ui.add_sized([ui.available_width(),32.],button(t("Вернуть стандартный фон","Use standard background"))).clicked();
                close |= decline;
                ui.label(small(t("Фон можно сменить в настройках внешнего вида.","Change the background later in Appearance.")));
            }
            close|=ui.add_sized([ui.available_width(),32.],button(t("Закрыть","Dismiss"))).clicked();
            ui.label(small(t("Ссылка останется в меню поддержки.","You can find this link in Support.")));
        });
        if close || open || modal.should_close() {
            if decline {
                self.wall.decline_default(s, &mut self.dock.cfg);
            }
            self.dock.cfg.channel_notice.insert(key.clone(), stamp);
            self.desktop.persist(&self.dock.cfg);
            if open {
                self.focus = false;
                let team = team.to_owned();
                open_channel(&mut self.state, &team, ctx)
            }
        }
    }
}
#[test]
fn telegram_menu_click_only() {
    for width in [220., 310.] {
        let ctx = Context::default();
        let mut pos = Pos2::ZERO;
        for i in 0..3 {
            let events = if i == 0 {
                vec![]
            } else {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: i == 1,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            let out = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(width);
                        pos = developer(ui, Lang(false)).rect.center();
                    });
                },
            );
            assert!(out.shapes.iter().any(
                |s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Telegram · @bebmah")
            ));
            let count = out
                .platform_output
                .commands
                .iter()
                .filter(
                    |cmd| matches!(cmd,OutputCommand::OpenUrl(u) if u.url==settings::SUPPORT_URL),
                )
                .count();
            assert_eq!(count, usize::from(i == 2));
        }
    }
}
