use super::*;
use crate::controller::meeting::Stage;
use matterflow::api::ktalk;
use url::Url;

pub(super) const HEIGHT: f32 = 84.;
fn clean(s: &str) -> String {
    s.chars()
        .take(180)
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn topic(p: &Post, l: Lang) -> String {
    let v = &p.props;
    let name = clean(v["meeting_topic"].as_str().unwrap_or_default());
    let personal = v["meeting_personal"] == true || v["meeting_personal"] == "true";
    // The sender is already identified by the containing message.
    if name.eq_ignore_ascii_case("personal meeting")
        || name.to_ascii_lowercase().ends_with(" personal meeting")
        || (personal && name.is_empty())
    {
        l.t("Личная встреча", "Personal meeting").into()
    } else if name.is_empty() {
        l.t("Видеовстреча", "Video meeting").into()
    } else {
        name
    }
}

pub(super) fn card(ui: &mut Ui, p: &Post, l: Lang) {
    let t = |a, b| l.t(a, b);
    let width = ui.available_width().min(368.).max(1.);
    let (r, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let link = p.props["meeting_link"].as_str().and_then(ktalk::link);
    let name = topic(p, l);
    let x = r.left() + 2.;
    let y = r.top();
    let cap = (width - 4.).max(1.);
    let offset = if cap >= 132. {
        mark(ui, pos2(x + 16., y + 21.), "ktalk", 32., Color32::WHITE);
        42.
    } else {
        0.
    };
    truncated(
        ui,
        pos2(x + offset, y + 12.),
        t("Контур.Толк", "Kontur Talk"),
        semibold(13.),
        acc_color(),
        cap - offset,
    );
    let title = truncated_rect(
        ui,
        pos2(x + offset, y + 31.),
        &name,
        semibold(15.),
        txt_color(),
        cap - offset,
    );
    if title.width() >= cap - offset - 4. {
        ui.interact(title, ui.id().with("meeting-title"), Sense::hover())
            .on_hover_text(&name);
    }
    if let Some(link) = link {
        let copy = width >= 145.;
        let join = place(x, y + 48., (cap - if copy { 39. } else { 0. }).max(1.), 32.);
        let b = ui.put(
            join,
            primary(if cap >= 184. {
                t("Присоединиться", "Join meeting")
            } else {
                t("Войти", "Join")
            })
            .truncate(),
        );
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("qa_join_ktalk"), b.rect));
        if b.on_hover_text(link.as_str()).clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(link.to_string()));
        }
        if copy {
            let at = pos2(r.right() - 18., y + 64.);
            let key = ui.id().with(("meeting-copy", &p.id));
            let btn = ui
                .interact(
                    Rect::from_center_size(at, Vec2::splat(32.)),
                    key,
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::new("qa_copy_ktalk"), btn.rect));
            let now = ui.input(|i| i.time);
            if btn.clicked() {
                ui.ctx().copy_text(link.to_string());
                ui.data_mut(|d| d.insert_temp(key, now + 1.4));
                ui.ctx().request_repaint_after(Duration::from_millis(1420))
            }
            let done = ui.data(|d| d.get_temp::<f64>(key).unwrap_or_default() > now);
            if btn.hovered() {
                ui.painter().rect_filled(btn.rect, 8, field_color());
            }
            mark(
                ui,
                at,
                if done { "copy-check" } else { "copy" },
                17.,
                acc_color(),
            );
            btn.on_hover_text(if done {
                t("Скопировано", "Copied")
            } else {
                t("Копировать ссылку", "Copy link")
            });
        }
    } else {
        truncated(
            ui,
            pos2(x, y + 64.),
            t("Ссылка недоступна", "Link unavailable"),
            font(13.),
            dim_color(),
            cap,
        );
    }
}

// Only a direct response to the user's own call can open a tab automatically.
// Unexpected hosts and uncorrelated socket links require another explicit click.
fn expected(base: &str, meeting: &Url) -> bool {
    let Ok(mm) = Url::parse(base) else {
        return false;
    };
    if mm.scheme() != "https" || meeting.port().is_some() {
        return false;
    }
    let Some((_, suffix)) = mm.domain().and_then(|d| d.split_once('.')) else {
        return false;
    };
    suffix.contains('.') && meeting.domain().and_then(|d| d.strip_prefix("talk.")) == Some(suffix)
}

