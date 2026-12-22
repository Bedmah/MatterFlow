use super::*;
use api::{Issue, Match};
use std::collections::{BTreeSet, HashMap};
pub(super) fn fields_ui(ui: &mut Ui, d: &mut Draft, l: Lang) {
    let t = |a, b| l.t(a, b);
    use api::LinkMode::*;
    let before = (d.cfg.links, d.cfg.custom_reporter, d.cfg.custom_users);
    if d.cfg.links == Both && d.cfg.field == "-" && d.cfg.projects.is_empty() {
        d.cfg.links = Reporter;
    }
    ui.horizontal_wrapped(|ui| {
        for (mode, caption) in [
            (Both, t("Автор + User", "Reporter + User")),
            (Reporter, t("Только автор", "Reporter only")),
            (Users, t("Только User", "User only")),
            (Custom, t("Собственная настройка", "Custom")),
        ] {
            if ui
                .selectable_value(&mut d.cfg.links, mode, caption)
                .clicked()
                && mode != Reporter
                && d.cfg.field == "-"
            {
                d.cfg.field.clear()
            }
        }
    });
    let text = match d.cfg.links {
        Both => t(
            "Автор (reporter) и все сотрудники из поля User. Один сотрудник показывается один раз.",
            "Reporter and everyone in User. Each person appears once.",
        ),
        Reporter => t(
            "Только создатель заявки из поля reporter. Поле User не учитывается.",
            "Only the reporter. User is ignored.",
        ),
        Users => t(
            "Только сотрудники из поля User. При пустом или недоступном поле связь не создаётся.",
            "Only people in User. No link if the field is empty or unavailable.",
        ),
        Custom => t(
            "Выберите источники для папки, значков и профилей. Для разных проектов можно выбрать разные поля.",
            "Choose sources for the folder, badges and profiles. Fields can vary by project.",
        ),
    };
    ui.label(small(text));
    if d.cfg.links == Custom {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut d.cfg.custom_reporter,
                t("Автор (reporter)", "Reporter"),
            );
            ui.checkbox(
                &mut d.cfg.custom_users,
                t("Сотрудники (User)", "People (User)"),
            );
        });
        if !d.cfg.custom_reporter && !d.cfg.custom_users {
            ui.label(small(t(
                "Список заявок доступен без привязки к чатам.",
                "Issues remain available without chat links.",
            )));
        }
    }
    if before != (d.cfg.links, d.cfg.custom_reporter, d.cfg.custom_users) {
        d.report = None;
    }
    if d.cfg.use_users() {
        ui.add_space(4.);
        ui.label(small(t(
            "User · дополнительное поле Jira",
            "User · Jira custom field",
        )));
        let old = d.cfg.field.clone();
        let fmt = |f: &Field| format!("{}  ·  {}  ·  {}", f.name, f.id, f.kind);
        let current = match d.cfg.field.as_str() {
            "" => t("Автоматически · User", "Automatic · User").to_owned(),
            "-" => t("Только автор", "Reporter only").to_owned(),
            id => d
                .fields
                .iter()
                .find(|f| f.id == id)
                .map(fmt)
                .unwrap_or_else(|| id.to_owned()),
        };
        ComboBox::from_id_salt("fields")
            .width(ui.available_width())
            .truncate()
            .selected_text(current)
            .show_ui(ui, |ui| {
                ui.set_max_width(ui.available_width().min(660.));
                kit::search(
                    ui,
                    &mut d.field_query,
                    t("Название, ID или тип", "Name, ID or type"),
                );
                ui.selectable_value(
                    &mut d.cfg.field,
                    String::new(),
                    t("Автоматически · User", "Automatic · User"),
                );
                let term = d.field_query.to_lowercase();
                for f in &d.fields {
                    let label = fmt(f);
                    if label.to_lowercase().contains(&term) {
                        ui.add_enabled_ui(f.picker(), |ui| {
                            ui.selectable_value(&mut d.cfg.field, f.id.clone(), label);
                        });
                    }
                }
            });
        if old != d.cfg.field {
            d.report = None;
        }
        ui.collapsing(t("Указать ID или настроить проекты","Set field ID or project overrides"),|ui|{
 ui.label(small(t("Оставьте проект пустым для общего правила. Для проекта можно указать «-», чтобы отключить User.","Leave project empty for the default. Use - to exclude User.")));
 ui.horizontal_wrapped(|ui|{
 ui.add(TextEdit::singleline(&mut d.project).hint_text(t("Ключ проекта","Project key")).desired_width(135.));
 ui.add(TextEdit::singleline(&mut d.custom).hint_text("customfield_…").desired_width(170.));
 let project=d.project.trim().to_ascii_uppercase();
 let id=if !project.is_empty()&&d.custom.trim()=="-"{Some("-".to_owned())}else{api::field_id(&d.custom)};
 if ui.add_enabled(id.is_some()&&(project.is_empty()||api::issue_key(&format!("{project}-1"))),button(t("Применить","Apply"))).clicked(){
 let id=id.unwrap();if project.is_empty(){d.cfg.field=id}else{d.cfg.projects.insert(project,id);}
 d.report=None;d.custom.clear();d.project.clear();
 }
 });
 d.cfg.projects.retain(|name,id|ui.horizontal_wrapped(|ui|{
 ui.label(title(name,14.));ui.label(id.as_str());
 if tool(ui,"x",t("Убрать","Remove"),26.).clicked(){d.report=None;false}else{true}
 }).inner);
 });
    }
    if let Some(
        [
            off,
            missing,
            ambiguous,
            empty,
            invalid,
            found,
            linked,
            people,
            count,
        ],
    ) = d.report
    {
        Frame::NONE.fill(field_color()).corner_radius(10).inner_margin(10).show(ui,|ui|{
            ui.label(title(&if l.0{format!("Active links · {linked} issues · {people} people")}else{format!("Активные связи   ·   заявок {linked}   ·   сотрудников {people}")},15.));
            ui.label(small(if l.0{format!("Checked {count} recent issues before matching Mattermost logins.")}else{format!("Проверено последних заявок: {count}. Наличие аккаунтов в Mattermost проверяется отдельно.")}));
            if d.cfg.use_users() && missing+ambiguous+invalid>0{ui.colored_label(acc_color(),t("Выберите поле User по ID выше или задайте отдельный ID для проекта.","Select a User field ID or set a project override."));}
        });
        if !d.cfg.use_users() {
            return;
        }
        ui.label(small(if l.0{format!("Recent issues · matched {found}, empty {empty}, unavailable {missing}, ambiguous {ambiguous}, invalid {invalid}, disabled {off}")}else{format!("Последние заявки · с сотрудниками {found}, пусто {empty}, нет поля {missing}, неоднозначно {ambiguous}, иной тип {invalid}, User отключён {off}")}));
    } else {
        ui.label(small(t(
            "«Проверить подключение» проверит поле на последних 50 заявках.",
            "Test connection checks this field on up to 50 recent issues.",
        )));
    }
}
pub(in crate::ui) fn state_color(i: &Issue) -> Color32 {
    if i.done {
        ok_color()
    } else if i.category == "indeterminate" {
        acc_color()
    } else {
        dim_color()
    }
}
fn priority_color(i: &Issue) -> Color32 {
    // Jira priority IDs and names are not ordered or standardised.
    match i.priority_tone.as_str() {
        "red" => bad_color(),
        "green" => ok_color(),
        "orange" => {
            if IS_LIGHT.get() {
                Color32::from_rgb(157, 82, 9)
            } else {
                Color32::from_rgb(248, 184, 99)
            }
        }
        _ => acc_color(),
    }
}
fn label(ui: &mut Ui, value: &str, col: Color32) {
    Frame::NONE
        .inner_margin(Margin::symmetric(8, 3))
        .corner_radius(7)
        .fill(col.gamma_multiply(0.10))
        .show(ui, |ui| {
            ui.add(Label::new(RichText::new(value).font(semibold(13.)).color(col)).truncate())
                .on_hover_text(value);
        });
}
impl Manager {
    pub(in crate::ui) fn for_user(&self, s: &Controller) -> Option<&Arc<Board>> {
        self.identity
            .as_ref()
            .filter(|(c, id)| self.visible() && *id == s.serial_session && matches(s, c))
            .map(|_| &self.board)
    }
    pub(in crate::ui) fn avatar_button(
        &self,
        ui: &mut Ui,
        s: &Controller,
        user: &User,
        center: Pos2,
        r: f32,
        l: Lang,
    ) {
        if self.no_badges{return}
        let rows = self.linked(s, &user.username);
        if rows.is_empty() {
            return;
        }
        let at = center - vec2(r * 0.68, r * 0.68);
        let rad = if r < 16. { 7. } else { 8.5 };
        let id = ui.id().with(("jira-avatar", &user.id, self.revision));
        let b = ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(2. * rad + 2.)),
                id,
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let k = motion::level(ui.ctx(), id.with("hover"), b.hovered(), false);
        ui.painter().circle_filled(at, rad + 1.6, surface_color());
        ui.painter().circle_filled(at, rad + k * 0.6, acc_color());
        let a = rad * 0.71;
        ui.painter().add(Shape::convex_polygon(
            [vec2(0., -a), vec2(a, 0.), vec2(0., a), vec2(-a, 0.)]
                .map(|p| at + p)
                .to_vec(),
            surface_color(),
            Stroke::NONE,
        ));
        ui.painter().circle_filled(at, a * 0.36, acc_color());
        self.popup(ui, b, rows, &user.username, l);
    }
    pub(in crate::ui) fn popup(
        &self,
        ui: &mut Ui,
        b: Response,
        rows: &[usize],
        user: &str,
        l: Lang,
    ) {
        let b = b.on_hover_text(format!("Jira  ·  {}", rows.len()));
        let w = (ui.ctx().content_rect().width() - 36.).clamp(195., 338.);
        Popup::menu(&b)
            .id(b.id.with((user, self.revision)))
            .show(|ui| {
                ui.set_width(w);
                self.cards(ui, rows, user, l, true);
            });
    }
    pub(in crate::ui) fn related(
        &self,
        ui: &mut Ui,
        rows: &[usize],
        user: &str,
        l: Lang,
        header: f32,
    ) {
        let Some(&first) = rows.first() else { return };
        if header == 0. {
            if self.no_cards{return}
            self.cards(ui, rows, user, l, false);
            return;
        }
        let (r, b) = ui.allocate_exact_size(vec2(header, 30.), Sense::click());
        ui.painter().rect_filled(
            r,
            8,
            acc_color().gamma_multiply(if b.hovered() { 0.21 } else { 0.12 }),
        );
        badge(ui, r.left_center() + vec2(13., 0.), 14.);
        let key = &self.board.items[first].key;
        let label = if rows.len() > 1 {
            format!("{key} +{}", rows.len() - 1)
        } else {
            key.clone()
        };
        if header > 35. {
            truncated(
                ui,
                r.left_center() + vec2(25., 0.),
                &label,
                semibold(13.),
                acc_color(),
                header - 30.,
            )
        }
        self.popup(
            ui,
            b.on_hover_cursor(CursorIcon::PointingHand),
            rows,
            user,
            l,
        )
    }
    fn cards(&self, ui: &mut Ui, rows: &[usize], user: &str, l: Lang, popup: bool) {
        let c = &self.identity.as_ref().unwrap().0;
        kit::section(ui, &format!("Jira   ·   {}", rows.len()));
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 6.);
            ScrollArea::vertical()
                .id_salt(("related", user, popup))
                .max_height(if popup {
                    (ui.ctx().content_rect().height() * 0.5).min(368.)
                } else {
                    275.
                })
                .show_rows(ui, 88., rows.len(), |ui, range| {
                    for &idx in &rows[range] {
                        let item = &self.board.items[idx];
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 88.), Sense::hover());
                        ui.painter().rect_filled(r, 10, field_color());
                        let a = r.left_top();
                        badge(ui, a + vec2(16., 17.), 14.);
                        let key =
                            Rect::from_min_max(a + vec2(28., 3.), r.right_top() + vec2(-96., 31.));
                        let b = ui
                            .interact(key, ui.id().with(("copy", &item.key)), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(l.t("Скопировать номер", "Copy key"));
                        truncated(
                            ui,
                            key.left_center(),
                            &item.key,
                            semibold(14.),
                            acc_color(),
                            key.width(),
                        );
                        if b.clicked() {
                            ui.ctx().copy_text(item.key.clone())
                        }
                        let open = {
                            let mut toolbar = ui.new_child(
                                UiBuilder::new()
                                    .id_salt(&item.key)
                                    .max_rect(Rect::from_min_size(
                                        r.right_top() + vec2(-94., 3.),
                                        vec2(90., 28.),
                                    ))
                                    .layout(Layout::left_to_right(Align::Center)),
                            );
                            let ui = &mut toolbar;
                            if tool(
                                ui,
                                "external-link",
                                l.t("Открыть в браузере", "Open in browser"),
                                26.,
                            )
                            .clicked()
                            {
                                browse(ui, c.url(&item.key))
                            }
                            if tool(ui, "link", l.t("Скопировать ссылку", "Copy link"), 26.)
                                .clicked()
                            {
                                ui.ctx().copy_text(c.url(&item.key))
                            }
                            tool(
                                ui,
                                "arrow-right",
                                l.t("Открыть в MatterFlow", "Open in MatterFlow"),
                                26.,
                            )
                            .clicked()
                        };
                        truncated(
                            ui,
                            a + vec2(11., 42.),
                            &item.summary,
                            semibold(14.),
                            txt_color(),
                            r.width() - 22.,
                        );
                        let status = r.width() * 0.52;
                        truncated(
                            ui,
                            a + vec2(11., 67.),
                            &item.state,
                            font(13.),
                            state_color(item),
                            status - 19.,
                        );
                        ui.painter()
                            .circle_filled(a + vec2(status, 67.), 3., priority_color(item));
                        truncated(
                            ui,
                            a + vec2(status + 9., 67.),
                            &item.priority,
                            font(13.),
                            dim_color(),
                            r.width() - status - 19.,
                        );
                        if open
                            || ui
                                .interact(
                                    Rect::from_min_max(a + vec2(0., 33.), r.max),
                                    ui.id().with(("go", &item.key)),
                                    Sense::click(),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(&item.summary)
                                .clicked()
                        {
                            self.goto.replace(Some(item.key.clone()));
                            ui.ctx().request_repaint();
                            if popup {
                                ui.close()
                            }
                        }
                    }
                });
        });
    }
}
impl View {
    pub(super) fn options(&mut self, b: &Board) {
        self.active = b.items.iter().filter(|i| !i.done).count();
        self.options=b.items.iter().map(|r|r.state.as_str()).filter(|s|!s.is_empty())
            .collect::<BTreeSet<_>>().into_iter().map(str::to_owned).collect();
    }
    pub(super) fn pick(&mut self, key: String) {
        if self.key != key {
            self.key = key;
            self.note_page = 0;
            self.focus_notes = false;
            self.restore_detail = false;
            self.detail_offset = 0.;
            self.detail = None;
            self.error = None;
            self.preview.clear();
            self.picture_failed = false
        }
        self.compact_detail = true;
    }
}

