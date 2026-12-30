//! Shared Unicode editor for both timelines, message edits and the scheduler.
use super::*;
use egui::text::{CCursor, CCursorRange};
const FORMATS: [(&str, &str, &str); 10] = [
    ("B", "Полужирный", "Bold"),
    ("I", "Курсив", "Italic"),
    ("S", "Зачёркнутый", "Strike"),
    ("H", "Заголовок", "Heading"),
    ("↗", "Ссылка", "Link"),
    ("‹›", "Код в строке", "Inline code"),
    ("{ }", "Отдельный блок кода", "Separate code block"),
    ("❯", "Цитата", "Quote"),
    ("•", "Список", "List"),
    ("1.", "Нумерация", "Numbered list"),
];
#[derive(Clone, Copy)]
enum Op {
    Substitute,
    Format(usize),
    Undo,
    Redo,
    Copy,
    Cut,
    Paste(paste::Kind),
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
// egui 0.33 stops the selection foreground at the *start* of the last
// glyph on continued rows. Keep its cursor, copy range and background.
// Only repair the affected glyph vertices in this widget's painted copy.
pub(super) fn finish_selection(
    ui: &Ui,
    original: &std::sync::Arc<Galley>,
    first_shape: Option<usize>,
) {
    use std::sync::Arc;
    if original.rows.len() < 2 {
        return;
    }
    let ink = ui.visuals().selection.stroke.color;
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|layers| {
        let Some(list) = layers.get_mut(layer) else {
            return;
        };
        let end = list.next_idx().0;
        for i in (first_shape.unwrap_or(end.saturating_sub(1))..end).rev() {
            let mut found = false;
            list.mutate_shape(egui::layers::ShapeIdx(i), |shape| {
                let Shape::Text(t) = &mut shape.shape else {
                    return;
                };
                if !Arc::ptr_eq(&original.job, &t.galley.job)
                    || Arc::ptr_eq(original, &t.galley)
                    || original.rows.len() != t.galley.rows.len()
                {
                    return;
                }
                found = true;
                // The selection painter adds one quad to each selected row.
                // Requiring it on the next row excludes the actual end of the range.
                let selected = |n: usize| {
                    t.galley.rows[n].visuals.mesh.vertices.len()
                        == original.rows[n].visuals.mesh.vertices.len() + 4
                };
                let Some(first) = (0..original.rows.len()).find(|&n| selected(n)) else {
                    return;
                };
                let last = (first + 1..original.rows.len())
                    .take_while(|&n| selected(n))
                    .last()
                    .unwrap_or(first);
                if first == last {
                    return;
                }
                let text = Arc::make_mut(&mut t.galley);
                for n in first..last {
                    let source = &original.rows[n];
                    let Some(tail) = source.glyphs.last() else {
                        continue;
                    };
                    let row = Arc::make_mut(&mut text.rows[n].row);
                    let glyphs = &source.visuals.glyph_vertex_range;
                    let vertices = &mut row.visuals.mesh.vertices;
                    // Selecting just the newline must not color the preceding word.
                    let left = vertices[source.visuals.mesh.vertices.len()].pos.x;
                    if left >= source.size.x && source.size.x > 0. {
                        vertices[glyphs.clone()]
                            .copy_from_slice(&source.visuals.mesh.vertices[glyphs.clone()]);
                    } else if let Some(slice) =
                        vertices.get_mut((tail.first_vertex as usize).max(glyphs.start)..glyphs.end)
                    {
                        for v in slice {
                            v.color = ink
                        }
                    }
                }
            });
            if found {
                break;
            }
        }
    })
}
pub(super) fn editor_lift(
    ctx: &Context,
    body: &str,
    list: &[Emoji],
    width: f32,
    buttons: f32,
    size: u8,
    room: f32,
    formatting:bool,
) -> f32 {
    let f = font(size.into());
    let line = ctx.fonts_mut(|fonts| fonts.row_height(&f)).ceil();
    let icons = inline_icons(body, list);
    let single = !formatting && width >= 395.
        && !body.contains('\n')
        && shape(ctx, body, &icons, &f, (width - buttons - 48.).max(8.))
            .rows
            .len()
            <= 1;
    if single {
        return 0.;
    }
    let measured = shape(ctx, body, &icons, &f, (width - 12.).max(8.));
    let limit = (ctx.content_rect().height() * 0.5 - 40.)
        .min(room)
        .floor()
        .max(line);
    let rows = measured
        .rows
        .partition_point(|r| r.rect().bottom() <= limit);
    let height = measured
        .rows
        .get(rows.saturating_sub(1))
        .map_or(line, |r| r.rect().bottom().ceil())
        .max(line);
    height + 22.
}
pub(super) fn bar_height(ctx: &Context, id: Id, open: bool) -> f32 {
    motion::composer_lift(ctx, id.with("bar-height"), if open { 32. } else { 0. }, 0.)
}

