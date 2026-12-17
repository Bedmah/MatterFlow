use super::chats::{avatar, stamp};
use super::*;
use crate::controller::Chat;
use crate::controller::quote;
use std::collections::BTreeMap;
#[derive(Default, PartialEq)]
struct LayoutKey {
    channel: String,
    epoch: u64,
    version: u64,
    width: u32,
    scale: u32,
    text: u8,
    classic: bool,
    direct: bool,
    inline_dm: bool,
    link_cards: bool,
    scope: u64,
    light: bool,
    history_retry: bool,
    english: bool,
    hide: bool,
    unread: i64,
    dense: bool,
}
#[derive(Default)]
pub(super) struct LayoutCache {
    key: LayoutKey,
    rows: Vec<Row>,
    deletions: Vec<f32>,
    height: f32,
    bottom: bool,
    anchor: Option<(String, f32)>,
}
struct Row {
    signature: (String, i64, u64),
    index: usize,
    y: f32,
    h: f32,
    day: Option<String>,
    unread: bool,
    group: bool,
    own: bool,
    system: bool,
    header: bool,
    quote: Option<String>,
    body: rich::Body,
    text_size: Vec2,
    last_line: f32,
    footer_h: f32,
    bare: bool,
    time: String,
    files_h: f32,
    base_width: f32,
    inner_h: f32,
    inline: bool,
    cap: f32,
}
const META: f32 = 12.;
const HEAD: f32 = 14.;
const PAD: f32 = 12.;
const DATE: f32 = 32.;
const UNREAD: f32 = 25.;
const FOOT: f32 = 32.;
const AVATAR: f32 = 16.;
const GUTTER: f32 = 40.;
const EDGE: f32 = 14.;
const MENU: f32 = 30.;
const RADIUS: u8 = 14;
pub(super) fn author_color(id: &str) -> Color32 {
    let h = id
        .bytes()
        .fold(2166136261_u32, |h, x| (h ^ x as u32).wrapping_mul(16777619));
    let colors = if IS_LIGHT.get() {
        [
            [14, 95, 165],
            [121, 61, 163],
            [5, 108, 96],
            [156, 62, 69],
            [135, 81, 12],
            [44, 102, 57],
        ]
    } else {
        [
            [130, 198, 255],
            [206, 173, 255],
            [109, 220, 203],
            [255, 157, 174],
            [255, 200, 129],
            [150, 220, 164],
        ]
    };
    let [r, g, b] = colors[h as usize % colors.len()];
    Color32::from_rgb(r, g, b)
}
pub(super) fn outgoing() -> Color32 {
    if IS_LIGHT.get() {
        Color32::from_rgb(202, 228, 255)
    } else {
        Color32::from_rgb(34, 69, 108)
    }
}
pub(super) fn membership(kind: &str) -> bool {
    matches!(
        kind,
        "system_join_channel"
            | "system_guest_join_channel"
            | "system_leave_channel"
            | "system_join_leave"
    )
}
pub(super) fn hide_membership(c: &Chat, local: bool) -> bool {
    let cfg = &c.extra.cfg["EnableJoinLeaveMessageByDefault"];
    local
        || c.extra
            .pref("advanced_settings", "join_leave")
            .map_or(cfg == false || cfg == "false", |s| s == "false")
}
pub(super) fn event_text(p: &Post, c: &Chat, l: Lang) -> String {
    if l.0 {
        return p.message.clone();
    }
    let who = |id: &str, key: &str| {
        c.users
            .get(id)
            .map(User::title)
            .or_else(|| p.props[key].as_str().map(|n| format!("@{n}")))
            .unwrap_or_else(|| "Участник".into())
    };
    match p.kind.as_str() {
        "system_join_channel" => format!("{} теперь в канале", who(&p.user_id, "username")),
        "system_guest_join_channel" => {
            format!("Гость {} теперь в канале", who(&p.user_id, "username"))
        }
        "system_leave_channel" => format!("{} покинул канал", who(&p.user_id, "username")),
        "system_add_to_channel" | "system_add_guest_to_chan" => format!(
            "В канал добавлен {}",
            who(
                p.props["addedUserId"].as_str().unwrap_or_default(),
                "addedUsername"
            )
        ),
        "system_remove_from_channel" => format!(
            "Из канала удалён {}",
            who(
                p.props["removedUserId"].as_str().unwrap_or_default(),
                "removedUsername"
            )
        ),
        "system_displayname_change" => p.props["new_displayname"].as_str().map_or_else(
            || "Название канала изменено".into(),
            |s| format!("Новое название канала «{s}»"),
        ),
        "system_channel_deleted" => "Канал архивирован".into(),
        "system_channel_restored" => "Канал восстановлен".into(),
        _ => p.message.clone(),
    }
}
fn grouped(prev: Option<&Post>, p: &Post, boundary: bool) -> bool {
    !boundary
        && prev.is_some_and(|a| {
            a.user_id == p.user_id
                && a.kind.is_empty()
                && p.kind.is_empty()
                && a.root_id == p.root_id
                && a.props["override_username"] == p.props["override_username"]
                && (0..300_000).contains(&(p.create_at.saturating_sub(a.create_at)))
        })
}
fn margin(width: f32) -> f32 {
    EDGE + ((width - 1440.) * 0.25).max(0.)
}
fn preview(f: &FileInfo) -> Vec2 {
    if f.width <= 0 || f.height <= 0 {
        return vec2(280., 184.);
    }
    let d = vec2(f.width as f32, f.height as f32);
    let scale = (428. / d.x).min(334. / d.y).min(1.);
    (d * scale).max(vec2(118., 84.))
}
// The same layout is used for measurement and painting. Files in mixed
// posts stack vertically so a document never pushes a photo offscreen.
fn attachment_layout(
    files: &[FileInfo],
    cap: f32,
    mut place_file: impl FnMut(usize, Rect),
) -> Vec2 {
    let cap = cap.max(1.);
    if files.len() > 1 && files.iter().all(FileInfo::picture) && cap >= 285. {
        let n = if cap >= 530. && files.len() >= 3 && files.len() != 4 {
            3
        } else {
            2
        };
        let w = cap.min(630.);
        let cw = (w + 5.) / n as f32 - 5.;
        let mut y = 0.;
        for (row, group) in files.chunks(n).enumerate() {
            let cell = if group.len() == 1 { w } else { cw };
            let h = group
                .iter()
                .map(|f| {
                    let v = preview(f);
                    cell * v.y / v.x
                })
                .fold(0., f32::max)
                .clamp((cell * 0.55).min(184.), (cell * 1.2).min(295.));
            for i in 0..group.len() {
                place_file(row * n + i, place(i as f32 * (cell + 5.), y, cell, h));
            }
            y += h + 5.;
        }
        return vec2(w, y - 5.);
    }
    let mut size = Vec2::ZERO;
    for (i, f) in files.iter().enumerate() {
        let d = if f.picture() {
            let d = preview(f);
            let scale = (cap / d.x).min(1.);
            vec2(d.x.min(cap), (d.y * scale).max(64.))
        } else if f.video() {
            let w = cap.min(436.);
            vec2(w, (w * 9. / 16.).max(112.) + 55.)
        } else {
            vec2(cap.min(336.), 60.)
        };
        if i > 0 {
            size.y += 6.
        }
        place_file(i, Rect::from_min_size(pos2(0., size.y), d));
        size.x = size.x.max(d.x);
        size.y += d.y;
    }
    size
}
fn media_size(files: &[FileInfo], cap: f32) -> Vec2 {
    attachment_layout(files, cap, |_, _| {})
}
fn thread_version(posts: &[Post]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in posts {
        signature(p).hash(&mut h);
        p.reply_count.hash(&mut h);
        p.edit_at.hash(&mut h);
        for r in p.reactions() {
            r.emoji_name.hash(&mut h);
        }
    }
    h.finish()
}
fn signature(p: &Post) -> (String, i64, u64) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.message.hash(&mut h);
    p.reply_count.hash(&mut h);
    p.root_id.hash(&mut h);
    p.props["attachments"].hash(&mut h);
    p.kind.hash(&mut h);
    for f in p.files() {
        (&f.id, f.width, f.height, &f.mime_type, &f.name).hash(&mut h)
    }
    (p.id.clone(), p.update_at, h.finish())
}
fn root(p: &Post) -> String {
    if p.root_id.is_empty() {
        p.id.clone()
    } else {
        p.root_id.clone()
    }
}
fn integrations(p: &Post) -> impl Iterator<Item = &serde_json::Value> {
    p.props["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .take(6)
}
pub(super) fn highlight_strength(ctx: &Context, c: &Chat, id: &str) -> Option<(f32, f32)> {
    let (target, started) = c.quotes.highlight.as_ref()?;
    if target != id {
        return None;
    }
    let elapsed = started.elapsed().as_secs_f32();
    let fade = ((2.5 - elapsed) / 0.65).clamp(0., 1.);
    if fade <= 0. {
        return None;
    }
    if ctx.style().animation_time <= 0. {
        ctx.request_repaint_after(Duration::from_secs_f32((2.5 - elapsed).max(0.)));
        return Some((1., 0.));
    }
    let alpha = fade * fade * (3. - 2. * fade);
    // One brief settling accent, then a static reading interval.
    let glow = (1. - elapsed / 0.24).clamp(0., 1.).powi(2);
    let delay = if glow > 0. || fade < 1. {
        16
    } else {
        ((1.85 - elapsed).max(0.) * 1000.) as u64 + 1
    };
    ctx.request_repaint_after(Duration::from_millis(delay));
    Some((alpha, glow))
}
// Use the feed's link rules and card in every full-post view. Keep the
// original message intact for editing, copying and server operations.
pub(super) fn detail_body(
    ui: &mut Ui,
    chat: &Chat,
    base: &str,
    p: &Post,
    l: Lang,
    cfg: &services::Prefs,
    action: &mut Option<Action>,
) -> rich::Body {
    let quoted = quote::display(chat, base, p, cfg.link_cards);
    if let Some(target) = quoted.map(|(id, _)| id).or_else(|| quote::reminder_post(p)) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
        if quote_card(ui, chat, base, target, l, r, false).0 {
            *action = Some(Action::Quoted(target.into()));
        }
    }
    body(p, quoted, ui.available_width()).scaled(cfg.text_size)
}
fn body(p: &Post, quoted: Option<(&str, &str)>, width: f32) -> rich::Body {
    let mut text = quoted
        .map_or(p.message.as_str(), |(_, value)| value)
        .to_owned();
    for a in integrations(p) {
        for k in ["pretext", "author_name", "title", "text"] {
            if let Some(v) = a[k].as_str() {
                text.push('\n');
                text.push_str(v)
            }
        }
        for field in a["fields"].as_array().into_iter().flatten().take(32) {
            if let Some(value) = field["value"].as_str() {
                text.push_str("\n\n");
                if let Some(title) = field["title"].as_str().filter(|s| !s.is_empty()) {
                    text.push_str("**");
                    text.push_str(title);
                    text.push_str("**  ");
                }
                text.push_str(value);
            }
        }
        if let Some(footer) = a["footer"].as_str() {
            text.push_str("\n\n");
            text.push_str(footer);
        }
    }
    if text.trim().is_empty() && p.files().is_empty() {
        text = p.kind.clone()
    }
    rich::render(&text, width)
}
fn actions(p: &Post) -> impl Iterator<Item = &serde_json::Value> {
    integrations(p)
        .flat_map(|a| a["actions"].as_array().into_iter().flatten())
        .filter(|v| v["id"].is_string() && v["name"].is_string())
}
pub(super) const CODE_BAR: f32 = 28.;
pub(super) fn code_bar(ui: &mut Ui, area: Rect, id: Id, body: &rich::Body, l: Lang) {
    let blocks = &body.code;
    if blocks.is_empty() || !ui.is_rect_visible(area) {
        return;
    }
    let saved = id.with("copied-code");
    let now = ui.input(|i| i.time);
    let until = ui.data(|d| d.get_temp::<f64>(saved)).unwrap_or_default();
    let done = until > now;
    let label = if done {
        l.t("Скопировано", "Copied")
    } else if blocks.len() > 1 {
        l.t("Выбрать блок", "Choose block")
    } else {
        l.t("Копировать код", "Copy code")
    };
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), semibold(12.), txt_color());
    let icon_only = area.width() < text.size().x + 28.;
    let width = if icon_only { 26. } else { text.size().x + 28. };
    let r = Rect::from_min_size(pos2(area.right() - width, area.top()), vec2(width, 23.));
    let b = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let color = if done {
        ok_color()
    } else if b.hovered() {
        txt_color()
    } else {
        acc_color()
    };
    if b.hovered() || b.has_focus() {
        ui.painter()
            .rect_filled(r, 6, acc_color().gamma_multiply(0.14));
    }
    if r.left() - area.left() > 30. {
        ui.painter().text(
            area.left_top() + vec2(1., 11.),
            Align2::LEFT_CENTER,
            "</>",
            FontId::monospace(13.),
            dim_color(),
        );
    }
    mark(
        ui,
        r.left_center() + vec2(12., 0.),
        if done { "check" } else { "copy" },
        15.,
        color,
    );
    if !icon_only {
        ui.painter().galley_with_override_text_color(
            pos2(r.left() + 23., r.center().y - text.size().y * 0.5),
            text,
            color,
        );
    }
    ui.painter().hline(
        area.x_range(),
        area.bottom() - 3.,
        Stroke::new(1_f32, dim_color().gamma_multiply(0.25)),
    );
    let copy = |ui: &Ui, chunk: &str| {
        ui.ctx().copy_text(chunk.to_owned());
        ui.data_mut(|d| d.insert_temp(saved, now + 1.5));
        ui.ctx().request_repaint();
    };
    if done {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(until - now));
    }
    if blocks.len() == 1 {
        if b.clicked() {
            copy(ui, &blocks[0]);
        }
    } else {
        Popup::menu(&b).show(|ui| {
            ui.set_width(230.);
            ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                for (i, chunk) in blocks.iter().enumerate() {
                    let head = chunk
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default()
                        .trim()
                        .chars()
                        .take(32)
                        .collect::<String>();
                    if ui
                        .add(Button::new(format!("{}   {head}", i + 1)).truncate())
                        .clicked()
                    {
                        copy(ui, chunk);
                        ui.close();
                    }
                }
            });
        });
    }
    b.on_hover_text(label);
}
pub(super) fn foot(p: &Post) -> bool {
    !p.reactions().is_empty()
        || p.reply_count > 0
        || !p.root_id.is_empty()
        || actions(p).next().is_some()
}
impl LayoutCache {
    fn offset(&self, id: &str, delta: f32) -> Option<f32> {
        let row = self.rows.iter().find(|r| r.signature.0 == id)?;
        Some((row.y + delta.min(row.h - 1.)).max(0.))
    }
    #[allow(clippy::too_many_arguments)]
    fn update(
        &mut self,
        ui: &Ui,
        s: &Controller,
        width: f32,
        l: Lang,
        light: bool,
        cfg: &services::Prefs,
        root: Option<&str>,
    ) -> bool {
        let c = &s.chat;
        let posts = if root.is_some() {
            &c.results
        } else {
            &c.feed.posts
        };
        let key = LayoutKey {
            channel: root.unwrap_or(&c.current).into(),
            epoch: c.epoch,
            version: if root.is_some() {
                thread_version(posts).wrapping_add(c.feed.version.rotate_left(32))
            } else {
                c.feed.version
            },
            width: width.to_bits(),
            scale: ui.ctx().pixels_per_point().to_bits(),
            history_retry: if root.is_some() {
                c.thread_ui.failed
            } else {
                c.history_failed && c.feed.before.is_some()
            },
            english: l.0,
            light,
            text: cfg.text_size,
            classic: cfg.classic,
            direct: c.active().is_some_and(|ch| ch.kind == "D"),
            link_cards: cfg.link_cards,
            inline_dm: root.is_none() && c.inline(&c.current),
            scope: Id::new((&c.dm_scope, &c.team, c.teams.len())).value(),
            hide: hide_membership(c, cfg.hide_joins),
            unread: if root.is_some() { 0 } else { c.extra.unread },
            dense: cfg.compact_rows,
        };
        if key == self.key {
            return false;
        }
        let mut old = if self.key.channel == key.channel
            && self.key.epoch == key.epoch
            && self.key.light == key.light
            && self.key.text == key.text
            && self.key.scope == key.scope
            && self.key.link_cards == key.link_cards
            && self.key.inline_dm == key.inline_dm
        {
            std::mem::take(&mut self.rows)
                .into_iter()
                .map(|r| (r.signature.clone(), r))
                .collect::<std::collections::HashMap<_, _>>()
        } else {
            Default::default()
        };
        self.rows.clear();
        self.deletions.clear();
        let mut removed = c.feed.markers(root, key.inline_dm).collect::<Vec<_>>();
        removed.sort_unstable();
        let mut markers = removed.into_iter().peekable();
        self.height = if key.history_retry || (root.is_some() && posts.len() >= LIMIT) {
            46.
        } else {
            8.
        };
        let mut prev = None;
        let mut day = String::new();
        let mut waiting = key.unread > 0;
        let usable = width - 2. * margin(width);
        let classic = key.classic;
        for (index, p) in posts.iter().enumerate() {
            if root == Some(&p.id) || key.hide && membership(&p.kind) {
                prev = None;
                continue;
            }
            while markers.next_if(|at| *at <= p.create_at).is_some() {
                self.deletions.push(self.height + 15.);
                self.height += 30.;
                prev = None;
            }
            let date = stamp(p.create_at, true);
            let new_day = date != day;
            day = date;
            let system = p.kind.starts_with("system_")
                && p.files().is_empty()
                && p.reactions().is_empty()
                && actions(p).next().is_none()
                && p.reply_count == 0;
            let own = p.user_id == c.me.id;
            let unread = waiting && p.create_at > key.unread && !own && !system;
            if unread {
                waiting = false;
            }
            let group = grouped(prev, p, new_day || unread);
            let header =
                !group && (classic || !own && !key.direct || p.props["from_webhook"] == "true");
            let rails = if own && !classic { 0. } else { GUTTER };
            let technical = p.message.len() > 450
                || p.message.contains("```")
                || p.message.contains('|')
                || p.message.lines().count() > 4
                || !p.files().is_empty()
                || integrations(p).next().is_some();
            let limit = if classic {
                usable
            } else if technical {
                (usable * 0.96).min(1180.)
            } else {
                (usable * 0.79).min(780.)
            };
            let cap = (usable - rails - MENU - 2. * PAD)
                .min(limit)
                .floor()
                .max(28.);
            let signature = signature(p);
            let quoted = s
                .api
                .as_ref()
                .and_then(|a| quote::display(c, &a.base, p, key.link_cards));
            let target = quoted
                .map(|(id, _)| id)
                .or_else(|| {
                    (key.inline_dm && !p.root_id.is_empty() && p.root_id != p.id)
                        .then_some(p.root_id.as_str())
                })
                .or_else(|| quote::reminder_post(p));
            let (body, text_size, last_line) = if system {
                (rich::render("", cap), Vec2::ZERO, 0.)
            } else {
                let (mut b, measured) =
                    if let Some(row) = old.remove(&signature).filter(|r| !r.system) {
                        let reuse = row.cap == cap && self.key.scale == key.scale;
                        (row.body, reuse.then_some((row.text_size, row.last_line)))
                    } else {
                        (body(p, quoted, cap).scaled(key.text), None)
                    };
                b.job.wrap.max_width = cap;
                let (sz, last) = measured.unwrap_or_else(|| {
                    if b.job.text.is_empty() {
                        (Vec2::ZERO, 0.)
                    } else {
                        let g = ui.fonts_mut(|f| f.layout_job(b.job.clone()));
                        (
                            g.size().ceil(),
                            g.rows.last().map_or(0., |r| r.rect().right().ceil()),
                        )
                    }
                });
                (b, sz, last)
            };
            let files = p.files();
            let media = media_size(files, cap);
            let files_h = if files.is_empty() { 0. } else { media.y + 8. };
            let bare = target.is_none()
                && !classic
                && !files.is_empty()
                && files.iter().all(FileInfo::picture)
                && text_size.y == 0.;
            let time = format!(
                "{}{}",
                if p.edit_at > 0 {
                    l.t("изм. ", "edited ")
                } else {
                    ""
                },
                stamp(p.create_at, false)
            );
            let mw = ui
                .painter()
                .layout_no_wrap(time.clone(), font(META), dim_color())
                .size()
                .x
                .ceil()
                + if own && !p.id.is_empty() { 19. } else { 0. };
            let inline = files.is_empty() && text_size.y > 0. && last_line + mw + 10. <= cap;
            let base_width = text_size
                .x
                .max(media.x)
                .max(if body.code.is_empty() { 0. } else { 184. })
                .max(if target.is_some() { 262. } else { 0. })
                .max(if inline { last_line + 10. + mw } else { mw })
                .min(cap);
            let footer_h = foot_height(p, cap, root.is_some() || key.inline_dm);
            let inner_h = if system {
                26.
            } else {
                (if header { 20. } else { 0. })
                    + text_size.y
                    + if body.code.is_empty() { 0. } else { CODE_BAR }
                    + if target.is_some() { 54. } else { 0. }
                    + files_h
                    + if inline { 0. } else { 16. }
                    + if classic || bare { 6. } else { 14. }
            };
            let gap = if group {
                3.
            } else if key.dense || classic {
                6.
            } else {
                10.
            };
            let h = inner_h
                + footer_h
                + gap
                + if new_day { DATE } else { 0. }
                + if unread { UNREAD } else { 0. };
            self.rows.push(Row {
                index,
                signature,
                y: self.height,
                h,
                day: new_day.then(|| day.clone()),
                unread,
                group,
                own,
                system,
                header,
                quote: target.map(str::to_owned),
                body,
                text_size,
                last_line,
                footer_h,
                bare,
                time,
                files_h,
                base_width,
                inner_h,
                inline,
                cap,
            });
            self.height += h;
            prev = Some(p);
        }
        for _ in markers {
            self.deletions.push(self.height + 15.);
            self.height += 30.;
        }
        // The typing gutter travels with the final message, not the viewport.
        self.height += 30.;
        self.key = key;
        true
    }
}
pub(super) fn quote_card(
    ui: &Ui,
    c: &Chat,
    base: &str,
    target: &str,
    l: Lang,
    r: Rect,
    close: bool,
) -> (bool, bool) {
    if !ui.is_rect_visible(r) {
        return (false, false);
    }
    let t = |a, b| l.t(a, b);
    let id = ui
        .id()
        .with(("quote", base, &c.me.id, &c.current, target, close));
    let (author, summary, active) = match c.quotes.lookup(target) {
        Some(quote::State::Found(p)) => {
            let body =
                quote::display(c, base, p, true).map_or(p.message.as_str(), |(_, body)| body);
            let file = p
                .files()
                .first()
                .map(|f| {
                    if f.picture() {
                        t("Изображение", "Image")
                    } else {
                        t("Файл", "File")
                    }
                })
                .unwrap_or_default();
            let label = if file.is_empty() {
                body.into()
            } else {
                format!("{file}   {body}")
            };
            (c.name(&p.user_id), label.replace(['\n', '\r'], " "), true)
        }
        Some(quote::State::Gone) => (
            t("Сообщение недоступно", "Message unavailable").into(),
            String::new(),
            false,
        ),
        Some(quote::State::Retry) => (
            t("Не удалось загрузить", "Could not load").into(),
            t("Повторить", "Retry").into(),
            true,
        ),
        None => {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
            (
                t("Загружаем цитату…", "Loading quote…").into(),
                String::new(),
                false,
            )
        }
    };
    let area = Rect::from_min_max(r.min, r.max - vec2(if close { 32. } else { 0. }, 0.));
    let b = ui.interact(area, id, Sense::click());
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(Id::new("card_observation"), (id, b.hovered())));
    ui.painter().rect_filled(
        r,
        8,
        if active && b.hovered() {
            selected_color()
        } else {
            field_color()
        },
    );
    if !close {
        ui.painter().rect_stroke(
            r,
            8,
            Stroke::new(1_f32, acc_color().gamma_multiply(0.14)),
            StrokeKind::Inside,
        );
    }
    ui.painter().rect_filled(
        place(r.left(), r.top() + 2., 3., r.height() - 4.),
        2,
        acc_color(),
    );
    truncated(
        ui,
        r.left_top() + vec2(12., if summary.is_empty() { 24. } else { 14. }),
        &author,
        semibold(13.),
        acc_color(),
        area.width() - 18.,
    );
    if !summary.is_empty() {
        truncated(
            ui,
            r.left_top() + vec2(12., 33.),
            &summary,
            font(13.),
            txt_color(),
            area.width() - 18.,
        )
    }
    let mut cleared = false;
    if close {
        let center = r.right_center() - vec2(16., 0.);
        mark(ui, center, "x", 16., dim_color());
        cleared = ui
            .interact(
                Rect::from_center_size(center, Vec2::splat(30.)),
                id.with("remove"),
                Sense::click(),
            )
            .on_hover_text(t("Убрать цитату", "Remove quote"))
            .clicked();
    }
    (
        active && b.on_hover_cursor(CursorIcon::PointingHand).clicked(),
        cleared,
    )
}
pub(super) enum Action {
    Mention(String, bool),
    GroupInfo(String),
    HoverName(String),
    Photo,
    Remind(String, Option<i64>),
    Tracked(String, String),
    Members,
    Pins,
    Open(String),
    Download(FileInfo),
    Reveal(String),
    Thread(String),
    Edit(String, String),
    Delete(String),
    React(String, String, bool),
    Pick(String),
    QuickSettings,
    Pin(String),
    Profile(String),
    View(Vec<FileInfo>, usize),
    Call(Command),
    Quote(String),
    Quoted(String),
    Jump(String),
    Link(String),
}
pub(super) fn handle(s: &mut Controller, a: Action) {
    match a {
        Action::Photo => s.photo(),
        Action::Mention(name, direct) => s.follow_name(name, direct),
        Action::GroupInfo(name) => s.show_group(name, false),
        Action::HoverName(name) => s.hover_name(name),
        Action::Remind(post, when) => {
            if !s.running("reminder") {
                s.chat.reminder_error = None;
                let mut plan = planner::Plan::change(
                    WorkingPost {
                        id: post.clone(),
                        scheduled_at: when.unwrap_or(0),
                        ..Default::default()
                    },
                    false,
                    planner::Operation::Save,
                );
                plan.zone = planner::reminder_zone(&s.chat.me);
                let local = planner::in_zone(
                    when.unwrap_or_else(|| planner::now() + 3_600_000),
                    &plan.zone,
                );
                plan.date = local.strftime(planner::DATE).to_string();
                plan.time = local.strftime(planner::TIME).to_string();
                s.chat.reminder = Some(plan);
                if let Some(at) = when {
                    s.set_reminder(post, at)
                }
            }
        }
        Action::Tracked(ch, id) => {
            if s.chat.current != ch {
                s.open(ch)
            }
            s.thread(id)
        }
        Action::Members => s.members(true),
        Action::Pins => s.collection(Panel::Pinned),
        Action::Open(id) => s.open(id),
        Action::Download(f) => s.download(f),
        Action::Reveal(id) => s.reveal(&id),
        Action::Thread(id) => {
            if let Some(ch) = s
                .chat
                .results
                .iter()
                .find(|p| p.id == id || p.root_id == id)
                .map(|p| p.channel_id.clone())
                .filter(|ch| ch != &s.chat.current)
            {
                s.open(ch);
            }
            s.thread(id)
        }
        Action::Edit(id, text) => {
            s.chat.edit = if s.chat.pending_edit.as_ref().is_some_and(|p| p.0 == id) {
                s.chat.pending_edit.take()
            } else {
                Some((id, text))
            }
        }
        Action::Delete(id) => s.chat.delete = Some(id),
        Action::React(id, key, remove) => s.react(id, key, remove),
        Action::Profile(u) => s.profile(&u),
        Action::Pick(p) => {
            s.chat.extra.picker = Some(p);
            s.chat.extra.picker_query.clear()
        }
        Action::View(list, i) => {
            s.chat.extra.viewer_thread = false;
            s.chat.extra.viewer = Some((list, i, 1.))
        }
        Action::Call(c) => s.command(c),
        Action::Quote(id) => {
            s.chat.drafts.1.insert(s.chat.current.clone(), id);
        }
        Action::Quoted(id) => s.quote_jump(id),
        Action::Jump(id) => s.jump(id),
        Action::Link(url) => {
            if rich::safe(&url) {
                s.open_link(url)
            }
        }
        Action::Pin(name) => s.chat.quick.toggle(name),
        Action::QuickSettings => {
            s.collection(Panel::Settings);
            s.chat.quick.setup = true;
        }
    }
}
// egui 0.33 treats any pressed button as a selection gesture. Only filter the
// response passed to text selection. Menus, mentions and links need the real one.
fn paint_selectable(ui: &mut Ui, label: Label) -> (Response, std::sync::Arc<Galley>) {
    let (pos, g, r) = label
        .selectable(true)
        .sense(Sense::click_and_drag())
        .layout_in_ui(ui);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, ui.is_enabled(), g.text()));
    if ui.is_rect_visible(r.rect) {
        let mut selection = r.clone();
        if ui.input(|i| {
            i.pointer.secondary_down() || i.pointer.button_pressed(PointerButton::Secondary)
        }) {
            selection.sense = Sense::hover();
            selection
                .flags
                .remove(egui::response::Flags::IS_POINTER_BUTTON_DOWN_ON);
        }
        let visuals = ui.style().interact(&r);
        let underline = if r.has_focus() || r.highlighted() {
            Stroke::new(1_f32, visuals.text_color())
        } else {
            Stroke::NONE
        };
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            &selection,
            pos,
            g.clone(),
            visuals.text_color(),
            underline,
        );
    }
    (r, g)
}

