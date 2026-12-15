//! Shared Unicode editor for both timelines, message edits and the scheduler.
use super::*;
use egui::text::{CCursor, CCursorRange};
const FORMATS: [(&str, &str, &str); 10] = [
    ("B", "Полужирный", "Bold"),
    ("I", "Курсив", "Italic"),
    ("S", "Зачёркнутый", "Strike"),
    ("H", "Заголовок", "Heading"),
    ("↗", "Ссылка", "Link"),
    ("‹›", "Код", "Code"),
    ("{ }", "Блок кода", "Code block"),
    ("❯", "Цитата", "Quote"),
    ("•", "Список", "List"),
    ("1.", "Нумерация", "Numbered list"),
];
#[derive(Clone, Copy)]
enum Op {
    Format(usize),
    Undo,
    Redo,
    Copy,
    Cut,
    Paste(bool),
    All,
}
fn range(start: usize, end: usize) -> CCursorRange {
    CCursorRange::two(CCursor::new(start), CCursor::new(end))
}
fn chars(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}
fn edit(s: &str, a: usize, b: usize, k: usize) -> (String, CCursorRange) {
    let mut left = chars(s, 0, a);
    let mut right = s.chars().skip(b).collect::<String>();
    let part = chars(s, a, b);
    if matches!(k, 3 | 7..=9) {
        let prefix = |i: usize| match k {
            3 => "## ".into(),
            7 => "> ".into(),
            8 => "- ".into(),
            _ => format!("{}. ", i + 1),
        };
        let off = left.rfind('\n').map_or(0, |i| i + 1);
        let start = left[..off].chars().count();
        let block = format!("{}{}", &left[off..], part);
        left.truncate(off);
        let clear = block
            .split('\n')
            .enumerate()
            .all(|(i, l)| l.starts_with(&prefix(i)));
        let out = block
            .split('\n')
            .enumerate()
            .map(|(i, l)| {
                if clear {
                    l[prefix(i).len()..].to_string()
                } else {
                    format!("{}{l}", prefix(i))
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let end = start + out.chars().count();
        return (
            format!("{left}{out}{right}"),
            range(if a == b { end } else { start }, end),
        );
    }
    let (pre, post) = match k {
        0 => ("**", "**"),
        1 => ("_", "_"),
        2 => ("~~", "~~"),
        4 => ("[", "](https://)"),
        5 => ("\u{60}", "\u{60}"),
        _ => ("\u{60}\u{60}\u{60}\n", "\n\u{60}\u{60}\u{60}"),
    };
    if left.ends_with(pre) && right.starts_with(post) {
        left.truncate(left.len() - pre.len());
        right.drain(..post.len());
        let start = left.chars().count();
        return (
            format!("{left}{part}{right}"),
            range(start, start + part.chars().count()),
        );
    }
    if let Some(inner) = part.strip_prefix(pre).and_then(|v| v.strip_suffix(post)) {
        return (
            format!("{left}{inner}{right}"),
            range(a, a + inner.chars().count()),
        );
    }
    let shift = pre.chars().count();
    (
        format!("{left}{pre}{part}{post}{right}"),
        range(a + shift, b + shift),
    )
}
pub(super) fn expanded(ui: &Ui, id: Id, body: &str, width: f32, size: u8) -> bool {
    ui.data(|d| d.get_temp::<bool>(id.with("format")).unwrap_or_default())
        || body.contains('\n')
        || ui.fonts_mut(|f| {
            f.layout(
                body.into(),
                font(size.into()),
                txt_color(),
                (width - 14.).max(20.),
            )
            .rows
            .len()
                > 1
        })
}
pub(super) fn toggle(ui: &mut Ui, id: Id, l: Lang) {
    let key = id.with("format");
    let mut open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or_default();
    let b = ui
        .add(Button::selectable(open, "Aa").min_size(vec2(32., 29.)))
        .on_hover_text(l.t("Форматирование", "Formatting"));
    if b.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(key, open));
        ui.memory_mut(|m| m.request_focus(id))
    }
}
pub(super) struct Outcome {
    pub response: Response,
    pub image: bool,
    pub submit: bool,
}
#[cfg(windows)]
fn clipboard_has(image: bool) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsClipboardFormatAvailable(format: u32) -> i32;
    }
    // Query only the standard Unicode text and DIB formats on menu opening.
    unsafe {
        IsClipboardFormatAvailable(13) != 0
            || image && (IsClipboardFormatAvailable(8) != 0 || IsClipboardFormatAvailable(17) != 0)
    }
}
#[cfg(not(windows))]
fn clipboard_has(_: bool) -> bool {
    true
}
fn menu(
    ui: &mut Ui,
    l: Lang,
    selected: bool,
    undo: bool,
    redo: bool,
    images: bool,
    cmd: &mut Option<Op>,
) {
    let t = |a, b| l.t(a, b);
    for (label, enabled, event) in [
        (t("Отменить", "Undo"), undo, Op::Undo),
        (t("Повторить", "Redo"), redo, Op::Redo),
        (t("Вырезать", "Cut"), selected, Op::Cut),
        (t("Копировать", "Copy"), selected, Op::Copy),
        (
            t("Вставить", "Paste"),
            clipboard_has(images),
            Op::Paste(false),
        ),
        (
            t("Вставить как текст", "Paste as text"),
            clipboard_has(false),
            Op::Paste(true),
        ),
        (t("Выделить всё", "Select all"), true, Op::All),
    ] {
        if ui.add_enabled(enabled, Button::new(label)).clicked() {
            *cmd = Some(event);
            ui.close()
        }
    }
    ui.menu_button(t("Форматирование", "Formatting"), |ui| {
        for (k, (_, ru, en)) in FORMATS.iter().enumerate() {
            if ui.button(t(ru, en)).clicked() {
                *cmd = Some(Op::Format(k));
                ui.close_kind(UiKind::Menu);
            }
        }
    });
}
pub(super) struct Field<'a> {
    pub id: Id,
    pub hint: &'a str,
    pub size: u8,
    pub lang: Lang,
    pub focus: bool,
    pub submit: Option<bool>,
    pub images: bool,
}
impl Field<'_> {
    pub fn show(&self, ui: &mut Ui, body: &mut String) -> Outcome {
        self.with_room(ui, body, ui.ctx().content_rect().height() - 198.)
    }
    pub fn with_room(&self, ui: &mut Ui, body: &mut String, room: f32) -> Outcome {
        let start = ui.cursor().top();
        let Self {
            id,
            hint,
            size,
            lang: l,
            focus,
            submit,
            images,
        } = *self;
        let mut cmd = None;
        let focused = ui.memory(|m| m.has_focus(id));
        let mut enter = false;
        let ime = id.with("preedit");
        let mut composing = focused && ui.data(|d| d.get_temp::<bool>(ime)).unwrap_or_default();
        ui.input(|i| {
            for e in &i.events {
                if let Event::Ime(ev) = e {
                    composing = focused && matches!(ev,ImeEvent::Preedit(s) if !s.is_empty());
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(ime, composing));
        if focused && !composing && !Popup::is_any_open(ui.ctx()) {
            ui.input_mut(|i| {
                for (mods, key, k) in [
                    (Modifiers::CTRL, Key::B, 0),
                    (Modifiers::CTRL, Key::I, 1),
                    (Modifiers::CTRL | Modifiers::ALT, Key::K, 4),
                ] {
                    if i.consume_key(mods, key) {
                        cmd = Some(Op::Format(k))
                    }
                }

                if let Some(ctrl) = submit
                    && !i.events.iter().any(|e| matches!(e, Event::Ime(_)))
                {
                    i.events.retain(|e| {
                        if let Event::Key {
                            key: Key::Enter,
                            pressed: true,
                            modifiers,
                            repeat,
                            ..
                        } = e
                            && !modifiers.shift
                            && !modifiers.alt
                            && modifiers.ctrl == ctrl
                        {
                            enter |= !repeat;
                            return false;
                        }
                        true
                    });
                }
            });
        }
        let bar = ui
            .data(|d| d.get_temp::<bool>(id.with("format")))
            .unwrap_or_default();
        if bar {
            ui.horizontal_wrapped(|ui| {
                for (i, (label, ru, en)) in FORMATS.iter().enumerate() {
                    let b = ui
                        .add(Button::new(RichText::new(*label).size(14.)).min_size(vec2(25., 26.)))
                        .on_hover_text(l.t(ru, en));
                    if b.clicked() {
                        cmd = Some(Op::Format(i))
                    }
                }
            });
        }
        let f = font(size.into());
        let width = ui.available_width().max(20.);
        let line = ui.fonts_mut(|fnt| fnt.row_height(&f));
        // Use the active viewport. The panel still has the previous frame's height.
        let window = ui.ctx().content_rect().height();
        let toolbar = (ui.cursor().top() - start).max(0.);
        let limit = (window * 0.5 - 40.)
            .min(room - toolbar)
            .floor()
            .max(line.ceil());
        // Round once at a real row boundary. Rounding each row independently
        // accumulates several spare pixels at fractional Windows scale factors.
        let measured = ui.fonts_mut(|fonts| {
            fonts.layout(body.clone(), f.clone(), txt_color(), (width - 12.).max(8.))
        });
        let full = measured.size().y.ceil().max(line.ceil());
        let overflow = full > limit;
        let height = if overflow {
            let count = measured
                .rows
                .partition_point(|row| row.rect().bottom() <= limit);
            measured
                .rows
                .get(count.saturating_sub(1))
                .map_or(line, |row| row.rect().bottom())
        } else {
            full
        };
        let width = if overflow {
            (width - 12.).max(20.)
        } else {
            width
        };
        let dimensions = (width, limit, ui.ctx().pixels_per_point());
        let resized = ui.data_mut(|d| {
            let key = id.with("editor_size");
            let old = d.get_temp::<(f32, f32, f32)>(key);
            d.insert_temp(key, dimensions);
            old != Some(dimensions)
        });
        ui.add_space(8.);
        // A ScrollArea normally paints beyond its bounds for widget shadows. In
        // a text field this leaks the tops of glyphs from the next line.
        let clip_margin = ui.visuals().clip_rect_margin;
        ui.visuals_mut().clip_rect_margin = 0.;
        let original = ui.spacing().scroll;
        let style = &mut ui.spacing_mut().scroll;
        style.floating = false;
        style.bar_width = 8.;
        style.bar_inner_margin = 3.;
        style.bar_outer_margin = 1.;
        style.handle_min_length = 22.;
        use egui::scroll_area::{ScrollBarVisibility, ScrollSource};
        let scroll = ScrollArea::vertical()
            .id_salt(id.with("lines"))
            .auto_shrink([false, true])
            .max_height(height)
            .min_scrolled_height(height)
            .animated(false)
            .scroll_source(ScrollSource::SCROLL_BAR | ScrollSource::MOUSE_WHEEL)
            .scroll_bar_visibility(if overflow {
                ScrollBarVisibility::AlwaysVisible
            } else {
                ScrollBarVisibility::AlwaysHidden
            });
        let out = scroll.show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            let mut out = TextEdit::multiline(body)
                .id(id)
                .hint_text(small(hint))
                .desired_width((width - 12.).max(8.))
                .font(f)
                .desired_rows(1)
                .frame(false)
                .margin(Margin::symmetric(6, 0))
                .char_limit(65535)
                .show(ui);
            let r = &mut out.response;
            if focus {
                r.request_focus()
            }
            let n = body.chars().count();
            let mut cursor = out.state.cursor.char_range().unwrap_or_else(|| range(n, n));
            if r.secondary_clicked()
                && cursor.is_empty()
                && let Some(p) = r.interact_pointer_pos()
            {
                cursor = CCursorRange::one(out.galley.cursor_from_pos(p - out.galley_pos));
                out.state.cursor.set_char_range(Some(cursor));
            }
            let span = cursor.as_sorted_char_range();
            let (a, b) = (span.start.min(n), span.end.min(n));
            let mut image = false;
            r.context_menu(|ui| {
                let history = out.state.undoer();
                let current = (cursor, body.clone());
                menu(
                    ui,
                    l,
                    a != b,
                    history.has_undo(&current),
                    history.has_redo(&current),
                    images,
                    &mut cmd,
                )
            });
            if let Some(op) = cmd {
                let mut history = out.state.undoer();
                let before = (cursor, body.clone());
                let mut after = None;
                match op {
                    Op::All => cursor = range(0, n),
                    Op::Undo => {
                        if let Some((c, text)) = history.undo(&before).cloned() {
                            cursor = c;
                            *body = text;
                            r.mark_changed()
                        }
                    }
                    Op::Redo => {
                        if let Some((c, text)) = history.redo(&before).cloned() {
                            cursor = c;
                            *body = text;
                            r.mark_changed()
                        }
                    }
                    Op::Copy | Op::Cut => {
                        ui.ctx().copy_text(chars(body, a, b));
                        if matches!(op, Op::Cut) {
                            after = Some((
                                format!("{}{}", chars(body, 0, a), chars(body, b, n)),
                                range(a, a),
                            ))
                        }
                    }
                    Op::Format(k) => after = Some(edit(body, a, b, k)),
                    Op::Paste(plain) => {
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            if let Ok(text) = cb.get_text() {
                                let text = text.replace("\r\n", "\n");
                                let end = a + text.chars().count();
                                after = Some((
                                    format!("{}{}{}", chars(body, 0, a), text, chars(body, b, n)),
                                    range(end, end),
                                ))
                            } else {
                                image = images && !plain
                            }
                        }
                    }
                }
                if let Some((text, c)) = after
                    && text.chars().count() <= 65535
                {
                    history.add_undo(&before);
                    *body = text;
                    cursor = c;
                    history.add_undo(&(cursor, body.clone()));
                    r.mark_changed();
                }
                out.state.set_undoer(history);
                out.state.cursor.set_char_range(Some(cursor));
                r.request_focus();
                ui.ctx().request_repaint();
            }
            if cmd.is_some() || r.secondary_clicked() {
                out.state.store(ui.ctx(), id)
            }
            let drag = r.dragged_by(PointerButton::Primary);
            if drag
                && overflow
                && let Some(p) = ui.input(|i| i.pointer.interact_pos())
            {
                let clip = ui.clip_rect();
                let dy = (p.y - clip.bottom()).max(0.) + (p.y - clip.top()).min(0.);
                if dy != 0. {
                    ui.scroll_with_delta_animation(
                        vec2(0., -dy.clamp(-line * 2., line * 2.)),
                        style::ScrollAnimation::none(),
                    );
                    ui.ctx().request_repaint();
                }
            }
            if (r.changed()
                || r.gained_focus()
                || r.has_focus() && resized
                || r.dragged_by(PointerButton::Primary)
                || r.has_focus()
                    && ui.input(|i| {
                        i.events
                            .iter()
                            .any(|e| matches!(e, Event::Key { pressed: true, .. }))
                    })
                || focus)
                && let Some(c) = out.cursor_range
            {
                let caret = out
                    .galley
                    .pos_from_cursor(c.primary)
                    .translate(out.galley_pos.to_vec2());
                ui.scroll_to_rect_animation(caret, None, style::ScrollAnimation::none())
            }
            Outcome {
                response: out.response,
                image,
                submit: enter,
            }
        });
        ui.spacing_mut().scroll = original;
        ui.visuals_mut().clip_rect_margin = clip_margin;
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                id.with("geometry"),
                (out.inner_rect, out.content_size.y, out.state.offset.y),
            )
        });
        ui.add_space(8.);
        if out
            .inner_rect
            .contains(ui.input(|i| i.pointer.hover_pos().unwrap_or(Pos2::ZERO)))
            && out.content_size.y > out.inner_rect.height()
        {
            ui.input_mut(|i| {
                i.raw_scroll_delta = Vec2::ZERO;
                i.smooth_scroll_delta = Vec2::ZERO;
            })
        }
        out.inner
    }
}
#[test]
fn format_toggles_preserve_unicode() {
    for k in 0..10 {
        let input = "ёж 🎨";
        let (text, r) = edit(input, 0, 4, k);
        let span = r.as_sorted_char_range();
        assert_eq!(edit(&text, span.start, span.end, k).0, input);
    }
    assert_eq!(edit("", 0, 0, 0).1.primary.index, 2);
    assert_eq!(edit("а\nб", 0, 3, 9).0, "1. а\n2. б")
}

