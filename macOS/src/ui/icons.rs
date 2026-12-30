//! Lucide Static ISC/MIT, offline 3x atlas, see docs/licenses/Lucide.txt.
use super::*;
const KEYS: &[&str] = &[
    "paperclip",
    "smile",
    "image",
    "send",
    "calendar-clock",
    "chevron-down",
    "chevron-right",
    "chevron-left",
    "chevron-up",
    "settings-2",
    "settings",
    "log-out",
    "panel-left",
    "search",
    "plus",
    "x",
    "lock",
    "hash",
    "star",
    "star-off",
    "messages-square",
    "message-square-text",
    "bookmark",
    "inbox",
    "at-sign",
    "ellipsis",
    "refresh-cw",
    "arrow-down",
    "arrow-left",
    "arrow-right",
    "reply",
    "pencil",
    "trash-2",
    "copy",
    "check",
    "check-check",
    "pin",
    "pin-off",
    "circle-alert",
    "cloud-off",
    "external-link",
    "panels-top-left",
    "panel-top-close",
    "list-filter",
    "eye",
    "eye-off",
    "menu",
    "clock-3",
    "users-round",
    "bell",
    "bell-off",
    "volume-2",
    "mic",
    "video",
    "clipboard",
    "copy-check",
    "chevrons-up-down",
    "circle-help",
    "corner-down-left",
    "monitor-up",
    "grip-vertical",
    "maximize-2",
    "minimize-2",
    "panel-right",
    "file-text",
    "square-pen",
    "bold",
    "italic",
    "code",
    "link",
    "quote",
    "list",
    "folder-open",
    "life-buoy",
    "sliders-horizontal",
    "calendar-days",
    "history",
    "layout-grid",
    "message-circle",
    "speech",
];
fn img(ctx: &Context, key: &'static str, bytes: &[u8]) -> Option<TextureHandle> {
    let id = Id::new(key);
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(t);
    }
    let mut png = image::load_from_memory(bytes).ok()?;
    if key == "mm_brand" {
        png = png.thumbnail(192, 192);
    }
    let buf = png.into_rgba8();
    let t = ctx.load_texture(
        key,
        ColorImage::from_rgba_unmultiplied(
            [buf.width() as usize, buf.height() as usize],
            buf.as_raw(),
        ),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}
