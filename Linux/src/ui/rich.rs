use super::*;
use egui::text::{LayoutJob, TextFormat};
use pulldown_cmark::{Event as E, Options, Parser, Tag, TagEnd};
use std::ops::Range;

pub(super) struct Body {
    pub job: LayoutJob,
    pub icons: Vec<(usize, String)>,
    pub links: Vec<(Range<usize>, String)>,
    pub mentions: Vec<(Range<usize>, String)>,
    pub code: Vec<String>,
}
impl Body {
    pub fn scaled(mut self, size: u8) -> Self {
        if size != 15 {
            for section in &mut self.job.sections {
                section.format.font_id.size *= f32::from(size) / 15.;
            }
        }
        self
    }
}
pub(super) const TONES: [&str; 6] = [
    "",
    "_light_skin_tone",
    "_medium_light_skin_tone",
    "_medium_skin_tone",
    "_medium_dark_skin_tone",
    "_dark_skin_tone",
];
pub(super) fn emoji(name: &str) -> String {
    if let Some(e) = emojis::get(name) {
        return e.as_str().into();
    }
    let (root, shade) = TONES
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(|(i, suffix)| name.strip_suffix(suffix).map(|base| (base, i)))
        .min_by_key(|(base, _)| base.len())
        .unwrap_or((name, 0));
    let lookup = match root {
        "thinking_face" => "thinking",
        "rolling_on_the_floor_laughing" => "rofl",
        "robot_face" => "robot",
        "face_with_rolling_eyes" => "roll_eyes",
        "slightly_smiling_face" => "slightly_smiling_face",
        "hugging_face" => "hugs",
        "face_palm" => "facepalm",
        "star-struck" => "star_struck",
        "thumbsup" => "+1",
        "thumbsdown" => "-1",
        other => other,
    };
    if let Some(e) = emojis::get_by_shortcode(crate::controller::quick::display(lookup)) {
        return e
            .skin_tones()
            .and_then(|mut it| it.nth(shade))
            .unwrap_or(e)
            .as_str()
            .to_string();
    }
    format!(":{name}:")
}
fn expand(t: &str) -> String {
    let mut out = String::new();
    let mut tail = t;
    while let Some((before, next)) = tail.split_once(':') {
        out.push_str(before);
        if let Some((name, rest)) = next.split_once(':')
            && name.len() <= 72
            && !name.is_empty()
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+-_".contains(&c))
            && !emoji(name).starts_with(':')
        {
            out.push_str(&emoji(name));
            tail = rest
        } else {
            out.push(':');
            tail = next
        }
    }
    out.push_str(tail);
    out
}
pub(super) fn safe(url: &str) -> bool {
    !url.chars().any(|c| c.is_control() || c == '\\')
        && url::Url::parse(url).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
fn syntax(job: &mut LayoutJob, t: &str, f: &TextFormat) {
    for word in t.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_') {
        let mut style = f.clone();
        let clean = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
        if matches!(
            clean,
            "let"
                | "pub"
                | "mut"
                | "if"
                | "else"
                | "true"
                | "false"
                | "fn"
                | "async"
                | "await"
                | "for"
                | "while"
                | "import"
                | "class"
                | "def"
                | "const"
                | "return"
                | "function"
                | "var"
                | "match"
                | "use"
                | "struct"
                | "impl"
                | "from"
                | "SELECT"
                | "FROM"
                | "WHERE"
        ) {
            style.color = acc_color()
        } else if !clean.is_empty() && clean.bytes().all(|b| b.is_ascii_digit()) {
            style.color = ok_color()
        }
        job.append(word, 0., style);
    }
}
// Reserve equal column widths only for compact tables. Wide tables still wrap.
fn columns(text: &str) -> std::collections::VecDeque<Vec<usize>> {
    let mut tables = std::collections::VecDeque::new();
    if !text.contains('|') || !text.contains("---") {
        return tables;
    }
    let mut widths = Vec::new();
    let mut column = 0;
    let mut len = 0;
    for evt in Parser::new_ext(text, Options::ENABLE_TABLES) {
        match evt {
            E::Start(Tag::Table(align)) => {
                widths = vec![0; align.len().min(64)];
                column = 0;
            }
            E::Start(Tag::TableCell) => len = 0,
            E::Text(s) | E::Code(s) if !widths.is_empty() => len += s.chars().count(),
            E::End(TagEnd::TableCell) => {
                if let Some(w) = widths.get_mut(column) {
                    *w = (*w).max(len.min(28))
                }
                column += 1;
            }
            E::End(TagEnd::TableHead | TagEnd::TableRow) => column = 0,
            E::End(TagEnd::Table) => tables.push_back(std::mem::take(&mut widths)),
            _ => {}
        }
    }
    tables
}
pub(super) fn shortcode(s: &str) -> Option<&str> {
    let s = s.strip_prefix(':')?;
    let n = s.as_bytes().iter().take(65).position(|v| *v == b':')?;
    let name = &s[..n];
    (n > 0
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-_".contains(&b))
        && (name == "100" || name.bytes().any(|b| !b.is_ascii_digit())))
    .then_some(name)
}
// Keep byte offsets stable for the composer. Otherwise CommonMark turns
// :_name_: into emphasis, and can split one shortcode into multiple events.
pub(super) fn protect_names(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('_') || text.contains('\x01') {
        return text.into();
    }
    let mut bytes = None;
    // Preserve Markdown destinations. Bare URLs still need protection
    // because CommonMark can otherwise split them at underscores.
    let mut link_dest = false;
    for (i, ch) in text.char_indices() {
        if ch.is_whitespace() || ch == ')' || ch == '>' {
            link_dest = false;
        }
        if ch == '<' || (ch == '(' && text[..i].ends_with(']')) {
            link_dest = true
        }
        if ch != ':' || link_dest {
            continue;
        }
        if let Some(name) = shortcode(&text[i..])
            && name.contains('_')
        {
            let buf = bytes.get_or_insert_with(|| text.as_bytes().to_vec());
            for b in &mut buf[i + 1..i + 1 + name.len()] {
                if *b == b'_' {
                    *b = 1
                }
            }
        }
    }
    match bytes {
        None => text.into(),
        Some(v) => String::from_utf8(v).expect("ASCII substitution").into(),
    }
}
pub(super) fn render(text: &str, width: f32) -> Body {
    let source = protect_names(text);
    let restore = |v: &mut pulldown_cmark::CowStr<'_>| {
        if matches!(source, std::borrow::Cow::Owned(_)) && v.contains('\x01') {
            *v = v.replace('\x01', "_").into();
        }
    };
    let mut tables = columns(text);
    let mut widths = Vec::new();
    let mut column = 0;
    let mut cell_start = 0;
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut fmt = TextFormat::simple(font(15.), txt_color());
    let mut stack = Vec::new();
    let mut mentions = Vec::new();
    let mut links = Vec::new();
    let mut code = Vec::<String>::new();
    let mut block = false;
    let mut pending = false;
    let mut link = None;
    let mut lists = Vec::new();
    let mut chars = 0;
    let mut icons = Vec::new();
    for (mut evt, span) in Parser::new_ext(
        &source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS,
    )
    .into_offset_iter()
    {
        match &mut evt {
            E::Text(v) | E::Code(v) | E::Html(v) | E::InlineHtml(v) => restore(v),
            E::Start(Tag::Link { dest_url, .. }) => restore(dest_url),
            _ => {}
        }
        if pending && !matches!(evt, E::End(_)) && !job.text.is_empty() {
            job.append("\n", 0., fmt.clone());
            chars += 1;
            pending = false;
        }
        match evt {
            E::Start(tag) => {
                stack.push(fmt.clone());
                match tag {
                    Tag::Strong => fmt.font_id = semibold(fmt.font_id.size),
                    Tag::Emphasis => fmt.italics = true,
                    Tag::Strikethrough => fmt.strikethrough = Stroke::new(1_f32, dim_color()),
                    Tag::Heading { level, .. } => {
                        fmt.font_id = semibold((24. - level as u8 as f32 * 1.6).max(16.))
                    }
                    Tag::BlockQuote(_) => {
                        fmt.color = dim_color();
                        job.append("▏ ", 0., fmt.clone());
                        chars += 2;
                    }
                    Tag::CodeBlock(_) => {
                        block = true;
                        fmt.font_id = FontId::monospace(14.);
                        fmt.background = field_color();
                        code.push(String::new());
                    }
                    Tag::List(n) => lists.push(n),
                    Tag::Item => {
                        // CommonMark treats a solitary '+' as an empty list item.
                        let prefix = if text[span].trim() == "+" {
                            "+".to_owned()
                        } else if let Some(Some(n)) = lists.last_mut() {
                            let v = format!("{n}. ");
                            *n += 1;
                            v
                        } else {
                            "• ".into()
                        };
                        let prefix = format!(
                            "{}{prefix}",
                            "  ".repeat(lists.len().saturating_sub(1).min(10))
                        );
                        chars += prefix.chars().count();
                        job.append(&prefix, 0., fmt.clone())
                    }
                    Tag::Table(_) => {
                        widths = tables.pop_front().unwrap_or_default();
                        column = 0;
                        fmt.font_id = FontId::monospace(14.);
                    }
                    Tag::TableHead => fmt.color = acc_color(),
                    Tag::TableCell => cell_start = chars,
                    Tag::Link { dest_url, .. } if safe(&dest_url) => {
                        link = Some((chars, dest_url.to_string()));
                        fmt.color = acc_color();
                        fmt.underline = Stroke::new(1_f32, acc_color())
                    }
                    _ => {}
                }
            }
            E::End(tag) => {
                match tag {
                    TagEnd::Link => {
                        if let Some((start, url)) = link.take() {
                            links.push((start..chars, url))
                        }
                    }
                    TagEnd::CodeBlock => {
                        block = false;
                        pending = true
                    }
                    TagEnd::List(_) => {
                        lists.pop();
                        pending = true
                    }
                    TagEnd::TableCell => {
                        column += 1;
                        if column < widths.len() {
                            let n = widths[column - 1].saturating_sub(chars - cell_start);
                            let sep = format!("{} │ ", " ".repeat(n));
                            job.append(
                                &sep,
                                0.,
                                TextFormat::simple(FontId::monospace(14.), dim_color()),
                            );
                            chars += n + 3;
                        } else if widths.is_empty() {
                            job.append(" │ ", 0., fmt.clone());
                            chars += 3;
                        }
                    }
                    TagEnd::Paragraph
                    | TagEnd::Item
                    | TagEnd::BlockQuote(_)
                    | TagEnd::Heading(_) => pending = true,
                    TagEnd::TableHead | TagEnd::TableRow => {
                        column = 0;
                        pending = true
                    }
                    _ => {}
                }
                if let Some(old) = stack.pop() {
                    fmt = old
                }
            }
            E::Text(s) if block => {
                if let Some(chunk) = code.last_mut() {
                    chunk.push_str(&s);
                }
                let body = s.trim_end_matches('\n');
                syntax(&mut job, body, &fmt);
                chars += body.chars().count()
            }
            E::Code(s) => {
                let mut f = fmt.clone();
                f.font_id = FontId::monospace(14.);
                f.background = field_color();
                chars += s.chars().count();
                job.append(&s, 0., f)
            }
            E::Html(s) | E::InlineHtml(s) => {
                chars += s.chars().count();
                job.append(&s, 0., fmt.clone());
            }
            E::Text(s) => {
                // In ordinary Markdown a doubled backslash is an escape. Recover the
                // Windows network prefix from the source span only in plain text.
                if s.starts_with('\\')
                    && span.start > 0
                    && text.as_bytes()[span.start - 1] == b'\\'
                    && text[..span.start - 1]
                        .chars()
                        .next_back()
                        .is_none_or(|c| c.is_whitespace() || c == '(')
                    && text[span.start + 1..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
                {
                    job.append("\\", 0., fmt.clone());
                    chars += 1;
                }
                let body = if s.contains("://") {
                    s.split_inclusive(char::is_whitespace)
                        .map(|w| {
                            if w.contains("://") {
                                w.to_string()
                            } else {
                                expand(w)
                            }
                        })
                        .collect()
                } else {
                    expand(&s)
                };
                for word in body.split_inclusive(char::is_whitespace) {
                    let mut f = fmt.clone();
                    let clean = word.trim_end();
                    if link.is_none() && word.contains('@') && !safe(clean) {
                        let hits = crate::controller::navigation::names(word);
                        if !hits.is_empty() {
                            let mut offset = 0;
                            for (bytes, name) in hits {
                                let prefix = &word[offset..bytes.start];
                                append_icons(&mut job, &mut icons, &mut chars, prefix, fmt.clone());
                                let value = &word[bytes.clone()];
                                let end = chars + value.chars().count();
                                mentions.push((chars..end, name));
                                let mut pin = fmt.clone();
                                pin.color = acc_color();
                                pin.background = selected_color().gamma_multiply(0.55);
                                job.append(value, 0., pin);
                                chars = end;
                                offset = bytes.end;
                            }
                            let tail = &word[offset..];
                            append_icons(&mut job, &mut icons, &mut chars, tail, fmt.clone());
                            continue;
                        }
                    }
                    if clean.starts_with('#') {
                        f.color = acc_color();
                        f.background = selected_color()
                    }
                    let mut clean = if clean.ends_with(':') && clean.contains("://") {
                        clean
                    } else {
                        clean.trim_end_matches(['.', ',', '!', ':', ';', '…'])
                    };
                    if clean.ends_with(')')
                        && clean.matches(')').count() > clean.matches('(').count()
                    {
                        clean = &clean[..clean.len() - 1];
                    }
                    if link.is_none() && safe(clean) {
                        f.color = acc_color();
                        links.push((chars..chars + clean.chars().count(), clean.to_owned()))
                    }
                    if clean.contains("://") || (word.is_ascii() && !word.contains(':')) {
                        chars += word.chars().count();
                        job.append(word, 0., f);
                        continue;
                    }
                    append_icons(&mut job, &mut icons, &mut chars, word, f);
                }
            }
            E::SoftBreak | E::HardBreak => pending = true,
            E::Rule => {
                job.append("─────────", 0., fmt.clone());
                chars += 9;
                pending = true
            }
            E::TaskListMarker(ok) => {
                job.append(if ok { "☑ " } else { "☐ " }, 0., fmt.clone());
                chars += 2
            }
            _ => {}
        }
    }
    Body {
        job,
        links,
        mentions,
        code,
        icons,
    }
}
pub(super) fn channel_text(
    ui: &mut Ui,
    text: &str,
    m: &mut media::Media,
    list: &[Emoji],
) -> Option<String> {
    let b = render(text.trim(), ui.available_width()).scaled(14);
    let r = ui.add(
        Label::new(b.job.clone())
            .wrap()
            .selectable(false)
            .sense(Sense::click()),
    );
    paint(ui, &r, &b, m, list);
    channel_link(ui, &r, &b)
}

