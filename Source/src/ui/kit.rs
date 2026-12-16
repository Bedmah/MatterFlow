//! Shared controls. Sizes in logical points. No geometry changes on hover.
use super::*;
pub const ROW: f32 = 40.;
pub fn sheet(ctx: &Context, ui: &mut Ui, width: f32) {
    ui.set_max_height((ctx.content_rect().height() - 56.).max(112.));
    ui.set_width(width.min((ctx.content_rect().width() - 56.).max(200.)));
    ui.spacing_mut().item_spacing = vec2(8., 4.);
}
pub fn modal(id: &'static str) -> Modal {
    Modal::new(Id::new(id)).frame(
        Frame::NONE
            .corner_radius(16)
            .fill(surface_color())
            .stroke(Stroke::new(1_f32, line_color()))
            .inner_margin(16),
    )
}
pub fn scroll(ctx: &Context, id: impl std::hash::Hash, reserve: f32) -> ScrollArea {
    ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, true])
        .max_height((ctx.content_rect().height() - reserve).max(64.))
}
pub fn section(ui: &mut Ui, name: &str) {
    ui.add_space(8.);
    ui.label(title(name, 14.).color(acc_color()));
    ui.add_space(2.);
}
pub fn heading(ui: &mut Ui, l: Lang, name: &str, back: bool) -> (bool, bool) {
    let mut prev = false;
    let mut close = false;
    ui.horizontal(|ui| {
        if back {
            prev = tool(ui, "arrow-left", l.t("Назад", "Back"), 32.).clicked();
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 40., 36.), Sense::hover());
        truncated(
            ui,
            r.left_center(),
            name,
            semibold(19.),
            txt_color(),
            r.width(),
        );
        close = tool(ui, "x", l.t("Закрыть", "Close"), 32.).clicked();
    });
    ui.add_space(4.);
    (prev, close)
}
pub fn line(ui: &mut Ui, h: f32) -> (Rect, Response) {
    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if b.hovered() || b.has_focus() {
        ui.painter().rect_filled(r, 8, field_color());
    }
    (r, b.on_hover_cursor(CursorIcon::PointingHand))
}
pub fn tile(ui: &Ui, at: Pos2, ico: &str) {
    ui.painter().rect_filled(
        Rect::from_center_size(at, Vec2::splat(28.)),
        8,
        selected_color(),
    );
    mark(ui, at, ico, 17., acc_color());
}
pub fn row(ui: &mut Ui, ico: &str, name: &str, detail: &str) -> Response {
    let (r, b) = line(ui, ROW);
    tile(ui, r.left_center() + vec2(19., 0.), ico);
    let label = ui
        .painter()
        .layout_no_wrap(detail.into(), font(13.), dim_color());
    let len = label.size().x.min(r.width() * 0.4);
    truncated(
        ui,
        r.left_center() + vec2(46., 0.),
        name,
        font(15.),
        txt_color(),
        r.width() - 82. - len,
    );
    truncated(
        ui,
        r.right_center() - vec2(32. + len, 0.),
        detail,
        font(13.),
        dim_color(),
        len,
    );
    mark(
        ui,
        r.right_center() - vec2(12., 0.),
        "chevron-right",
        16.,
        dim_color(),
    );
    b.on_hover_text(name)
}
pub fn person(ui: &mut Ui, name: &str, sub: &str, key: &str, selected: bool) -> Response {
    let (r, b) = line(ui, 54.);
    if selected {
        ui.painter().rect_filled(r, 10, field_color());
    }
    chats::avatar(ui, r.left_center() + vec2(26., 0.), 18., name, key);
    truncated(
        ui,
        r.left_center() + vec2(54., -10.),
        name,
        semibold(15.),
        txt_color(),
        r.width() - 80.,
    );
    truncated(
        ui,
        r.left_center() + vec2(54., 10.),
        sub,
        font(13.),
        dim_color(),
        r.width() - 80.,
    );
    mark(
        ui,
        r.right_center() - vec2(12., 0.),
        "chevron-right",
        16.,
        dim_color(),
    );
    b.on_hover_text(name)
}
fn track(ui: &Ui, at: Pos2, on: bool) {
    let color = if on {
        BLUE
    } else if IS_LIGHT.get() {
        Color32::from_gray(138)
    } else {
        Color32::from_rgb(83, 101, 122)
    };
    ui.painter()
        .rect_filled(Rect::from_center_size(at, vec2(36., 21.)), 11, color);
    ui.painter().circle_filled(
        at + vec2(if on { 7.5 } else { -7.5 }, 0.),
        8.,
        Color32::WHITE,
    );
}
pub fn toggle(ui: &mut Ui, v: &mut bool, name: &str) -> Response {
    toggle_label(ui, v, name, false)
}
pub(super) fn wrapped_toggle(ui: &mut Ui, v: &mut bool, name: &str) -> Response {
    toggle_label(ui, v, name, true)
}
fn toggle_label(ui: &mut Ui, v: &mut bool, name: &str, wrap: bool) -> Response {
    let label = wrap.then(|| {
        ui.painter().layout(
            name.to_owned(),
            font(15.),
            txt_color(),
            (ui.available_width() - 56.).max(60.),
        )
    });
    let height = label.as_ref().map_or(36., |g| (g.size().y + 10.).max(36.));
    let (r, mut b) = line(ui, height);
    if b.clicked() {
        *v = !*v;
        b.mark_changed()
    }
    b.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *v, name));
    track(ui, r.right_center() - vec2(22., 0.), *v);
    if let Some(g) = label {
        ui.painter().galley(
            r.left_center() + vec2(4., -g.size().y * 0.5),
            g,
            txt_color(),
        );
        b
    } else {
        truncated(
            ui,
            r.left_center() + vec2(4., 0.),
            name,
            font(15.),
            txt_color(),
            r.width() - 54.,
        );
        b.on_hover_text(name)
    }
}
pub fn switch(ui: &mut Ui, on: bool) -> Response {
    let (r, b) = ui.allocate_exact_size(vec2(38., 32.), Sense::click());
    track(ui, r.center(), on);
    b.on_hover_cursor(CursorIcon::PointingHand)
}
pub fn check(ui: &Ui, at: Pos2, v: bool) {
    let r = Rect::from_center_size(at, Vec2::splat(19.));
    if v {
        ui.painter().rect_filled(r, 6, BLUE);
        mark(ui, at, "check", 16., Color32::WHITE);
    } else {
        ui.painter()
            .rect_stroke(r, 6, Stroke::new(1.5_f32, dim_color()), StrokeKind::Inside);
    }
}
pub fn search(ui: &mut Ui, s: &mut String, hint: &str) -> Response {
    let mut b = ui.add(
        TextEdit::singleline(s)
            .desired_width(f32::INFINITY)
            .margin(Margin {
                left: 34,
                right: 30,
                top: 8,
                bottom: 8,
            })
            .hint_text(hint),
    );
    mark(
        ui,
        b.rect.left_center() + vec2(17., 0.),
        "search",
        16.,
        dim_color(),
    );
    if !s.is_empty() {
        let at = b.rect.right_center() - vec2(15., 0.);
        let clear = ui.interact(
            Rect::from_center_size(at, Vec2::splat(23.)),
            b.id.with("clear"),
            Sense::click(),
        );
        mark(
            ui,
            at,
            "x",
            15.,
            if clear.hovered() {
                acc_color()
            } else {
                dim_color()
            },
        );
        if clear.clicked() {
            s.clear();
            b.mark_changed();
            b.request_focus()
        }
    }
    b
}
pub fn empty(ui: &mut Ui, ico: &str, name: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(16.);
        let (r, _) = ui.allocate_exact_size(Vec2::splat(36.), Sense::hover());
        tile(ui, r.center(), ico);
        ui.label(small(name));
        ui.add_space(16.);
    });
}
pub fn error(ui: &mut Ui, message: &str) {
    ui.colored_label(bad_color(), message);
}
pub fn loading(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.add(Spinner::new().size(16.));
        ui.label(small(label));
    });
}
pub fn choice(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let (r, b) = line(ui, 32.);
    let at = r.left_center() + vec2(13., 0.);
    let color = if selected { acc_color() } else { dim_color() };
    ui.painter()
        .circle_stroke(at, 9., Stroke::new(1.6_f32, color));
    if selected {
        ui.painter().circle_filled(at, 5., color);
    }
    truncated(
        ui,
        r.left_center() + vec2(36., 0.),
        label,
        font(15.),
        txt_color(),
        r.width() - 38.,
    );
    b.widget_info(|| {
        WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, label)
    });
    b.on_hover_text(label)
}