fn list(ui: &mut Ui, cfg:&Config, view:&crate::controller::contacts::queue::View,known:&HashMap<String,User>, v: &mut View, b: &Board, l: Lang, rev: u64, wide: bool) {
    let t = |a, b| l.t(a, b);
    let mut change = kit::search(
        ui,
        &mut v.query,
        t("Номер, название, сотрудник", "Key, summary, person"),
    )
    .changed();
    ui.horizontal_wrapped(|ui| {
        for (i, (name, n)) in [
            (t("Активные", "Active"), v.active),
            (t("Закрытые", "Done"), b.items.len() - v.active),
            (t("Все", "All"), b.items.len()),
        ]
        .into_iter()
        .enumerate()
        {
            if kit::tab(ui, &format!("{name} {n}"), v.filter == i).clicked() {
                v.filter = i;
                change = true
            }
        }
    });
    let all=t("Все статусы","All statuses");
    let caption=match v.statuses.len(){
        0=>all.to_owned(),
        1=>v.options.iter().find(|s|v.statuses.contains(&mark((v.status_scope,*s)))).cloned()
            .unwrap_or_else(||t("Выбран 1 статус","1 status selected").into()),
        n=>format!("{} · {n}",t("Статусы","Statuses")),
    };
    let width=ui.available_width();
    let status_menu=ComboBox::from_id_salt(("jira-statuses",v.status_scope))
        .width(width).height(310.).truncate().selected_text(&caption)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui,|ui|{
            ui.set_width((width-18.).max(95.));
            if kit::command(ui,"list",all,false,v.statuses.is_empty()).clicked(){
                v.statuses.clear();
                change=true;
            }
            ui.separator();
            for name in &v.options {
                let key=mark((v.status_scope,name));
                let selected=v.statuses.contains(&key);
                let (r,hit)=kit::line(ui,33.);
                if hit.hovered()||selected{
                    ui.painter().rect_filled(r,6,acc_color().gamma_multiply(if hit.hovered(){0.16}else{0.08}));
                }
                kit::check(ui,r.left_center()+vec2(17.,0.),selected);
                truncated(ui,r.left_center()+vec2(36.,0.),name,font(14.),txt_color(),r.width()-42.);
                if hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name).clicked(){
                    if selected{v.statuses.remove(&key);}else{v.statuses.insert(key);}
                    change=true;
                }
            }
        });
    status_menu.response.on_hover_text(t("Можно выбрать несколько статусов","Select one or more statuses"));
    ui.horizontal_wrapped(|ui| {
        let order = [
            t("По обновлению", "Updated"),
            t("По созданию", "Created"),
            t("По номеру", "Key"),
            t("По статусу", "Status"),
        ];
        ComboBox::from_id_salt("sort-jira")
            .selected_text(order[v.order])
            .show_ui(ui, |ui| {
                for (i, name) in order.iter().enumerate() {
                    change |= ui.selectable_value(&mut v.order, i, *name).changed();
                }
            });
        if change {
            v.rebuild(b)
        }
        ui.label(small(format!(
            "{}  {}",
            t("Найдено", "Found"),
            v.rows.len()
        )));
        if (!v.query.is_empty() || !v.statuses.is_empty())
            && ui.link(t("Сбросить", "Reset")).clicked()
        {
            v.statuses.clear();
            v.query.clear();
            v.rebuild(b);
            change = true;
        }
    });
    if v.key.is_empty()
        && wide
        && let Some(&i) = v.rows.first()
    {
        v.pick(b.items[i].key.clone());
        v.compact_detail = false;
    }
    if v.rows.is_empty() {
        ui.add_space(18.);
        ui.label(small(t(
            "Нет заявок по этим условиям",
            "No matching issues",
        )));
        return;
    }
    ui.add_space(6.);
    let mut area = ScrollArea::vertical()
        .id_salt(("jira-list", rev))
        .auto_shrink([false, false]);
    ui.spacing_mut().item_spacing.y = 5.;
    if v.focus {
        let idx = v
            .rows
            .iter()
            .position(|&i| b.items[i].key == v.key)
            .unwrap_or_default();
        area = area.vertical_scroll_offset(idx as f32 * 93.);
        v.focus = false
    } else if change {
        area = area.vertical_scroll_offset(0.)
    } else if v.restore_list {
        area = area.vertical_scroll_offset(v.list_offset)
    }
    v.restore_list = false;
    let result = area.show_rows(ui, 88., v.rows.len(), |ui, range| {
        for j in range {
            let row = &b.items[v.rows[j]];
            let (r, hit) = kit::line(ui, 88.);
            if ui.is_rect_visible(r){for who in std::iter::once(&row.author).chain(&row.users){if let Some(id)=v.people.get(&cfg.login(&who.login)){view.seen(ui.ctx(),id,4)}}}
            let selected = row.key == v.key;
            let k = motion::level(ui.ctx(), hit.id.with(&row.key), selected, false);
            if k > 0. {
                ui.painter()
                    .rect_filled(r, 10, selected_color().gamma_multiply(k));
            }
            let at = r.left_top() + vec2(12., 17.);
            let w = r.width() - 24.;
            truncated(ui, at, &row.key, semibold(14.), acc_color(), w * 0.47);
            let right = at + vec2(w * 0.50, 0.);
            ui.painter().circle_filled(right, 3.5, state_color(row));
            truncated(
                ui,
                right + vec2(10., 0.),
                &row.state,
                font(13.),
                state_color(row),
                w * 0.50 - 10.,
            );
            truncated(
                ui,
                at + vec2(0., 25.),
                &row.summary,
                semibold(15.),
                txt_color(),
                w,
            );
            let foot = at + vec2(0., 49.);
            ui.painter()
                .circle_filled(foot + vec2(4., 0.), 3., priority_color(row));
            truncated(
                ui,
                foot + vec2(14., 0.),
                &format!("{}  ·  {}", row.priority, v.people.get(&cfg.login(&row.author.login)).and_then(|id|known.get(id)).filter(|u|u.username==cfg.login(&row.author.login)).map_or_else(||row.author.label(),|u|u.title())),
                font(13.),
                dim_color(),
                w - 97.,
            );
            let date = row.updated.split_whitespace().next().unwrap_or("");
            truncated(
                ui,
                foot + vec2(w - 76., 0.),
                date,
                font(12.),
                dim_color(),
                76.,
            );
            if hit.on_hover_text(&row.summary).clicked() {
                v.pick(row.key.clone())
            }
        }
    });
    v.list_offset = result.state.offset.y;
}
struct Faces<'a> {
    view:&'a crate::controller::contacts::queue::View,
    users: &'a HashMap<String,User>, people: std::sync::Arc<HashMap<String,String>>,
    media: &'a mut media::Media,
}
impl Faces<'_> {
    fn person(
        &mut self,
        ui: &mut Ui,
        c: &Config,
        user: &Person,
        role: &str,
        l: Lang,
        out: &mut wiki::Events,
    ) {
        let login = c.login(&user.login);
        let u = self.people.get(&login).and_then(|id|self.users.get(id)).filter(|u|u.username==login);
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(35.), Sense::hover());
            if let Some(u) = u {
                if ui.is_rect_visible(r){self.view.seen(ui.ctx(),&u.id,4)}
                self.media.face(ui, r.center(), 16., u, None)
            } else {
                chats::avatar(ui, r.center(), 16., &user.label(), &user.login)
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                ui.label(small(role));
                if u.is_some_and(|user|user.contactable()) {
                    if ui
                        .add(
                            Label::new(RichText::new(u.map_or_else(||user.label(),|v|v.title())).color(acc_color()))
                                .sense(Sense::click())
                                .truncate(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(format!("{} @{login}", l.t("Написать", "Message")))
                        .clicked()
                    {
                        out.dm = Some(login)
                    }
                } else {
                    if !login.is_empty() && login==out.me {ui.label(format!("{} ({})",user.label(),l.t("вы","you")));return}
                    if !login.is_empty(){out.lookup.insert(login);}
                    ui.label(user.label());
                    if !user.login.is_empty(){ui.label(small("Нет подтверждённого профиля Mattermost"));}
                }
            });
        });
    }
}
fn info(
    ui: &mut Ui,
    c: &Config,
    row: &Issue,
    l: Lang,
    faces: &mut Faces<'_>,
    out: &mut wiki::Events,
) {
    let t = |a, b| l.t(a, b);
    ui.horizontal_wrapped(|ui| {
        label(ui, &row.state, state_color(row));
        if !row.priority.is_empty() {
            label(ui, &row.priority, priority_color(row))
        }
    });
    ui.add_space(6.);
    if !row.author.login.is_empty() || !row.author.display.is_empty() {
        faces.person(ui, c, &row.author, t("Автор", "Reporter"), l, out)
    }
    for person in &row.users {
        faces.person(ui, c, person, "User", l, out)
    }
    if (row.users.is_empty() || row.selection == Match::Invalid) && row.selection != Match::Off {
        let reason = match row.selection {
            Match::Empty => t("Поле не заполнено", "Empty"),
            Match::Ambiguous => t(
                "Выберите ID для проекта в настройках Jira",
                "Choose a field ID for this project",
            ),
            Match::Invalid => t("Нет проверяемого логина", "No verifiable login"),
            _ => t(
                "Поле не возвращено для проекта",
                "Field unavailable for this project",
            ),
        };
        ui.label(small(format!("User   ·   {reason}")));
    }
    ui.add_space(5.);
    ui.horizontal_wrapped(|ui| {
        for (label, date) in [
            (t("Создана", "Created"), &row.created),
            (t("Обновлена", "Updated"), &row.updated),
        ] {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                ui.label(small(label));
                ui.label(date);
            });
            ui.add_space(12.);
        }
    });
}
fn detail(
    ui: &mut Ui,
    c: &Config,
    b: &Board,
    v: &mut View,
    l: Lang,
    faces: &mut Faces<'_>,
    out: &mut wiki::Events,
    busy: bool,
    load: &mut Option<usize>,
    rev: u64,
) {
    let t = |a, b| l.t(a, b);
    let Some(row) = b.items.iter().find(|r| r.key == v.key) else {
        return;
    };
    Frame::NONE
        .fill(surface_color())
        .corner_radius(14)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                badge(ui, ui.cursor().min + vec2(9., 14.), 17.);
                ui.add_space(24.);
                ui.label(
                    RichText::new(&row.key)
                        .font(semibold(15.))
                        .color(acc_color()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    actions(ui, c, &row.key, l)
                });
            });
            ui.separator();
            let mut scroll = ScrollArea::vertical()
                .id_salt(("jira-detail", rev, &v.key))
                .auto_shrink([false, false]);
            if v.restore_detail && v.detail.is_some() {
                scroll = scroll.vertical_scroll_offset(v.detail_offset);
                v.restore_detail = false;
            }
            let result = scroll.show(ui, |ui| {
                ui.add_space(5.);
                ui.add(Label::new(title(&row.summary, 20.)).wrap());
                ui.add_space(7.);
                let side = ui.available_width() >= 815.;
                if !side {
                    info(ui, c, row, l, faces, out);
                    ui.add_space(7.);
                    ui.separator();
                }
                let mut content = |ui: &mut Ui, faces: &mut Faces<'_>, out: &mut wiki::Events| {
                    if let Some(d) = &v.detail {
                        if !d.assignee.login.is_empty(){faces.person(ui,c,&d.assignee,t("Исполнитель","Assignee"),l,out)}
                        kit::section(ui, t("Описание", "Description"));
                        if d.body.is_empty() {
                            ui.label(small(t("Описание отсутствует", "No description")));
                        } else {
                            wiki::Wiki {
                                cfg: c,
                                b,
                                d,
                                lang: l,
                                out,
                            }
                            .render(ui, &d.body)
                        }
                        if !d.extra.is_empty() {
                            ui.add_space(5.);
                            ui.collapsing(
                                format!(
                                    "{}  ·  {}",
                                    t("Дополнительные поля", "More fields"),
                                    d.extra.len()
                                ),
                                |ui| {
                                    for (name, value) in &d.extra {
                                        ui.label(small(name));
                                        wiki::Wiki {
                                            cfg: c,
                                            b,
                                            d,
                                            lang: l,
                                            out,
                                        }
                                        .render(ui, value);
                                    }
                                },
                            );
                        }
                        if !d.files.is_empty() {
                            kit::section(
                                ui,
                                &format!(
                                    "{}   ·   {}",
                                    t("Вложения", "Attachments"),
                                    d.files.len()
                                ),
                            );
                            for file in &d.files {
                                ui.horizontal(|ui|{
                                    if file.image {out.image(ui,file,false)}
                                    let w = (ui.available_width() - 74.).max(48.);
                                    ui.allocate_ui_with_layout(
                                        vec2(w, 27.),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    Label::new(
                                                        RichText::new(&file.name)
                                                            .color(acc_color()),
                                                    )
                                                    .sense(Sense::click())
                                                    .truncate(),
                                                )
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .on_hover_text(&file.name)
                                                .clicked()
                                            {
                                                if file.image {
                                                    out.file = Some(file.clone())
                                                } else {
                                                    browse(
                                                        ui,
                                                        if file.url.is_empty() {
                                                            c.url(&row.key)
                                                        } else {
                                                            file.url.clone()
                                                        },
                                                    )
                                                }
                                            }
                                        },
                                    );
                                    if file.size>0{ui.label(small(format!("{} KB", file.size.div_ceil(1024))));}
                                });
                            }
                        }
                        if v.picture_failed || d.partial || d.denied || out.partial {
                            fallback(ui, l, c, row);
                            out.partial = false
                        }
                        ui.add_space(10.);
                        ui.separator();
                        kit::section(
                            ui,
                            &format!(
                                "{}  ·  {}{}",
                                t("Комментарии", "Comments"),
                                d.notes.len(),
                                if d.more { "+" } else { "" }
                            ),
                        );
                        if d.notes.is_empty() && !d.denied && !d.partial {
                            ui.label(small(t("Нет комментариев", "No comments")));
                        }
                        v.note_page = v.note_page.min(d.notes.len().saturating_sub(1) / 25);
                        let from = v.note_page * 25;
                        let end = (from + 25).min(d.notes.len());
                        if std::mem::take(&mut v.focus_notes) {
                            ui.scroll_to_cursor(Some(Align::Min));
                        }
                        if d.notes.len() > 25 {
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(from > 0, button("‹"))
                                    .on_hover_text(t("Предыдущие", "Previous"))
                                    .clicked()
                                {
                                    v.note_page -= 1;
                                    v.focus_notes = true
                                }
                                ui.label(small(format!(
                                    "{}–{} / {}",
                                    from + 1,
                                    end,
                                    d.notes.len()
                                )));
                                if ui
                                    .add_enabled(end < d.notes.len(), button("›"))
                                    .on_hover_text(t("Следующие", "Next"))
                                    .clicked()
                                {
                                    v.note_page += 1;
                                    v.focus_notes = true
                                }
                            });
                        }
                        for note in &d.notes[from..end] {
                            ui.add_space(4.);
                            faces.person(
                                ui,
                                c,
                                &note.user,
                                &format!(
                                    "{}{}",
                                    if note.system {
                                        t("Система  ·  ", "System  ·  ")
                                    } else if note.internal {
                                        t("Ограниченный доступ  ·  ", "Restricted  ·  ")
                                    } else {
                                        ""
                                    },
                                    note.date
                                ),
                                l,
                                out,
                            );
                            ui.indent(ui.next_auto_id(), |ui| {
                                let mut ev = wiki::Wiki {
                                    cfg: c,
                                    b,
                                    d,
                                    lang: l,
                                    out,
                                };
                                if note.unsupported {
                                    out.partial = true;
                                    ui.label(small(t(
                                        "Содержимое доступно в Jira",
                                        "Open in Jira",
                                    )));
                                } else {
                                    ev.render(ui, &note.body);
                                }
                            });
                            ui.add_space(3.);
                            ui.separator();
                        }
                        if out.partial && !d.notes.is_empty() {
                            fallback(ui, l, c, row)
                        }
                        if end == d.notes.len()
                            && d.more
                            && v.error.is_none()
                            && ui
                                .add_enabled(!busy, button(t("Ещё комментарии", "More comments")))
                                .clicked()
                        {
                            *load = Some(d.notes.len())
                        }
                    } else if v.error.is_none() {
                        ui.label(small(t(
                            "Загружаем описание и комментарии…",
                            "Loading description and comments…",
                        )));
                        *load = Some(0)
                    }
                    if let Some(e) = v.error {
                        hint(ui, e, l);
                        fallback(ui, l, c, row);
                        if ui
                            .add_enabled(!busy, button(t("Повторить", "Retry")))
                            .clicked()
                        {
                            *load = Some(v.detail.as_ref().map_or(0, |p| p.notes.len()));
                            v.error = None;
                        }
                    }
                };
                if side {
                    let w = ui.available_width();
                    let sidebar = (w * 0.32).clamp(265., 370.);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width((w - sidebar - 26.).min(940.));
                            content(ui, faces, out);
                        });
                        ui.add_space(10.);
                        Frame::NONE
                            .fill(field_color().gamma_multiply(0.52))
                            .inner_margin(13)
                            .corner_radius(10)
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(sidebar - 26.);
                                    info(ui, c, row, l, faces, out);
                                });
                            });
                    });
                } else {
                    content(ui, faces, out)
                }
            });
            if v.detail.is_some() {
                v.detail_offset = result.state.offset.y;
            }
        });
}
fn fallback(ui: &mut Ui, l: Lang, c: &Config, row: &Issue) {
    ui.horizontal_wrapped(|ui| {
        ui.label(small(l.t(
            "Часть данных недоступна или требует Jira.",
            "Some content requires Jira.",
        )));
        if ui.link(l.t("Открыть оригинал", "View original")).clicked() {
            browse(ui, c.url(&row.key))
        }
    });
}
impl App {
    pub(in crate::ui) fn jira_page(&mut self, ctx: &Context) {
        let d = &mut self.dock;
        let s = &mut self.state;
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let c = &d.cfg.jira;
        let p = owner(s, c);
        if let Some(g)=&mut d.jira.gallery{
            if !g.jira_frame(ctx,s,&mut self.media,l,d.cfg.wheel_zoom){d.jira.gallery=None;ctx.request_repaint()}
            return
        }
        let (ctrl, media) = if p == Page::Mattermost {
            (&*s, &mut self.media)
        } else if let Some(n) = d.natives.get_mut(&p) {
            (&n.state, &mut n.media)
        } else {
            return;
        };
        let serial = ctrl.serial_session;
        let m = &mut d.jira;
        if m.for_user(ctrl).is_none() {
            return;
        }
        let mut prefs = false;
        let mut refresh = false;
        let mut load = None;
        let b = m.board.clone();
        let busy = m.job.is_some() || !m.delay().is_zero();
        if !m.delay().is_zero() {
            ctx.request_repaint_after(m.delay())
        }
        let v = &mut m.view;
        let mut out = wiki::Events::default();
        let scope = mark((&c.base, &c.scope, c.slot, &b.who.login));
        v.restore(&b, &d.cfg.jira_resume, scope);

        if v.people_key
            != (
                v.key.clone(),
                ctrl.chat.users.len(),
                v.detail.as_ref().map(|x| x.notes.len()),
            )
        {
            v.people_key = (
                v.key.clone(),
                ctrl.chat.users.len(),
                v.detail.as_ref().map(|x| x.notes.len()),
            );
            let people=std::sync::Arc::make_mut(&mut v.people);people.clear();
            if let Some(row) = b
                .items
                .iter()
                .find(|i| i.key == v.key)
                .or_else(|| v.rows.first().map(|&i| &b.items[i]))
            {
                let mut wanted: BTreeSet<_> = std::iter::once(&row.author)
                    .chain(&row.users)
                    .chain(v.detail.iter().map(|d|&d.assignee))
                    .chain(
                        v.detail
                            .iter()
                            .flat_map(|d| d.notes.iter().map(|n| &n.user)),
                    )
                    .map(|p| c.login(&p.login))
                    .filter(|n| !n.is_empty())
                    .collect();
                if let Some(detail)=&v.detail {
                    for text in std::iter::once(&detail.body).chain(detail.notes.iter().map(|n|&n.body)){
                        for login in text.split("[~").skip(1).filter_map(|s|s.split_once(']').map(|x|x.0)).filter(|n|n.len()<=128){
                            wanted.insert(c.login(login));
                        }
                    }
                }
                for user in ctrl.chat.users.values() {
                    if user.contactable() && user.id!=ctrl.chat.me.id && (wanted.contains(&user.username)||b.index.contains_key(&user.username)) {
                        people.insert(user.username.clone(), user.id.clone());
                    }
                }
            }
        }
        out.me=ctrl.chat.me.username.clone();
        out.thumbs=v.preview.clone();
        out.people=v.people.clone();
        let initial_key=v.key.clone();
        let mut faces=Faces{view:&ctrl.chat.view,users:&ctrl.chat.users,people:v.people.clone(),media};
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()).inner_margin(14))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(title(t("Мои заявки", "My issues"), 21.));
                    ui.label(small(format!(
                        "{}   ·   {} {}",
                        b.who.login,
                        t("Обновлено", "Updated"),
                        m.last
                    )));
                    ui.add_enabled_ui(!busy, |ui| {
                        refresh = tool(ui, "refresh-cw", t("Обновить", "Refresh"), 30.).clicked()
                    });
                    prefs =
                        tool(ui, "settings", t("Настройки Jira", "Jira settings"), 30.).clicked();
                    if busy {
                        ui.label(small(t("Загрузка…", "Loading…")));
                    }
                });
                if let Some(e) = m.error {
                    hint(ui, e, l)
                }
                if b.field_unavailable {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(small(t(
                            "Для части заявок поле User не определено.",
                            "User field unavailable on some issues.",
                        )));
                        if ui.link(t("Настроить поля", "Configure fields")).clicked() {
                            prefs = true
                        }
                    });
                }
                ui.add_space(7.);
                let width = ui.available_width();
                let wide = width >= 738.;
                let show_list = wide || !v.compact_detail || v.key.is_empty();
                ui.horizontal_top(|ui| {
                    if show_list {
                        ui.vertical(|ui| {
                            ui.set_width(if wide {
                                (width * 0.385).clamp(345., 580.)
                            } else {
                                width
                            });
                            list(ui, &c,&ctrl.chat.view, &ctrl.chat.users, v, &b, l, m.revision, wide);
                        });
                    }
                    if wide || !show_list {
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            if !wide && ui.add(button(t("‹  К списку", "‹  Back"))).clicked()
                            {
                                v.compact_detail = false;
                            }
                            if !v.key.is_empty() {
                                detail(
                                    ui, c, &b, v, l, &mut faces, &mut out, busy, &mut load,
                                    m.revision,
                                );
                            } else {
                                ui.add_space(100.);
                                ui.vertical_centered(|ui| {
                                    ui.label(small(t(
                                        "Выберите другой фильтр",
                                        "Try a different filter",
                                    )));
                                });
                            }
                        });
                    }
                });
            });
        if v.restored && !b.items.is_empty() {
            d.cfg.jira_resume = v.save_view(scope);
        }
        let requested=if initial_key!=v.key && d.cfg.ad.enabled && !d.cfg.ad.hide_names {
            b.items.iter().find(|r|r.key==v.key).into_iter().flat_map(|r|std::iter::once(&r.author).chain(&r.users)).filter_map(|author|v.people.get(&c.login(&author.login)).cloned()).take(3).collect::<Vec<_>>()
        }else{Vec::new()};
        let checks=out.lookup.into_iter().collect::<Vec<_>>();
        if prefs {
            d.select(ctx, s, Page::Settings);
            d.settings_section = 6
        } else if let Some(login) = out.dm {
            d.select(ctx, s, p);
            if let Some(ctrl) = d
                .controller_mut(s, p)
                .filter(|s| s.serial_session == serial)
            {
                ctrl.jira_direct(login)
            }
        } else if let Some(i) = out.go {
            m.goto.replace(b.items.get(i).map(|r| r.key.clone()));
            ctx.request_repaint()
        } else if refresh {
            m.sync_at = Some(Instant::now());
            ctx.request_repaint()
        }else if let Some(file)=out.file{
            if let Some(detail)=&v.detail{
                let thumbs=v.preview.iter().filter_map(|(id,tex)|Some((id.clone(),tex.clone()?))).collect();
                m.gallery=crate::ui::viewer::Viewer::jira(s,ctx,c.clone(),&detail.files,&file.id,thumbs);
                if m.gallery.is_none(){v.picture_failed=true}
                ctx.request_repaint();
            }
        }else if let Some(file)=out.need && !busy{
            let key=v.key.clone();
            m.start(ctx,s,c.clone(),serial,Action::Preview(key,file),None)
        } else if let Some(offset) = load
            && !busy
            && !v.key.is_empty()
        {
            let key = v.key.clone();
            m.start(ctx, s, c.clone(), serial, Action::Open(key, offset), None)
        }
        if !checks.is_empty() && d.page==Page::Jira && let Some(ctrl)=d.controller_mut(s,p).filter(|v|v.serial_session==serial){ctrl.jira_batch(checks)}
        if !requested.is_empty()&&let Some(ctrl)=d.controller_mut(s,p).filter(|v|v.serial_session==serial){for id in requested{ctrl.ad.want(&id)}}
    }
}