// The action row is a separate child. Its width and animation never affect
// the TextEdit ID, selection, wrapping or the pinned send controls.
pub(super) fn toolbar(ui: &mut Ui, id: Id, l: Lang, height: f32) -> Option<usize> {
    if height <= 0. {
        return None;
    }
    let start = ui.cursor().min;
    let width = ui.available_width();
    let clip = place(start.x, start.y, width, height);
    ui.add_space(height);
    let alpha = ((height - 16.) / 16.).clamp(0., 1.);
    if alpha <= 0. || width < 24. {
        return None;
    }
    let mut bar = ui.new_child(UiBuilder::new().id_salt(id.with("tools")).max_rect(clip));
    bar.shrink_clip_rect(clip);
    bar.multiply_opacity(alpha);
    let ui = &mut bar;
    let step = ((width - 6.) / 10.).clamp(26., 32.);
    let capacity = (((width - 6.) / step + 0.001).floor() as usize).clamp(1, FORMATS.len());
    let direct = if capacity < FORMATS.len() {
        capacity - 1
    } else {
        capacity
    };
    let mut cmd = None;
    let icon = [
        "bold", "italic", "", "", "link", "code", "", "quote", "list", "",
    ];
    let mid = clip.center().y;
    for i in 0..capacity {
        let at = pos2(start.x + 3. + step * (i as f32 + 0.5), mid);
        let rect = Rect::from_center_size(at, vec2(step - 2., 26.));
        let more = i >= direct;
        let (label, ru, en) = FORMATS[i];
        let r = ui
            .interact(rect, id.with(("format-tool", i, more)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let tip = if more {
            l.t("Другие действия", "More formatting")
        } else {
            l.t(ru, en)
        };
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 7, selected_color());
        }
        let color = if r.hovered() {
            acc_color()
        } else {
            txt_color()
        };
        if more {
            mark(ui, at, "ellipsis", 17., color);
            Popup::menu(&r).show(|ui| {
                for (j, (_, ru, en)) in FORMATS.iter().enumerate().skip(direct) {
                    if ui.button(l.t(ru, en)).clicked() {
                        cmd = Some(j);
                        ui.close();
                    }
                }
            });
        } else {
            if icon[i].is_empty() {
                ui.painter()
                    .text(at, Align2::CENTER_CENTER, label, semibold(14.), color);
                if i == 2 {
                    ui.painter()
                        .hline(at.x - 6.0..=at.x + 6., at.y, Stroke::new(1.3_f32, color));
                }
            } else {
                mark(ui, at, icon[i], 16., color);
            }
            if r.clicked() {
                cmd = Some(i)
            }
        }
        if i == 3 || i == 6 {
            ui.painter().vline(
                at.x + step * 0.5,
                mid - 6.0..=mid + 6.,
                Stroke::new(1_f32, line_color()),
            );
        }
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(id.with(("qa-tool", i)), rect));
        r.on_hover_text(tip);
    }
    ui.painter().hline(
        clip.left()..=clip.right(),
        clip.bottom() - 1.,
        Stroke::new(1_f32, line_color()),
    );
    cmd
}
pub(super) fn toggle(ui: &mut Ui, id: Id, l: Lang) {
    let key = id.with("format");
    let mut open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or_default();
    let b = ui
        .add(Button::selectable(open, "Aa").min_size(vec2(32., 29.)))
        .on_hover_text(l.t("Форматирование", "Formatting"));
    #[cfg(test)]
    ui.ctx().data_mut(|d|d.insert_temp(id.with("qa-aa"),b.rect));
    if b.clicked() {
        open = !open;
        ui.ctx().request_repaint();
        ui.data_mut(|d| d.insert_temp(key, open));
        ui.memory_mut(|m| m.request_focus(id))
    }
}
pub(super) struct Outcome {
    pub response: Response,
    pub image: bool,
    pub submit: bool,
}
fn paste_button(
    ui: &mut Ui,
    kind: paste::Kind,
    sequence: u32,
    enabled: bool,
    button: Button<'_>,
) -> Response {
    // When clipboard formats change mid-click, the row under the pointer
    // can become a different command. Do not reuse the previous press.
    ui.push_id(("paste", kind, sequence), |ui| ui.add_enabled(enabled, button)).inner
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
    ui.set_width(218_f32.min((ui.ctx().content_rect().width() - 28.).max(152.)));
    ui.spacing_mut().item_spacing.y = 2.;
    let sequence = paste::clipboard_sequence();
    let text = paste::text_available();
    let attachment = images && paste::binary();
    let primary = paste::primary(text, attachment, false);
    for (label, enabled, event) in [
        (t("Отменить", "Undo"), undo, Op::Undo),
        (t("Повторить", "Redo"), redo, Op::Redo),
        (t("Вырезать", "Cut"), selected, Op::Cut),
        (t("Копировать", "Copy"), selected, Op::Copy),
        (
            if attachment { t("Вставить как текст", "Paste as text") } else { t("Вставить", "Paste") },
            text,
            Op::Paste(paste::Kind::Text),
        ),
        (
            if attachment && paste::files_available() {
                t("Вставить файлы", "Paste files")
            } else {
                t("Вставить изображение", "Paste image")
            },
            attachment,
            Op::Paste(paste::Kind::Attachment),
        ),
        (t("Выделить всё", "Select all"), true, Op::All),
    ] {
        if let Op::Paste(kind) = event
            && !enabled && (primary.is_some() || kind == paste::Kind::Attachment)
        {
            continue;
        }
        if matches!(event, Op::Cut) {
            ui.separator();
        }
        let key = match event {
            Op::Undo => desktop_text!("Ctrl+Z","⌘Z"),
            Op::Redo => desktop_text!("Ctrl+Y","⇧⌘Z"),
            Op::Cut => desktop_text!("Ctrl+X","⌘X"),
            Op::Copy => desktop_text!("Ctrl+C","⌘C"),
            Op::Paste(kind) if primary == Some(kind) => desktop_text!("Ctrl+V","⌘V"),
            Op::All => desktop_text!("Ctrl+A","⌘A"),
            _ => "",
        };
        let button = Button::new(label)
            .shortcut_text(key)
            .min_size(vec2(ui.available_width(), 30.));
        let response = match event {
            Op::Paste(kind) => paste_button(ui, kind, sequence, enabled, button),
            _ => ui.add_enabled(enabled, button),
        };
        if response.clicked() {
            if matches!(event, Op::Paste(_)) && paste::clipboard_sequence() != sequence {
                ui.close();
                continue;
            }
            *cmd = Some(event);
            ui.close()
        }
    }
    ui.separator();
    kit::submenu(
        ui,
        "bold",
        t("Форматирование", "Formatting"),
        |ui| {
            for (k, (_, ru, en)) in FORMATS.iter().enumerate() {
                if ui.button(t(ru, en)).clicked() {
                    *cmd = Some(Op::Format(k));
                    ui.close_kind(UiKind::Menu);
                }
            }
        },
    );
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

// Keep one cursor index per original scalar. Only the painted layout changes.
// Clipboard, drafts, undo and the transport always see the original Markdown.
#[derive(Debug)]
struct Glyph {
    start: usize,
    end: usize,
    name: String,
    bytes: std::ops::Range<usize>,
}
fn inline_icons(body: &str, list: &[Emoji]) -> Vec<Glyph> {
    use pulldown_cmark::{Event as Md, Tag, TagEnd};
    use unicode_segmentation::UnicodeSegmentation;
    let mut result = Vec::new();
    if !body.contains(':') && body.is_ascii() {
        return result;
    }
    let (mut byte, mut start, mut skip) = (0, 0, 0usize);
    let protected=rich::protect_names(body);
    for (ev, r) in pulldown_cmark::Parser::new(&protected).into_offset_iter() {
        match ev {
            Md::Start(Tag::CodeBlock(_) | Tag::Image { .. } | Tag::Link { .. }) => skip += 1,
            Md::End(TagEnd::CodeBlock | TagEnd::Image | TagEnd::Link) => {
                skip = skip.saturating_sub(1)
            }
            Md::Text(_) if skip == 0 && r.start >= byte => {
                start += body[byte..r.start].chars().count();
                byte = r.start;
                let mut url = false;
                while byte < r.end && result.len() < 192 {
                    let raw = &body[byte..r.end];
                    let g = raw.graphemes(true).next().unwrap();
                    if raw.starts_with("://") {
                        url = true
                    } else if g.trim().is_empty() {
                        url = false
                    }
                    let name = raw.strip_prefix(':').and_then(|v| {
                        if url {
                            return None;
                        }
                        let n = v.as_bytes().iter().take(65).position(|c| *c == b':')?;
                        let name = &v[..n];
                        (n > 0
                            && name
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"-_+".contains(&b))
                            && (!rich::emoji(name).starts_with(':')
                                || list.iter().any(|e| e.name == name)))
                        .then_some(name)
                    });
                    let part = if let Some(n) = name {
                        &raw[..n.len() + 2]
                    } else {
                        g
                    };
                    let end = start + part.chars().count();
                    if name.is_some() || (!g.is_ascii() && emojis::get(g).is_some()) {
                        result.push(Glyph {
                            start,
                            end,
                            name: name.unwrap_or(g).to_owned(),
                            bytes: byte..byte + part.len(),
                        });
                    }
                    byte += part.len();
                    start = end;
                }
                if result.len() == 192 {
                    break;
                }
            }
            _ => {}
        }
    }
    result
}
fn shape(
    ctx: &Context,
    raw: &str,
    icons: &[Glyph],
    f: &FontId,
    width: f32,
) -> std::sync::Arc<Galley> {
    let plain = TextFormat::simple(f.clone(), txt_color());
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut last = 0;
    for v in icons {
        job.append(&raw[last..v.bytes.start], 0., plain.clone());
        job.append(
            "\u{2003}",
            0.,
            TextFormat::simple(f.clone(), Color32::TRANSPARENT),
        );
        if v.end > v.start + 1 {
            job.append(
                &"\u{200b}".repeat(v.end - v.start - 1),
                0.,
                TextFormat::simple(font(0.1), Color32::TRANSPARENT),
            );
        }
        last = v.bytes.end;
    }
    job.append(&raw[last..], 0., plain);
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}
fn snap_icons(c: &mut CCursorRange, icons: &[Glyph], left: bool) {
    for edge in [&mut c.primary, &mut c.secondary] {
        if let Some(g) = icons
            .iter()
            .find(|g| g.start < edge.index && g.end > edge.index)
        {
            edge.index = if left { g.start } else { g.end }
        }
    }
}
pub(super) fn insert(ctx: &Context, id: Id, body: &mut String, text: &str) {
    let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let n = body.chars().count();
    let c = st.cursor.char_range().unwrap_or_else(|| range(n, n));
    let span = c.as_sorted_char_range();
    let (a, b) = (span.start.min(n), span.end.min(n));
    let end = a + text.chars().count();
    if end + n - b > 65535 {
        return;
    }
    let mut history = st.undoer();
    history.add_undo(&(c, body.clone()));
    *body = format!("{}{}{}", chars(body, 0, a), text, chars(body, b, n));
    st.cursor.set_char_range(Some(range(end, end)));
    history.add_undo(&(range(end, end), body.clone()));
    st.set_undoer(history);
    st.store(ctx, id);
}
impl Field<'_> {
    pub fn show(
        &self,
        ui: &mut Ui,
        body: &mut String,
        m: &mut media::Media,
        list: &[Emoji],
    ) -> Outcome {
        let open=ui.data(|d|d.get_temp::<bool>(self.id.with("format")).unwrap_or_default());
        let bar=bar_height(ui.ctx(),self.id,open);
        let action=toolbar(ui,self.id,self.lang,bar);
        self.with_room(ui, body, ui.ctx().content_rect().height() - 198. - bar, m, list,action)
    }
    pub fn with_room(
        &self,
        ui: &mut Ui,
        body: &mut String,
        room: f32,
        m: &mut media::Media,
        list: &[Emoji],
        action:Option<usize>,
    ) -> Outcome {
        let Self {
            id,
            hint,
            size,
            lang: l,
            focus,
            submit,
            images,
        } = *self;
        let mut cmd = action.map(Op::Format);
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
                    (Modifiers::COMMAND, Key::B, 0),
                    (Modifiers::COMMAND, Key::I, 1),
                    (Modifiers::COMMAND | Modifiers::ALT, Key::K, 4),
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
                            && (modifiers.command || modifiers.ctrl) == ctrl
                        {
                            enter |= !repeat;
                            return false;
                        }
                        true
                    });
                }
            });
        }
        let f = font(size.into());
        let width = ui.available_width().max(20.);
        let line = ui.fonts_mut(|fnt| fnt.row_height(&f));
        // Use the active viewport. The panel still has the previous frame's height.
        let window = ui.ctx().content_rect().height();
        let limit = (window * 0.5 - 40.)
            .min(room)
            .floor()
            .max(line.ceil());
        // Round once at a real row boundary. Rounding each row independently
        // accumulates several spare pixels at fractional Windows scale factors.
        let mut icons = inline_icons(body, list);
        let measured = shape(ui.ctx(), body, &icons, &f, (width - 12.).max(8.));
        if focused
            && !composing
            && !icons.is_empty()
            && let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), id)
            && let Some(mut cur) = st.cursor.char_range()
        {
            snap_icons(&mut cur, &icons, false);
            if cur.is_empty()
                && let Some(v) = icons.iter().find(|v| {
                    ui.input(|i| {
                        !i.modifiers.any()
                            && ((i.key_pressed(Key::Backspace) && cur.primary.index == v.end)
                                || (i.key_pressed(Key::Delete) && cur.primary.index == v.start))
                    })
                })
            {
                cur = range(v.start, v.end);
            }
            st.cursor.set_char_range(Some(cur));
            st.store(ui.ctx(), id);
        }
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
            let mut first = true;
            let mut original=measured.clone();
            let mut layouter = |ui: &Ui, txt: &dyn TextBuffer, w: f32| {
                if first && (w - (width - 12.).max(8.)).abs() < 0.1 && !overflow {
                    first = false;
                    return measured.clone();
                }
                first = false;
                icons = inline_icons(txt.as_str(), list);
                original=shape(ui.ctx(), txt.as_str(), &icons, &f, w);
                original.clone()
            };
            // TextEdit can move its cursor on the secondary press, before the popup opens.
            let keep = ui.input(|i|i.pointer.secondary_down() || i.pointer.secondary_released())
                .then(||TextEdit::load_state(ui.ctx(),id)?.cursor.char_range()).flatten()
                .filter(|v|!v.is_empty());
            let layer=ui.layer_id();
            let begin=ui.ctx().graphics(|g|g.get(layer).map_or(0,|p|p.next_idx().0));
            let mut out = TextEdit::multiline(body)
                .layouter(&mut layouter)
                .id(id)
                .hint_text(small(hint))
                .desired_width((width - 12.).max(8.))
                .font(f.clone())
                .desired_rows(1)
                .frame(false)
                .margin(Margin::symmetric(6, 0))
                .char_limit(65535)
                .show(ui);
            if out.cursor_range.is_some_and(|r|!r.is_empty()) {
                finish_selection(ui,&original,Some(begin));
            }
            if let Some(range)=keep && out.response.contains_pointer() && !out.response.changed() {
                out.state.cursor.set_char_range(Some(range));
                out.cursor_range=Some(range);
                out.state.clone().store(ui.ctx(),id);
            }
            let hit=super::spell::paint(ui,id,body,&out,out.state.cursor.char_range().map_or(0,|c|c.primary.index));
            let mut replace=None;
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
            let initial = cursor;
            snap_icons(
                &mut cursor,
                &icons,
                ui.input(|i| i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::Backspace)),
            );
            let snapped = cursor != initial;
            if snapped {
                out.state.cursor.set_char_range(Some(cursor));
                out.cursor_range = Some(cursor);
                ui.ctx().request_repaint();
            }
            for v in &icons {
                let mut k = CCursor::new(v.start);
                k.prefer_next_row = true;
                let here = out.galley.pos_from_cursor(k);
                let at = out.galley_pos + vec2(here.left() + 0.5 * f.size, here.center().y);
                if ui.is_rect_visible(Rect::from_center_size(at, Vec2::splat(line))) {
                    popup::draw_glyph(ui, m, list, &v.name, at, f.size.min(line - 1.));
                }
            }
            let span = cursor.as_sorted_char_range();
            let (a, b) = (span.start.min(n), span.end.min(n));
            let mut image = false;
            let correction = hit.as_ref().filter(|_|a==b).filter(|_|a==b).and_then(|h|
                h.anchor(&out.galley,out.galley_pos).map(|rect|(h,rect)));
            let mut popup = egui::Popup::context_menu(r);
            if let Some((_,rect)) = correction {
                popup = popup.anchor(rect).align(egui::RectAlign::TOP_START).gap(5.);
            }
            popup.show(|ui| {
                let history = out.state.undoer();
                let current = (cursor, body.clone());
                let actions = |ui: &mut Ui, cmd: &mut Option<Op>| {
                    menu(ui,l,a!=b,history.has_undo(&current),history.has_redo(&current),images,cmd)
                };
                if let Some((h,_)) = correction {
                    ui.spacing_mut().item_spacing.y=1.;
                    if let Some(value) = h.menu(ui,l) {
                        replace=Some(value);
                        cmd=Some(Op::Substitute);
                    }
                    kit::submenu(ui,"ellipsis",l.t("Правка","Edit"),|ui|actions(ui,&mut cmd));
                } else {actions(ui,&mut cmd);}
            });
            if let Some(op) = cmd {
                let mut history = out.state.undoer();
                let before = (cursor, body.clone());
                let mut after = None;
                match op {
                    Op::Substitute=>if let Some((lo,hi,word))=replace{
                        let d=word.chars().count();
                        let adjust=|i:usize|if i<lo{i}else if i<hi{lo+d}else{i-hi+lo+d};
                        let mut next=cursor;
                        next.primary.index=adjust(cursor.primary.index);
                        next.secondary.index=adjust(cursor.secondary.index);
                        after=Some((format!("{}{}{}",chars(body,0,lo),word,chars(body,hi,n)),next));
                    },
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
                    Op::Paste(paste::Kind::Attachment) => {
                        image = images && paste::binary();
                    }
                    Op::Paste(paste::Kind::Text) => {
                        // Do not turn a failed text lookup into an unsolicited attachment.
                        if let Ok(mut cb) = arboard::Clipboard::new()
                            && let Ok(text) = cb.get_text()
                            && !text.is_empty()
                        {
                            let text = text.replace("\r\n", "\n");
                            let end = a + text.chars().count();
                            after = Some((
                                format!("{}{}{}", chars(body, 0, a), text, chars(body, b, n)),
                                range(end, end),
                            ));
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
            if snapped || cmd.is_some() || r.secondary_clicked() {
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
fn paste_click_is_bound_to_command_and_clipboard_sequence() {
    use paste::Kind::{Attachment, Text};
    for (before, after, sequence, expected) in [
        (Text, Text, 31, true),
        (Attachment, Attachment, 31, true),
        (Text, Attachment, 31, false),
        (Attachment, Text, 31, false),
        (Text, Text, 32, false),
        (Attachment, Attachment, 32, false),
    ] {
        let ctx = Context::default();
        let draw = |kind, seq, events| {
            let mut result = (Pos2::ZERO, false);
            let input = RawInput { screen_rect: Some(place(0., 0., 400., 240.)), events, ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let r = paste_button(ui, kind, seq, true, Button::new("Paste"));
                    result = (r.rect.center(), r.clicked());
                });
            });
            result
        };
        let pos = draw(before, 31, vec![]).0;
        let click = |pressed| vec![
            Event::PointerMoved(pos),
            Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ];
        assert!(!draw(before, 31, click(true)).1);
        assert_eq!(draw(after, sequence, click(false)).1, expected, "{before:?} {after:?} {sequence}");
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
fn formatting22_full_selection_in_editor() {
    for source in ["Русский\nEnglish\n12345", "ш".repeat(75).as_str()] {
        let ctx = Context::default();
        let _app = App::new(&ctx, false);
        let id = Id::new("test-colors");
        let mut body = source.to_owned();
        for frame in 0..3 {
            let mut raw = RawInput {
                screen_rect: Some(place(0., 0., 248., 600.)),
                ..Default::default()
            };
            if frame > 0 {
                ctx.memory_mut(|m| m.request_focus(id));
                let mut state = TextEdit::load_state(&ctx, id).unwrap();
                let n = source.chars().count();
                state.cursor.set_char_range(Some(if frame == 1 {
                    range(0, n)
                } else {
                    range(n, 0)
                }));
                state.store(&ctx, id);
                raw.events.push(Event::Copy);
            }
            let out = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    Field {
                        id,
                        hint: "",
                        size: 16,
                        lang: Lang(false),
                        focus: false,
                        images: false,
                        submit: None,
                    }
                    .show(ui, &mut body, &mut media::Media::default(), &[]);
                });
            });
            if frame > 0 {
                let ink = ctx.style().visuals.selection.stroke.color;
                let g = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == source => Some(&t.galley),
                        _ => None,
                    })
                    .unwrap();
                assert!(g.rows.len() > 1);
                for (n, row) in g.rows.iter().enumerate() {
                    let glyphs = &row.visuals.mesh.vertices[row.visuals.glyph_vertex_range.clone()];
                    assert!(
                        !glyphs.is_empty() && glyphs.iter().all(|v| v.color == ink),
                        "line {n} of {source}"
                    );
                }
                assert!(
                    out.platform_output
                        .commands
                        .iter()
                        .any(|op| matches!(op,OutputCommand::CopyText(t) if t==source))
                );
            }
        }
    }
}
#[test]
fn beta21_right_click_selection(){
    let ctx=Context::default();
    let id=Id::new("secondary-click-test");
    let mut body=String::from("Пример текста");
    let mut draw=|events| {
        let mut bounds=Rect::NOTHING;
        let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,550.,500.)),events,..Default::default()},|ctx|{
            CentralPanel::default().show(ctx,|ui|{
                bounds=Field{id,hint:"",size:15,lang:Lang(false),focus:false,submit:Some(false),images:false}
                    .show(ui,&mut body,&mut media::Media::default(),&[]).response.rect;
            });
        });
        bounds
    };
    let r=draw(vec![]);
    let start=r.left_center()+vec2(6.,0.);
    let end=start+vec2(84.,0.);
    let click=|pos,button,pressed|vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE}];
    draw(click(start,PointerButton::Primary,true));
    draw(vec![Event::PointerMoved(end)]);
    draw(click(end,PointerButton::Primary,false));
    let value=||TextEdit::load_state(&ctx,id).unwrap().cursor.char_range().unwrap().as_sorted_char_range();
    let old=value();
    assert!(old.len()>4);
    for pressed in [true,false]{draw(click(start+vec2(27.,0.),PointerButton::Secondary,pressed));assert_eq!(value(),old);}
    draw(vec![]);assert_eq!(value(),old);
    assert!(Popup::is_any_open(&ctx));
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
                    .show(ui, &mut body, &mut media::Media::default(), &[]);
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

#[test]
fn tokens_are_atomic_and_code_and_links_stay_literal() {
    let wire = "Привет :custom_1: 👨‍💻 :smile: `:smile:` https://s.invalid/\n\n```\n:smile:\n```\n[тест](https://a.org/:smile:) :not_known:";
    let list = [Emoji {
        id: "custom".into(),
        name: "custom_1".into(),
    }];
    let v = inline_icons(wire, &list);
    assert_eq!(
        v.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["custom_1", "👨‍💻", "smile"]
    );
    let at = v[0].start + 1;
    let mut cur = range(at, at);
    snap_icons(&mut cur, &v, true);
    assert_eq!(cur.primary.index, v[0].start);
    let mut cur = range(at, at);
    snap_icons(&mut cur, &v, false);
    assert_eq!(cur.primary.index, v[0].end);
    assert_eq!(chars(wire, v[0].start, v[0].end), ":custom_1:");
}
