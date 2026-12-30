//! Shared controls. Sizes in logical points. No geometry changes on hover.
use super::*;
pub const ROW: f32 = 40.;
// A painted sub-region must not inherit hover from the entire clickable row.
pub(super) fn detail_hint(r: &Response, body: impl FnOnce(&mut Ui)) {
    let ctx = &r.ctx;
    let keyboard = r.has_focus() && ctx.input(|i| i.pointer.hover_pos().is_none());
    if !r.enabled() || (!keyboard && (!r.contains_pointer()
        || !Tooltip::should_show_tooltip(r, false))) {
        return;
    }
    let area = ctx.content_rect();
    let width = (area.width() - 36.).clamp(48., 360.);
    let height = (area.height() - r.rect.height() - 48.).max(40.);
    Tooltip::for_widget(r).width(width).show(|ui| {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
        ui.set_max_width(width);
        ScrollArea::vertical().max_height(height).show(ui, body);
    });
}
pub(super) fn avatar_hint(ui: &Ui, r: &Response, center: Pos2, radius: f32, name: &str, presence: Option<&String>, l: Lang) {
    if !r.hovered() { return; }
    let dot = Rect::from_center_size(center + Vec2::splat(radius * 0.72), Vec2::splat(11.));
    let state = presence.map(String::as_str).unwrap_or_default();
    let on_dot = matches!(state, "online" | "away" | "dnd" | "ooo") && ui.rect_contains_pointer(dot);
    let mut target = r.clone();
    target.rect = if on_dot { dot } else { Rect::from_center_size(center, Vec2::splat(radius*2.)) };
    target.id = r.id.with(if on_dot { "presence" } else { "avatar" });
    detail_hint(&target, |ui| { ui.label(if on_dot { panel::status(l, state) } else { name }); });
}
pub fn sheet(ctx: &Context, ui: &mut Ui, width: f32) {
    ui.set_max_height((ctx.content_rect().height() - 56.).max(112.));
    ui.set_width(width.min((ctx.content_rect().width() - 56.).max(200.)));
    ui.spacing_mut().item_spacing = vec2(8., 4.);
}
/// A press and release in the same frame can raise both the modal and
/// its popup. Explicitly order them so an earlier popup never stays behind.
pub(super) fn above_modal(parent: LayerId, popup: &Ui) {
    let child = popup.layer_id();
    if parent.order == Order::Foreground && child.order == parent.order && parent != child {
        popup.ctx().set_sublayer(parent, child);
    }
}