// The title and subtitle share one click target. Only actual, visible link glyphs
// should override the normal action of opening channel information.
fn channel_link(ui: &Ui, r: &Response, body: &Body) -> Option<String> {
    if body.links.is_empty() {
        return None;
    }
    let pos = r.hover_pos()?;
    if !r.rect.contains(pos) {
        return None;
    }
    let layout = ui.fonts_mut(|f| f.layout_job(body.job.clone()));
    let mut offset = 0;
    for row in &layout.rows {
        let local = pos - r.rect.min - row.pos.to_vec2();
        if local.y >= 0. && local.y < row.size.y {
            let i = row
                .glyphs
                .iter()
                .position(|g| g.logical_rect().x_range().contains(local.x))?;
            if layout.elided && i + 1 == row.glyphs.len() {
                return None;
            }
            let (_, url) = body
                .links
                .iter()
                .find(|(range, _)| range.contains(&(offset + i)))?;
            r.clone()
                .on_hover_text(url)
                .on_hover_cursor(CursorIcon::PointingHand);
            return r.clicked().then(|| url.clone());
        }
        offset += row.char_count_including_newline();
    }
    None
}

pub(super) fn channel_header(
    ui: &Ui,
    head: &Response,
    text: &str,
    width: f32,
    m: &mut media::Media,
    list: &[Emoji],
) -> Option<String> {
    if width < 8. {
        return None;
    }
    // Keep only the current heading in RAM. The same layout is reused while the feed scrolls.
    let slot = head.id.with("channel-heading");
    let key = Id::new((
        text,
        width.to_bits(),
        txt_color(),
        dim_color(),
        acc_color(),
        ui.ctx().pixels_per_point().to_bits(),
    ));
    type Cached = (Id, std::sync::Arc<Body>);
    let cached = ui.data(|d| d.get_temp::<Cached>(slot));
    let b = if let Some((old, b)) = cached
        && key == old
    {
        b
    } else {
        let mut b = render(text.trim(), width).scaled(13);
        b.job.wrap.max_rows = 1;
        b.job.wrap.break_anywhere = true;
        b.job.break_on_newline = false;
        for section in &mut b.job.sections {
            if section.format.color == txt_color() {
                section.format.color = dim_color()
            }
        }
        let galley = ui.fonts_mut(|f| f.layout_job(b.job.clone()));
        b.icons.retain(|(i, _)| {
            galley
                .rows
                .first()
                .is_some_and(|row| *i + usize::from(galley.elided) < row.glyphs.len())
        });
        let b = std::sync::Arc::new(b);
        ui.data_mut(|d| d.insert_temp(slot, (key, b.clone())));
        b
    };
    let galley = ui.fonts_mut(|f| f.layout_job(b.job.clone()));
    let mut r = head.clone();
    r.rect = Rect::from_min_size(
        head.rect.left_top() + vec2(0., 34. - galley.size().y * 0.5),
        galley.size(),
    );
    ui.painter()
        .with_clip_rect(head.rect)
        .galley(r.rect.min, galley, dim_color());
    paint(ui, &r, &b, m, list);
    channel_link(ui, &r, &b)
}
pub(super) fn preview(ui: &mut Ui, body: &str, m: &mut media::Media, list: &[Emoji]) {
    let b = render(body, ui.available_width());
    let r = ui.add(Label::new(b.job.clone()).wrap().selectable(false));
    paint(ui, &r, &b, m, list);
}
pub(super) fn paint(ui: &Ui, r: &Response, b: &Body, m: &mut media::Media, list: &[Emoji]) {
    if b.icons.is_empty() || !ui.is_rect_visible(r.rect) {
        return;
    }
    let layout = ui.fonts_mut(|f| f.layout_job(b.job.clone()));
    for (i, name) in &b.icons {
        let mut cursor = egui::text::CCursor::new(*i);
        cursor.prefer_next_row = true;
        let p = layout.pos_from_cursor(cursor);
        let after = layout.pos_from_cursor(egui::text::CCursor::new(*i + 1));
        let span = (after.left() - p.left()).clamp(8., p.height().max(8.));
        let at = r.rect.min + vec2(p.left() + span * 0.5, p.center().y);
        let rect = Rect::from_center_size(at, Vec2::splat(span));
        if ui.is_rect_visible(rect) {
            popup::draw_glyph(ui, m, list, name, at, span - 0.5);
            if ui.rect_contains_pointer(rect) {
                r.clone().on_hover_text(name);
            }
        }
    }
}
pub(super) fn link_at(ui: &Ui, r: &Response, b: &Body) -> Option<String> {
    if b.links.is_empty() {
        return None;
    }
    let at = r.hover_pos()?;
    let galley = ui.fonts_mut(|f| f.layout_job(b.job.clone()));
    let index = galley.cursor_from_pos(at - r.rect.min).index;
    let url = b
        .links
        .iter()
        .find(|(range, _)| range.contains(&index))?
        .1
        .clone();
    r.clone()
        .on_hover_text(&url)
        .on_hover_cursor(CursorIcon::PointingHand);
    r.clicked().then_some(url)
}
pub(super) const SEARCH_BACKGROUND: Color32 = Color32::from_rgb(249, 202, 91);
pub(super) const SEARCH_TEXT: Color32 = Color32::from_rgb(28, 34, 41);
pub(super) fn highlight(job: &mut egui::text::LayoutJob, query: &str) {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return;
    }
    let text = job.text.to_lowercase();
    if text.len() != job.text.len() {
        return;
    }
    let hits: Vec<_> = text
        .match_indices(&q)
        .map(|(at, v)| at..at + v.len())
        .filter(|r| job.text.get(r.clone()).is_some())
        .collect();
    if hits.is_empty() {
        return;
    }
    for part in std::mem::take(&mut job.sections) {
        let mut begin = part.byte_range.start;
        let end = part.byte_range.end;
        for hit in &hits {
            if hit.end <= begin {
                continue;
            }
            if hit.start >= end {
                break;
            }
            if begin < hit.start {
                let mut p = part.clone();
                p.byte_range = begin..hit.start;
                job.sections.push(p)
            }
            let mut p = part.clone();
            p.byte_range = begin.max(hit.start)..end.min(hit.end);
            p.format.background = SEARCH_BACKGROUND;
            p.format.color = SEARCH_TEXT;
            begin = p.byte_range.end;
            job.sections.push(p);
        }
        if begin < end {
            let mut p = part;
            p.byte_range = begin..end;
            job.sections.push(p)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn network_path_visible() {
        for input in [r"\\host\share", r"Путь: \\host\отдел"] {
            assert_eq!(render(input, 600.).job.text, input);
        }
        assert_eq!(render(r"\*literal\*", 600.).job.text, "*literal*");
    }
    #[test]
    fn blocks_and_link_punctuation() {
        let b = render(
            "~~~rs\nlet a = 1;\n~~~\n\n~~~js\nalert('x');\n~~~\n\n(слово) https://example.org/a(b).",
            470.,
        );
        assert_eq!(b.code, ["let a = 1;\n", "alert('x');\n"]);
        assert_eq!(b.links[0].1, "https://example.org/a(b)");
    }
    #[test]
    fn compact_table_columns_align() {
        let b = render("| Вывод | Код |\n| --- | --- |\n| Да | 200 |", 360.);
        let lines = b.job.text.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0].chars().position(|v| v == '│'),
            lines[1].chars().position(|v| v == '│')
        );
        assert!(lines[1].ends_with("200"));
    }
    #[test]
    fn plus_and_scheduled_preview() {
        for raw in ["+", "+ ", "++", "+1", "C++", "+\n+\n+", "\n+\r\n"] {
            let b = render(raw, 300.);
            assert_eq!(b.job.text.trim(), raw.trim(), "{raw:?}");
        }
        for raw in ["+ item", "- item", "* item"] {
            assert_eq!(render(raw, 300.).job.text, "• item")
        }
        assert_eq!(render("1. item", 300.).job.text, "1. item");
        assert_eq!(render("> +", 300.).job.text, "▏ +");
        assert_eq!(render("[+](https://example.test/)", 300.).job.text, "+");
        assert_eq!(render("```\n+\n```", 300.).job.text.trim(), "+");
        let b = render(":tangerine: :1c-git-compare: `:tangerine:`", 300.);
        assert_eq!(
            b.icons.iter().map(|v| v.1.as_str()).collect::<Vec<_>>(),
            ["🍊", "1c-git-compare"]
        );
        assert!(b.job.text.contains(":tangerine:"));
    }
    #[test]
    fn emoji_slots() {
        assert_eq!(emoji("thumbsup_medium_dark_skin_tone"), "👍🏾");
        let b = render(
            "🎉 👩🏽‍💻 :custom_team: :+1_medium_light_skin_tone: `:smile:`",
            350.,
        );
        assert_eq!(
            b.icons.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(),
            ["🎉", "👩🏽‍💻", "custom_team", "👍🏼"]
        );
        assert!(b.job.text.contains(":smile:"));
    }
    #[test]
    fn no_active_content() {
        let r = render(
            "**bold** ~~old~~ [test](javascript:alert) [ok](https://example.invalid) :rocket:",
            400.,
        );
        assert_eq!(r.links.len(), 1);
        assert_eq!(r.icons[0].1, "🚀");
        assert!(!safe("file:///C:/test"));
        assert!(!safe("https://x@evil.com"))
    }
}