pub(super) fn pixel_square(ui: &Ui, at: Pos2, size: f32) -> Rect {
    let p = ui.ctx().pixels_per_point();
    let size = (size * p).round() / p;
    let min = at - Vec2::splat(size * 0.5);
    Rect::from_min_size(
        pos2((min.x * p).round() / p, (min.y * p).round() / p),
        Vec2::splat(size),
    )
}
#[test]
fn all_icon_uvs_fit_atlas() {
    let png = include_bytes!("../../assets/icons.png");
    assert_eq!(
        (
            u32::from_be_bytes(png[16..20].try_into().unwrap()),
            u32::from_be_bytes(png[20..24].try_into().unwrap())
        ),
        (720, 576)
    );
    assert_eq!(KEYS.len(), 80);
}
pub(super) fn mark(ui: &Ui, at: Pos2, name: &str, size: f32, color: Color32) {
    if !ui.clip_rect().expand(size).contains(at) {
        return;
    }
    if name == "ktalk" {
        let id = Id::new("ktalk-brand");
        let texture = ui.ctx().data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
            let rgba = include_bytes!(concat!(env!("OUT_DIR"), "/ktalk.rgba"));
            let t = ui.ctx().load_texture("ktalk-brand", ColorImage::from_rgba_premultiplied([96, 96], rgba), TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            t
        });
        let side = if size == 18. { 21. } else { size };
        ui.painter().image(texture.id(), pixel_square(ui, at, side), Rect::from_min_max(Pos2::ZERO, pos2(1.,1.)), Color32::WHITE);
        return;
    }
    if name == "service-plug" {
        let scale = size / 24.;
        let pos = |x: f32, y: f32| at + vec2(x - 12., y - 12.) * scale;
        let pen = Stroke::new(1.95 * scale, color);
        let painter = ui.painter();
        for x in [8., 16.] {
            painter.line_segment([pos(x, 2.), pos(x, 8.)], pen);
        }
        painter.line_segment([pos(4., 8.), pos(20., 8.)], pen);
        painter.add(Shape::line(vec![pos(6., 8.), pos(6., 13.), pos(6.6, 15.),
            pos(8., 16.4), pos(10., 17.), pos(14., 17.), pos(16., 16.4),
            pos(17.4, 15.), pos(18., 13.), pos(18., 8.)], pen));
        painter.line_segment([pos(12., 17.), pos(12., 22.)], pen);
        return;
    }
    if name == "support" {
        let unit = size / 24.;
        let stroke = Stroke::new(unit * 1.95, color);
        let pos = |x: f32, y: f32| at + vec2(x - 12., y - 12.) * unit;
        let mut arch = vec![pos(3., 14.)];
        for i in 0..=22 {
            let a = std::f32::consts::PI * i as f32 / 22.;
            arch.push(pos(12. - 9. * a.cos(), 11.4 - 9. * a.sin()));
        }
        arch.push(pos(21., 16.));
        ui.painter().add(Shape::line(arch, stroke));
        for x in [3., 16.6] {
            ui.painter().rect_stroke(
                Rect::from_min_max(pos(x, 11.5), pos(x + 4.4, 18.3)),
                2,
                stroke,
                StrokeKind::Middle,
            );
        }
        ui.painter().add(Shape::line(
            vec![
                pos(20.8, 17.),
                pos(20.3, 19.),
                pos(19., 20.5),
                pos(17., 21.2),
                pos(12., 21.2),
            ],
            stroke,
        ));
        ui.painter()
            .circle_filled(pos(12., 21.2), 1.35 * unit, color);
        return;
    }
    let Some(index) = KEYS.iter().position(|v| *v == name) else {
        debug_assert!(false, "{name}");
        return;
    };
    if let Some(t) = img(ui.ctx(), "tools", include_bytes!("../../assets/icons.png")) {
        let uv = place(
            (index % 10) as f32 / 10.,
            (index / 10) as f32 / 8.,
            0.1,
            0.125,
        );
        ui.painter()
            .image(t.id(), pixel_square(ui, at, size), uv, color);
    }
}
pub(super) fn logo_service(ui: &Ui, at: Pos2, web: bool, small: bool) {
    let ctx = ui.ctx();
    let icon = if web {
        let side = if small { 22. } else { 27. };
        ui.painter().rect_filled(
            Rect::from_center_size(at, Vec2::splat(side)),
            7,
            Color32::from_rgb(50, 101, 179),
        );
        ui.painter().text(
            at,
            Align2::CENTER_CENTER,
            "eX",
            semibold(side * 0.52),
            Color32::WHITE,
        );
        return;
    } else {
        ctx.data(|d| d.get_temp::<TextureHandle>(Id::new("mm_brand")))
    };
    if let Some(t) = icon {
        let dims = t.size_vec2();
        let sz = if small { 21. } else { 26. };
        let rect = Rect::from_center_size(at, dims * (sz / dims.max_elem()));
        ui.painter().rect_filled(
            Rect::from_center_size(at, Vec2::splat(sz + 4.)),
            6,
            Color32::WHITE,
        );
        ui.painter().image(
            t.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        mark(ui, at, "messages-square", 21., acc_color());
    }
}
pub(super) fn load_brand(ctx: &Context) {
    // Only use a locally approved, unmodified logo supplied with the deployment.
    if let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("Mattermost.png")))
        && path.metadata().is_ok_and(|m| m.len() <= 512000)
        && let Ok(data) = std::fs::read(path)
        && data.starts_with(b"\x89PNG\r\n\x1a\n")
        && data.len() > 24
        && data[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|v| u32::from_be_bytes(*v) <= 1024)
    {
        let _ = img(ctx, "mm_brand", &data);
    }
}
pub(super) fn tool(ui: &mut Ui, name: &str, tip: &str, side: f32) -> Response {
    let (r, out) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let color = if !ui.is_enabled() {
        line_color()
    } else if out.is_pointer_button_down_on() {
        selected_color()
    } else if out.hovered() || out.has_focus() {
        field_color()
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(r.shrink(1.), 9, color);
    kit::focus_ring(ui, &out, r, 9);
    mark(
        ui,
        r.center(),
        name,
        if side >= 36. { 21. } else { 18. },
        if out.hovered() || out.has_focus() {
            acc_color()
        } else {
            dim_color()
        },
    );
    out.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
    out.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
}
pub(super) fn nav(ui: &mut Ui, key: &str, label: &str, on: bool, count: i64) -> Response {
    let (r, o) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    if on || o.hovered() || o.has_focus() {
        ui.painter()
            .rect_filled(r, 8, if on { selected_color() } else { field_color() });
    }
    mark(
        ui,
        r.left_center() + vec2(17., 0.),
        key,
        18.,
        if on { acc_color() } else { dim_color() },
    );
    truncated(
        ui,
        r.left_center() + vec2(36., -1.),
        label,
        semibold(14.),
        if on { acc_color() } else { txt_color() },
        r.width() - if count > 0 { 80. } else { 40. },
    );
    if count > 0 {
        let a = pos2(r.right() - 20., r.center().y);
        ui.painter()
            .rect_filled(Rect::from_center_size(a, vec2(32., 20.)), 10, button_color());
        ui.painter().text(
            a,
            Align2::CENTER_CENTER,
            if count > 99 {
                "99+".into()
            } else {
                count.to_string()
            },
            semibold(12.),
            Color32::WHITE,
        );
    }
    kit::focus_ring(ui, &o, r, 8);
    o.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, label));
    o.on_hover_cursor(CursorIcon::PointingHand)
}