// A single, viewport-local selection. Never leave a copy string per post.
#[derive(Clone)]
struct Fragment {
    post: Id,
    widget: Id,
    seen: u64,
    range: egui::text_selection::CCursorRange,
    value: std::sync::Arc<str>,
}
fn slot(ctx: &Context) -> Id {
    Id::new(("selected_message", ctx.viewport_id()))
}
fn post_key(base: &str, c: &Chat, p: &Post) -> Id {
    Id::new((
        base,
        &c.me.id,
        &c.dm_scope,
        &p.channel_id,
        &p.id,
        p.update_at,
        c.extra.generation,
    ))
}
pub(super) fn message_label(ui: &mut Ui, label: Label, base: &str, c: &Chat, p: &Post) -> Response {
    let (r, g) = paint_selectable(ui, label);
    if !ui.is_rect_visible(r.rect) {
        return r;
    }
    let ctx = ui.ctx();
    let key = slot(ctx);
    let frame = ctx.cumulative_frame_nr();
    let (pressed, escape) = ui.input(|i| (i.pointer.primary_pressed(), i.key_pressed(Key::Escape)));
    let mut previous = ctx.data(|d| d.get_temp::<Fragment>(key));
    if let Some(old) = &previous
        && (escape
            || old.seen.saturating_add(1) < frame
            || (pressed
                && old.seen != frame
                && !Popup::is_any_open(ctx)
                && !ctx.input(|i| i.modifiers.shift)))
    {
        ctx.data_mut(|d| d.remove::<Fragment>(key));
        previous = None;
    }
    let previous = previous.filter(|v| v.widget == r.id);
    let dragging =
        r.dragged_by(PointerButton::Primary) || r.drag_stopped_by(PointerButton::Primary);
    let gesture = r.hovered() && pressed || dragging || r.double_clicked() || r.triple_clicked();
    if !gesture && previous.is_none() {
        return r;
    }
    let post = post_key(base, c, p);
    let previous = previous.filter(|v| v.post == post);
    let mut cursor = previous
        .as_ref()
        .map(|v| egui::text_selection::TextCursorState::from(v.range))
        .unwrap_or_default();
    if gesture && let Some(point) = ui.input(|i| i.pointer.interact_pos()) {
        let at = g.cursor_from_pos(point - r.rect.min);
        cursor.pointer_interaction(ui, &r, at, &g, dragging);
    }
    if let Some(mut range) = cursor.range(&g) {
        let os = ctx.os();
        ui.input(|i| {
            for event in &i.events {
                range.on_event(os, event, &g, r.id);
            }
        });
        if previous.as_ref().is_some_and(|v| v.range == range) {
            if let Some(mut v) = previous {
                v.seen = frame;
                ctx.data_mut(|d| d.insert_temp(key, v));
            }
        } else {
            let value = range.slice_str(g.text()).into();
            ctx.data_mut(|d| {
                d.insert_temp(
                    key,
                    Fragment {
                        post,
                        widget: r.id,
                        seen: frame,
                        range,
                        value,
                    },
                )
            });
        }
    }
    r
}
fn selected_fragment(ctx: &Context, post: Id) -> Option<Fragment> {
    let key = slot(ctx);
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<Fragment>(key))
        .filter(|f| f.post == post && !f.range.is_empty() && f.seen.saturating_add(1) >= frame)
}
fn copy_fragment(ui: &mut Ui, post: Id, l: Lang) -> Option<Response> {
    let f = selected_fragment(ui.ctx(), post)?;
    let b = kit::command(
        ui,
        "clipboard",
        l.t("Копировать выделенное", "Copy selection"),
        false,
        false,
    );
    if b.clicked() {
        ui.ctx().copy_text(f.value.to_string());
        let key = slot(ui.ctx());
        ui.ctx().data_mut(|d| d.remove::<Fragment>(key));
        ui.close();
    }
    Some(b)
}