#[test]
fn channel21_markdown_clicks_and_safe_targets() {
    let ctx = Context::default();
    let mut app = App::new(&ctx, false);
    let text =
        "Инструкция [по настройке](https://example.test/a) и [подробнее](https://example.test/b)";
    let mut target = None;
    let mut click = None;
    for pressed in [None, None, Some(true), Some(false)] {
        let mut raw = RawInput {
            screen_rect: Some(place(0., 0., 240., 340.)),
            ..Default::default()
        };
        if let Some(pressed) = pressed {
            let pos = target.unwrap();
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
        let out = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.set_width(158.);
                click = channel_text(ui, text, &mut app.media, &[]);
            });
        });
        if target.is_none() {
            for shape in out.shapes {
                if let Shape::Text(t) = shape.shape {
                    assert!(!t.galley.text().contains("https://"));
                    assert!(t.galley.rows.len() > 1);
                    let row = t.galley.rows.last().unwrap();
                    target = Some(t.pos + row.rect().center().to_vec2());
                }
            }
        }
    }
    assert_eq!(click.as_deref(), Some("https://example.test/b"));
    assert!(
        render(
            "[путь](file:///a) [скрипт](javascript:alert) [логин](https://user@example.test)",
            180.
        )
        .links
        .is_empty()
    );
}