#[test]
fn popup_order_is_tied_to_its_foreground_modal() {
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        let parent = LayerId::new(Order::Foreground, Id::new("modal"));
        Area::new(Id::new("menu")).order(Order::Foreground).show(ctx, |ui| {
            above_modal(parent, ui);
            let child = ui.layer_id();
            assert_eq!(ctx.memory(|m| m.areas().parent_layer(child)), Some(parent));
        });
    });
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
pub fn tab(ui: &mut Ui, label: &str, current: bool) -> Response {
    // Reserve the same space in both states, including when the row wraps.
    let g = ui.painter().layout_no_wrap(
        label.into(),
        semibold(14.),
        if current { acc_color() } else { dim_color() },
    );
    let (r, b) = ui.allocate_exact_size(vec2(g.size().x + 22., 36.), Sense::click());
    if b.hovered() || b.has_focus() {
        ui.painter()
            .rect_filled(r, 8, acc_color().gamma_multiply(0.08));
    }
    let k = motion::level(ui.ctx(), b.id.with(label), current, false);
    if k > 0. {
        let at = r.center_bottom() - vec2(0., 2.);
        ui.painter().rect_filled(
            Rect::from_center_size(at, vec2(g.size().x * (0.5 + 0.5 * k), 3.)),
            2,
            acc_color().gamma_multiply(k),
        );
    }
    ui.painter().galley_with_override_text_color(
        r.center() - g.size() * 0.5 - vec2(0., 1.),
        g,
        motion::mix(dim_color(), acc_color(), k),
    );
    b.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), current, label)
    });
    b.on_hover_cursor(CursorIcon::PointingHand)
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
        let space = (ui.available_width() - ui.spacing().item_spacing.x - 32.).max(0.);
        let (r, heading) = ui.allocate_exact_size(vec2(space, 36.), Sense::hover());
        if heading.hovered() && ui.painter().layout_no_wrap(name.into(), semibold(19.), txt_color()).size().x > space {
            detail_hint(&heading, |ui| {ui.label(name);});
        }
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
        ui.painter()
            .rect_filled(r, 8, acc_color().gamma_multiply(0.10));
    }
    (r, b.on_hover_cursor(CursorIcon::PointingHand))
}
pub fn tile(ui: &Ui, at: Pos2, ico: &str) {
    ui.painter().rect_filled(
        Rect::from_center_size(at, Vec2::splat(28.)),
        8,
        acc_color().gamma_multiply(0.11),
    );
    mark(ui, at, ico, 17., acc_color());
}
pub fn row(ui: &mut Ui, ico: &str, name: &str, detail: &str) -> Response {
    let available = (ui.available_width() - 78.).max(1.);
    let detail_width = if detail.is_empty() {
        0.
    } else {
        ui.painter()
            .layout_no_wrap(detail.into(), font(13.), dim_color())
            .size()
            .x
    };
    let stack = detail_width > 0.
        && ui
            .painter()
            .layout_no_wrap(name.into(), font(15.), txt_color())
            .size()
            .x
            + detail_width
            + 12.
            > available;
    let (r, b) = line(
        ui,
        if stack {
            54.
        } else if detail.is_empty() {
            36.
        } else {
            ROW
        },
    );
    tile(ui, r.left_center() + vec2(20., 0.), ico);
    let at = r.left_center() + vec2(46., 0.);
    truncated(
        ui,
        at - vec2(0., if stack { 10. } else { 0. }),
        name,
        font(15.),
        txt_color(),
        if stack || detail.is_empty() {
            available
        } else {
            available - detail_width - 10.
        },
    );
    if !detail.is_empty() {
        truncated(
            ui,
            if stack {
                at + vec2(0., 10.)
            } else {
                r.right_center() - vec2(32. + detail_width, 0.)
            },
            detail,
            font(13.),
            dim_color(),
            if stack { available } else { detail_width },
        );
    }
    mark(
        ui,
        r.right_center() - vec2(14., 0.),
        "chevron-right",
        16.,
        dim_color(),
    );
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    if stack {
        b.on_hover_text(format!("{name} · {detail}"))
    } else {
        b.on_hover_text(name)
    }
}
/// A keyboard hint, anchored at its right edge. Never consumes input.
pub fn keycap(ui: &Ui, right: Pos2, key: &str) -> f32 {
    let g = ui
        .painter()
        .layout_no_wrap(key.into(), semibold(12.), dim_color());
    let width = g.size().x + 16.;
    let r = Rect::from_center_size(right - vec2(width / 2., 0.), vec2(width, 22.));
    ui.painter()
        .rect_filled(r, 6, dim_color().gamma_multiply(0.06));
    ui.painter().rect_stroke(
        r,
        6,
        Stroke::new(1_f32, dim_color().gamma_multiply(0.32)),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(r.center() - g.size() * 0.5, g, dim_color());
    width
}
pub fn shortcut(ui: &mut Ui, caption: &str, key: &str) {
    let label = ui.painter().layout(
        caption.into(),
        font(15.),
        txt_color(),
        (ui.available_width() - 122.).max(48.),
    );
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), (label.size().y + 10.).max(36.)),
        Sense::hover(),
    );
    ui.painter().galley(
        r.left_center() + vec2(4., -label.size().y / 2.),
        label,
        txt_color(),
    );
    keycap(ui, r.right_center() - vec2(4., 0.), key);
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
fn track(ui: &Ui, id: Id, at: Pos2, on: bool) {
    let k = motion::level(ui.ctx(), id.with("knob"), on, false);
    let off = if graphite::active(){Color32::from_gray(88)}else if IS_LIGHT.get() {
        Color32::from_gray(138)
    } else {
        Color32::from_rgb(83, 101, 122)
    };
    let color = motion::mix(off, button_color(), k);
    ui.painter()
        .rect_filled(Rect::from_center_size(at, vec2(36., 21.)), 11, color);
    ui.painter()
        .circle_filled(at + vec2(15. * k - 7.5, 0.), 8., Color32::WHITE);
}
pub fn toggle(ui: &mut Ui, v: &mut bool, name: &str) -> Response {
    let label = ui.painter().layout(
        name.into(),
        font(15.),
        txt_color(),
        (ui.available_width() - 56.).max(40.),
    );
    let (r, mut b) = line(ui, (label.size().y + 10.).max(36.));
    if b.clicked() {
        *v = !*v;
        b.mark_changed()
    }
    b.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *v, name));
    track(ui, b.id.with(name), r.right_center() - vec2(22., 0.), *v);
    ui.painter().galley(
        r.left_center() + vec2(4., -label.size().y / 2.),
        label,
        txt_color(),
    );
    b
}
pub(super) use toggle as wrapped_toggle;
pub fn switch(ui: &mut Ui, on: bool) -> Response {
    let (r, b) = ui.allocate_exact_size(vec2(38., 32.), Sense::click());
    track(ui, b.id, r.center(), on);
    b.on_hover_cursor(CursorIcon::PointingHand)
}
pub fn check(ui: &Ui, at: Pos2, v: bool) {
    let r = Rect::from_center_size(at, Vec2::splat(19.));
    if v {
        ui.painter().rect_filled(r, 6, button_color());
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
    let k = motion::level(ui.ctx(), b.id.with(label), selected, false);
    let color = motion::mix(dim_color(), acc_color(), k);
    ui.painter()
        .circle_stroke(at, 9., Stroke::new(1.6_f32, color));
    if k > 0. {
        ui.painter().circle_filled(at, 5. * k, color);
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
    let b = action(ui, ico, label, false, "chevron-right");
    egui::containers::menu::SubMenu::new().show(ui, &b, show);
}
pub fn command(ui: &mut Ui, ico: &str, label: &str, danger: bool, checked: bool) -> Response {
    action(ui, ico, label, danger, if checked { "check" } else { "" })
}
fn action(ui: &mut Ui, ico: &str, label: &str, danger: bool, tail: &str) -> Response {
    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    let b = b.on_hover_cursor(CursorIcon::PointingHand);
    let checked = tail == "check";
    let k = motion::level(
        ui.ctx(),
        b.id.with(("menu", ico)),
        b.hovered() || b.has_focus(),
        true,
    );
    if checked || k > 0. {
        ui.painter().rect_filled(
            r,
            8,
            acc_color().gamma_multiply(if checked { 0.08 + 0.05 * k } else { 0.1 * k }),
        );
    }
    let ink = if danger {
        bad_color()
    } else if checked || b.hovered() {
        acc_color()
    } else {
        dim_color()
    };
    mark(ui, r.left_center() + vec2(16., 0.), ico, 17., ink);
    let width = (r.width() - if tail.is_empty() { 42. } else { 64. }).max(1.);
    truncated(
        ui,
        r.left_center() + vec2(36., 0.),
        label,
        font(14.),
        if danger { bad_color() } else { txt_color() },
        width,
    );
    if !tail.is_empty() {
        mark(ui, r.right_center() - vec2(14., 0.), tail, 16., ink);
    }
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    if b.hovered()
        && ui
            .painter()
            .layout_no_wrap(label.into(), font(14.), txt_color())
            .size()
            .x
            > width
    {
        b.on_hover_text(label)
    } else {
        b
    }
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
    track(
        ui,
        resp.id.with(label),
        r.right_center() - vec2(22., 0.),
        *value,
    );
    if let Some(b) = b {
        ui.painter()
            .galley(pos + vec2(0., a.size().y + 2.), b, dim_color());
    }
    ui.painter().galley(pos, a, txt_color());
    resp
}

#[cfg(test)]
mod polish_tests {
    use super::*;
    #[test]
    fn narrow_rows_expand_and_tabs_do_not_move_on_selection() {
        let ctx = Context::default();
        theme(&ctx);
        for light in [false, true] {
            IS_LIGHT.set(light);
            palette(&ctx, light);
            for scale in [1., 1.25, 1.5, 2.] {
                ctx.set_pixels_per_point(scale);
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 690.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        ui.scope_builder(
                            UiBuilder::new()
                                .max_rect(Rect::from_min_size(ui.cursor().min, vec2(224., 560.))),
                            |ui| {
                                assert!((ui.available_width() - 224.).abs() < 1.);
                                let mut on = false;
                                let a = toggle(
                                    ui,
                                    &mut on,
                                    "Получать уведомления о новых сообщениях в обсуждениях",
                                )
                                .rect;
                                assert!(a.height() > 40.);
                                let b = row(ui, "bell", "Уведомления и звуки", "Mattermost").rect;
                                assert!(
                                    b.height() > ROW && b.top() >= a.bottom(),
                                    "scale {scale} a {a:?} b {b:?}"
                                );
                                let inactive = tab(ui, "Уведомления", false).rect;
                                let active = tab(ui, "Уведомления", true).rect;
                                assert_eq!(inactive.size(), active.size());
                                assert!(active.left() >= a.left() && active.right() <= a.right());
                                let select = command(ui, "check", "Выбрать", false, false).rect;
                                let selected = command(ui, "check", "Выбрать", false, true).rect;
                                assert_eq!(select.size(), selected.size());
                            },
                        );
                    });
                });
            }
        }
        IS_LIGHT.set(false);
    }
}