pub fn submenu(ui: &mut Ui, ico: &str, label: &str, show: impl FnOnce(&mut Ui)) {
    let b = command(ui, ico, label, false, false);
    mark(
        ui,
        b.rect.right_center() - vec2(12., 0.),
        "chevron-right",
        15.,
        dim_color(),
    );
    egui::containers::menu::SubMenu::new().show(ui, &b, show);
}
pub fn command(ui: &mut Ui, ico: &str, label: &str, danger: bool, checked: bool) -> Response {
    let (r, b) = line(ui, 33.);
    mark(
        ui,
        r.left_center() + vec2(16., 0.),
        ico,
        17.,
        if danger { bad_color() } else { dim_color() },
    );
    truncated(
        ui,
        r.left_center() + vec2(35., 0.),
        label,
        font(14.),
        if danger { bad_color() } else { txt_color() },
        (r.width() - if checked { 62. } else { 38. }).max(1.),
    );
    if checked {
        mark(
            ui,
            r.right_center() - vec2(14., 0.),
            "check",
            16.,
            acc_color(),
        )
    }
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    b
}
pub fn setting(ui: &mut Ui, ico: &str, label: &str, sub: &str, value: &mut bool) -> Response {
    let w = (ui.available_width() - 88.).max(40.);
    let a = ui.painter().layout(label.into(), font(15.), txt_color(), w);
    let b = (!sub.is_empty()).then(|| ui.painter().layout(sub.into(), font(13.), dim_color(), w));
    let h = a.size().y + b.as_ref().map_or(0., |b| b.size().y + 2.);
    let (r, mut resp) = line(ui, (h + 12.).max(40.));
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed()
    }
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *value, label));
    let pos = r.left_center() + vec2(34., -h * 0.5);
    mark(ui, r.left_center() + vec2(14., 0.), ico, 18., acc_color());
    track(ui, r.right_center() - vec2(22., 0.), *value);
    if let Some(b) = b {
        ui.painter()
            .galley(pos + vec2(0., a.size().y + 2.), b, dim_color());
    }
    ui.painter().galley(pos, a, txt_color());
    resp
}