pub(super) fn menu(
    ui: &mut Ui,
    c: &Chat,
    base: &str,
    p: &Post,
    l: Lang,
    action: &mut Option<Action>,
    m: &mut media::Media,
) {
    let t = |a, b| l.t(a, b);
    let picks = c.quick.top(jiff::Timestamp::now().as_second());
    let size = ((ui.ctx().content_rect().width() - 36.) / 8.).clamp(23., 34.);
    let cols = if c.quick.favorites.len() > 5 { 8 } else { 7 };
    ui.set_width(size * cols as f32);
    ui.spacing_mut().item_spacing.y = 2.;
    let mut emit = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(0., 3.);
        let width = size * cols as f32;
        ui.set_min_width(width);
        let top = ui.cursor().min;
        for (row, items) in [&picks, &c.quick.favorites].into_iter().enumerate() {
            if row != 0 {
                ui.separator();
            }
            let (line, _) = ui.allocate_exact_size(vec2(width, size), Sense::hover());
            for index in 0..cols {
                let empty = row == 1 && items.is_empty() && index == 1;
                let right = index + 1 == cols;
                if !right && index > items.len() && !empty {
                    continue;
                }
                let rect = Rect::from_min_size(
                    line.min + vec2(index as f32 * size, 0.),
                    vec2(if empty { width - 2. * size } else { size }, size),
                );
                let b = ui.interact(
                    rect,
                    ui.id().with(("react-cell", &p.id, row, index)),
                    Sense::click(),
                );
                let center = rect.center();
                if empty || index == 0 || right {
                    let label = if empty {
                        t("Добавить в избранное", "Add favorites")
                    } else if index == 0 {
                        if row == 0 {
                            t("Частые реакции", "Frequent reactions")
                        } else {
                            t("Избранные реакции", "Favorite reactions")
                        }
                    } else if row == 0 {
                        t("Все реакции", "All reactions")
                    } else {
                        t("Настроить избранное", "Manage favorites")
                    };
                    if b.hovered() {
                        ui.painter().rect_filled(rect.shrink(1.), 9, field_color());
                    }
                    if empty {
                        ui.painter().text(
                            center,
                            Align2::CENTER_CENTER,
                            label,
                            font(13.),
                            acc_color(),
                        );
                    } else {
                        let icon = if index == 0 {
                            if row == 0 { "clock-3" } else { "star" }
                        } else if row == 0 {
                            "plus"
                        } else {
                            "sliders-horizontal"
                        };
                        let tint = if index == 0 && row == 1 {
                            Color32::from_rgb(233, 169, 46)
                        } else if b.hovered() || right && row == 0 {
                            acc_color()
                        } else {
                            dim_color()
                        };
                        mark(ui, center, icon, 18., tint);
                        if b.hovered() {
                            let anchor = Rect::from_min_size(top, vec2(width, size * 2. + 15.));
                            Tooltip::always_open(
                                ui.ctx().clone(),
                                ui.layer_id(),
                                b.id.with("legend"),
                                anchor,
                            )
                            .show(|ui| {
                                ui.label(label);
                            });
                        }
                    }
                    if right && cfg!(feature = "lab") {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                Id::new(if row == 0 { "qa_plus" } else { "qa_star" }),
                                rect,
                            )
                        });
                    }
                    if index == 0 && row == 0 {
                        continue;
                    }
                    if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        emit = Some(if row == 0 {
                            Action::Pick(p.id.clone())
                        } else if empty {
                            Action::Pick("favorite/".into())
                        } else {
                            Action::QuickSettings
                        });
                    }
                } else if let Some(name) = items.get(index - 1) {
                    let own = p
                        .reactions()
                        .iter()
                        .any(|r| r.user_id == c.me.id && r.emoji_name == *name);
                    if own || b.hovered() {
                        ui.painter().rect_filled(
                            rect.shrink(1.),
                            9,
                            if own { selected_color() } else { field_color() },
                        );
                    }
                    let k = motion::level(
                        ui.ctx(),
                        b.id.with("hover"),
                        b.hovered() && !b.is_pointer_button_down_on(),
                        true,
                    );
                    popup::glyph(ui, m, c, name, center - vec2(0., k), 21. + 2. * k);
                    if own {
                        ui.painter().circle_filled(
                            rect.center_bottom() - vec2(0., 3.),
                            1.8,
                            acc_color(),
                        );
                    }
                    if cfg!(feature = "lab") && index == 1 && row == 0 {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(Id::new("qa_first"), rect));
                    }
                    if popup::pin_menu(&b, c, name, l) {
                        emit = Some(Action::Pin(name.clone()));
                    }
                    if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        emit = Some(Action::React(p.id.clone(), name.clone(), own));
                    }
                }
            }
        }
    });
    if let Some(choice) = emit {
        if !matches!(choice, Action::Pin(_)) {
            ui.close();
        }
        *action = Some(choice);
    }

    ui.separator();
    // Keep reactions visible even when the file actions need a scrollbar.
    ScrollArea::vertical()
        .id_salt(("message-actions", &p.id))
        .max_height((ui.ctx().content_rect().height() - 2. * size - 64.).max(80.))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut item = |title: &str, choice: Action| {
                let icon = match &choice {
                    Action::Thread(_) => "messages-square",
                    Action::Quote(_) => "reply",
                    Action::Jump(_) => "corner-down-left",
                    Action::Call(Command::Pin(_, true)) => "pin",
                    Action::Call(Command::Pin(_, false)) => "pin-off",
                    Action::Edit(..) => "pencil",
                    Action::Delete(_) => "trash-2",
                    _ => "bookmark",
                };
                let b = kit::command(ui, icon, title, matches!(&choice, Action::Delete(_)), false);
                #[cfg(feature = "lab")]
                if matches!(choice, Action::Quote(_) | Action::Edit(..)) {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            Id::new(if matches!(choice, Action::Quote(_)) {
                                "qa_quote"
                            } else {
                                "qa_edit"
                            }),
                            b.rect,
                        )
                    });
                }
                if b.clicked() {
                    *action = Some(choice);
                    ui.close()
                }
            };
            let inline = c.inline(&p.channel_id);
            if !inline {
                item(
                    if p.reply_count > 0 || !p.root_id.is_empty() {
                        t("Открыть обсуждение", "Open thread")
                    } else {
                        t("Ответить в обсуждении", "Reply in thread")
                    },
                    Action::Thread(root(p)),
                );
            }

            item(
                if inline {
                    t("Ответить", "Reply")
                } else {
                    t("Ответить с цитатой", "Quote reply")
                },
                Action::Quote(p.id.clone()),
            );
            if !inline && !p.root_id.is_empty() {
                item(t("К исходному", "Go to original"), Action::Jump(root(p)))
            }
            let saved = c.extra.pref("flagged_post", &p.id).is_some();
            item(
                if saved {
                    t("Из сохранённых", "Unsave")
                } else {
                    t("Сохранить", "Save")
                },
                Action::Call(Command::Preference(
                    "flagged_post".into(),
                    p.id.clone(),
                    (!saved).then(|| "true".into()),
                )),
            );
            item(
                if p.is_pinned {
                    t("Открепить", "Unpin")
                } else {
                    t("Закрепить", "Pin")
                },
                Action::Call(Command::Pin(p.id.clone(), !p.is_pinned)),
            );
            if p.user_id == c.me.id && !p.kind.starts_with("system_") && p.delete_at == 0 {
                let limit = c.extra.cfg["PostEditTimeLimit"]
                    .as_str()
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(-1);
                if limit < 0
                    || planner::now().saturating_sub(p.create_at) < limit.saturating_mul(1000)
                {
                    item(
                        t("Редактировать", "Edit"),
                        Action::Edit(p.id.clone(), p.message.clone()),
                    );
                }
                item(t("Удалить…", "Delete…"), Action::Delete(p.id.clone()))
            }
            if !p.id.is_empty()
                && p.delete_at == 0
                && !p.kind.starts_with("system_")
                && !matches!(p.kind.as_str(), "reminder" | "ephemeral")
            {
                kit::submenu(ui, "clock-3", t("Напомнить", "Remind me"), |ui| {
                    ui.set_width(260.);
                    ui.spacing_mut().item_spacing.y = 2.;
                    let now = planner::now();
                    let tz = planner::reminder_zone(&c.me);
                    for (name, at) in [
                        (t("Через 30 минут", "In 30 minutes"), Some(now + 1_800_000)),
                        (t("Через час", "In an hour"), Some(now + 3_600_000)),
                        (t("Через 2 часа", "In 2 hours"), Some(now + 7_200_000)),
                        (
                            t("Завтра в 09:00", "Tomorrow at 09:00"),
                            planner::tomorrow_at_nine(now, &tz),
                        ),
                    ] {
                        if let Some(ms) = at {
                            let when = planner::in_zone(ms, &tz);
                            let date = when.strftime("%d.%m").to_string();
                            let time = when.strftime("%H:%M").to_string();
                            let (r, b) = kit::line(ui, 34.);
                            let edge = r.right_center() - vec2(10., 0.);
                            truncated(
                                ui,
                                r.left_center() + vec2(10., 0.),
                                name,
                                font(14.),
                                txt_color(),
                                r.width() - 126.,
                            );
                            ui.painter().text(
                                edge - vec2(55., 0.),
                                Align2::RIGHT_CENTER,
                                &date,
                                font(13.),
                                dim_color(),
                            );
                            ui.painter().text(
                                edge,
                                Align2::RIGHT_CENTER,
                                &time,
                                semibold(14.),
                                acc_color(),
                            );
                            b.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    format!("{name}  {date}  {time}"),
                                )
                            });
                            if b.clicked() {
                                *action = Some(Action::Remind(p.id.clone(), Some(ms)));
                                ui.close()
                            }
                        }
                    }
                    ui.separator();
                    let (r, custom) = kit::line(ui, 36.);
                    let label = t("Выбрать дату и время…", "Choose date and time…");
                    mark(
                        ui,
                        r.left_center() + vec2(18., 0.),
                        "calendar-clock",
                        17.,
                        acc_color(),
                    );
                    text(
                        ui,
                        r.left_center() + vec2(35., 0.),
                        label,
                        semibold(14.),
                        acc_color(),
                    );
                    custom.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                    if custom.clicked() {
                        *action = Some(Action::Remind(p.id.clone(), None));
                        ui.close()
                    }
                });
            }
            ui.separator();
            let selected = copy_fragment(ui, post_key(base, c, p), l).is_some();
            let caption = if selected {
                t("Копировать весь текст", "Copy entire message")
            } else {
                t("Копировать текст", "Copy text")
            };
            if kit::command(ui, "copy", caption, false, false).clicked() {
                ui.ctx().copy_text(p.message.clone());
                ui.close()
            }
            if let Some(link) = c.permalink(base, &p.id)
                && kit::command(
                    ui,
                    "link",
                    t("Копировать ссылку", "Copy link"),
                    false,
                    false,
                )
                .clicked()
            {
                ui.ctx().copy_text(link);
                ui.close()
            }
            for f in p.files() {
                if c.downloads.get(&f.id).is_some()
                    && kit::command(
                        ui,
                        "folder-open",
                        &format!("{} · {}", t("Открыть папку", "Show in folder"), f.name),
                        false,
                        false,
                    )
                    .clicked()
                {
                    *action = Some(Action::Reveal(f.id.clone()));
                    ui.close()
                }
                if kit::command(ui, "arrow-down", &f.name, false, false).clicked() {
                    *action = Some(Action::Download(f.clone()));
                    ui.close()
                }
            }
        });
}
pub(super) fn file_size(f: &FileInfo, l: Lang) -> String {
    let n = f.size.max(0) as f64;
    if n >= 1048576. {
        format!("{:.1} {}", n / 1048576., l.t("МБ", "MB"))
    } else if n >= 1024. {
        format!("{:.0} {}", n / 1024., l.t("КБ", "KB"))
    } else {
        format!("{n} {}", l.t("Б", "B"))
    }
}
pub(super) fn files(
    ui: &mut Ui,
    m: &mut media::Media,
    c: &Chat,
    p: &Post,
    l: Lang,
    action: &mut Option<Action>,
) {
    let t = |a, b| l.t(a, b);
    let cap = ui.available_width();
    let data = p.files();
    if data.is_empty() {
        return;
    }
    let (area, _) = ui.allocate_exact_size(media_size(data, cap), Sense::hover());
    attachment_layout(data, cap, |i, local| {
        let r = local.translate(area.min.to_vec2());
        if !ui.is_rect_visible(r) {
            return;
        }
        let f = &data[i];
        let id = ui.id().with(("file", &p.id, i));
        let saved = c.downloads.get(&f.id).is_some();
        let size = file_size(f, l);
        let state = if saved {
            t("Скачано", "Downloaded")
        } else {
            t("Скачать", "Download")
        };
        let hint = if saved {
            t("Открыть папку", "Show in folder")
        } else {
            t("Сохранить как…", "Save as…")
        };
        let info = format!("{} · {size}\n{hint}", f.name);
        let icon = if saved { "folder-open" } else { "arrow-down" };
        let pnt = ui.painter().clone();
        let save = if f.picture() {
            pnt.rect_filled(r, 9, field_color());
            let key = if f.width.max(f.height) > 300 || f.width <= 0 {
                MediaKey::Preview(f.id.clone())
            } else {
                MediaKey::Thumbnail(f.id.clone())
            };
            if let Some((tex, d)) = m.texture(ui.ctx(), key) {
                let scale = (r.width() / d.x).min(r.height() / d.y);
                let fit = d * scale.min(if f.width > 0 && f.height > 0 {
                    (f.width as f32 / d.x).max(f.height as f32 / d.y).max(2.)
                } else {
                    1.
                });
                Image::new((tex, fit))
                    .corner_radius(8)
                    .paint_at(ui, Rect::from_center_size(r.center(), fit));
            } else {
                mark(ui, r.center(), "image", 25., dim_color());
            }
            pnt.rect_stroke(
                r,
                9,
                Stroke::new(1.5_f32, dim_color().gamma_multiply(0.65)),
                StrokeKind::Inside,
            );
            let hit = ui
                .interact(r, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{} · {size}", f.name));
            if ui
                .ctx()
                .data(|d| d.get_temp::<bool>(Id::new("qa")) == Some(true))
            {
                ui.ctx().data_mut(|d| d.insert_temp(Id::new("qa_image"), r));
            }
            if hit.clicked() {
                let photos = data.iter().filter(|v| v.picture()).cloned().collect();
                *action = Some(Action::View(
                    photos,
                    data[..i].iter().filter(|v| v.picture()).count(),
                ))
            }
            if r.width() > 145. && (data.len() == 1 || hit.hovered() || f.mime_type == "image/gif")
            {
                let label = if f.mime_type == "image/gif" {
                    "GIF"
                } else {
                    t("Фото", "Photo")
                };
                let tag = place(r.left() + 6., r.top() + 6., 49., 22.);
                pnt.rect_filled(tag, 11, Color32::from_black_alpha(152));
                pnt.text(
                    tag.center(),
                    Align2::CENTER_CENTER,
                    label,
                    semibold(12.),
                    Color32::WHITE,
                );
            }
            let at = r.right_top() + vec2(-19., 19.);
            let mut button = Rect::from_center_size(at, Vec2::splat(28.));
            let wide = saved && r.width() >= 178.;
            if wide {
                button.min.x -= 70.;
            }
            let b = ui
                .interact(button, id.with("save"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(info);
            pnt.rect_filled(
                button,
                14,
                if b.hovered() {
                    BLUE
                } else {
                    Color32::from_black_alpha(160)
                },
            );
            if wide {
                pnt.text(
                    button.left_center() + vec2(9., 0.),
                    Align2::LEFT_CENTER,
                    state,
                    font(12.),
                    Color32::WHITE,
                );
            }
            mark(ui, at, icon, 16., Color32::WHITE);
            b.clicked()
        } else {
            let video = f.video();
            let audio = f.mime_type.starts_with("audio/");
            let footer = if video {
                place(r.left(), r.bottom() - 55., r.width(), 55.)
            } else {
                r
            };
            let hit = ui
                .interact(footer, id.with("save"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(info);
            let fill = if hit.hovered() {
                selected_color()
            } else {
                field_color()
            };
            pnt.rect_filled(r, 10, fill);
            if video {
                let mut clip = r;
                clip.max.y = footer.min.y;
                let sub = ui.new_child(UiBuilder::new().id(id).max_rect(clip));
                video::card(&sub, m, f, clip, l);
            }
            let ext = f
                .name
                .rsplit_once('.')
                .map(|(_, e)| e)
                .filter(|e| {
                    !e.is_empty() && e.len() <= 5 && e.bytes().all(|c| c.is_ascii_alphanumeric())
                })
                .unwrap_or("FILE")
                .to_ascii_uppercase();
            let color = match ext.as_str() {
                "PDF" => bad_color(),
                "XLS" | "XLSX" | "CSV" => ok_color(),
                _ => acc_color(),
            };
            let mut x = footer.left() + 10.;
            let y = footer.center().y;
            if footer.width() > 180. {
                let badge = Rect::from_center_size(pos2(x + 21., y), vec2(42., 36.));
                pnt.rect_filled(badge, 9, color.gamma_multiply(0.16));
                pnt.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    &ext,
                    semibold(if ext.len() > 4 { 10. } else { 11.5 }),
                    color,
                );
                x += 51.;
            }
            let w = (footer.right() - x - 38.).max(8.);
            let kind = if video {
                t("Видео", "Video")
            } else if audio {
                t("Аудио", "Audio")
            } else {
                t("Файл", "File")
            };
            truncated(ui, pos2(x, y - 10.), &f.name, semibold(14.), txt_color(), w);
            let label = if w < 170. {
                format!("{state} · {size}")
            } else {
                format!("{kind} · {size} · {state}")
            };
            truncated(
                ui,
                pos2(x, y + 10.),
                &label,
                font(12.5),
                if saved { ok_color() } else { acc_color() },
                w,
            );
            mark(
                ui,
                footer.right_center() - vec2(20., 0.),
                icon,
                19.,
                acc_color(),
            );
            hit.clicked()
        };
        if save {
            *action = Some(if saved {
                Action::Reveal(f.id.clone())
            } else {
                Action::Download(f.clone())
            })
        }
    });
}
const CHIP_ROW: f32 = 30.;
fn chips(p: &Post, cap: f32) -> Vec<(&str, Vec<&str>, Rect)> {
    let mut by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in p.reactions() {
        by.entry(&r.emoji_name).or_default().push(&r.user_id)
    }
    let (mut x, mut y) = (0., 4.);
    by.into_iter()
        .map(|(key, users)| {
            let w = (39. + 8. * users.len().to_string().len() as f32).min(cap);
            if x > 0. && x + w > cap {
                x = 0.;
                y += CHIP_ROW
            }
            let r = place(x, y, w, 26.);
            x += w + 5.;
            (key, users, r)
        })
        .collect()
}
fn link(p: &Post, thread: bool) -> bool {
    !thread && (p.reply_count > 0 || !p.root_id.is_empty())
}
fn foot_height(p: &Post, cap: f32, thread: bool) -> f32 {
    if !foot(p) {
        return 0.;
    }
    chips(p, cap).first().map_or(0., |(_, _, r)| r.bottom())
        + if link(p, thread) { 28. } else { 0. }
        + if actions(p).next().is_some() {
            FOOT
        } else {
            0.
        }
}
fn answers(n: i64, l: Lang) -> String {
    let ending = if l.0 {
        if n == 1 { "reply" } else { "replies" }
    } else if (11..=14).contains(&(n % 100)) {
        "ответов"
    } else {
        match n % 10 {
            1 => "ответ",
            2..=4 => "ответа",
            _ => "ответов",
        }
    };
    format!("{n} {ending}")
}
#[allow(clippy::too_many_arguments)]
pub(super) fn footer(
    ui: &mut Ui,
    m: &mut media::Media,
    c: &Chat,
    p: &Post,
    l: Lang,
    action: &mut Option<Action>,
    thread: bool,
    classic: bool,
) {
    let t = |a, b| l.t(a, b);
    let cap = ui.available_width();
    let right = p.user_id == c.me.id && !classic;
    let parts = chips(p, cap);
    let h = parts.first().map_or(0., |(_, _, r)| r.bottom());
    ui.spacing_mut().item_spacing.y = 0.;
    if h > 0. {
        let (_, box_rect) = ui.allocate_space(vec2(cap, h));
        let shown = if parts.last().is_some_and(|p| p.2.bottom() > h) {
            parts
                .iter()
                .take_while(|p| p.2.bottom() <= h && p.2.right() + 85. <= cap)
                .count()
        } else {
            parts.len()
        };
        if shown < parts.len() {
            let n = parts.len() - shown;
            let x = if shown > 0 {
                parts[shown - 1].2.right() + 5.
            } else {
                0.
            };
            let w = 80f32.min(cap);
            let rect = place(
                box_rect.left() + if right { cap - x - w } else { x },
                box_rect.top() + 4.,
                w,
                26.,
            );
            let b = ui.put(
                rect,
                Button::new(format!("{} {n}", t("Ещё", "More"))).corner_radius(13),
            );
            Popup::menu(&b).show(|ui| {
                ui.set_width(245.);
                ScrollArea::vertical().max_height(312.).show(ui, |ui| {
                    for (key, users, _) in &parts {
                        let own = users.contains(&c.me.id.as_str());
                        ui.push_id(key, |ui| {
                            ui.horizontal(|ui| {
                                let (slot, button) =
                                    ui.allocate_exact_size(Vec2::splat(26.), Sense::click());
                                if own {
                                    ui.painter().circle_filled(
                                        slot.center(),
                                        13.,
                                        selected_color(),
                                    );
                                }
                                popup::glyph(ui, m, c, key, slot.center(), 18.);
                                if button
                                    .on_hover_text(t("Переключить реакцию", "Toggle reaction"))
                                    .clicked()
                                {
                                    *action = Some(Action::React(p.id.clone(), (*key).into(), own));
                                    ui.close()
                                }
                                ui.collapsing(
                                    format!(
                                        "{} :{}:  {}",
                                        if own { "✓" } else { "" },
                                        key,
                                        users.len()
                                    ),
                                    |ui| {
                                        ScrollArea::vertical().max_height(160.).show_rows(
                                            ui,
                                            22.,
                                            users.len(),
                                            |ui, range| {
                                                for user in &users[range] {
                                                    if ui
                                                        .selectable_label(false, c.name(user))
                                                        .clicked()
                                                    {
                                                        *action =
                                                            Some(Action::Profile((*user).into()));
                                                        ui.close()
                                                    }
                                                }
                                            },
                                        );
                                    },
                                );
                            });
                        });
                    }
                });
            });
        }
        for (key, users, r) in parts.into_iter().take(shown) {
            let own = users.contains(&c.me.id.as_str());
            let rect = r.translate(
                box_rect.min.to_vec2()
                    + vec2(
                        if right {
                            cap - r.left() - r.right()
                        } else {
                            0.
                        },
                        0.,
                    ),
            );
            let res = ui
                .interact(
                    rect,
                    ui.make_persistent_id(("reaction", key)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let key_id = res.id.with(&p.id);
            let k = motion::level(ui.ctx(), key_id.with("own"), own, false);
            let down = motion::level(
                ui.ctx(),
                key_id.with("press"),
                res.is_pointer_button_down_on(),
                true,
            );
            let plain = if IS_LIGHT.get() {
                surface_color()
            } else {
                field_color()
            };
            let fill = if res.hovered() {
                if own { acc_color() } else { line_color() }
            } else {
                motion::mix(plain, selected_color(), k)
            };
            ui.painter().rect_filled(rect, 13, fill);
            if k > 0. {
                ui.painter().rect_stroke(
                    rect,
                    13,
                    Stroke::new(1_f32, acc_color().gamma_multiply(k)),
                    StrokeKind::Inside,
                );
            }
            popup::glyph(
                ui,
                m,
                c,
                key,
                rect.left_center() + vec2(15., 0.),
                18. - 1.8 * down + 4. * k * (1. - k),
            );
            text(
                ui,
                rect.left_center() + vec2(29., 0.),
                &users.len().to_string(),
                semibold(13.),
                if own {
                    if res.hovered() {
                        bg_color()
                    } else {
                        acc_color()
                    }
                } else {
                    txt_color()
                },
            );
            if ui
                .ctx()
                .data(|d| d.get_temp::<bool>(Id::new("qa")) == Some(true))
                && c.extra.emoji.iter().any(|e| e.name == key)
            {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("qa_custom"), rect));
            }
            if res.clicked() {
                *action = Some(Action::React(p.id.clone(), key.into(), own))
            }
            res.context_menu(|ui| {
                ui.label(title(format!(":{key}:   {}", users.len()), 14.));
                ScrollArea::vertical().max_height(280.).show_rows(
                    ui,
                    22.,
                    users.len(),
                    |ui, range| {
                        for user in &users[range] {
                            if ui.selectable_label(false, c.name(user)).clicked() {
                                *action = Some(Action::Profile((*user).into()));
                                ui.close()
                            }
                        }
                    },
                );
            });
            res.on_hover_ui(|ui| {
                ui.set_max_width(264.);
                ui.label(format!(":{key}:"));
                ui.label(
                    users
                        .iter()
                        .take(12)
                        .map(|id| c.name(id))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                if users.len() > 12 {
                    ui.label(small(t(
                        "Весь список по правой кнопке",
                        "Right-click for full list",
                    )));
                }
            });
        }
    }
    if link(p, thread) {
        let (_, r) = ui.allocate_space(vec2(cap, 28.));
        let original = !p.root_id.is_empty();
        let label = if original {
            t("К началу", "Original").into()
        } else {
            answers(p.reply_count, l)
        };
        let unread = c
            .extra
            .tracked
            .iter()
            .find(|it| it.id == p.id)
            .map_or(0, |v| v.unread_replies);
        let label = if unread > 0 {
            format!("{label}   +{unread}")
        } else {
            label
        };
        let w = (ui
            .painter()
            .layout_no_wrap(label.clone(), semibold(13.), acc_color())
            .size()
            .x
            + 48.)
            .ceil()
            .min(cap);
        let r = place(
            if right { r.right() - w } else { r.left() },
            r.top() + 2.,
            w,
            26.,
        );
        let b = ui
            .interact(r, ui.make_persistent_id("discussion-link"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if b.hovered() {
            ui.painter().rect_filled(r, 7, field_color());
        }
        mark(
            ui,
            r.left_center() + vec2(12., 0.),
            "messages-square",
            16.,
            acc_color(),
        );
        truncated(
            ui,
            r.left_center() + vec2(26., 0.),
            &label,
            semibold(13.),
            acc_color(),
            w - 42.,
        );
        mark(
            ui,
            r.right_center() - vec2(9., 0.),
            "chevron-right",
            13.,
            acc_color(),
        );
        if ui
            .ctx()
            .data(|d| d.get_temp::<bool>(Id::new("qa")) == Some(true))
            && !original
        {
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::new("qa_thread"), r));
        }
        if b.clicked() {
            *action = Some(if original {
                Action::Jump(root(p))
            } else {
                Action::Thread(root(p))
            })
        }
    }
    if actions(p).next().is_none() {
        return;
    }
    ScrollArea::horizontal()
        .id_salt(("actions", &p.id))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for v in actions(p) {
                    let name = v["name"].as_str().unwrap_or_default();
                    let call = |value: String| {
                        Action::Call(Command::Action(
                            p.id.clone(),
                            v["id"].as_str().unwrap_or_default().into(),
                            value,
                        ))
                    };
                    if matches!(v["data_source"].as_str(), Some("users" | "channels")) {
                        ui.menu_button(name, |ui| {
                            let users = v["data_source"] == "users";
                            let mut choices = if users {
                                c.users
                                    .values()
                                    .map(|user| (user.title(), &user.id))
                                    .collect::<Vec<_>>()
                            } else {
                                c.channels
                                    .iter()
                                    .filter(|ch| matches!(ch.kind.as_str(), "O" | "P"))
                                    .map(|ch| (ch.title(&c.me.id, &c.users), &ch.id))
                                    .collect()
                            };
                            choices.sort_by(|a, b| a.0.cmp(&b.0));
                            if choices.is_empty() {
                                ui.label(small(t(
                                    "Нет доступных вариантов",
                                    "No available choices",
                                )));
                            }
                            ScrollArea::vertical().max_height(280.).show_rows(
                                ui,
                                24.,
                                choices.len(),
                                |ui, range| {
                                    for (label, id) in &choices[range] {
                                        if ui.button(label).clicked() {
                                            *action = Some(call((*id).clone()));
                                            ui.close()
                                        }
                                    }
                                },
                            );
                        });
                    } else if let Some(options) = v["options"].as_array().filter(|v| !v.is_empty())
                    {
                        ui.menu_button(name, |ui| {
                            for o in options {
                                if let (Some(k), Some(label)) =
                                    (o["value"].as_str(), o["text"].as_str())
                                    && ui.button(label).clicked()
                                {
                                    *action = Some(call(k.into()));
                                    ui.close()
                                }
                            }
                        });
                    } else if v["type"] != "select" && ui.button(name).clicked() {
                        *action = Some(call(String::new()))
                    }
                }
            });
        });
}
impl App {
    pub(super) fn feed(&mut self, ui: &mut Ui) {
        self.feed_view(ui, false)
    }
    pub(super) fn feed_view(&mut self, ui: &mut Ui, thread: bool) {
        self.wall.feed(ui, &self.state, &self.dock.cfg, self.light);
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let root = match &s.chat.panel {
            Panel::Thread(id) if thread => Some(id.clone()),
            _ => None,
        };
        let posts = if thread {
            &s.chat.results
        } else {
            &s.chat.feed.posts
        };
        let loading = if thread {
            s.running("panel")
        } else {
            s.chat.loading
        };
        let bounds = ui.available_rect_before_wrap();
        if thread {
            qa_rect(ui, s, "qa_replies_bounds", bounds);
        }
        // The parent can already contain the thread title, root and bottom editor.
        // set_max_height on that Ui resets its cursor to the start of the panel.
        // Keep painting, hit testing, scrolling and read tracking in the same lane.
        if !bounds.is_positive() {
            return;
        }
        let mut viewport = ui.new_child(UiBuilder::new().max_rect(bounds));
        viewport.shrink_clip_rect(bounds);
        ui.advance_cursor_after_rect(bounds);
        let ui = &mut viewport;
        let available = if thread {
            s.chat.extra.more_thread
        } else {
            s.chat.feed.before.is_some()
        };
        let failed = if thread {
            s.chat.thread_ui.failed
        } else {
            s.chat.history_failed
        };
        if posts.is_empty()
            && !available
            && !failed
            && s.chat
                .feed
                .markers(root.as_deref(), !thread && s.chat.inline(&s.chat.current))
                .next()
                .is_none()
        {
            if !loading && !thread {
                let focused = ui.input(|i| i.focused && i.viewport().minimized != Some(true))
                    && !Popup::is_any_open(ui.ctx())
                    && ui.ctx().memory(|m| m.top_modal_layer().is_none())
                    && self.viewer.is_none()
                    && self.media.movie.is_none();
                s.visible_posts(false, &[], focused, true);
            }
            ui.centered_and_justified(|ui| {
                if loading {
                    ui.spinner();
                } else if s.error.is_none() {
                    if let Some(user) = s
                        .chat
                        .channels
                        .iter()
                        .find(|ch| ch.id == s.chat.current)
                        .and_then(|ch| ch.peer(&s.chat.me.id))
                        .and_then(|id| s.chat.users.get(id))
                        .filter(|_| !thread)
                    {
                        ui.label(format!(
                            "{}\n@{}\n{}",
                            user.title(),
                            user.username,
                            user.position
                        ));
                    } else {
                        ui.label(small(t(
                            "Напишите первое сообщение в поле внизу",
                            "No messages yet",
                        )));
                    }
                }
            });
            return;
        }
        let width = (ui.available_width() - 50.).floor().max(80.);
        let height = ui.available_height();
        let layout = if thread {
            &mut self.thread_layout
        } else {
            &mut self.layout
        };
        let key = root.as_deref().unwrap_or(&s.chat.current);
        let same = layout.key.channel == key && layout.key.epoch == s.chat.epoch;
        let changed = layout.update(ui, s, width, l, self.light, &self.dock.cfg, root.as_deref());
        let classic = layout.key.classic;
        let mut area = ScrollArea::vertical()
            .id_salt(("messages", &s.chat.dm_scope, thread, key))
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .stick_to_bottom(true);
        let anchor = if thread {
            if changed && same && !layout.bottom {
                layout.anchor.clone()
            } else {
                None
            }
        } else {
            s.chat.anchor.take().or_else(|| {
                (changed && same && (!layout.bottom || s.chat.guard_read))
                    .then(|| s.chat.last_visible.clone())
                    .flatten()
            })
        };
        let jump = if thread {
            s.chat.thread_ui.jump.clone()
        } else {
            s.chat.extra.jump.clone()
        };
        if let Some(row) = jump
            .as_ref()
            .and_then(|id| layout.rows.iter().find(|r| &r.signature.0 == id))
        {
            let top = row.y + row.h - row.inner_h - row.footer_h;
            let target = top - (height - row.inner_h).max(0.) * 0.5;
            if height > 1. && width > 1. {
                if thread {
                    s.chat.thread_ui.jump = None;
                } else {
                    s.chat.extra.jump = None;
                }
            }
            area = area
                .stick_to_bottom(false)
                .vertical_scroll_offset(target.clamp(0., (layout.height - height).max(0.)));
            s.chat.quotes.highlight = Some((row.signature.0.clone(), std::time::Instant::now()));
        } else if (!thread && (s.chat.just_opened || s.chat.go_end))
            || thread && !same
            || (changed && same && layout.bottom && anchor.is_none())
        {
            area = area.vertical_scroll_offset((layout.height - height).max(0.))
        } else if let Some((id, d)) = anchor
            && let Some(y) = layout.offset(&id, d)
        {
            area = area
                .stick_to_bottom(false)
                .vertical_scroll_offset(y.min((layout.height - height).max(0.)))
        }
        if !thread {
            s.chat.just_opened = false;
            s.chat.go_end = false;
        }
        let mut latest = false;
        let mut navigate = None;
        let mut visible = None;
        let mut in_view = Vec::new();
        let mut action = None;
        let mut retry = false;
        let out = area.show_viewport(ui, |ui, v| {
            ui.set_height(layout.height);
            let base = s.api.as_ref().map(|a| a.base.as_str()).unwrap_or_default();
            let origin = ui.max_rect().min;
            let left = origin.x + margin(width);
            let right = origin.x + width - margin(width);
            let mid = origin.x + width / 2.;
            if v.min.y < 46. {
                let rect = place(left, origin.y + 7., right - left, 32.);
                if layout.key.history_retry && !loading {
                    retry = ui
                        .place(
                            rect,
                            button(t("Повторить загрузку истории", "Retry loading history")),
                        )
                        .clicked()
                } else if loading && layout.rows.is_empty() {
                    ui.place(rect, Spinner::new());
                } else if thread && posts.len() >= LIMIT {
                    ui.place(
                        rect,
                        Label::new(small(t("Достигнут лимит истории", "History limit reached"))),
                    );
                }
            }
            for &y in &layout.deletions {
                if y + 15. >= v.min.y && y - 15. <= v.max.y {
                    ui.painter().text(
                        pos2(mid, origin.y + y),
                        Align2::CENTER_CENTER,
                        t("(сообщение удалено)", "(message deleted)"),
                        font(13.),
                        dim_color(),
                    );
                }
            }
            let first = layout.rows.partition_point(|r| r.y + r.h <= v.min.y);
            visible = layout
                .rows
                .get(first)
                .map(|r| (r.signature.0.clone(), v.min.y - r.y));
            for row in layout.rows.iter().skip(first).take_while(|r| r.y < v.max.y) {
                let p = &posts[row.index];
                let mut on_name = false;
                let top = origin.y + row.y;
                let id = Id::new(("feed", base, &s.chat.me.id, thread, &p.channel_id, &p.id));
                let mut lane = ui.new_child(UiBuilder::new().id(id).max_rect(place(
                    left,
                    top,
                    right - left,
                    row.h,
                )));
                lane.shrink_clip_rect(lane.max_rect());
                let ui = &mut lane;
                let mut y = top;
                let matched =
                    thread && s.chat.thread_ui.search && s.chat.thread_ui.hits.contains(&p.id);
                if let Some(day) = &row.day {
                    let at = pos2(mid, y + 16.);
                    ui.painter().rect_filled(
                        Rect::from_center_size(at, vec2(102., 24.)),
                        12,
                        field_color(),
                    );
                    ui.painter()
                        .text(at, Align2::CENTER_CENTER, day, semibold(13.), dim_color());
                    y += DATE;
                }
                if row.unread {
                    let at = pos2(mid, y + 12.);
                    for line in [left..=mid - 74., mid + 74. ..=right] {
                        ui.painter()
                            .hline(line, at.y, Stroke::new(1_f32, line_color()));
                    }
                    ui.painter().text(
                        at,
                        Align2::CENTER_CENTER,
                        t("Новые сообщения", "New messages"),
                        semibold(13.),
                        acc_color(),
                    );
                }
                let y = top + row.h - row.inner_h - row.footer_h;
                if row.system {
                    if row.index + 1 == posts.len() {
                        in_view.push(row.index);
                    }
                    let event = event_text(p, &s.chat, l);
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        event.replace('\n', " "),
                        font(13.),
                        dim_color(),
                    );
                    job.wrap.max_width = (right - left - 10.).max(12.);
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    let rect = Rect::from_center_size(pos2(mid, y + row.inner_h * 0.5), g.size());
                    ui.painter().galley(rect.min, g, dim_color());
                    Popup::context_menu(
                        &ui.interact(rect, id.with("event"), Sense::click())
                            .on_hover_text(&p.message),
                    )
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| menu(ui, &s.chat, base, p, l, &mut action, &mut self.media));
                    continue;
                }
                let own = row.own && !classic;
                let name = if row.header || (!row.group && !own) {
                    if p.props["from_webhook"] == "true" {
                        p.props["override_username"]
                            .as_str()
                            .map(|n| format!("{n}  ·  webhook"))
                            .unwrap_or_else(|| s.chat.name(&p.user_id))
                    } else {
                        s.chat.name(&p.user_id)
                    }
                } else {
                    String::new()
                };
                let name_w = if row.header {
                    ui.painter()
                        .layout_no_wrap(name.clone(), semibold(HEAD), txt_color())
                        .size()
                        .x
                        .ceil()
                        .min(row.cap)
                } else {
                    0.
                };
                let saved = s.chat.extra.pref("flagged_post", &p.id).is_some();
                let body_w = if classic {
                    row.cap
                } else {
                    row.base_width
                        .max(if row.header { row.cap.min(176.) } else { 0. })
                };
                let meta = &row.time;
                let w = body_w + 2. * PAD;
                let highlight = highlight_strength(ui.ctx(), &s.chat, &p.id);
                let pulse = highlight.map_or(0., |(_, v)| v);
                let x = if own {
                    right - w - pulse * 8.
                } else {
                    left + GUTTER + pulse * 8.
                };
                let bubble = place(x, y, w, row.inner_h);
                if ui.clip_rect().intersect(bubble).height() >= (row.inner_h * 0.5).min(42.) {
                    in_view.push(row.index);
                }
                let hit = place(left, y, right - left, row.inner_h);
                let hot = ui.rect_contains_pointer(hit);
                let mut corners = CornerRadius::same(RADIUS);
                if own {
                    corners.se = 5;
                    if row.group {
                        corners.ne = 5;
                    }
                } else {
                    corners.sw = 5;
                    if row.group {
                        corners.nw = 5;
                    }
                }
                let accent = if own {
                    outgoing()
                } else if IS_LIGHT.get() {
                    surface_color()
                } else {
                    Color32::from_rgb(34, 46, 63)
                };
                if !row.bare && (!classic || hot) {
                    ui.painter().rect_filled(
                        bubble,
                        if classic {
                            CornerRadius::same(7)
                        } else {
                            corners
                        },
                        if classic { surface_color() } else { accent },
                    );
                    if !classic {
                        let edge = if IS_LIGHT.get() {
                            Color32::from_black_alpha(20)
                        } else {
                            Color32::from_white_alpha(16)
                        };
                        ui.painter().rect_stroke(
                            bubble,
                            corners,
                            Stroke::new(1.0 / ui.ctx().pixels_per_point(), edge),
                            StrokeKind::Inside,
                        );
                    }
                }
                if let Some((alpha, glow)) = highlight {
                    let tint = if IS_LIGHT.get() { BLUE } else { acc_color() };
                    let radii = if classic {
                        CornerRadius::same(7)
                    } else {
                        corners
                    };
                    let fill = if IS_LIGHT.get() { 0.21 } else { 0.32 };
                    ui.painter().rect_stroke(
                        bubble.expand2(vec2(1. + glow * 6., 1. + glow * 2.)),
                        radii,
                        Stroke::new(1. + glow * 2., tint.gamma_multiply(alpha * glow * 0.72)),
                        StrokeKind::Inside,
                    );
                    ui.painter().rect(
                        bubble,
                        radii,
                        tint.gamma_multiply(alpha * (fill + glow * 0.23)),
                        Stroke::new(1.6 + glow * 1.6, acc_color().gamma_multiply(alpha)),
                        StrokeKind::Inside,
                    );
                    ui.painter().rect_filled(
                        place(
                            bubble.left() + 4.,
                            bubble.top() + 7.,
                            3.5,
                            (bubble.height() - 14.).max(3.),
                        ),
                        2,
                        acc_color().gamma_multiply(alpha),
                    );
                }
                if matched
                    && (!s.chat.thread_ui.author.trim().is_empty()
                        || s.chat.thread_ui.selected.as_ref() == Some(&p.id))
                {
                    ui.painter().rect_stroke(
                        bubble,
                        9,
                        Stroke::new(1.5_f32, acc_color()),
                        StrokeKind::Inside,
                    );
                }
                if saved || p.is_pinned {
                    ui.painter().vline(
                        if own {
                            bubble.left() + 2.
                        } else {
                            bubble.right() - 2.
                        },
                        bubble.top() + 9. ..=bubble.bottom() - 9.,
                        Stroke::new(2_f32, acc_color()),
                    );
                    let point = pos2(
                        if own {
                            bubble.left() - 10.
                        } else {
                            bubble.right() + 10.
                        },
                        bubble.center().y,
                    );
                    if !hot && (saved || p.is_pinned) {
                        mark(
                            ui,
                            point,
                            if p.is_pinned { "pin" } else { "bookmark" },
                            14.,
                            acc_color(),
                        );
                    }
                }
                let x = bubble.left() + PAD;
                let mut line = y + if classic || row.bare { 1. } else { 6. };
                if !row.group && !own {
                    let c = pos2(left + AVATAR, (line + AVATAR).min(bubble.bottom() - AVATAR));
                    let face = Rect::from_center_size(c, Vec2::splat(AVATAR * 2.));
                    if s.isolated && p.user_id != s.chat.me.id && p.reply_count > 0 {
                        qa_rect(ui, s, "qa_author", face);
                    }
                    if let Some(u) = s.chat.users.get(&p.user_id) {
                        self.media
                            .face(ui, c, AVATAR, u, s.chat.extra.presence.get(&u.id))
                    } else {
                        avatar(ui, c, AVATAR, &name, &p.user_id)
                    }
                    if ui
                        .interact(face, id.with("avatar"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(&name)
                        .clicked()
                    {
                        action = Some(Action::Profile(p.user_id.clone()));
                    }
                }
                if row.header {
                    super::status::name(
                        ui,
                        &mut self.media,
                        &s.chat,
                        s.chat
                            .users
                            .get(&p.user_id)
                            .filter(|_| p.props["from_webhook"] != "true"),
                        l,
                        pos2(x, line + 9.),
                        &name,
                        semibold(HEAD),
                        author_color(&p.user_id),
                        body_w,
                    );
                    if ui
                        .interact(place(x, line, name_w, 19.), id.with("name"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        action = Some(Action::Profile(p.user_id.clone()));
                    }
                    line += 20.;
                }
                if let Some(target) = &row.quote {
                    if quote_card(
                        ui,
                        &s.chat,
                        base,
                        target,
                        l,
                        place(x, line, body_w, 48.),
                        false,
                    )
                    .0
                    {
                        action = Some(Action::Quoted(target.clone()))
                    }
                    line += 54.;
                }
                if !row.body.code.is_empty() {
                    code_bar(
                        ui,
                        place(x, line, body_w, CODE_BAR),
                        id.with("code"),
                        &row.body,
                        l,
                    );
                    line += CODE_BAR;
                }
                if row.text_size.y > 0. {
                    let rect = place(x, line, body_w, row.text_size.y);
                    let mut text_ui = ui.new_child(
                        UiBuilder::new()
                            .id(id.with("body"))
                            .max_rect(rect)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    text_ui.shrink_clip_rect(rect.expand(1.));
                    // Use precisely the same wrap width for measurement, selection, links and icons.
                    // Acquire this frame's galley so an atlas rebuild cannot leave stale texture UVs.
                    let mut job = row.body.job.clone();
                    for (range, name) in &row.body.mentions {
                        if name.eq_ignore_ascii_case(&s.chat.me.username)
                            && let Some((byte, _)) = job.text.char_indices().nth(range.start)
                            && let Some(part) = job
                                .sections
                                .iter_mut()
                                .find(|p| p.byte_range.contains(&byte))
                        {
                            part.format.color = Color32::WHITE;
                            part.format.background = Color32::from_rgb(35, 110, 184);
                        }
                    }
                    if matched {
                        rich::highlight(&mut job, &s.chat.thread_ui.query)
                    }
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let r =
                        message_label(&mut text_ui, Label::new(galley.clone()), base, &s.chat, p);
                    if s.isolated && ui.is_rect_visible(r.rect) {
                        qa_rect(
                            ui,
                            s,
                            if row.own { "qa_my_post" } else { "qa_post" },
                            r.rect.intersect(ui.clip_rect()),
                        );
                    }
                    rich::paint(
                        &text_ui,
                        &r,
                        &row.body,
                        &mut self.media,
                        &s.chat.extra.emoji,
                    );
                    if !row.body.mentions.is_empty() {
                        on_name = mention_card(
                            &r,
                            id,
                            &galley,
                            &row.body,
                            &s.chat,
                            &mut self.media,
                            l,
                            &mut action,
                        );
                    }
                    if let Some(url) = rich::link_at(&text_ui, &r, &row.body) {
                        action = Some(Action::Link(url))
                    }

                    line += row.text_size.y;
                }
                let mut section = |key: &str, y: f32, h: f32| {
                    let rect = place(x, y, body_w, h);
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id(id.with(key))
                            .max_rect(rect)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    child.shrink_clip_rect(rect);
                    child
                };
                if row.files_h > 0. {
                    let mut child = section("attachments", line + 4., row.files_h - 4.);
                    files(&mut child, &mut self.media, &s.chat, p, l, &mut action);
                    line += row.files_h;
                }
                if row.footer_h > 0. {
                    let x = if own {
                        bubble.right() - row.cap
                    } else {
                        bubble.left()
                    };
                    let rect = place(x, bubble.bottom(), row.cap, row.footer_h);
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id(id.with("footer"))
                            .max_rect(rect)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    child.shrink_clip_rect(rect);
                    footer(
                        &mut child,
                        &mut self.media,
                        &s.chat,
                        p,
                        l,
                        &mut action,
                        thread || layout.key.inline_dm,
                        classic,
                    )
                }
                let meta_y = if row.inline {
                    line - 8.
                } else {
                    bubble.bottom() - if classic || row.bare { 10. } else { 13. }
                };
                ui.painter().text(
                    pos2(
                        bubble.right() - PAD - if row.own && !p.id.is_empty() { 19. } else { 0. },
                        meta_y,
                    ),
                    Align2::RIGHT_CENTER,
                    meta,
                    font(META),
                    if own {
                        if IS_LIGHT.get() {
                            Color32::from_rgb(55, 83, 115)
                        } else {
                            Color32::from_rgb(175, 206, 239)
                        }
                    } else {
                        dim_color()
                    },
                );
                if row.own && !p.id.is_empty() {
                    use crate::controller::receipts::Mark;
                    let mark = s.receipts.mark(&s.chat, p);
                    let rect = place(bubble.right() - PAD - 18., meta_y - 9., 19., 18.);
                    let col = if mark == Mark::Sent {
                        dim_color()
                    } else if IS_LIGHT.get() {
                        Color32::from_rgb(14, 111, 200)
                    } else {
                        Color32::from_rgb(110, 200, 255)
                    };
                    let ink = Stroke::new(1.45_f32, col);
                    let left = rect.center() - vec2(if mark == Mark::Sent { 5. } else { 7.5 }, 0.);
                    let check = |at: Pos2| {
                        ui.painter().add(Shape::line(
                            vec![at, at + vec2(3., 3.), at + vec2(9.5, -4.)],
                            ink,
                        ))
                    };
                    check(left);
                    if mark != Mark::Sent {
                        check(left + vec2(5., 0.));
                    }
                    let hint = match mark {
                        Mark::Sent => t("Отправлено", "Sent").to_owned(),
                        Mark::Peer(e) => e.tooltip(!l.0).into(),
                        Mark::Read => t("Прочитано", "Read").into(),
                        Mark::Readers(_)
                            if s.chat
                                .channels
                                .iter()
                                .any(|ch| ch.id == p.channel_id && s.chat.peer_dialog(ch)) =>
                        {
                            t("Прочитано", "Read").into()
                        }
                        Mark::Readers(n) => format!("{} · {n}", t("Прочитали", "Read by")),
                    };
                    ui.interact(rect, id.with("sent"), Sense::hover())
                        .on_hover_text(hint);
                }
                let tools = Rect::from_center_size(
                    pos2(
                        if own {
                            bubble.left() - MENU / 2.
                        } else {
                            bubble.right() + MENU / 2.
                        },
                        bubble.top() + row.inner_h.min(36.) / 2.,
                    ),
                    Vec2::splat(26.),
                );
                let r = ui.interact(tools, id.with("menu"), Sense::click());
                let secondary = !on_name
                    && ui.rect_contains_pointer(bubble)
                    && ui.input(|i| i.pointer.secondary_clicked());
                let context = Popup::context_menu(&r)
                    .id(id.with("post_context"))
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .open_memory(secondary.then_some(SetOpenCommand::Bool(true)));
                let context = if (secondary || context.is_open())
                    && selected_fragment(ui.ctx(), post_key(base, &s.chat, p)).is_some()
                {
                    context.gap(16.)
                } else {
                    context
                };
                let open = egui::Popup::menu(&r)
                    .id(id.with("popup"))
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
                if hot || r.has_focus() || open.is_open() || context.is_open() {
                    ui.painter().rect_filled(tools, 9, field_color());
                    mark(
                        ui,
                        tools.center(),
                        "ellipsis",
                        17.,
                        if r.hovered() {
                            acc_color()
                        } else {
                            dim_color()
                        },
                    );
                }
                r.clone()
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(t("Действия с сообщением", "Message actions"));
                r.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Button,
                        true,
                        t("Действия с сообщением", "Message actions"),
                    )
                });
                context.show(|ui| menu(ui, &s.chat, base, p, l, &mut action, &mut self.media));
                open.show(|ui| menu(ui, &s.chat, base, p, l, &mut action, &mut self.media));
            }
            if v.height() >= 42. {
                let (mentions, missed) = s.chat.navigator.counts();
                let mut y = origin.y + v.max.y - 31.;
                for (kind, count, show, hint) in [
                    (
                        0,
                        if thread {
                            0
                        } else {
                            s.chat.extra.arrivals.len()
                        },
                        v.max.y + 84. < layout.height || !thread && s.chat.extra.context,
                        t("К последнему сообщению", "Latest message"),
                    ),
                    (
                        1,
                        missed,
                        !thread && missed > 0,
                        t("К первому непрочитанному", "First unread message"),
                    ),
                    (
                        2,
                        mentions,
                        !thread && mentions > 0,
                        t("К следующему упоминанию", "Next unread mention"),
                    ),
                ] {
                    let id = Id::new(("latest", &s.chat.dm_scope, thread, &s.chat.current, kind));
                    let opacity = motion::level(ui.ctx(), id.with("alpha"), show, false);
                    if opacity <= 0. || y < origin.y + v.min.y + 22. {
                        continue;
                    }
                    let center = pos2(origin.x + width + 20., y);
                    let rect = Rect::from_center_size(center, Vec2::splat(38.));
                    let r =
                        ui.interact(rect, id, if show { Sense::click() } else { Sense::hover() });
                    let mut child =
                        ui.new_child(UiBuilder::new().id(id.with("glyph")).max_rect(rect));
                    child.set_opacity(opacity);
                    child.painter().circle_filled(
                        center,
                        19.,
                        if r.hovered() {
                            selected_color()
                        } else {
                            field_color()
                        },
                    );
                    child
                        .painter()
                        .circle_stroke(center, 19., Stroke::new(1_f32, line_color()));
                    mark(
                        &child,
                        center,
                        ["arrow-down", "inbox", "at-sign"][kind],
                        20.,
                        acc_color(),
                    );
                    if show && count > 0 {
                        nav::badge(&child, center + vec2(20., -15.), count as i64, false, false);
                    }
                    qa_rect(ui, s, ["qa_latest", "qa_missed", "qa_mention"][kind], rect);
                    if r.on_hover_text(hint)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                        && show
                    {
                        if kind == 0 {
                            if !thread && s.chat.extra.context {
                                latest = true;
                            }
                            ui.scroll_to_rect(
                                place(mid, origin.y + layout.height - 1., 1., 1.),
                                Some(Align::Max),
                            );
                        } else {
                            navigate = Some(kind == 2);
                        }
                    }
                    y -= 48. * opacity;
                }
            }
        });
        qa_rect(
            ui,
            s,
            if thread {
                "qa_replies_scroll"
            } else {
                "qa_main_scroll"
            },
            out.inner_rect,
        );
        // Only paint in the unoccupied tail. Scrolling history uses the full viewport.
        if bounds.height() >= 82.
            && s.chat.online
            && out.content_size.y - out.state.offset.y <= out.inner_rect.height() + 1.
            && let Some(who) = s.chat.typing_names(root.as_deref().unwrap_or(""))
        {
            let y = out.inner_rect.bottom() - 14.;
            let x = bounds.left() + margin(bounds.width()).max(14.);
            for i in 0..3 {
                ui.painter()
                    .circle_filled(pos2(x + 5. * i as f32, y), 1.6, acc_color());
            }
            truncated(
                ui,
                pos2(x + 18., y),
                &format!("{} {}", who, t("печатает…", "typing…")),
                font(13.),
                acc_color(),
                (bounds.right() - x - 72.).max(1.),
            );
        }
        if latest {
            let ch = s.chat.current.clone();
            s.chat.desk.anchors.remove(&ch);
            s.open(ch);
            return;
        }
        let ahead = !thread
            && !failed
            && s.chat.extra.context
            && !s.chat.loading
            && jump.is_none()
            && out.state.offset.y + out.inner_rect.height() + 130. >= out.content_size.y
            && (ui.input(|i| i.smooth_scroll_delta.y < 0.)
                || !layout.bottom
                || out.content_size.y <= out.inner_rect.height());
        // Use the viewport, not wheel events: scrollbar drags, restored positions,
        // keyboard scrolling and short pages all follow the same path.
        let near_start = out.state.offset.y <= (out.inner_rect.height() * 0.35).min(180.);
        let prefetch = near_start
            && available
            && !failed
            && jump.is_none()
            && out.inner_rect.is_positive()
            && ui.is_visible()
            && !ui.ctx().will_discard();
        if ahead {
            s.newer()
        } else if !loading && (retry || prefetch) {
            if thread {
                s.thread_page(true)
            } else {
                s.page(true)
            }
        }
        layout.bottom = out.state.offset.y + out.inner_rect.height() + 3. >= out.content_size.y;
        if thread {
            layout.anchor = visible
        } else {
            s.chat.last_visible = visible;
            if ui.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|p| out.inner_rect.contains(p))
                    && (i.pointer.any_click() || i.raw_scroll_delta.y != 0.)
            }) {
                s.chat.guard_read = false;
            }
        }
        let focused = ui.input(|i| i.focused && i.viewport().minimized != Some(true))
            && !Popup::is_any_open(ui.ctx())
            && ui.ctx().memory(|m| m.top_modal_layer().is_none())
            && self.viewer.is_none()
            && self.media.movie.is_none();
        s.note_visible(thread, &in_view, focused);
        if let Some(at) = navigate {
            s.go_missed(at);
        }
        s.visible_posts(thread, &in_view, focused, layout.bottom);
        if let Some(a) = action {
            if let Some(root) = root {
                thread_action(s, a, &root)
            } else {
                self.focus = !matches!(a, Action::Thread(_));
                handle(s, a)
            }
        }
    }
    pub(super) fn composer(&mut self, ctx: &Context) {
        self.compose(ctx, None, "")
    }
    pub(super) fn compose(&mut self, ctx: &Context, inside: Option<&mut Ui>, root: &str) {
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let s = &mut self.state;
        let thread = !root.is_empty();
        // Measure the viewport *before* opening the bottom panel. Measuring inside
        // it uses the previous frame and can make the editor oscillate in height.
        let available = inside
            .as_ref()
            .map_or_else(|| ctx.available_rect().height(), |ui| ui.available_height());
        let history = if thread {
            194. + if s.chat.thread_ui.search { 62. } else { 0. }
        } else {
            84.
        };
        // Outer margins, padding, separator and the row with the send button.
        let budget = available - history - 94.;
        let ch = crate::controller::slot(&s.chat.current, root);
        let lane = if thread { "thread-send" } else { "send" };
        let valid = s.chat.valid_slot(&ch);
        let panel = TopBottomPanel::bottom(if thread { "write-thread" } else { "write" })
            .resizable(false)
            .frame(
                Frame::NONE
                    .fill(surface_color())
                    .inner_margin(Margin::symmetric(14, 11)),
            );
        let draw = |ui: &mut Ui| {
            let start_y = ui.cursor().top();
            super::inbox::schedule_bar(ui, s, lang, root);
            let mut focus = if thread {
                std::mem::take(&mut s.chat.thread_ui.editor_focus)
            } else {
                std::mem::take(&mut self.focus)
            };
            let preview = if thread {
                s.chat.thread_ui.preview
            } else {
                s.chat.desk.preview
            };
            if !self.uploads.editing()
                && ctx
                    .pointer_latest_pos()
                    .is_some_and(|p| p.x >= ui.max_rect().left() && p.x <= ui.max_rect().right())
            {
                for path in ctx.input(|i| {
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect::<Vec<_>>()
                }) {
                    s.attach_to(ch.clone(), path)
                }
            }
            // Transfers must not change the height of the bottom panel.
            let downloading = !thread && s.running("download");
            let saved = if !thread && !downloading {
                s.chat
                    .download_notice(std::time::Instant::now())
                    .and_then(|(id, remain)| {
                        ctx.request_repaint_after(remain);
                        s.chat.downloads.get(&id).is_some().then_some(id)
                    })
            } else {
                None
            };
            let mut transfer_clicked = false;
            if s.running(lane) || downloading {
                let fraction = if downloading {
                    s.saving.fraction()
                } else if thread {
                    s.thread_progress.fraction()
                } else {
                    s.progress.fraction()
                };
                let start = ui.cursor().left_top() - vec2(0., 6.);
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        start,
                        vec2(ui.available_width() * fraction.clamp(0., 1.), 3.),
                    ),
                    2,
                    acc_color(),
                );
            }
            if let Some(id) = s.chat.drafts.1.get(&ch).cloned() {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
                let (jump, clear) = quote_card(
                    ui,
                    &s.chat,
                    s.api.as_ref().map_or("", |a| &a.base),
                    &id,
                    lang,
                    r,
                    true,
                );
                if clear {
                    s.chat.drafts.1.remove(&ch);
                    focus = true
                } else if jump {
                    s.quote_jump(id)
                }
            }
            let invalid_files = self.uploads.strip(ui, s, &ch, lang);
            if let Some(p) = s.chat.outbox.get(&ch)
                && matches!(p.state, Delivery::Sending | Delivery::Retry)
                && p.started.elapsed() < Duration::from_millis(380)
            {
                ctx.request_repaint_after(
                    Duration::from_millis(380).saturating_sub(p.started.elapsed()),
                )
            }
            if let Some(p) = s.chat.outbox.get(&ch)
                && (p.started.elapsed() >= Duration::from_millis(380)
                    || !matches!(p.state, Delivery::Sending | Delivery::Retry))
            {
                let state = p.state;
                let preview = p.text.lines().next().unwrap_or_default();
                ui.add(Label::new(small(preview)).truncate());
                let (mut retry, mut recover, mut discard, mut cancel) =
                    (false, false, false, false);
                ui.horizontal_wrapped(|ui| {
                    match state {
                        Delivery::Uploading => {
                            ui.spinner();
                            ui.label(small(t("Загрузка файла…", "Uploading…")));
                            cancel = ui.add(button(t("Отмена", "Cancel"))).clicked();
                        }
                        Delivery::Sending | Delivery::Retry => {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                            mark(ui, r.center(), "clock-3", 16., dim_color());
                            ui.label(small(if state == Delivery::Retry {
                                t("Повторная отправка…", "Retrying…")
                            } else {
                                t("Отправляется…", "Sending…")
                            }));
                        }
                        Delivery::Failed(e) => {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                            mark(ui, r.center(), "circle-alert", 16., bad_color());
                            ui.colored_label(
                                bad_color(),
                                format!("{} · {}", t("Не отправлено", "Not sent"), lang.error(e)),
                            );
                            retry = ui.add(button(t("Повторить", "Retry"))).clicked();
                        }
                        Delivery::Unknown => {
                            ui.colored_label(
                                bad_color(),
                                t(
                                    "Проверяем отправку. Сверьте историю перед повтором.",
                                    "Checking delivery. Check history before resending.",
                                ),
                            );
                            discard = ui.add(button(t("Убрать", "Dismiss"))).clicked();
                        }
                    }
                    if matches!(state, Delivery::Failed(_) | Delivery::Unknown) {
                        recover = ui.add(button(t("В черновик", "Restore draft"))).clicked();
                    }
                });
                if cancel {
                    s.cancel_upload(ch.clone())
                } else if retry {
                    s.send_to(ch.clone(), true)
                } else if recover {
                    s.recover(ch.clone())
                } else if discard {
                    s.chat.outbox.remove(&ch);
                }
            } else if s.chat.outbox.contains_key(&ch) {
                ctx.request_repaint_after(Duration::from_millis(390))
            }
            let locked = !valid
                || invalid_files
                || self.uploads.editing()
                || s.running("clipboard")
                || s.chat.outbox.contains_key(&ch)
                || s.running(lane)
                || s.running("worksave");
            let file = s.chat.attached.contains_key(&ch);
            let mut send = false;
            let mut pick = false;
            let picking = s.running("pick");
            let mut emoji = false;
            let mut paste = false;
            let mut typed = false;
            let scheduled = s.chat.enabled("ScheduledPosts");
            let synced = s.chat.enabled("AllowSyncedDrafts");
            let mut plan = None;
            let mut queue = false;
            let ctrl = self.dock.cfg.ctrl_enter;
            let mut suggested = false;
            let mut accepted = false;
            let planned = s.chat.desk.queue(&s.chat.current, root).count();
            let draft = s.chat.drafts.text(&ch);
            let token = draft
                .split_whitespace()
                .next_back()
                .unwrap_or("")
                .to_string();
            if !draft.ends_with(char::is_whitespace) && token.starts_with(['@', '#']) {
                let term = token[1..].to_lowercase();
                let options: Vec<_> = if token.starts_with('@') {
                    let mut names = s
                        .chat
                        .users
                        .values()
                        .map(|u| u.username.as_str())
                        .chain(s.chat.navigator.groups.keys().map(String::as_str))
                        .chain(["channel", "here", "all"])
                        .filter(|n| !n.is_empty() && n.contains(&term))
                        .collect::<Vec<_>>();
                    names.sort_unstable_by(|a, b| {
                        (!a.starts_with(&term), *a).cmp(&(!b.starts_with(&term), *b))
                    });
                    names.dedup();
                    names
                        .into_iter()
                        .take(6)
                        .map(|name| format!("@{name}"))
                        .collect()
                } else {
                    s.chat
                        .channels
                        .iter()
                        .filter(|c| matches!(c.kind.as_str(), "P" | "O") && c.name.contains(&term))
                        .take(6)
                        .map(|c| format!("#{}", c.name))
                        .collect()
                };
                ui.horizontal_wrapped(|ui| {
                    suggested = !options.is_empty();
                    let enter = suggested
                        && ui.memory(|m| m.has_focus(Id::new(("compose", &s.chat.dm_scope, &ch))))
                        && !Popup::is_any_open(ctx)
                        && ui.input_mut(|i| {
                            !i.events.iter().any(|e| matches!(e, Event::Ime(_)))
                                && i.consume_key(Modifiers::NONE, Key::Enter)
                        });
                    for (idx, v) in options.into_iter().enumerate() {
                        if ui.add(button(&v)).clicked() || (idx == 0 && enter) {
                            accepted = true;
                            draft.truncate(draft.len() - token.len());
                            draft.push_str(&v);
                            draft.push(' ');
                            focus = true
                        }
                    }
                });
            }
            if preview && !draft.trim().is_empty() {
                ScrollArea::vertical()
                    .id_salt("md-preview")
                    .min_scrolled_height(32.)
                    .max_height((budget - (ui.cursor().top() - start_y) - 48.).clamp(32., 144.))
                    .show(ui, |ui| {
                        let b = rich::render(draft, ui.available_width())
                            .scaled(self.dock.cfg.text_size);
                        let r = ui.label(b.job.clone());
                        rich::paint(ui, &r, &b, &mut self.media, &s.chat.extra.emoji);
                    });
            }
            let id = Id::new(("compose", &s.chat.dm_scope, &ch));
            let has_focus = ui.memory(|m| m.has_focus(id));
            let overhead = (ui.cursor().top() - start_y).max(0.);
            let hint = if thread {
                t("Ответ в обсуждении…", "Reply in thread…")
            } else {
                t("Написать сообщение…", "Write a message…")
            };
            if !(self.uploads.editing() || cfg!(test) && s.isolated) && paste::take(ui, has_focus)
                || has_focus
                    && ui.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::V))
            {
                paste = true
            }
            let snapshot = draft.clone();
            let mut input = |ui: &mut Ui, draft: &mut String| {
                let out = editor::Field {
                    id,
                    lang,
                    size: self.dock.cfg.text_size,
                    hint,
                    focus,
                    images: true,
                    submit: (!accepted && !suggested).then_some(ctrl),
                }
                .with_room(
                    ui,
                    draft,
                    budget - overhead,
                    &mut self.media,
                    &s.chat.extra.emoji,
                );

                if s.isolated {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            Id::new(if thread { "qa_reply" } else { "qa_composer" }),
                            out.response.rect,
                        )
                    });
                }
                out
            };
            Frame::NONE
                .fill(field_color())
                .stroke(Stroke::new(
                    1_f32,
                    if has_focus { acc_color() } else { line_color() },
                ))
                .corner_radius(14)
                .inner_margin(Margin::symmetric(6, 4))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(2., 2.);
                    let width = ui.available_width();
                    let expanded = width < 395.
                        || editor::expanded(
                            ui,
                            id,
                            &snapshot,
                            width - 200.,
                            self.dock.cfg.text_size,
                        );
                    let mut result = if expanded {
                        let result = input(ui, draft);
                        ui.separator();
                        Some(result)
                    } else {
                        None
                    };
                    ui.allocate_ui_with_layout(
                        vec2(width, 38.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            editor::toggle(ui, id, lang);
                            if !expanded {
                                let w = (ui.available_width() - 156.).max(60.);
                                result = Some(
                                    ui.allocate_ui_with_layout(
                                        vec2(w, 36.),
                                        Layout::top_down(Align::Min),
                                        |ui| input(ui, draft),
                                    )
                                    .inner,
                                );
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let out = result.take().unwrap();
                                let enter = out.submit;
                                paste |= out.image;
                                typed = out.response.changed();
                                let can = !locked && (file || !draft.trim().is_empty());
                                let (rect, r) =
                                    ui.allocate_exact_size(Vec2::splat(36.), Sense::click());
                                ui.painter().rect_filled(
                                    rect,
                                    11,
                                    if can {
                                        if r.hovered() {
                                            BLUE.gamma_multiply(0.82)
                                        } else {
                                            BLUE
                                        }
                                    } else {
                                        line_color()
                                    },
                                );
                                mark(
                                    ui,
                                    rect.center(),
                                    "send",
                                    20.,
                                    if can { Color32::WHITE } else { dim_color() },
                                );
                                if s.isolated {
                                    ctx.data_mut(|d| {
                                        d.insert_temp(
                                            Id::new(if thread {
                                                "qa_send_reply"
                                            } else {
                                                "qa_send_room"
                                            }),
                                            rect,
                                        )
                                    });
                                }
                                send = can && (r.clicked() || enter);
                                let tip = if ctrl {
                                    t("Отправить · Ctrl+Enter", "Send · Ctrl+Enter")
                                } else {
                                    t("Отправить · Enter", "Send · Enter")
                                };
                                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, tip));
                                let menu = |ui: &mut Ui| {
                                    ui.set_width(
                                        279_f32
                                            .min((ui.ctx().content_rect().width() - 36.).max(130.)),
                                    );
                                    let action = if scheduled {
                                        t("Запланировать", "Schedule")
                                    } else {
                                        t("Доступность планирования", "Scheduling availability")
                                    };
                                    if ui
                                        .add_enabled_ui(can, |ui| {
                                            kit::command(ui, "calendar-clock", action, false, false)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        plan = Some(true);
                                        ui.close();
                                    }
                                    let label = format!(
                                        "{}  ·  {planned}",
                                        t("Запланированные в чате", "Scheduled in this chat")
                                    );
                                    if kit::command(ui, "list", &label, false, false).clicked() {
                                        queue = true;
                                        ui.close()
                                    }
                                    ui.separator();
                                    if synced
                                        && ui
                                            .add_enabled_ui(can && !file, |ui| {
                                                kit::command(
                                                    ui,
                                                    "file-text",
                                                    t(
                                                        "Сохранить черновик на сервере",
                                                        "Save draft to server",
                                                    ),
                                                    false,
                                                    false,
                                                )
                                            })
                                            .inner
                                            .clicked()
                                    {
                                        plan = Some(false);
                                        ui.close();
                                    }
                                    if width < 285. {
                                        if kit::command(
                                            ui,
                                            "paperclip",
                                            t("Прикрепить файлы", "Attach files"),
                                            false,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            pick = !locked && !picking;
                                            ui.close()
                                        }
                                        if kit::command(
                                            ui,
                                            "smile",
                                            t("Эмодзи", "Emoji"),
                                            false,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            emoji = true;
                                            ui.close()
                                        }
                                    }
                                    if kit::command(
                                        ui,
                                        "clipboard",
                                        t("Вставить файл или изображение", "Paste file or image"),
                                        false,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        paste = true;
                                        ui.close()
                                    }
                                    let toggle = if thread {
                                        &mut s.chat.thread_ui.preview
                                    } else {
                                        &mut s.chat.desk.preview
                                    };
                                    if kit::command(
                                        ui,
                                        "eye",
                                        t("Предпросмотр Markdown", "Markdown preview"),
                                        false,
                                        *toggle,
                                    )
                                    .clicked()
                                    {
                                        *toggle = !*toggle;
                                        ui.close()
                                    }
                                };
                                let options = if downloading {
                                    let pct = (s.saving.fraction() * 100.).round();
                                    let button = tool(
                                        ui,
                                        "x",
                                        &format!(
                                            "{} · {pct}% · {}",
                                            t("Скачивание", "Downloading"),
                                            t("Отменить", "Cancel")
                                        ),
                                        36.,
                                    );
                                    ui.painter().circle_stroke(
                                        button.rect.center(),
                                        14.,
                                        Stroke::new(1.5_f32, acc_color()),
                                    );
                                    button
                                } else if saved.is_some() {
                                    tool(
                                        ui,
                                        "folder-open",
                                        t("Скачано · Открыть папку", "Downloaded · Show in folder"),
                                        36.,
                                    )
                                } else {
                                    tool(
                                        ui,
                                        if scheduled && width > 295. {
                                            "calendar-clock"
                                        } else {
                                            "ellipsis"
                                        },
                                        t("Время отправки и редактор", "Send options and editor"),
                                        36.,
                                    )
                                };
                                transfer_clicked =
                                    (downloading || saved.is_some()) && options.clicked();
                                let open = options.clicked() && !transfer_clicked
                                    || r.secondary_clicked()
                                    || options.secondary_clicked();
                                Popup::menu(&options)
                                    .open_memory(
                                        (open || transfer_clicked)
                                            .then_some(SetOpenCommand::Bool(open)),
                                    )
                                    .show(menu);
                                r.on_hover_text(tip);
                                if width >= 285. {
                                    let face = tool(ui, "smile", t("Эмодзи", "Emoji"), 36.);
                                    if s.isolated {
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(
                                                Id::new(if thread {
                                                    "qa_reply_emoji"
                                                } else {
                                                    "qa_emoji"
                                                }),
                                                face.rect,
                                            )
                                        });
                                    }
                                    emoji = face.clicked();
                                    pick = tool(
                                        ui,
                                        "paperclip",
                                        t("Прикрепить файлы", "Attach files"),
                                        36.,
                                    )
                                    .clicked()
                                        && !locked
                                        && !picking;
                                }
                            });
                        },
                    );
                });
            if transfer_clicked {
                if downloading {
                    s.cancel_download()
                } else if let Some(id) = saved {
                    s.reveal(&id);
                    s.chat.saved_file = None;
                }
            }
            focus = false;
            if queue {
                s.show_queue(root);
            }
            if let Some(scheduled) = plan {
                s.error = None;
                s.chat.plan(scheduled, root.into());
            }
            #[cfg(windows)]
            if pick {
                s.pick(ch.clone())
            }
            if typed {
                s.suggest(&ch);
                s.typing(root.into())
            }
            if emoji {
                s.chat.extra.picker = Some(format!("draft/{ch}"));
                s.chat.extra.picker_query.clear()
            }
            if paste && !locked {
                s.paste_image(ch.clone())
            }
            if send {
                let msg = s.chat.drafts.text(&ch).clone();
                if msg.starts_with('/') && !file && !s.chat.drafts.1.contains_key(&ch) {
                    s.command(Command::Slash(s.chat.current.clone(), root.into(), msg))
                } else {
                    s.send_to(ch.clone(), false);
                }
                focus = true;
            }
            if thread {
                s.chat.thread_ui.editor_focus = focus
            } else {
                self.focus = focus
            }
        };
        if let Some(ui) = inside {
            panel.show_inside(ui, draw);
        } else {
            panel.show(ctx, draw);
        }
    }
}
pub(super) fn thread_action(s: &mut Controller, a: Action, root: &str) {
    match a {
        Action::Quote(id) => {
            s.chat
                .drafts
                .1
                .insert(crate::controller::slot(&s.chat.current, root), id);
            s.chat.thread_ui.editor_focus = true;
        }
        Action::View(list, i) => {
            s.chat.extra.viewer_thread = true;
            s.chat.extra.viewer = Some((list, i, 1.))
        }
        Action::Thread(_) => s.chat.thread_ui.editor_focus = true,
        other => handle(s, other),
    }
}