#[test]
fn growing_editor_scroll_and_drag() {
    let ctx = Context::default();
    let _app = App::new(&ctx, false);
    let id = Id::new("editor_test");
    let draw = |lines: usize, width: f32, height: f32, events: Vec<Event>| {
        let mut body = (1..=lines)
            .map(|i| format!("Строка {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(place(0., 0., width, height)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    Field {
                        id,
                        hint: "",
                        size: 15,
                        lang: Lang(false),
                        focus: false,
                        submit: Some(false),
                        images: false,
                    }
                    .show(ui, &mut body);
                });
            },
        );
        ctx.data(|d| d.get_temp::<(Rect, f32, f32)>(id.with("geometry")))
            .unwrap()
    };
    let one = draw(1, 370., 580., vec![]).0.height();
    let ten = draw(10, 370., 580., vec![]).0.height();
    let low = draw(50, 370., 580., vec![]).0.height();
    let high = draw(50, 900., 1150., vec![]).0.height();
    println!("editor height: {one} {ten} {low} {high}");
    assert!(one < 30. && ten > one * 8. && low <= 251. && high > 450.);
    let (r, full, _) = draw(50, 370., 580., vec![]);
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let scroll = |n| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0., n),
        modifiers: Modifiers::NONE,
    };
    let (_, _, wheel) = draw(
        50,
        370.,
        580.,
        vec![Event::PointerMoved(r.center()), scroll(-96.)],
    );
    assert!(wheel > 0.);
    let bar = pos2(r.right() + 6., r.bottom() - 10.);
    draw(50, 370., 580., vec![Event::PointerMoved(bar)]);
    draw(50, 370., 580., vec![pointer(bar, true)]);
    let (_, _, bottom) = draw(50, 370., 580., vec![Event::PointerMoved(bar)]);
    println!("wheel {wheel} track {bottom} max {}", full - r.height());
    assert!(bottom > wheel);
    let top = pos2(bar.x, r.top() + 4.);
    draw(50, 370., 580., vec![Event::PointerMoved(top)]);
    let (_, _, drag) = draw(50, 370., 580., vec![pointer(top, false)]);
    assert!(drag < bottom);
    let pt = r.min + vec2(10., 10.);
    draw(50, 370., 580., vec![Event::PointerMoved(pt)]);
    draw(50, 370., 580., vec![pointer(pt, true)]);
    let end = r.left_bottom() + vec2(60., 40.);
    draw(50, 370., 580., vec![Event::PointerMoved(end)]);
    let mut moved = 0.;
    for _ in 0..10 {
        moved = draw(50, 370., 580., vec![Event::PointerMoved(end)]).2;
    }
    let range = TextEdit::load_state(&ctx, id)
        .unwrap()
        .cursor
        .char_range()
        .unwrap();
    println!(
        "drag selection {} chars, offset {moved}",
        range.as_sorted_char_range().len()
    );
    assert!(moved > drag && !range.is_empty());
}