pub(super) fn dialog(ctx: &Context, s: &mut Controller, l: Lang, detached: bool) {
    let Some(mut m) = s.chat.extra.meeting.take() else {
        return;
    };
    if !s.meeting_valid(&m) {
        return;
    }
    if detached != (!m.root.is_empty() && s.chat.thread_ui.detached) {
        s.chat.extra.meeting = Some(m);
        return;
    }
    let t = |a, b| l.t(a, b);
    if let Stage::Created(Some(url)) = &m.stage
        && m.started.elapsed() < Duration::from_secs(22)
        && ctx.input(|i| i.focused && i.viewport().minimized != Some(true))
        && s.api.as_ref().is_some_and(|api| expected(&api.base, url))
        && !s.isolated
    {
        ctx.open_url(OpenUrl::new_tab(url.to_string()));
        return;
    }
    let mut close = false;
    let mut start = false;
    let modal = kit::modal("ktalk-start").show(ctx, |ui| {
        kit::sheet(ctx,ui,370.);
        close=kit::heading(ui,l,t("Встреча в Толке","Kontur Talk meeting"),false).1;
        let name=s.chat.channels.iter().find(|ch|ch.id==m.channel).map(|ch|ch.title(&s.chat.me.id,&s.chat.users)).unwrap_or_default();
        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),54.),Sense::hover());
        ui.painter().rect_filled(r,10,field_color());
        mark(ui,r.left_center()+vec2(25.,0.),"ktalk",30.,Color32::WHITE);
        truncated(ui,r.min+vec2(48.,17.),&name,semibold(15.),txt_color(),r.width()-58.);
        truncated(ui,r.min+vec2(48.,36.),if m.root.is_empty(){t("Ссылка появится в чате","Link will appear in chat")}else{t("Ссылка появится в обсуждении","Link will appear in this thread")},font(13.),dim_color(),r.width()-58.);
        ui.add_space(9.);
        match &m.stage {
            Stage::Confirm=>{
                let direct=s.chat.channels.iter().any(|ch|ch.id==m.channel && ch.kind=="D");
                let label=if direct{t("Позвонить собеседнику","Call the other person")}else{t("Позвонить участникам","Call participants")};
                let choice=ui.scope(|ui|{
                    ui.spacing_mut().icon_width=18.;
                    ui.spacing_mut().icon_width_inner=12.;
                    ui.spacing_mut().icon_spacing=9.;
                    let w=&mut ui.visuals_mut().widgets;
                    for v in [&mut w.inactive,&mut w.hovered,&mut w.active] {
                        v.corner_radius=CornerRadius::same(5);
                        v.bg_stroke=Stroke::new(1.4_f32, if m.sound {button_color()} else {dim_color()});
                        v.bg_fill=if m.sound {button_color()}else{field_color()};
                        v.fg_stroke=Stroke::new(2_f32,Color32::WHITE);
                    }
                    ui.add(Checkbox::new(&mut m.sound,RichText::new(label).size(15.).color(txt_color()))).on_hover_cursor(CursorIcon::PointingHand)
                }).inner;
                qa_rect(ui,s,"qa_ktalk_sound",choice.rect);
                let help=if m.sound{
                    if direct {t("Собеседник получит входящий вызов.","The other person will receive an incoming call.")}
                    else{t("Вызов получат все участники чата.","Everyone in this chat will receive a call.")}
                }else{t("Только ссылка на встречу, без звонка.","Share the meeting link without ringing anyone.")};
                ui.add_space(1.);
                ui.horizontal_top(|ui|{ui.add_space(27.);ui.add(Label::new(small(help)).wrap());});
                ui.add_space(12.);
                ui.allocate_ui_with_layout(vec2(ui.available_width(),36.), Layout::right_to_left(Align::Center),|ui|{
                    let w=(ui.available_width()-90.).clamp(94.,158.);
                    let b=ui.add_sized(vec2(w,36.),primary(if m.sound{t("Позвонить","Call")}else{t("Начать встречу","Start meeting")}).truncate());
                    qa_rect(ui,s,"qa_ktalk_start",b.rect);
                    start=b.clicked();
                    if ui.add_sized(vec2(82.,36.),button(t("Отмена","Cancel"))).clicked(){close=true;}
                });
            }
            Stage::Pending=>{ui.horizontal(|ui|{ui.spinner();ui.label(t("Создаём встречу…","Creating meeting…"));});ui.label(small(t("Закрытие окна не отменит запрос.","Closing this dialog will not cancel the request.")));}
            Stage::Failed(err)=>{
                let text=match err{
                    Error::Forbidden=>t("Нет прав на создание встречи в этом чате.","You cannot start a meeting here.").to_owned(),
                    Error::Missing=>t("Плагин Толка недоступен на сервере.","Talk plugin unavailable.").to_owned(),
                    e if e.uncertain()||*e==Error::Address=>t("Не удалось подтвердить результат. Проверьте чат перед повторным вызовом.","Cannot confirm the result. Check the chat before calling again.").to_owned(),
                    _=>l.error(*err)
                };
                ui.label(RichText::new(text).color(bad_color()));
            }
            Stage::Created(url)=>{
                if let Some(link)=url.as_ref().or(m.candidate.as_ref()) {
                    if url.is_none(){ui.label(small(t("Сервер прислал ссылку без подтверждения комнаты. Сверьте её с карточкой в чате.","Check this link against the meeting card in the chat.")));}
                    // Keep the destination and both actions visible while inspecting long URLs.
                    let origin = link.origin().ascii_serialization();
                    let host = ui.add(Label::new(title(&origin, 15.)).truncate()).on_hover_text(&origin);
                    let url_height = (ui.available_height() - 42.).clamp(46., 220.);
                    let body = ScrollArea::vertical()
                        .id_salt(("meeting-url", link.as_str()))
                        .auto_shrink([false, true])
                        .max_height(url_height)
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 10.).max(60.));
                            ui.add(Label::new(link.as_str()).wrap().selectable(true));
                        });
                    let open = ui.add(primary(t("Открыть в браузере", "Open in browser")));
                    qa_rect(ui, s, "qa_ktalk_origin", host.rect);
                    qa_rect(ui, s, "qa_ktalk_url", body.inner_rect);
                    qa_rect(ui, s, "qa_ktalk_open", open.rect);
                    if open.clicked() {
                        ctx.open_url(OpenUrl::new_tab(link.to_string()));
                        close = true;
                    }
                }else{ui.label(t("Запрос принят. Присоединитесь по карточке встречи в чате.","Request accepted. Join from the meeting card in chat."));}
            }
        }
    });
    if !close && !modal.should_close() {
        s.chat.extra.meeting = Some(m);
        if start {
            s.start_meeting();
        }
    }
}
#[test]
fn ktalk_auto_open_scope() {
    let base = "https://chat.example.org/mm";
    for (url, auto) in [
        ("https://talk.example.org/1", true),
        ("https://talk.example.org.evil.example/1", false),
        ("https://meet.example.org/1", false),
        ("https://talk.example.org:8150/1", false),
    ] {
        assert_eq!(expected(base, &ktalk::link(url).unwrap()), auto);
    }
}