#[test]
fn channel21_compact_heading_link_only_on_label() {
    let ctx = Context::default();
    let mut media = media::Media::default();
    let mut hit = None;
    for (x, expected) in [(25., Some("https://example.test/a")), (212., None)] {
        for pressed in [None, Some(true), Some(false)] {
            let mut raw = RawInput {
                screen_rect: Some(place(0., 0., 420., 130.)),
                ..Default::default()
            };
            if let Some(pressed) = pressed {
                let pos = pos2(x + 8., 42.);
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
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let (_, head) = ui.allocate_exact_size(vec2(300., 47.), Sense::click());
                    hit = channel_header(
                        ui,
                        &head,
                        "[Справка](https://example.test/a) и текст",
                        285.,
                        &mut media,
                        &[],
                    );
                });
            });
        }
        assert_eq!(hit.as_deref(), expected);
    }
}

#[test]
fn media26_markup() {
    for s in [
        ":team_ok:",
        ":_team_:",
        ":a_b_c:",
        ":team_ok::team_ok:",
        "**:team_ok:**",
        "@person:team_ok:",
        "Привет:team_ok:",
        ":a-b:",
        ":_one:",
        ":one_:",
        ":ok_hand_custom:",
        ":x:",
    ] {
        let b = render(s, 180.);
        assert_eq!(
            b.icons.len(),
            if s.contains("::") { 2 } else { 1 },
            "{s} {:?}",
            b.job.text
        );
    }
}