#[allow(clippy::too_many_arguments)]
fn mention_card(
    r: &Response,
    id: Id,
    galley: &Galley,
    body: &rich::Body,
    c: &Chat,
    m: &mut media::Media,
    l: Lang,
    choice: &mut Option<Action>,
) -> bool {
    let ctx = &r.ctx;
    let t = |a, b| l.t(a, b);
    let hit = r.hover_pos().and_then(|pos| {
        let cursor = galley.cursor_from_pos(pos - r.rect.min);
        let i = cursor.index;
        body.mentions.iter().find(|(range, _)| {
            range.contains(&i)
                || range.end == i && galley.pos_from_cursor(cursor).left() >= pos.x - r.rect.min.x
        })
    });
    let key = id.with(("at", c.drag_nonce));
    let mut secondary = false;
    if let Some((_, name)) = hit {
        let scope = match name.as_str() {
            "here" => Some(t(
                "Участники канала, которые сейчас в сети",
                "Channel members who are online",
            )),
            "channel" | "all" => Some(t("Все участники канала", "All channel members")),
            _ => None,
        };
        if let Some(hint) = scope {
            r.clone().on_hover_text(hint);
            return true;
        }
        r.clone().on_hover_cursor(CursorIcon::PointingHand);
        if let Some(group) = c.navigator.groups.get(name) {
            r.clone()
                .on_hover_text(format!("{} · @{}", group.display_name, name));
            if r.clicked() {
                *choice = Some(Action::GroupInfo(name.clone()));
            }
            return true;
        }
        let user = c
            .users
            .values()
            .find(|u| u.username.eq_ignore_ascii_case(name));
        if r.clicked() {
            *choice = Some(if let Some(u) = user {
                Action::Profile(u.id.clone())
            } else {
                Action::Mention(name.clone(), false)
            });
        }
        if r.secondary_clicked() {
            ctx.data_mut(|d| d.insert_temp(key, name.clone()));
            secondary = true;
        }
        if !Popup::is_any_open(ctx) && !secondary {
            r.clone().on_hover_ui(|ui| {
                ui.set_max_width(290.);
                if let Some(u) = user {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.), Sense::hover());
                        m.face(ui, rect.center(), 20., u, c.extra.presence.get(&u.id));
                        ui.vertical(|ui| {
                            ui.label(title(u.title(), 15.));
                            ui.label(small(format!("@{}", u.username)));
                        });
                    });
                    let (line, exact) = super::status::line(c, u, l);
                    ui.label(line);
                    if let Some(when) = exact {
                        ui.label(small(&when));
                    }
                    if matterflow::status::enabled(&c.extra.cfg)
                        && let Some(v) = matterflow::status::Status::read(u, jiff::Timestamp::now())
                    {
                        ui.horizontal(|ui| {
                            let (area, _) =
                                ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
                            popup::glyph(ui, m, c, &v.emoji, area.center(), 17.);
                            ui.label(v.text);
                        });
                    }
                } else {
                    ui.label(format!("@{name}"));
                    let last = key.with(name);
                    if ctx
                        .data(|d| d.get_temp::<std::time::Instant>(last))
                        .is_none_or(|t| t.elapsed().as_secs() > 60)
                    {
                        ctx.data_mut(|d| d.insert_temp(last, std::time::Instant::now()));
                        *choice = Some(Action::HoverName(name.clone()));
                    }
                    ui.label(small(t("Профиль пока недоступен", "Profile unavailable")));
                }
            });
        }
    }
    if let Some(name) = ctx.data(|d| d.get_temp::<String>(key)) {
        Popup::context_menu(r)
            .id(key.with("actions"))
            .open_memory(secondary.then_some(SetOpenCommand::Bool(true)))
            .show(|ui| {
                if ui.button(t("Написать", "Message")).clicked() {
                    *choice = Some(Action::Mention(name.clone(), true));
                }
                if ui.button(t("Скопировать логин", "Copy username")).clicked() {
                    ctx.copy_text(name.clone());
                }
                if ui.button(t("Открыть профиль", "Open profile")).clicked() {
                    *choice = Some(Action::Mention(name, false));
                }
            });
    }
    hit.is_some()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_quote_hover() {
        let ctx = Context::default();
        let _app = App::new(&ctx, false);
        let c = Chat::default();
        let mut ids = std::collections::HashSet::new();
        let mut hits = 0;
        for i in 0..24 {
            let raw = RawInput {
                screen_rect: Some(place(0., 0., 600., 500.)),
                events: vec![Event::PointerMoved(pos2(80. + i as f32, 85.))],
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let r = place(30., 60. + (i % 4) as f32, 220., 48.);
                    quote_card(
                        ui,
                        &c,
                        "https://example.test",
                        "aaaaaaaaaaaaaaaaaaaaaaaaaa",
                        Lang(false),
                        r,
                        false,
                    );
                });
            });
            let (id, hit) = ctx
                .data(|d| d.get_temp::<(Id, bool)>(Id::new("card_observation")))
                .unwrap();
            ids.insert(id);
            hits += usize::from(hit);
        }
        println!("moving quote: {} IDs, {hits}/24 hover frames", ids.len());
        assert_eq!(ids.len(), 1);
        assert!(hits >= 22);
    }
    fn post(n: i64) -> Post {
        Post {
            id: format!("p{n}"),
            user_id: "ivan".into(),
            create_at: 1_765_800_000_000 + n * 5_000,
            message: "Добрый день!".into(),
            channel_id: "a".into(),
            ..Default::default()
        }
    }
    #[test]
    fn quote_navigation_inside_and_outside_thread() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let s = &mut app.state;
        s.chat.current = "a".into();
        s.chat.panel = Panel::Thread("p1".into());
        let mut reply = post(2);
        reply.root_id = "p1".into();
        s.chat.results = vec![post(1), reply];
        s.chat.feed.upsert(post(3));
        s.quote_jump("p2".into());
        assert_eq!(s.chat.thread_ui.jump.as_deref(), Some("p2"));
        s.quote_jump("p1".into());
        assert_eq!(s.chat.thread_ui.jump.as_deref(), Some("p1"));
        assert!(matches!(s.chat.panel, Panel::Thread(_)));
        s.quote_jump("p3".into());
        assert!(matches!(s.chat.panel, Panel::Closed));
        assert_eq!(s.chat.extra.jump.as_deref(), Some("p3"));
    }
    #[test]
    fn short_window_keeps_history_above_long_reply() {
        for dpi in [1., 1.25, 1.5, 2.] {
            let ctx = Context::default();
            let mut app = App::new(&ctx, false);
            app.dock.cfg.text_size = 20;
            app.state.chat.current = "a".into();
            *app.state.chat.drafts.text("a") = "Строка текста\n".repeat(50);
            app.state
                .chat
                .drafts
                .1
                .insert("a".into(), "abcdefghijklmnopqrstuvwxyz".into());
            for preview in [false, true] {
                app.state.chat.desk.preview = preview;
                let mut last = None;
                for pass in 0..5 {
                    let mut raw = RawInput {
                        screen_rect: Some(place(0., 0., 700., 510.)),
                        ..Default::default()
                    };
                    raw.viewports
                        .get_mut(&ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(dpi);
                    let _ = ctx.run(raw, |ctx| {
                        TopBottomPanel::top("title")
                            .exact_height(109.)
                            .show(ctx, |_| {});
                        SidePanel::left("chats").exact_width(306.).show(ctx, |_| {});
                        app.composer(ctx);
                        let h = ctx.available_rect().height();
                        if pass >= 2 {
                            assert!(h >= 72., "height {h} preview {preview} dpi {dpi}");
                            assert_eq!(*last.get_or_insert(h), h);
                        }
                    });
                }
            }
        }
    }
    #[test]
    fn narrow_photo_pair_respects_chat_width() {
        let f = FileInfo {
            mime_type: "image/png".into(),
            width: 64,
            height: 64,
            ..Default::default()
        };
        let pair = [f.clone(), f.clone()];
        for width in [156., 238., 284., 285., 355., 530., 720.] {
            for data in [&pair[..], &[f.clone(), FileInfo::default(), f.clone()][..]] {
                let mut boxes = Vec::new();
                let measured = attachment_layout(data, width, |_, r| boxes.push(r));
                assert!(measured.x <= width && measured.y > 0.);
                for (i, r) in boxes.iter().enumerate() {
                    assert!(r.right() <= width + 0.01 && r.bottom() <= measured.y + 0.01);
                    assert!(boxes[..i].iter().all(|other| !r.intersects(*other)));
                }
                assert_eq!(measured, media_size(data, measured.x));
            }
        }
    }
    #[test]
    fn membership_uses_only_typed_server_data() {
        let mut c = Chat::default();
        c.users.insert(
            "ivan".into(),
            User {
                first_name: "Иван".into(),
                last_name: "Сергеев".into(),
                ..Default::default()
            },
        );
        let mut p = post(3);
        assert_eq!(event_text(&p, &c, Lang(false)), p.message);
        p.kind = "system_join_channel".into();
        assert_eq!(
            event_text(&p, &c, Lang(false)),
            "Иван Сергеев теперь в канале"
        );
        assert_eq!(event_text(&p, &c, Lang(true)), p.message);
        c.extra.cfg = serde_json::json!({"EnableJoinLeaveMessageByDefault":"false"});
        assert!(hide_membership(&c, false));
        assert!(!membership("system_displayname_change"));
        assert!(!grouped(Some(&p), &post(4), false));
        assert!(grouped(Some(&post(1)), &post(2), false));
        assert!(!grouped(Some(&post(1)), &post(2), true));
        assert!(!grouped(Some(&post(1)), &post(64), false));
    }
    #[test]
    fn contrast_in_both_palettes() {
        fn lum(c: Color32) -> f32 {
            let linear = |x: u8| {
                let s = f32::from(x) / 255.;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
        }
        let check = |a, b| {
            let (x, y) = (lum(a), lum(b));
            let ratio = (x.max(y) + 0.05) / (x.min(y) + 0.05);
            assert!(ratio >= 4.5, "{a:?} {b:?} {ratio}")
        };
        for light in [false, true] {
            IS_LIGHT.set(light);
            let received = if light {
                surface_color()
            } else {
                Color32::from_rgb(34, 46, 63)
            };
            for fg in [txt_color(), dim_color(), acc_color()] {
                for bg in [surface_color(), bg_color(), received, field_color()] {
                    check(fg, bg)
                }
            }
            for fg in [txt_color(), acc_color()] {
                check(fg, outgoing());
                check(fg, selected_color());
            }
            for i in 0..60 {
                check(author_color(&i.to_string()), received);
            }
        }
        IS_LIGHT.set(false)
    }
    #[test]
    fn post_selection_survives_right_click() {
        let ctx = Context::default();
        let app = App::new(&ctx, false);
        selection_scenario(&ctx, &app.state.chat, "Раз два три", 7, 4, "два", false);
    }
    #[test]
    fn post_selection_multiline_and_double_click() {
        let ctx = Context::default();
        let app = App::new(&ctx, false);
        selection_scenario(
            &ctx,
            &app.state.chat,
            "Это текст\nещё один",
            4,
            13,
            "текст\nещё",
            false,
        );
        let ctx = Context::default();
        let app = App::new(&ctx, false);
        selection_scenario(&ctx, &app.state.chat, "Раз два три", 5, 5, "два", true);
    }
    fn selection_scenario(
        ctx: &Context,
        chat: &Chat,
        text: &str,
        origin: usize,
        tip: usize,
        want: &str,
        double: bool,
    ) {
        let post = post(5);
        let mut start = Pos2::ZERO;
        let mut end = Pos2::ZERO;
        let mut click = Pos2::ZERO;
        let mut copy_at = Pos2::ZERO;
        for i in 0..13 {
            let pos = match i {
                1 | 2 => end,
                3 | 4 => start,
                10.. => copy_at,
                _ => click,
            };
            let mut events = vec![Event::PointerMoved(pos)];
            if matches!(i, 2 | 4 | 6 | 7 | 11 | 12) || double && matches!(i, 1 | 3) {
                events.push(Event::PointerButton {
                    pos,
                    button: if matches!(i, 6 | 7) {
                        PointerButton::Secondary
                    } else {
                        PointerButton::Primary
                    },
                    pressed: if double {
                        matches!(i, 1 | 3 | 6 | 11)
                    } else {
                        matches!(i, 2 | 6 | 11)
                    },
                    modifiers: Modifiers::NONE,
                });
            }
            if matches!(i, 5 | 8) {
                events.push(Event::Copy);
            }
            let out = ctx.run(
                RawInput {
                    time: Some(i as f64 * 0.08),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let galley =
                            ui.painter()
                                .layout_no_wrap(text.into(), font(16.), txt_color());
                        let label = Label::new(galley.clone())
                            .selectable(true)
                            .sense(Sense::click_and_drag());
                        let r = message_label(ui, label, "test", chat, &post);
                        let point = |index| {
                            r.rect.min
                                + galley
                                    .pos_from_cursor(egui::text::CCursor::new(index))
                                    .center()
                                    .to_vec2()
                        };
                        start = point(tip);
                        end = point(origin);
                        click = point(5);
                        r.context_menu(|ui| {
                            ui.set_width(226.);
                            assert!(
                                copy_fragment(ui, post_key("other", chat, &post), Lang(false))
                                    .is_none()
                            );
                            if let Some(row) =
                                copy_fragment(ui, post_key("test", chat, &post), Lang(false))
                            {
                                copy_at = row.rect.center();
                            }
                        });
                    });
                },
            );
            if matches!(i, 5..=9) {
                let fill = ctx.style().visuals.selection.bg_fill;
                assert!(out.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text()==text &&
                    t.galley.rows.iter().any(|row|row.visuals.mesh.vertices.iter().any(|v|v.color==fill)))),"missing highlight at frame {i}");
            }
            if matches!(i, 5 | 8 | 12) {
                let copied = out.platform_output.commands.iter().find_map(|op| {
                    if let OutputCommand::CopyText(v) = op {
                        Some(v.as_str())
                    } else {
                        None
                    }
                });
                assert_eq!(copied, Some(want), "frame {i}");
            }
        }
        assert!(selected_fragment(ctx, post_key("test", chat, &post)).is_none());
    }
    #[test]
    fn code_strip_copy_preserves_source() {
        let ctx = Context::default();
        let _app = App::new(&ctx, false);
        let b = rich::render("Описание\n```rust\nlet x = 1;\n```", 232.);
        let pos = pos2(230., 30.);
        for i in 0..4 {
            let events = if i == 1 || i == 2 {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: i == 1,
                        modifiers: Modifiers::NONE,
                    },
                ]
            } else {
                vec![]
            };
            let out = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        code_bar(
                            ui,
                            place(20., 20., 232., CODE_BAR),
                            Id::new("code-bar"),
                            &b,
                            Lang(false),
                        );
                    });
                },
            );
            assert_eq!(
                out.platform_output
                    .commands
                    .iter()
                    .filter(|v| matches!(v,OutputCommand::CopyText(t) if t=="let x = 1;\n"))
                    .count(),
                usize::from(i == 2)
            );
            if i == 3 {
                assert!(
                    out.shapes.iter().any(
                        |s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Скопировано")
                    )
                );
            }
        }
    }
    #[test]
    fn history_prefetch_uses_viewport_without_wheel_or_retry_loop() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let local = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        app.state.api = Some(
            matterflow::api::Api::new(&format!("http://{}", local.local_addr().unwrap())).unwrap(),
        );
        let c = &mut app.state.chat;
        c.current = "a".repeat(26);
        c.me.id = "me".into();
        c.feed.page((1..80).map(post).collect());
        c.feed.before = Some("p".repeat(26));
        let draw = |app: &mut App| {
            let raw = RawInput {
                screen_rect: Some(place(0., 0., 720., 410.)),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| app.feed(ui));
            });
        };
        app.state.chat.just_opened = true;
        draw(&mut app);
        assert!(!app.state.running("page"));
        app.state.chat.anchor = Some(("p1".into(), 0.));
        app.state.chat.history_failed = true;
        draw(&mut app);
        assert!(!app.state.running("page"));
        app.state.chat.history_failed = false;
        app.state.chat.feed.before = None;
        draw(&mut app);
        assert!(!app.state.running("page"));
        app.state.chat.feed.before = Some("p".repeat(26));
        draw(&mut app);
        assert!(app.state.running("page"));
        assert!(app.state.chat.loading);
    }
    #[test]
    fn exact_wrap_same_stamp_media_and_anchor_after_prepending() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let c = &mut app.state.chat;
        c.current = "a".into();
        c.me.id = "me".into();
        c.feed.page((1..80).map(post).collect());
        let draw = |app: &mut App, w: f32, dpi: f32| {
            ctx.set_pixels_per_point(dpi);
            let raw = RawInput {
                screen_rect: Some(place(0., 0., w, 350.)),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| app.feed(ui));
            });
        };
        for dpi in [1., 1.25, 1.5, 2.] {
            app.state.chat.anchor = Some(("p39".to_owned(), 4.));
            for _ in 0..3 {
                draw(&mut app, 720., dpi);
            }
            let (id, delta) = app.state.chat.last_visible.clone().unwrap();
            assert_eq!(id, "p39");
            assert!((delta - 4.).abs() <= 1.);
            assert!(
                app.layout
                    .rows
                    .windows(2)
                    .all(|p| p[0].y + p[0].h == p[1].y)
            );
        }
        let h = app.layout.height;
        let mut p = post(2);
        p.message = "https://example.invalid/".to_owned() + &"x".repeat(780);
        app.state.chat.feed.upsert(p.clone());
        app.state.chat.feed.upsert(post(-3));
        app.state.chat.feed.upsert(post(80));
        draw(&mut app, 720., 2.);
        assert!(app.layout.height > h + 110.);
        assert_eq!(app.state.chat.last_visible.as_ref().unwrap().0, "p39");
        let before = app.layout.height;
        p.metadata = Some(Metadata {
            files: Some(vec![FileInfo {
                id: "test".into(),
                name: "a.png".into(),
                width: 300,
                height: 600,
                mime_type: "image/png".into(),
                ..Default::default()
            }]),
            ..Default::default()
        });
        app.state.chat.feed.upsert(p);
        draw(&mut app, 720., 2.);
        assert!(app.layout.height > before + 120.);
        app.dock.cfg.text_size = 20;
        draw(&mut app, 512., 2.);
        assert_eq!(app.state.chat.last_visible.as_ref().unwrap().0, "p39");
        for row in &app.layout.rows {
            assert!(
                row.text_size.x <= row.cap + 2.,
                "{} {}",
                row.text_size.x,
                row.cap
            );
        }
    }
    #[test]
    fn child_ids_survive_virtualization() {
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut ids = Vec::new();
                for first in [0, 4] {
                    for i in first..6 {
                        let mut row = ui.new_child(UiBuilder::new().id(("feed", "a", i)));
                        let r = row.button("…");
                        if i == 5 {
                            ids.push(r.id)
                        }
                    }
                }
                assert_eq!(ids[0], ids[1]);
            });
        });
    }

    #[test]
    fn intrinsic_media_and_reactions_ignore_bubble_width() {
        let tiny = FileInfo {
            width: 26,
            height: 16,
            mime_type: "image/png".into(),
            ..Default::default()
        };
        assert_eq!(preview(&tiny), vec2(118., 84.));
        let mut large = tiny.clone();
        large.width = 2400;
        large.height = 1200;
        assert_eq!(preview(&large), vec2(428., 214.));
        for cap in [95., 230., 600.] {
            let album = media_size(&[tiny.clone(), large.clone(), large.clone()], cap);
            assert!(album.x <= cap);
        }
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        let mut p = post(1);
        p.message = "Я".into();
        app.state.chat.current = "a".into();
        app.state.chat.feed.upsert(p.clone());
        let draw = |app: &mut App| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(place(0., 0., 365., 590.)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| app.feed(ui));
                },
            );
        };
        draw(&mut app);
        let small = &app.layout.rows[0];
        let w = small.base_width;
        assert!(w < 80.);
        let h = small.inner_h;
        let list = (0..1350)
            .map(|i| Reaction {
                user_id: i.to_string(),
                post_id: p.id.clone(),
                emoji_name: i.min(25).to_string(),
            })
            .collect();
        p.metadata = Some(Metadata {
            reactions: Some(list),
            ..Default::default()
        });
        p.reply_count = 7;
        app.state.chat.feed.upsert(p.clone());
        draw(&mut app);
        let row = &app.layout.rows[0];
        assert_eq!(row.inner_h, h);
        assert_eq!(row.base_width, w);
        assert_eq!(row.footer_h, 58.);
        let parts = chips(&p, row.cap);
        assert_eq!(parts.len(), 26);
        assert!(parts.iter().all(|(_, _, r)| r.right() <= row.cap));
        assert!(
            parts
                .iter()
                .any(|(_, v, r)| v.len() > 1000 && r.width() > 64.)
        );
    }
    #[test]
    fn replies_never_cover_root_or_editor() {
        for (width, height, dpi, light, inbox) in [
            (1270., 730., 1., true, false),
            (1440., 780., 1.25, false, false),
            (840., 560., 1.5, true, true),
            (730., 488., 2., false, true),
            (680., 520., 1.75, true, false),
            (1520., 900., 2., false, true),
        ] {
            let ctx = Context::default();
            let mut app = App::new(&ctx, false);
            app.light = light;
            palette(&ctx, light);
            app.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
            let c = &mut app.state.chat;
            c.me.id = "self".into();
            c.current = "a".into();
            c.channels.push(Channel {
                id: "a".into(),
                kind: "O".into(),
                display_name: "Проект".into(),
                ..Default::default()
            });
            c.extra.crt = true;
            c.panel = Panel::Thread("p1".into());
            if inbox {
                c.desk.page = Shelf::Discussion;
            }
            let mut root = post(1);
            root.message = "Новая тема ".repeat(24);
            root.reply_count = 40;
            c.results.push(root.clone());
            c.feed.upsert(root);
            for n in 2..=41 {
                let mut p = post(n);
                p.root_id = "p1".into();
                p.message = format!("Ответ-{n} {}", "несколько слов ".repeat(4));
                c.results.push(p);
            }
            for i in 0..10 {
                if i == 4 {
                    app.state.chat.thread_ui.search = true;
                }
                if i == 7 {
                    app.state.chat.thread_ui.full_root = true;
                }
                let mut raw = RawInput {
                    screen_rect: Some(place(0., 0., width, height)),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                let out = ctx.run(raw, |ctx| app.workspace(ctx));
                let get = |key| ctx.data(|d| d.get_temp::<Rect>(Id::new(key))).unwrap();
                let bounds = get("qa_replies_bounds");
                let feed = get("qa_replies_scroll");
                let edit = get("qa_reply");
                assert!(
                    feed.top() >= bounds.top() - 1.
                        && feed.bottom() <= bounds.bottom() + 1.
                        && feed.bottom() <= edit.top() + 1.,
                    "width {width} dpi {dpi} pass {i} bounds {bounds:?} scroll {feed:?} edit {edit:?}"
                );
                if i >= 2 {
                    assert!(
                        feed.height() >= 48.
                            && edit.bottom() <= height
                            && edit.right() <= width + 1.,
                        "{width} {height} {i} {feed:?} {edit:?}"
                    );
                    for s in &out.shapes {
                        if let Shape::Text(t) = &s.shape
                            && t.galley.text().contains("Ответ-")
                        {
                            assert!(
                                s.clip_rect.top() >= bounds.top() - 0.5
                                    && s.clip_rect.bottom() <= bounds.bottom() + 0.5
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn independent_thread_scroll_and_same_timestamp_updates() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        app.state.chat.current = "a".into();
        app.state.chat.panel = Panel::Thread("p1".into());
        app.state.chat.results = vec![post(1), post(2)];
        app.state.chat.last_visible = Some(("main".into(), 9.));
        app.state.chat.go_end = true;
        let draw = |app: &mut App| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| app.feed_view(ui, true));
            });
        };
        draw(&mut app);
        let old = app.thread_layout.height;
        app.state.chat.results[1].message = "Текст ".repeat(250);
        draw(&mut app);
        assert!(app.thread_layout.height > old);
        assert!(app.state.chat.go_end);
        assert_eq!(app.state.chat.last_visible, Some(("main".into(), 9.)));
    }
}