fn append_icons(
    job: &mut LayoutJob,
    icons: &mut Vec<(usize, String)>,
    chars: &mut usize,
    word: &str,
    f: TextFormat,
) {
    use unicode_segmentation::UnicodeSegmentation;
    let mut rest = word;
    let mut start = 0;
    while !rest.is_empty() {
        let g = rest.graphemes(true).next().unwrap();
        let custom = shortcode(rest);
        let len = if let Some(name) = custom {
            name.len() + 2
        } else {
            g.len()
        };
        if icons.len() < 128 && (custom.is_some() || (!g.is_ascii() && emojis::get(g).is_some())) {
            let plain = &word[start..word.len() - rest.len()];
            job.append(plain, 0., f.clone());
            *chars += plain.chars().count();
            icons.push((*chars, custom.unwrap_or(g).to_string()));
            let mut reserved = f.clone();
            reserved.font_id = font(18.);
            reserved.color = Color32::TRANSPARENT;
            job.append("\u{2003}", 0., reserved);
            *chars += 1;
            start = word.len() - rest.len() + len;
        }
        rest = &rest[len..];
    }
    *chars += word[start..].chars().count();
    job.append(&word[start..], 0., f);
}

#[test]
fn media26_code_links_and_names() {
    let b = render(
        "**:_demo_icon_:** @member:demo_cat: \u{1f60a} \x60:_literal_:\x60 [manual](https://example.invalid/:_docs_:) https://example.invalid/:_demo_icon_: ",
        520.,
    );
    assert_eq!(
        b.icons.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
        ["_demo_icon_", "demo_cat", "😊"]
    );
    assert!(b.job.text.contains(":_literal_:"));
    assert_eq!(
        b.links
            .iter()
            .map(|(_, url)| url.as_str())
            .collect::<Vec<_>>(),
        [
            "https://example.invalid/:_docs_:",
            "https://example.invalid/:_demo_icon_:"
        ]
    );
    assert_eq!(b.mentions.len(), 1);
    assert!(!b.job.text.contains('\x01'));
}
