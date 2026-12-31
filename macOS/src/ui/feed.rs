use super::chats::{avatar, stamp};
use super::*;
use crate::controller::Chat;
use crate::controller::quote;
use std::collections::BTreeMap;
use crate::controller::receipts::Mark;

fn sidebar_ink(read:bool) -> Color32 {
    match (IS_LIGHT.get(),read) {
        (false,true)=>Color32::from_rgb(111,227,255),
        (false,false)=>Color32::from_rgb(218,229,246),
        (true,true)=>Color32::from_rgb(0,83,166),
        (true,false)=>Color32::from_rgb(62,80,103),
    }
}
/// Shared receipt glyph for message metadata and the conversation list.
pub(super) fn checks(ui:&Ui,at:Pos2,value:&Mark,small:bool) {
    let read=*value!=Mark::Sent;
    let color=if graphite::active(){if read{acc_color()}else{dim_color()}}else if small {sidebar_ink(read)} else if !read {dim_color()} else if IS_LIGHT.get() {
        Color32::from_rgb(14,111,200)
    } else { Color32::from_rgb(110,200,255) };
    let stroke=Stroke::new(if small{1.9_f32}else{1.45},color);
    let start=at-vec2(if read {7.5} else {5.},0.);
    let tick=|p:Pos2|ui.painter().add(Shape::line(vec![p,p+vec2(3.,3.),p+vec2(9.5,-4.)],stroke));
    tick(start);
    if read {tick(start+vec2(5.,0.));}
}
pub(super) fn receipt_tip(response: Response, text: String) {
    if !Tooltip::should_show_tooltip(&response, false) { return; }
    let rgb = Color32::from_rgb;
    let (fg, bg, edge) = if IS_LIGHT.get() {
        (rgb(19, 39, 62), Color32::WHITE, rgb(196, 209, 224))
    } else if graphite::active() {
        (rgb(248, 249, 252), rgb(32, 33, 37), rgb(79, 81, 88))
    } else {
        (rgb(247, 250, 255), rgb(17, 29, 45), rgb(62, 84, 108))
    };
    let frame = Frame::popup(&response.ctx.style())
        .fill(bg).stroke(Stroke::new(1_f32, edge))
        .inner_margin(Margin::symmetric(9, 5)).corner_radius(8)
        .shadow(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0,
            color: Color32::from_black_alpha(if IS_LIGHT.get() { 24 } else { 42 }) });
    let mut tip = Tooltip::for_enabled(&response);
    tip.popup = tip.popup.frame(frame).align(egui::emath::RectAlign::BOTTOM).gap(3.);
    tip.show(|ui| ui.label(RichText::new(text).font(font(14.)).color(fg)));
}
pub(super) fn receipt_hint(value:&Mark,l:Lang,direct:bool)->String {
    match value {
        Mark::Sent=>l.t("Отправлено · нет подтверждения прочтения","Sent · no read confirmation").into(),
        Mark::Peer(e)=>e.tooltip(!l.0).into(),
        Mark::Read=>l.t("Прочитано","Read").into(),
        Mark::Readers(_) if direct=>l.t("Прочитано","Read").into(),
        Mark::Readers(n)=>format!("{} · {n}",l.t("Прочитали","Read by")),
    }
}
#[derive(Default, PartialEq)]
struct LayoutKey {
    generation: u64,
    limited: bool,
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
    graphite: Option<u8>,
    history_retry: bool,
    marker_start: i64,
    bounded_end: bool,
    english: bool,
    hide: bool,
    hide_events: bool,
    unread: i64,
    dense: bool,
}
#[derive(Default)]
pub(super) struct LayoutCache {
    lane: Option<Id>,
    travel: travel::Travel,
    room_change: travel::RoomChange,
    buttons: [travel::ButtonSlot; 3],
    key: LayoutKey,
    rows: Vec<Row>,
    pending_wrap: bool,
    wrap_visible: bool,
    selection:Option<Span>,
    deletions: Vec<RemovedRow>,
    height: f32,
    bottom: bool,
    viewport:f32,
    resize_anchor: Option<(String, f32)>,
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
    single_line: bool,
    technical: bool,
    meeting: bool,
    meta_width: f32,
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
pub(super) const MIN_LANE_HISTORY: f32 = 54.;

fn lane_x(left: f32, right: f32, w: f32, own: bool, pulse: f32) -> f32 {
    if own { right - w - pulse * 8. } else { left + GUTTER + pulse * 8. }
}
struct RemovedRow {
    natural: f32,
    y: f32, h: f32, w: f32, split: bool, header: bool, own: bool, id: String, at: i64,
}
impl LayoutCache {
    #[cfg(test)] pub(super) fn split_position(&self)->(f32,bool){(self.travel.offset,self.bottom)}
    fn push_removed(&mut self, ui: &Ui, c: &Chat, key: &LayoutKey, usable: f32, id: &str, at: i64) {
        let author = c.removals.find(id).map_or("", |r| r.author.as_str());
        let own = !key.classic && !author.is_empty() && author == c.me.id;
        let header = !author.is_empty() && (key.classic || !own && !key.direct);
        let caption = Lang(key.english).t("Сообщение удалено", "Message deleted");
        let text_width = ui.painter().layout_no_wrap(caption.into(), font(13.), dim_color()).size().x;
        let time_width = ui.painter().layout_no_wrap(stamp(at,false), font(12.), dim_color()).size().x;
        let natural = (PAD * 2. + 21. + text_width + 12. + time_width).ceil();
        let limit = (usable - if own { 0. } else { GUTTER }).max(1.);
        let split = natural > limit;
        let w = natural.min(limit);
        let h = 32. + if header { 18. } else { 0. } + if split { 16. } else { 0. };
        self.deletions.push(RemovedRow{ natural, y:self.height+2., h, w, split, header, own, id:id.into(), at });
        self.height += h + 5.;
    }
}
fn bubble_cap(usable: f32, own: bool, technical: bool, classic: bool) -> f32 {
    let rails = if own && !classic { 0. } else { GUTTER };
    let limit = if classic {
        usable
    } else if technical {
        (usable * 0.96).min(1180.)
    } else {
        (usable * 0.79).min(780.)
    };
    (usable - rails - MENU - 2. * PAD)
        .min(limit)
        .floor()
        .max(28.)
}

impl Row {
    fn measure(&mut self, ui: &Ui, p: &Post, cap: f32, key: &LayoutKey, thread: bool) {
        self.body.job.wrap.max_width = cap;
        if self.cap != cap
            && !self.body.job.text.is_empty()
            && (!self.single_line || self.text_size.x + 1. > cap)
        {
            let g = ui.fonts_mut(|f| f.layout_job(self.body.job.clone()));
            self.text_size = g.size().ceil();
            self.last_line = g.rows.last().map_or(0., |r| r.rect().right().ceil());
            self.single_line = g.rows.len() == 1;
        }
        self.cap = cap;
        let files = p.files();
        let media = media_size(files, cap);
        self.files_h = if files.is_empty() { 0. } else { media.y + 8. };
        self.bare = self.quote.is_none()
            && !key.classic
            && !files.is_empty()
            && files.iter().all(FileInfo::picture)
            && self.text_size.y == 0.;
        let mw = self.meta_width;
        self.inline = files.is_empty() && self.text_size.y > 0. && self.last_line + mw + 10. <= cap;
        self.base_width = self
            .text_size
            .x
            .max(if self.meeting { 256. } else { 0. })
            .max(media.x)
            .max(if self.body.code.is_empty() { 0. } else { 184. })
            .max(if self.quote.is_some() { 262. } else { 0. })
            .max(if self.inline {
                self.last_line + 10. + mw
            } else {
                mw
            })
            .min(cap);
        self.footer_h = foot_height(p, cap, thread || key.inline_dm);
        self.inner_h = if self.system {
            26.
        } else {
            (if self.header { 20. } else { 0. })
                + self.text_size.y
                + if self.meeting { ktalk::HEIGHT } else { 0. }
                + if self.body.code.is_empty() {
                    0.
                } else {
                    CODE_BAR
                }
                + if self.quote.is_some() { 54. } else { 0. }
                + self.files_h
                + if self.inline { 0. } else { 16. }
                + if key.classic || self.bare { 6. } else { 14. }
        };
        let gap = if self.group {
            3.
        } else if key.dense || key.classic {
            6.
        } else {
            10.
        };
        self.h = self.inner_h
            + self.footer_h
            + gap
            + if self.day.is_some() { DATE } else { 0. }
            + if self.unread { UNREAD } else { 0. };
    }
}

impl LayoutCache {
    // When just the width changes, reuse parsed Markdown, signatures, dates and
    // metadata. Keep the viewport exact and amortize off-screen wrapping.
    fn reflow(
        &mut self,
        ui: &Ui,
        posts: &[Post],
        width: f32,
        thread: bool,
        anchor: Option<usize>,
        force: bool,
    ) {
        let usable = width - 2. * margin(width);
        let height = ui.available_height().max(self.viewport);
        // Even a grouped system event takes at least 26 points.
        let scroll = ui.input(|i| i.smooth_scroll_delta.y.abs().max(i.raw_scroll_delta.y.abs()));
        let pad = ((height + scroll) / 26.).ceil() as usize + 8;
        let pivot = anchor.unwrap_or(self.rows.len());
        let visible = pivot.saturating_sub(pad)..=pivot.saturating_add(pad);
        let start = std::time::Instant::now();
        let mut pending = false;
        let mut y = if self.key.history_retry || self.key.limited {
            46.
        } else {
            8.
        };
        let mut removed = self.deletions.iter_mut().peekable();
        for (index, row) in self.rows.iter_mut().enumerate() {
            while let Some(del) = removed.next_if(|r| r.y < row.y) {
                y = del.reflow(y, usable);
            }
            row.y = y;
            let cap = bubble_cap(usable, row.own, row.technical, self.key.classic);
            if row.cap != cap {
                if force || visible.contains(&index) || start.elapsed() < Duration::from_millis(2) {
                    row.measure(ui, &posts[row.index], cap, &self.key, thread);
                } else {
                    pending = true;
                }
            }
            y += row.h;
        }
        for del in removed {
            y = del.reflow(y, usable);
        }
        self.height = y;
        self.pending_wrap = pending;
        if pending {
            ui.ctx().request_repaint();
        }
    }
}

impl RemovedRow {
    fn reflow(&mut self, y: f32, usable: f32) -> f32 {
        let limit = (usable - if self.own { 0. } else { GUTTER }).max(1.);
        self.y = y + 2.;
        self.split = self.natural > limit;
        self.w = self.natural.min(limit);
        self.h = 32. + if self.header { 18. } else { 0. } + if self.split { 16. } else { 0. };
        y + self.h + 5.
    }
}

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
pub(super) fn incoming()->Color32{
    if graphite::active(){graphite::rgb(0x272728)}
    else if IS_LIGHT.get(){surface_color()}
    else {Color32::from_rgb(34,46,63)}
}
pub(super) fn outgoing() -> Color32 {
    if let Some(i)=graphite::current(){return graphite::tinted(i,true)}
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
            | "system_join_team" | "system_leave_team"
            | "system_add_to_channel" | "system_remove_from_channel" | "system_add_guest_to_chan"
            | "system_add_to_team" | "system_remove_from_team"
            | "system_team_abac_addition" | "system_team_abac_removal"
    )
}
// A membership event can be posted by an administrator on someone else's behalf.
fn event_profile(p:&Post)->Option<Action>{
    if p.delete_at!=0 || !membership(&p.kind) || p.kind=="system_join_leave" {return None}
    let (id,login)=p.event_target().unwrap_or((&p.user_id,p.props["username"].as_str().unwrap_or_default()));
    if !id.is_empty() && id.bytes().all(|b|b.is_ascii_alphanumeric()) {
        return Some(Action::Profile(id.into()));
    }
    let login=login.trim().trim_start_matches('@');
    (!login.is_empty() && login.len()<=64 &&
        login.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)))
        .then(||Action::Mention(login.into(),false))
}
// The server default governs the web client. MatterFlow has its own explicit
// visibility setting and never changes the account's server preferences.
pub(super) fn event_text(p: &Post, c: &Chat, l: Lang) -> String {
    if p.delete_at != 0 { return l.t("Сообщение удалено","Message deleted").into() }
    if !p.system_notice() || l.0 && !p.message.trim().is_empty() {return p.message.clone()}
    let t = |a,b|l.t(a,b);
    let name = |id:&str,login:&str| {
        let login = login.trim().trim_start_matches('@');
        c.users.get(id).map(User::title).filter(|n|!n.trim().is_empty())
            .or_else(|| (!login.is_empty()).then(||format!("@{login}")))
    };
    let fallback = |label:&str| if p.message.trim().is_empty(){label.to_owned()}else{p.message.clone()};
    let actor = |action:&str| name(&p.user_id,p.props["username"].as_str().unwrap_or_default())
        .map_or_else(||fallback(t("Изменился состав участников","Membership changed")),|n|format!("{n} {action}"));
    let member = |action:&str| p.event_target().and_then(|(id,login)| name(id,login))
        .map_or_else(||fallback(action),|n|format!("{action} · {n}"));
    let change = |key:&str,label:&str| match p.props[key].as_str().map(str::trim) {
        Some("") => label.into(),
        Some(value) => format!("{label} «{value}»"),
        None => fallback(label),
    };
    match p.kind.as_str() {
        "system_join_channel" => actor(t("теперь в канале","joined the channel")),
        "system_guest_join_channel" => actor(t("теперь в канале как гость","joined as a guest")),
        "system_leave_channel" => actor(t("покинул канал","left the channel")),
        "system_join_team" => actor(t("теперь в команде","joined the team")),
        "system_leave_team" => actor(t("покинул команду","left the team")),
        "system_add_to_channel" => member(t("Новый участник канала","New channel member")),
        "system_add_guest_to_chan" => member(t("Новый гость канала","New guest")),
        "system_remove_from_channel" => member(t("Из канала удалили участника","Member removed from channel")),
        "system_add_to_team" | "system_team_abac_addition" => member(t("Новый участник команды","New team member")),
        "system_remove_from_team" | "system_team_abac_removal" => member(t("Из команды удалили участника","Member removed from team")),
        "system_displayname_change" => change("new_displayname",t("Новое название канала","New channel name")),
        "system_header_change" => change("new_header",t("Обновлён заголовок канала","Channel header updated")),
        "system_purpose_change" => change("new_purpose",t("Изменено назначение канала","Channel purpose updated")),
        "system_channel_deleted" => t("Канал архивирован","Channel archived").into(),
        "system_channel_restored" => t("Канал восстановлен","Channel restored").into(),
        "system_gm_to_channel" => t("Групповой чат преобразован в канал","Group converted to a channel").into(),
        "system_autotranslation" => match p.props["enabled"].as_bool().or_else(||p.props["enabled"].as_str()?.parse().ok()) {
            Some(true)=>t("Автоперевод включён","Auto-translation enabled").into(),
            Some(false)=>t("Автоперевод отключён","Auto-translation disabled").into(),
            None=>fallback(t("Настройки автоперевода изменены","Auto-translation changed")),
        },
        _ => fallback(t("Системное событие","System event")),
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
    m: &mut media::Media,
    chat: &Chat,
    base: &str,
    p: &Post,
    l: Lang,
    cfg: &services::Prefs,
    action: &mut Option<Action>,
) -> rich::Body {
    if matterflow::api::ktalk::card(p) {
        ktalk::card(ui,p,l);
        return rich::render("",ui.available_width());
    }
    let quoted = quote::display(chat, base, p, cfg.link_cards);
    if let Some(target) = quoted.map(|(id, _)| id).or_else(|| quote::reminder_post(p)) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
        if quote_card(ui, m, chat, base, target, l, r, false).0 {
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
        text = if p.incomplete_files(){ "📎".to_owned() }else{ p.kind.clone() }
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
        self.update_lane(ui,s,width,l,light,cfg,root,false)
    }
    fn update_lane(&mut self,ui:&Ui,s:&Controller,width:f32,l:Lang,light:bool,cfg:&services::Prefs,root:Option<&str>,side:bool)->bool{
        let c = &s.chat;
        let (channel,timeline)=if side {(&c.split.id,&c.extra.cache[&c.split.id])}else{(&c.current,&c.feed)};
        let posts = if root.is_some() {
            &c.results
        } else {
            &timeline.posts
        };
        let key = LayoutKey {
            generation: timeline.generation(),
            limited: root.is_some() && c.thread_ui.limited,
            channel: root.unwrap_or(channel).into(),
            epoch: if side { c.split.token } else { c.epoch },
            version: if root.is_some() {
                thread_version(posts).wrapping_add(timeline.version.rotate_left(32))
            } else {
                timeline.version
            },
            width: width.to_bits(),
            scale: ui.ctx().pixels_per_point().to_bits(),
            // A paged window must not expose older, unrelated tombstones.
            // Its cursor can itself refer to a removed post.
            marker_start: if root.is_some() {
                if c.extra.more_thread || c.thread_ui.limited {
                    posts.iter().find(|p| Some(p.id.as_str()) != root)
                        .map_or(i64::MAX, |p| p.create_at)
                } else {
                    0
                }
            } else if let Some(cursor) = &timeline.before {
                let first = posts.first().map_or(i64::MAX, |p| p.create_at);
                c.removals.find(cursor).filter(|p| p.channel_id == *channel && p.create_at > 0)
                    .map_or(first, |p| first.min(p.create_at))
            } else {
                0
            },
            bounded_end: if root.is_some() {
                c.thread_ui.after
            } else {
                if side {timeline.newer.is_some()} else {c.extra.context}
            },
            history_retry: if root.is_some() {
                c.thread_ui.failed
            } else {
                !side && c.history_failed && timeline.before.is_some()
            },
            english: l.0,
            light,
            graphite:graphite::current(),
            text: cfg.text_size,
            classic: cfg.classic,
            direct: c.channels.iter().find(|ch|ch.id==*channel).is_some_and(|ch| ch.kind == "D"),
            link_cards: cfg.link_cards,
            inline_dm: root.is_none() && c.inline(channel),
            scope: Id::new((&c.dm_scope, &c.team, c.teams.len())).value(),
            hide: cfg.hide_joins,
            hide_events: cfg.hide_events,
            unread: if side {0} else if root.is_some() { c.thread_ui.edge } else { c.extra.unread },
            dense: cfg.compact_rows,
        };
        let width_changed = self.key.width != key.width;
        self.key.width = key.width;
        if key == self.key && self.rows.last().is_none_or(|r| r.index < posts.len()) {
            if !width_changed && !self.pending_wrap {
                return false;
            }
            let point = if side || root.is_some() { &self.anchor } else { &c.last_visible };
            let anchor = point.as_ref().and_then(|(id,_)| self.rows.iter().position(|r| r.signature.0 == *id));
            let force = std::mem::take(&mut self.wrap_visible) || self.travel.active() || c.extra.jump.is_some() || c.thread_ui.jump.is_some()
                || c.anchor.is_some() || c.thread_ui.resume.is_some()
                || c.go_end || c.split.tail || (!self.bottom && anchor.is_none())
                || ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { pressed:true, .. })));
            self.reflow(ui, posts, width, root.is_some(), if self.bottom { None } else { anchor }, force);
            return true;
        }
        self.pending_wrap = false;
        self.wrap_visible = false;
        let mut old = if self.key.channel == key.channel
            && self.key.epoch == key.epoch
            && self.key.light == key.light
            && self.key.graphite == key.graphite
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
        let upper = if key.bounded_end {
            posts.last().map_or(0, |p| p.create_at)
        } else {
            i64::MAX
        };
        let mut removed = timeline.positions(root, key.inline_dm)
            .filter(|(at, _)| *at >= key.marker_start && *at <= upper)
            .collect::<Vec<_>>();
        removed.sort_unstable();
        let mut markers = removed.into_iter().peekable();
        self.height = if key.history_retry || key.limited {
            46.
        } else {
            8.
        };
        let mut prev = None;
        let mut day = String::new();
        let mut waiting = key.unread > 0;
        let usable = width - 2. * margin(width);
        let classic = key.classic;
        // A newly opened long timeline starts at the tail. Use the same
        // incremental wrapping as resize, but never estimate a saved position,
        // unread boundary, thread or jump target.
        let cold_tail = posts.len() > 300 && root.is_none() && key.unread == 0
            && (self.key.channel != key.channel || self.key.epoch != key.epoch)
            && !self.travel.active()
            && (side || (c.anchor.is_none() && c.extra.jump.is_none() && !c.extra.context));
        for (index, p) in posts.iter().enumerate() {
            let system = p.system_notice() && p.kind != "system_auto_responder"
                && p.files().is_empty()
                && p.reactions().is_empty()
                && actions(p).next().is_none()
                && p.reply_count == 0;
            if root == Some(&p.id) || system && (key.hide_events || key.hide && membership(&p.kind)) {
                prev = None;
                continue;
            }
            while let Some((at,pid))=markers.next_if(|pos| *pos <= (p.create_at,p.id.as_str())) {
                self.push_removed(ui, c, &key, usable, pid, at);
                prev = None;
            }
            let date = stamp(p.create_at, true);
            let new_day = date != day;
            day = date;

            let own = p.user_id == c.me.id;
            let unread = waiting && p.delete_at==0 && p.create_at > key.unread && !own && !system;
            if unread {
                waiting = false;
            }
            let group = grouped(prev, p, new_day || unread);
            let header =
                !group && (classic || !own && !key.direct || p.props["from_webhook"] == "true");
            let meeting=matterflow::api::ktalk::card(p);
            let technical = meeting || p.message.len() > 450
                || p.message.contains("```")
                || p.message.contains('|')
                || p.message.lines().count() > 4
                || !p.files().is_empty()
                || integrations(p).next().is_some();
            let cap = bubble_cap(usable, own, technical, classic);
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
            let cached = old.remove(&signature)
                .filter(|r| r.system == system && r.meeting == meeting);
            let (body, text_size, last_line, single_line, measured_cap) = match cached {
                Some(row) if self.key.scale == key.scale =>
                    (row.body, row.text_size, row.last_line, row.single_line, row.cap),
                _ => {
                    let parsed = if system || meeting {
                        rich::render("", cap)
                    } else {
                        body(p, quoted, cap).scaled(key.text)
                    };
                    (parsed, Vec2::ZERO, 0., false, 0.)
                }
            };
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
            let mut row = Row {
                index,
                signature,
                y: self.height,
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
                single_line,
                technical,
                meeting,
                meta_width: mw,
                time,
                cap: measured_cap,
                h: 0.,
                footer_h: 0.,
                bare: false,
                files_h: 0.,
                base_width: 0.,
                inner_h: 0.,
                inline: false,
            };
            if cold_tail && !row.body.job.text.is_empty() {
                // A zero cap marks an unmeasured row. The visible range is
                // measured synchronously below before painting or read tracking.
                row.h = 48.;
            } else {
                row.measure(ui, p, cap, &key, root.is_some());
            }
            self.height += row.h;
            self.rows.push(row);
            prev = Some(p);
        }
        for (at,pid) in markers {
            self.push_removed(ui, c, &key, usable, pid, at);
        }
        // The typing gutter depends on the viewport, unlike the cached rows.
        self.key = key;
        if cold_tail {
            self.reflow(ui, posts, width, false, None, false);
        }
        true
    }
}
pub(super) fn quote_card(
    ui: &Ui,
    m: &mut media::Media,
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
    let (author, summary, active) = if c.removals.contains(target){(t("Сообщение удалено","Message deleted").into(),String::new(),false)}else{match c.quotes.lookup(target) {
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
    }};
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
    let compact = r.height() < 42.;
    if compact && !summary.is_empty() {
        nav::preview_line(
            ui, m, c,
            r.left_center() + vec2(12., 0.),
            &format!("{author} · {}", nav::snippet(&summary)),
            font(13.),
            acc_color(),
            area.width() - 18.,
        );
    } else {
        truncated(
            ui,
            pos2(r.left() + 12., if summary.is_empty() { r.center().y } else { r.top() + 14. }),
            &author,
            semibold(13.),
            acc_color(),
            area.width() - 18.,
        );
    }
    if !compact && !summary.is_empty() {
        nav::preview_line(
            ui, m, c,
            r.left_top() + vec2(12., 33.),
            &nav::snippet(&summary),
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
    Portrait(String),
    Remind(String, Option<i64>),
    Tracked(String, String),
    Members,
    AddPeople,
    ReloadMembers,
    Pins,
    Open(String),
    Download(FileInfo),
    DragFiles(Vec<FileInfo>,Context),
    Reveal(String),
    Thread(String),
    Edit(String, String),
    Delete(String),
    Forward(String),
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
        Action::Portrait(user) => {
            if matches!(&s.chat.panel,Panel::Profile(id) if *id==user){
                s.chat.extra.viewer_lane=None;
                s.chat.extra.viewer_thread=false;
                s.chat.extra.viewer=Some((Vec::new(),0,1.));
            }
        }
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
        Action::ReloadMembers => s.members(false),
        Action::AddPeople => s.chat.extra.invite = Some(Default::default()),
        Action::Pins => s.collection(Panel::Pinned),
        Action::Open(id) => s.open(id),
        Action::Download(f) => s.download(f),
        Action::DragFiles(files,ctx)=>super::relay::begin(s,files,&ctx),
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
        Action::Forward(id) => s.chat.forward=Some((id,String::new())),
        Action::React(id, key, remove) => s.react(id, key, remove),
        Action::Profile(u) => s.profile(&u),
        Action::Pick(p) => {
            s.chat.extra.picker = Some(p);
            s.chat.extra.picker_query.clear()
        }
        Action::View(list, i) => {
            s.chat.extra.viewer_lane = None;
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
        if g.rows.len()>1 && ui.ctx().plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection() {
            editor::finish_selection(ui,&g,None);
        }
    }
    (r, g)
}

// Endpoints refer to rendered text, not the current set of visible widgets.
// They survive virtualization and prepending older history.
#[derive(Clone,Copy,PartialEq,Eq)]
struct PointInPost { row:usize, version:Id, ch:usize }
impl PointInPost {
    fn new(index:usize,row:&Row,ch:usize)->Self{
        Self{row:index,version:Id::new(&row.signature),ch}
    }
    fn reconcile(&mut self,rows:&[Row])->bool{
        if let Some(i)=rows.iter().position(|row|Id::new(&row.signature)==self.version){
            self.row=i;true
        }else{false}
    }
}
#[derive(Clone,Copy)]
struct Span { start:PointInPost, end:PointInPost, dragging:bool, scope:Id }
impl Span {
    fn limits(self)->(PointInPost,PointInPost){
        if (self.start.row,self.start.ch)<(self.end.row,self.end.ch){(self.start,self.end)}else{(self.end,self.start)}
    }
    fn range(self,i:usize)->Option<std::ops::Range<usize>>{
        let (a,b)=self.limits();
        if a.row==b.row || i<a.row || i>b.row{return None}
        Some((if i==a.row{a.ch}else{0})..(if i==b.row{b.ch}else{usize::MAX}))
    }
    fn text(self,rows:&[Row])->String{
        let (a,b)=self.limits();
        let mut out=String::new();
        for i in a.row..=b.row {
            let Some(range)=self.range(i) else{continue};
            let row=&rows[i];
            if row.system || row.text_size.y<=0. {continue}
            let mut chars=row.body.job.text.chars().skip(range.start).take(range.len()).peekable();
            if chars.peek().is_none(){continue}
            if !out.is_empty(){out.push('\n')}
            out.extend(chars);
        }
        out
    }
}
fn edge_scroll(bounds:Rect,point:Pos2,dt:f32)->f32{
    if point.x<bounds.left()-32.||point.x>bounds.right()+32.{return 0.}
    let band=(bounds.height()*0.22).clamp(1.,48.);
    let speed=|d:f32| ((band-d)/band).clamp(0.,1.).powi(2);
    (speed(point.y-bounds.top())-speed(bounds.bottom()-point.y))*840.*dt.clamp(0.,0.04)
}
fn paint_span(ui:&Ui,r:Rect,g:&Galley,s:std::ops::Range<usize>){
    let mut at=0;
    for line in &g.rows{
        let end=at+line.char_count_excluding_newline();
        if end>s.start && at<s.end{
            let mut rect=line.rect().translate(r.min.to_vec2());
            rect.min.x+=line.x_offset(s.start.saturating_sub(at));
            rect.max.x=r.min.x+line.pos.x+line.x_offset(s.end.min(end)-at);
            if rect.is_positive(){ui.painter().rect_filled(rect,1,acc_color().gamma_multiply(0.35));}
        }
        at+=line.char_count_including_newline();
    }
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
    span_menu(ui,c,base,p,l,action,m,None)
}
#[allow(clippy::too_many_arguments)]
fn span_menu(ui:&mut Ui,c:&Chat,base:&str,p:&Post,l:Lang,action:&mut Option<Action>,m:&mut media::Media,span:Option<(Span,&[Row])>){
    let t = |a, b| l.t(a, b);
    let height=ui.ctx().content_rect().height();
    // The default popup area is only 400 points tall. Give its scroll area
    // room to measure all actions before egui positions the popup on screen.
    ui.set_max_height((height - 24.).max(80.));
    let selected = span.is_some() || selected_fragment(ui.ctx(), post_key(base, c, p)).is_some();
    let extra_rows = usize::from(selected)
        + usize::from(!p.files().is_empty())
        + usize::from(matches!(p.files(), [f] if c.downloads.get(&f.id).is_some()));
    let compact = if extra_rows == 0 {
        height < 525.
    } else {
        height < 580. + 34. * (extra_rows - 1) as f32
    };
    let picks = c.quick.top(jiff::Timestamp::now().as_second());
    let size = ((ui.ctx().content_rect().width() - 36.) / 8.).clamp(23., 34.);
    let cols = if c.quick.favorites.len() > 5 { 8 } else { 7 };
    ui.set_width(size * cols as f32);
    ui.spacing_mut().item_spacing.y = 2.;
    let mut emit = None;
    if c.hide_quick || height<358. {
        if kit::command(ui,"plus",t("Добавить реакцию","Add reaction"),false,false).clicked(){emit=Some(Action::Pick(p.id.clone()))}
    }else{ui.scope(|ui| {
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
                            let mut tip = Tooltip::for_enabled(&b);
                            tip.popup = tip.popup.anchor(anchor);
                            tip.show(|ui| {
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
    });}
    if let Some(choice) = emit {
        if !matches!(choice, Action::Pin(_)) {
            ui.close();
        }
        *action = Some(choice);
    }

    ui.separator();
    // Keep reactions visible even when the file actions need a scrollbar.
    let _actions = ScrollArea::vertical()
        .id_salt(("message-actions", &p.id))
        .max_height((height - if c.hide_quick || height<358. {70.}else{2.*size+55.}).max(80.))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if compact {ui.spacing_mut().item_spacing.y=0.;}
            let item = |ui:&mut Ui,action:&mut Option<Action>,title: &str, choice: Action| {
                let icon = match &choice {
                    Action::Thread(_) => "messages-square",
                    Action::Quote(_) => "reply",
                    Action::Jump(_) => "corner-down-left",
                    Action::Call(Command::Pin(_, true)) => "pin",
                    Action::Call(Command::Pin(_, false)) => "pin-off",
                    Action::Edit(..) => "pencil",
                    Action::Delete(_) => "trash-2",
                    Action::Forward(_) => "send",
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
                item(ui,action,
                    if p.reply_count > 0 || !p.root_id.is_empty() {
                        t("Открыть обсуждение", "Open thread")
                    } else {
                        t("Ответить в обсуждении", "Reply in thread")
                    },
                    Action::Thread(root(p)),
                );
            }

            item(ui,action,
                if inline {
                    t("Ответить", "Reply")
                } else {
                    t("Ответить с цитатой", "Quote reply")
                },
                Action::Quote(p.id.clone()),
            );
            if !inline && !p.root_id.is_empty() {
                item(ui,action,t("К исходному", "Go to original"), Action::Jump(root(p)))
            }
            if p.delete_at==0 && !p.id.is_empty() && c.channels.iter().any(|ch|ch.id==p.channel_id && matches!(ch.kind.as_str(),"G"|"O"|"P")){
                item(ui,action,t("Переслать","Forward"),Action::Forward(p.id.clone()))
            }

            let more=|ui:&mut Ui,action:&mut Option<Action>|{
                let saved = c.extra.pref("flagged_post", &p.id).is_some();
            item(ui,action,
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
            item(ui,action,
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
                    item(ui,action,
                        t("Редактировать", "Edit"),
                        Action::Edit(p.id.clone(), p.message.clone()),
                    );
                }
                }
            if (p.user_id==c.me.id || c.moderate(&p.channel_id)) && !p.kind.starts_with("system_") && p.delete_at==0{
                item(ui,action,t("Удалить…", "Delete…"), Action::Delete(p.id.clone()))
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

            };
            if compact {
                kit::submenu(ui,"ellipsis",t("Ещё","More"),|ui| {
                    ui.set_width(218.);
                    ui.spacing_mut().item_spacing.y=1.;
                    more(ui,action);
                });
            } else {
                more(ui,action);
            }
            ui.separator();
            let selected=if let Some((pick,rows))=span{
                if kit::command(ui,"clipboard",t("Копировать выделенное","Copy selection"),false,false).clicked(){
                    ui.ctx().copy_text(pick.text(rows));ui.close()
                }
                true
            }else{copy_fragment(ui,post_key(base,c,p),l).is_some()};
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

            let mut download=|ui:&mut Ui|{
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

            };
            if p.files().len()>1 || compact && !p.files().is_empty(){
                kit::submenu(ui,"paperclip",t("Вложения","Attachments"),|ui|{
                    ui.set_width(240.);
                    ui.set_max_height((height - 48.).max(60.));
                    ScrollArea::vertical().max_height((height-48.).max(60.)).show(ui,&mut download);
                });
            }else {download(ui)}
        });
    #[cfg(test)]
    {
        // ScrollAreaOutput::inner_rect is measured before vertical auto-shrink.
        let visible = _actions.inner_rect.intersect(ui.min_rect());
        ui.ctx().data_mut(|d| d.insert_temp(Id::new("qa_menu_extent"), (visible, _actions.content_size, compact)));
    }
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
            if let Some((tex, d)) = m.picture(ui.ctx(), &key,f) {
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
                if !m.failed(&key){mark(ui, r.center(), "image", 25., dim_color());}
            }
            pnt.rect_stroke(
                r,
                9,
                Stroke::new(1.5_f32, dim_color().gamma_multiply(0.65)),
                StrokeKind::Inside,
            );
            let hit = ui
                .interact(r, id, Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{} · {size}\nПеретащите в чат или папку · Shift — все вложения", f.name));
            if super::transfer::begins(&hit,hit.rect){
                *action=Some(Action::DragFiles(if ui.input(|i|i.modifiers.shift){data.to_vec()}else{vec![f.clone()]},ui.ctx().clone()));
            }
            if ui
                .ctx()
                .data(|d| d.get_temp::<bool>(Id::new("qa")) == Some(true))
            {
                ui.ctx().data_mut(|d| d.insert_temp(Id::new("qa_image"), r));
            }
            let mut retry=false;
            if m.failed(&key) {
                let btn=Rect::from_center_size(r.center(),vec2(r.width().min(128.),30.));
                let b=ui.interact(btn,id.with("retry"),Sense::click()).on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(t("Миниатюра недоступна · Повторить загрузку","Preview unavailable · Retry"));
                pnt.rect_filled(btn,10,if b.hovered(){selected_color()}else{button_color()});
                mark(ui,if btn.width()>=115.{btn.left_center()+vec2(16.,0.)}else{btn.center()},"refresh-cw",16.,txt_color());
                if btn.width()>=115.{pnt.text(btn.center()+vec2(10.,0.),Align2::CENTER_CENTER,t("Повторить","Retry"),font(13.),txt_color());}
                retry=b.clicked();
                if retry{m.retry(ui.ctx(),&key);}
            }
            if !retry && hit.clicked() {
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
                    button_color()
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
                .interact(footer, id.with("save"), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{info}\nПеретащите в чат или папку · Shift — все вложения"));
            if super::transfer::begins(&hit,hit.rect){
                *action=Some(Action::DragFiles(if ui.input(|i|i.modifiers.shift){data.to_vec()}else{vec![f.clone()]},ui.ctx().clone()));
            }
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
                let cover=p.delete_at==0 && p.props["is_sensitive"]!=true && p.props["is_burn_on_read"]!=true && !p.kind.contains("burn_on_read");
                video::card(&sub, m, f, clip, l,cover);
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
                            c.view.seen(ui.ctx(),user,3);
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
                            c.view.seen(ui.ctx(),user,3);
                            if ui.selectable_label(false, c.name(user)).clicked() {
                                *action = Some(Action::Profile((*user).into()));
                                ui.close()
                            }
                        }
                    },
                );
            });
            kit::detail_hint(&res, |ui| {
                ui.set_max_width(ui.available_width().min(264.));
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
// Keep the recovery action visible even if the remaining draft accessories
// need to scroll. A second quote must never silently replace the first.
fn delivery_controls(ui: &mut Ui, s: &mut Controller, ch: &str, lang: Lang, compact: bool) {
    use crate::controller::RecoveryQuote;
    let Some(p) = s.chat.outbox.get(ch) else {
        return;
    };
    let t = |a, b| lang.t(a, b);
    let status = match p.state {
        Delivery::Failed(e) => format!("{} · {}", t("Не отправлено", "Not sent"), lang.error(e)),
        Delivery::Recovered(true) if p.key.is_empty() => t(
            "В черновике были файлы. Прикрепите их заново.",
            "This draft had attachments. Please reattach them.",
        )
        .to_owned(),
        Delivery::Unknown if p.file.is_some() => t(
            "Проверьте, все ли вложения дошли. Не повторяйте отправку до проверки.",
            "Check that all attachments arrived before resending.",
        )
        .to_owned(),
        Delivery::Recovered(true) => t(
            "Проверьте отправку. Файлы нужно прикрепить заново.",
            "Check delivery. Reattach files before sending.",
        )
        .to_owned(),
        Delivery::Recovered(false) => t(
            "Отправка не подтверждена. Проверьте чат.",
            "Delivery unconfirmed. Check the conversation.",
        )
        .to_owned(),
        Delivery::Unknown => t(
            "Проверяем отправку. Сверьте историю перед повтором.",
            "Checking delivery. Check history before resending.",
        )
        .to_owned(),
        Delivery::Cancelled => t("Загрузка отменена", "Upload cancelled").to_owned(),
        _ => return,
    };
    let preview = p.text.lines().next().unwrap_or_default();
    if !compact {
        if !preview.is_empty() {
            ui.add(Label::new(small(preview)).truncate());
        }
        ui.colored_label(bad_color(), &status);
    }
    let conflict = s.recovery_needs_quote(ch);
    let (mut retry, mut recover, mut discard) = (false, false, false);
    let mut choice = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        if compact {
            let b = ui.allocate_response(vec2(26., 28.), Sense::click());
            mark(ui, b.rect.center(), "circle-alert", 17., bad_color());
            Popup::menu(&b).show(|ui| {
                ui.set_width(245.);
                ui.colored_label(bad_color(), &status);
                if !preview.is_empty() {
                    ui.add(Label::new(small(preview)).wrap());
                }
            });
            b.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&status);
            if p.key.is_empty() && p.state == Delivery::Recovered(true) {
                ui.label(small(t("Прикрепите файлы заново", "Reattach files")));
            }
        }
        if matches!(p.state, Delivery::Failed(_)) {
            retry = ui.add(button(t("Повторить", "Retry"))).clicked();
        } else if p.state != Delivery::Cancelled {
            discard = ui.add(button(t("Убрать", "Dismiss"))).clicked();
        }
        if !p.text.is_empty() || p.quote.is_some() || !matches!(p.state, Delivery::Recovered(_)) {
            let restore = ui.add(button(t("В черновик", "Restore draft")));
            if conflict {
                Popup::menu(&restore).id(restore.id.with(("choose-quote", &p.key, ch))).show(|ui| {
                    ui.set_width(247.);
                    ui.label(t("Два ответа с разными цитатами. Объединить тексты и оставить одну цитату?",
                        "These replies quote different messages. Combine the text and keep one quote?"));
                    if ui.button(t("Из неотправленного сообщения", "From unsent message")).clicked() {
                        choice = Some(RecoveryQuote::Earlier);
                        ui.close();
                    }
                    if ui.button(t("Из текущего черновика", "From current draft")).clicked() {
                        choice = Some(RecoveryQuote::Current);
                        ui.close();
                    }
                    if ui.button(t("Отмена", "Cancel")).clicked() {
                        ui.close();
                    }
                });
            } else {
                recover = restore.clicked();
            }
        }
    });
    if retry {
        s.send_to(ch.to_owned(), true)
    } else if choice.is_some() {
        s.recover_with_quote(ch.to_owned(), choice)
    } else if recover {
        s.recover(ch.to_owned())
    } else if discard {
        s.chat.outbox.remove(ch);
    }
}

impl App {
    pub(super) fn feed(&mut self, ui: &mut Ui) {
        self.feed_view(ui, false)
    }
    pub(super) fn feed_view(&mut self, ui: &mut Ui, thread: bool) {
        self.feed_lane(ui,thread,false);
    }
    pub(super) fn feed_lane(&mut self, ui:&mut Ui, thread:bool, side:bool) {
        self.wall.feed(ui, &self.state, &self.dock.cfg, self.light);
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let mut retry_gutter = 0.;
        if s.tail_retry(thread, side) {
            let short = ui.available_height() < 90.;
            let compact = short || ui.available_width() < 260.;
            let text = if compact {
                t("Догрузить сообщения", "Load missing posts")
            } else {
                t("История неполная · Повторить", "Incomplete history · Retry")
            };
            let retry = if short {
                // In a stacked view a top banner could leave less than a line
                // of text. Reserve a separate gutter, keeping the scroll ID.
                let bounds = ui.available_rect_before_wrap();
                let icon = bounds.width() < 400. || bounds.height() < 38.;
                let width = if icon { 32. } else { 86. };
                let size = vec2(width, bounds.height().min(if icon { 32. } else { 44. }));
                let button_rect = Rect::from_center_size(
                    bounds.right_center() - vec2(width * 0.5 + 4., 0.),
                    size,
                );
                let r = ui.interact(
                    button_rect,
                    ui.id().with(("retry-gap", thread, side)),
                    Sense::click(),
                );
                ui.painter().rect_filled(
                    r.rect,
                    8,
                    if r.hovered() {
                        selected_color()
                    } else {
                        field_color()
                    },
                );
                if icon {
                    mark(ui, r.rect.center(), "refresh-cw", 16., acc_color());
                } else {
                    let label =
                        ui.painter()
                            .layout(text.to_owned(), font(13.), acc_color(), width - 8.);
                    ui.painter()
                        .galley(r.rect.center() - label.size() * 0.5, label, acc_color());
                }
                retry_gutter = width + 8.;
                r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t(
                    "История неполная · Повторить",
                    "Incomplete history · Retry",
                ))
            } else {
                ui.add_sized(vec2(ui.available_width(), 30.), button(text))
            };
            if retry.clicked() {
                s.retry_missing_tail(thread, side);
            }
        }
        if side
            && s.chat.split.tail
            && s.chat.split.error.is_none()
            && s.chat
                .extra
                .cache
                .get(&s.chat.split.id)
                .is_some_and(|t| t.newer.is_some())
        {
            s.side_page(false);
        }
        if thread && s.chat.thread_ui.smooth_tail && s.chat.thread_ui.after {
            s.latest_replies();
        }else if !side && !thread && s.chat.smooth_tail && s.chat.go_end && s.chat.extra.context {
            s.latest_chat();
        }
        let root = match &s.chat.panel {
            Panel::Thread(id) if thread => Some(id.clone()),
            _ => None,
        };
        let channel=if side {&s.chat.split.id}else{&s.chat.current};
        let Some(timeline) = (if side { s.chat.extra.cache.get(channel) } else { Some(&s.chat.feed) }) else { return };
        let side_older = side && timeline.newer.is_some();
        let posts = if thread {
            &s.chat.results
        } else {
            &timeline.posts
        };
        let loading = if side {s.running("split-page")} else if thread {
            s.running("panel")
        } else {
            s.chat.loading
        };
        // Shrink the feed itself. The parent may already span the full width
        // because it also contains a pinned title or the thread root.
        let mut bounds = ui.available_rect_before_wrap();
        bounds.max.x -= retry_gutter;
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
            timeline.before.is_some()
        };
        let failed = if side {s.chat.split.error.is_some()} else if thread {
            s.chat.thread_ui.failed
        } else {
            s.chat.history_failed
        };
        // A restore can supply years of deletion markers before the first
        // response establishes the history boundaries. Never paint that as a
        // page, nor let a racing websocket event end the loading transition.
        let initial = if thread {
            !s.chat.thread_ui.received_page
        } else {
            !timeline.has_page()
        };
        let empty = (posts.is_empty()
            || thread && posts.len() == 1 && root.as_ref() == Some(&posts[0].id))
            && !available
            && !failed
            && timeline
                .markers(root.as_deref(), !thread && s.chat.inline(channel))
                .next()
                .is_none();
        let layout = if side {&mut self.side_layout} else if thread {
            &mut self.thread_layout
        } else {
            &mut self.layout
        };
        let key = root.as_deref().unwrap_or(channel);
        let scope = Id::new((
            &s.chat.dm_scope,
            &s.chat.team,
            &s.chat.me.id,
            s.serial_session,
            ui.ctx().viewport_id(),
        ));
        let interrupt = ui.input(|i| {
            !i.focused
                || i.pointer.hover_pos().is_some_and(|p| bounds.contains(p))
                    && (i.pointer.any_down() || i.raw_scroll_delta.y != 0.)
        });
        let targeted = if side {false} else if thread {
            s.chat.thread_ui.jump.is_some()
        } else {
            s.chat.extra.jump.is_some()
        };
        let waiting_for_page = loading && (initial || empty);
        let mut reveal = layout.room_change.update(
            ui,
            scope,
            Id::new(key),
            waiting_for_page,
            interrupt || s.relay.drag.is_some() || targeted || failed,
            if thread {
                t("Загружаем ответы…", "Loading replies…")
            } else {
                t("Загружаем сообщения…", "Loading messages…")
            },
        );
        if waiting_for_page || initial && failed {
            layout.travel.cancel();
            // The pinned pane already has its own error and retry control.
            if !loading && !side {
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    ui.add_space((bounds.height() * 0.5 - 18.).max(0.));
                    if ui.add(button(t("Повторить загрузку истории", "Retry loading history"))).clicked() {
                        if thread {
                            s.thread_page(false);
                        } else {
                            s.page(false);
                        }
                    }
                });
            }
            return;
        }
        if empty && posts.is_empty() {
            if !thread && !side {
                let focused = ui.input(|i| i.focused && i.viewport().minimized != Some(true))
                    && !Popup::is_any_open(ui.ctx())
                    && ui.ctx().memory(|m| m.top_modal_layer().is_none())
                    && self.viewer.is_none()
                    && self.media.movie.is_none();
                s.visible_posts(false, &[], focused, true,None);
            }
            ui.centered_and_justified(|ui| {
                if s.error.is_none() {
                    ui.multiply_opacity(reveal.opacity);
                    if let Some(user) = s
                        .chat
                        .channels
                        .iter()
                        .find(|ch| ch.id == if side {&s.chat.split.id}else{&s.chat.current}.as_str())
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
        let same = layout.key.channel == key && layout.key.epoch == if side {s.chat.split.token} else {s.chat.epoch};
        let previous_version = layout.key.version;
        let resizing = layout.key.width != width.to_bits()
            || layout.key.scale != ui.ctx().pixels_per_point().to_bits()
            || (layout.viewport - height).abs() > 0.5;
        let changed = if side {layout.update_lane(ui,s,width,l,self.light,&self.dock.cfg,None,true)}else{layout.update(ui, s, width, l, self.light, &self.dock.cfg, root.as_deref())};
        let classic = layout.key.classic;
        let mut area = ScrollArea::vertical()
            .id_salt(("messages", &s.chat.dm_scope, thread, key))
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .stick_to_bottom(true);
        let changed = changed || (layout.viewport - height).abs() > 0.5;
        layout.viewport = height;
        let opening = if side {!same} else if thread {
            s.chat.thread_ui.opening
        } else {
            s.chat.just_opened || s.chat.anchor.is_some()
        };
        let wait = (loading || failed && layout.rows.is_empty()) && opening;
        use travel::Destination;
        let smooth_tail = if side {s.chat.split.tail && !side_older} else if thread {
            s.chat.thread_ui.smooth_tail
        } else {
            s.chat.smooth_tail && s.chat.go_end
        };
        let end = if thread || side { smooth_tail } else { s.chat.go_end };
        let jump = if side {None} else if thread {
            s.chat.thread_ui.jump.clone()
        } else {
            s.chat.extra.jump.clone()
        };
        let saved = if side {None} else if thread {
            s.chat.thread_ui.resume.clone()
        } else {
            s.chat.anchor.clone()
        };
        let resume = saved.as_ref().and_then(|(id, d)| layout.offset(id, *d));
        // Below 82 points typing is hidden. Reclaim the bottom gap gradually
        // so resizing a split lane keeps the last line in view.
        let gutter = if side {
            // The pinned lane never paints a typing indicator.
            (height - 90.).clamp(6., 30.)
        } else {
            (height - MIN_LANE_HISTORY + 4.).clamp(4., 30.)
        };
        let extent = layout.height + gutter;
        let inset = (height - extent).max(0.);
        let max_y = (extent - height).max(0.);
        let center = |row: &Row| {
            let top = row.y + row.h - row.inner_h - row.footer_h;
            (top - (height - row.inner_h).max(0.) * 0.5).clamp(0., max_y)
        };
        let target = jump
            .as_ref()
            .and_then(|id| layout.rows.iter().find(|r| &r.signature.0 == id))
            .or_else(|| {
                (opening && !wait && !end && resume.is_none() && jump.is_none())
                    .then(|| layout.rows.iter().find(|r| r.unread))
                    .flatten()
            });
        let (now, interrupt) = ui.input(|i| {
            let inside = i.pointer.hover_pos().is_some_and(|p| bounds.contains(p));
            (
                i.time,
                !i.focused
                    || i.key_pressed(Key::Escape)
                    || inside
                        && (i.raw_scroll_delta.y != 0.
                            || i.pointer.any_pressed()
                            || i.pointer.primary_down()
                            || [Key::PageUp, Key::PageDown, Key::End, Key::Home]
                                .iter()
                                .any(|k| i.key_pressed(*k))),
            )
        });
        let lane = Id::new((
            &s.chat.dm_scope,
            &s.chat.me.id,
            s.serial_session,
            key,
            thread,
        ));
        let replaced = layout.lane != Some(lane) || !same || opening;
        if replaced || interrupt || jump.is_some() {
            layout.travel.cancel();
        }
        // Widening a chat can make its last message fit temporarily. Keep the
        // reader's original post through reflow, without changing read tracking.
        if replaced || interrupt || end || jump.is_some() || layout.travel.active()
            || previous_version != layout.key.version
        {
            layout.resize_anchor = None;
        } else if resizing && !layout.bottom && layout.resize_anchor.is_none() {
            layout.resize_anchor = if thread || side { layout.anchor.clone() } else { s.chat.last_visible.clone() };
        }
        let continuing = layout.lane == Some(lane);
        layout.lane = Some(lane);
        let mut fixed = None;
        if let Some(row) = target {
            let y = center(row);
            if jump.is_some() {
                if thread {
                    s.chat.thread_ui.jump = None
                } else {
                    s.chat.extra.jump = None
                }
                let pid = row.signature.0.clone();
                if continuing && !interrupt && !wait {
                    layout
                        .travel
                        .start(now, Destination::Post(pid), y, height, replaced);
                } else {
                    fixed = Some(y);
                    s.chat.quotes.highlight = Some((pid, std::time::Instant::now()));
                }
            } else {
                fixed = Some(y)
            }
        } else if smooth_tail && !wait && continuing {
            if !replaced && layout.bottom {
                fixed = Some(max_y);
            } else if !interrupt {
                layout
                    .travel
                    .start(now, Destination::Tail, max_y, height, replaced);
            }
        } else if changed && layout.travel.active() {
            // Keep targeting a message, never a stale pixel after a reflow.
            let y = match layout.travel.goal() {
                Some(Destination::Tail) => Some(max_y),
                Some(Destination::Post(id)) => layout
                    .rows
                    .iter()
                    .find(|r| &r.signature.0 == id)
                    .map(center),
                None => None,
            };
            if let Some(y) = y {
                layout.travel.retarget(y)
            } else {
                layout.travel.cancel()
            }
        }
        let mut page_alpha = 1.;
        if let Some((y, alpha, finished)) = layout.travel.step(ui.ctx(), now, height) {
            fixed = Some(y.clamp(0., max_y));
            page_alpha = alpha;
            if let Some(Destination::Post(id)) = finished {
                s.chat.quotes.highlight = Some((id, std::time::Instant::now()));
            }
        }
        let moving = layout.travel.active();
        if moving || smooth_tail {
            reveal = travel::Reveal::STILL;
        }
        page_alpha *= reveal.opacity;
        if let Some(y) = fixed {
            area = area.stick_to_bottom(false).vertical_scroll_offset(y);
        } else if changed && resume.is_none()
            && let Some((id, delta)) = &layout.resize_anchor
            && let Some(y) = layout.offset(id, *delta)
        {
            area = area.stick_to_bottom(false).vertical_scroll_offset(y.min(max_y));
        } else if end && !(smooth_tail && interrupt && !replaced)
            || !wait && opening && resume.is_none()
            || !same && resume.is_none()
            || changed && same && layout.bottom && resume.is_none() && (side || thread || !s.chat.guard_read)
        {
            area = area.vertical_scroll_offset(max_y);
        } else if let Some(y) = resume.or_else(|| {
            let point = if thread || side {
                &layout.anchor
            } else {
                &s.chat.last_visible
            };
            point
                .as_ref()
                .filter(|_| changed && same)
                .and_then(|(id, d)| layout.offset(id, *d))
        }) {
            area = area
                .stick_to_bottom(false)
                .vertical_scroll_offset(y.min(max_y));
        }
        if !wait && (!ui.ctx().will_discard() || moving) {
            if side {if !side_older {s.chat.split.tail=false;}} else if thread {
                s.chat.thread_ui.opening = false;
                s.chat.thread_ui.resume = None;
                s.chat.thread_ui.smooth_tail = false;
            } else {
                s.chat.just_opened = false;
                s.chat.anchor = None;
                s.chat.go_end = false;
                s.chat.smooth_tail = false;
            }
        }
        let mut latest = false;
        let mut navigate = None;
        let mut visible = None;
        let mut in_view = Vec::new();
        let mut removal_visible = false;
        let mut missing=None;
        let mut action = None;
        let cfg=&mut self.dock.cfg;
        let mut retry = false;
        let scope=Id::new((ui.ctx().viewport_id(),&s.chat.dm_scope,&s.chat.me.id,s.serial_session,key,thread));
        let (pressed,down,released,point,esc,focus)=ui.input(|i|(i.pointer.primary_pressed(),i.pointer.primary_down(),i.pointer.primary_released(),i.pointer.interact_pos(),i.key_pressed(Key::Escape),i.focused));
        let popup=Popup::is_any_open(ui.ctx());
        let mut span=layout.selection.take().filter(|v|v.scope==scope && !esc && (!pressed||popup));
        if let Some(v)=span.as_mut(){
            if changed && (!v.start.reconcile(&layout.rows)||!v.end.reconcile(&layout.rows)){
                span=None;
            }
        }
        if let Some(v)=span && v.start.row!=v.end.row && focus && !popup && !ui.ctx().wants_keyboard_input()
            && ui.ctx().memory(|m|m.top_modal_layer().is_none()) && self.viewer.is_none(){
            let copy=ui.input_mut(|i|{
                let mut copy=false;
                i.events.retain(|e|if matches!(e,Event::Copy){copy=true;false}else{true});
                copy
            });
            if copy{ui.ctx().copy_text(v.text(&layout.rows));}
        }
        // egui otherwise re-applies bottom anchoring after the requested delta.
        if span.is_some_and(|v|v.dragging) && down && !popup {
            area=area.stick_to_bottom(false).animated(false);
        }
        // Keep scroll state and read tracking at the final position. Only move
        // the visible tail, and let direct manipulation win immediately.
        let tail=layout.rows.last();
        let entering=s.chat.arrival_motion[usize::from(thread)].as_ref().filter(|(pid,_)|{
            tail.is_some_and(|r| r.signature.0==*pid && !r.system && !r.bare && r.inner_h<height*0.7)
            && !moving && reveal.lift==0. && !opening && !wait && !popup && focus && !down && span.is_none()
            && !s.chat.extra.context && (jump.is_none() || thread && jump.as_ref()==Some(pid))
            && ui.ctx().style().animation_time>0. && ui.input(|i|i.smooth_scroll_delta.y==0.)
        });
        let mut nearest=None;
        let mut distance=f32::INFINITY;
        let out = area.show_viewport(ui, |ui, v| {
            ui.set_height(extent.max(height));
            let normal_alpha=ui.opacity();
            if page_alpha<1. {ui.multiply_opacity(page_alpha);}
            let base = s.api.as_ref().map(|a| a.base.as_str()).unwrap_or_default();
            let origin = ui.max_rect().min;
            // Only row coordinates move. Header, editor, scrollbar and floating controls
            // keep their geometry, and the same row origin drives painting and hit testing.
            let left = origin.x + reveal.shift + margin(width);
            let right = origin.x + reveal.shift + width - margin(width);
            let mid = origin.x + reveal.shift + width / 2.;
            if v.min.y < 46. {
                let rect = place(left, origin.y + 7., right - left, 32.);
                if layout.key.history_retry && !loading {
                    retry = ui
                        .place(
                            rect,
                            button(t("Повторить загрузку истории", "Retry loading history")),
                        )
                        .clicked()
                } else if !loading && !thread && layout.rows.is_empty() && layout.deletions.is_empty() && !posts.is_empty() && (cfg.hide_events||cfg.hide_joins) {
                        if ui.place(rect,button(t("Служебные сообщения скрыты · Показать","Service messages hidden · Show"))).clicked(){
                            cfg.hide_joins=false;
                            cfg.hide_events=false;
                        }
                    } else if thread && s.chat.thread_ui.limited {
                    ui.place(
                        rect,
                        Label::new(small(t("Достигнут лимит истории", "History limit reached"))),
                    );
                }
            }
            let remaining = if v.max.y + 2. >= extent
                && let Some((_, at)) = entering
            {
                let progress = at.elapsed().as_secs_f32() / 0.18;
                if progress < 1. {
                    ui.ctx().request_repaint();
                    (1. - progress).powi(3)
                } else {
                    0.
                }
            } else {
                0.
            };
            let mut rise = reveal.lift;
            let mut launch = 0.;
            if remaining > 0.
                && let Some(row) = tail
            {
                rise = row.h.min(64.) * remaining;
                if row.own {
                    // The input can be shrinking at the same time. Account for
                    // that travel once, so the bubble never reverses direction.
                    let slot =
                        crate::controller::slot(channel, root.as_deref().unwrap_or(""));
                    let lift_key = Id::new(("compose", &s.chat.dm_scope, &slot))
                        .with(("box", s.serial_session, ui.ctx().viewport_id()))
                        .with("collapsing");
                    let shrinking = ui
                        .ctx()
                        .data(|d| d.get_temp::<f32>(lift_key))
                        .unwrap_or_default();
                    rise = rise.max(shrinking.min(row.h));
                    launch = 24. * remaining;
                }
            }
            let origin = origin + vec2(0., inset + rise);
            let start = layout.deletions.partition_point(|d| d.y + d.h <= v.min.y);
            for d in layout.deletions.iter().skip(start).take_while(|d| d.y < v.max.y) {
                removal_visible = true;
                let info = s.chat.removals.find(&d.id);
                let author = info.map_or("", |r| r.author.as_str());
                let name = if author.is_empty() { String::new() } else if author == s.chat.me.id {
                    t("Вы","You").into()
                } else { s.chat.name(author) };
                let x = lane_x(left, right, d.w, d.own, 0.);
                let r = place(x, origin.y + d.y, d.w, d.h);
                if !d.own && !author.is_empty() {
                    let center = pos2(left + AVATAR, r.top() + AVATAR);
                    if let Some(u) = s.chat.users.get(author) {
                        self.media.face(ui, center, AVATAR, u, None)
                    } else { avatar(ui, center, AVATAR, &name, author) }
                }
                if !classic {
                    let fill = if d.own { outgoing() } else { incoming() };
                    ui.painter().rect_filled(r, 12, fill);
                }
                let mut y = r.top() + 16.;
                if d.header {
                    truncated(ui, pos2(x + PAD,y), &name, semibold(13.), acc_color(), d.w - PAD*2.);
                    y += 18.;
                }
                let time = ui.painter().text(pos2(r.right()-PAD,y + if d.split {16.} else {0.}),
                    Align2::RIGHT_CENTER, stamp(d.at,false), font(12.),dim_color());
                mark(ui, pos2(x+PAD+7.,y), "trash-2", 14., dim_color());
                let end = if d.split { r.right()-PAD } else { time.left()-8. };
                let caption = t("Сообщение удалено","Message deleted");
                truncated(ui, pos2(x+PAD+21.,y), caption, font(13.),dim_color(),end-x-PAD-21.);
                let mut hint = if name.is_empty() { caption.to_owned() } else { format!("{name} · {caption}") };
                if let Some(p) = info.filter(|p| !p.actor.is_empty()) {
                    hint.push_str(&format!("\n{} · {}",t("Удалил","Deleted by"),s.chat.name(&p.actor)));
                }
                ui.interact(r, Id::new(("removed",key,&d.id)), Sense::hover()).on_hover_text(hint);
            }
            let first = layout.rows.partition_point(|r| r.y + r.h <= v.min.y);
            // A scrollbar drag may skip the premeasured area in one frame.
            if layout.pending_wrap && layout.rows.iter().skip(first).take_while(|r| r.y < v.max.y)
                .any(|r| r.cap != bubble_cap(width - 2. * margin(width), r.own, r.technical, classic)) {
                layout.wrap_visible = true;
                ui.ctx().request_discard("Reflow newly visible messages");
                return;
            }
            visible = layout
                .rows
                .get(first)
                .map(|r| (r.signature.0.clone(), v.min.y - r.y));
            for (index,row) in layout.rows.iter().enumerate().skip(first).take_while(|(_,r)| r.y < v.max.y) {
                let Some(p) = posts.get(row.index).filter(|p| p.id == row.signature.0) else {
                    // A stale row must never draw or act on a different message.
                    layout.key.generation = 0;
                    ui.ctx().request_repaint();
                    continue;
                };
                let mut on_name = false;
                let dy=if index+1==layout.rows.len(){launch}else{0.};
                let top = origin.y + row.y+dy;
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
                    for line in [left..=(mid - 103.).max(left), (mid + 103.).min(right)..=right] {
                        ui.painter()
                            .hline(line, at.y, Stroke::new(1_f32, line_color()));
                    }
                    ui.painter().text(
                        at,
                        Align2::CENTER_CENTER,
                        t("Непрочитанные сообщения", "Unread messages"),
                        semibold(13.),
                        acc_color(),
                    );
                }
                let y = top + row.h - row.inner_h - row.footer_h;
                if row.system {
                    if index + 1 == layout.rows.len() {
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
                    let mut response=ui.interact(rect,id.with("event"),Sense::click());
                    let person=event_profile(p);
                    if person.is_some(){
                        qa_rect(ui,s,"qa_event_user",rect);
                        response=response.on_hover_cursor(CursorIcon::PointingHand);
                        if response.clicked(){action=event_profile(p)}
                    }
                    if person.is_some() && response.hovered(){
                        ui.painter().galley_with_override_text_color(rect.min,g,acc_color());
                        response=response.on_hover_text(t("Открыть профиль","Open profile"));
                    }else{
                        if g.elided {response=response.on_hover_text(&event)}
                        ui.painter().galley(rect.min,g,dim_color());
                    }
                    Popup::context_menu(&response)
                        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui|{
                            ui.set_width(238.);
                            if person.is_some() && kit::command(ui,"users-round",t("Открыть профиль","Open profile"),false,false).clicked(){
                                action=event_profile(p);
                                ui.close();
                            }
                            super::settings::event_menu(ui,&mut cfg.hide_joins,&mut cfg.hide_events,l);
                            ui.separator();
                            menu(ui,&s.chat,base,p,l,&mut action,&mut self.media);
                        });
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
                let entry=if index+1==layout.rows.len(){remaining}else{0.};
                if entry>0.{ui.set_opacity(1.-entry*0.72);}
                let final_x=lane_x(left, right, w, own, pulse);
                let x=if own {final_x-(final_x-left).clamp(0.,88.)*entry}else{final_x};
                let bubble = place(x, y, w, row.inner_h);
                if missing.is_none() && ui.is_rect_visible(bubble) && s.chat.needs_files(p){missing=Some((p.channel_id.clone(),p.id.clone()));}
                if ui.is_rect_visible(bubble)&&p.delete_at==0{s.chat.view.seen(ui.ctx(),&p.user_id,if thread{3}else{1})}
                let visible_bubble=if rise==0. {ui.clip_rect().intersect(bubble)}
                else {bounds.intersect(bubble.translate(vec2(0.,-rise-dy)))};
                if visible_bubble.height() >= (row.inner_h * 0.5).min(42.) {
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
                let accent = if own {outgoing()}else{incoming()};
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
                    let tint = if IS_LIGHT.get() { button_color() } else { acc_color() };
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
                    let face = ui.interact(face, id.with("avatar"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    kit::avatar_hint(ui, &face, c, AVATAR, &name, s.chat.extra.presence.get(&p.user_id), l);
                    if face.clicked() {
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
                        ui, &mut self.media,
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
                    if let Some(point)=point && !popup && ui.is_rect_visible(r.rect){
                        let ch=galley.cursor_from_pos(point-r.rect.min).index;
                        if pressed && r.is_pointer_button_down_on() && r.rect.contains(point){
                            let start=PointInPost::new(index,row,ch);
                            span=Some(Span{start,end:start,dragging:true,scope});
                        }
                        if let Some(v)=span {
                            if v.dragging && (down||released){
                                let gap=(point.y-point.y.clamp(r.rect.top(),r.rect.bottom())).abs();
                                if gap<distance{
                                    distance=gap;
                                    nearest=Some(PointInPost::new(index,row,ch));
                                }
                            }
                        }
                    }
                    if let Some(range)=span.and_then(|v|v.range(index)){
                        paint_span(&text_ui,r.rect,&galley,range);
                    }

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
                if matterflow::api::ktalk::card(p) {
                    let mut child=section("meeting",line,ktalk::HEIGHT);
                    ktalk::card(&mut child,p,l);
                    line+=ktalk::HEIGHT;
                }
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
                        if graphite::active(){dim_color()}else if IS_LIGHT.get() {
                            Color32::from_rgb(55, 83, 115)
                        } else {
                            Color32::from_rgb(175, 206, 239)
                        }
                    } else {
                        dim_color()
                    },
                );
                if row.own && !p.id.is_empty() {
                    let mark = s.receipts.mark(&s.chat,p);
                    let rect = place(bubble.right() - PAD - 18., meta_y - 9., 19., 18.);
                    checks(ui,rect.center(),&mark,false);
                    let hint=receipt_hint(&mark,l,matches!(mark,Mark::Readers(_)) && s.chat.channels.iter().any(|ch|ch.id==p.channel_id && s.chat.peer_dialog(ch)));
                    receipt_tip(ui.interact(rect, id.with("sent"), Sense::hover()),hint);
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
                let selection=span.filter(|v|v.range(index).is_some()).map(|v|(v,layout.rows.as_slice()));
                context.show(|ui| span_menu(ui, &s.chat, base, p, l, &mut action, &mut self.media,selection));
                open.show(|ui| span_menu(ui, &s.chat, base, p, l, &mut action, &mut self.media,selection));
            }
            if let Some(pick)=&mut span && pick.dragging {
                if let Some(end)=nearest && (down||released){pick.end=end}
                if down && focus && !popup && let Some(point)=point{
                    let delta=edge_scroll(bounds,point,ui.input(|i|i.stable_dt));
                    if delta>0. && v.top()>0. || delta<0. && v.bottom()<extent {
                        ui.scroll_with_delta_animation(vec2(0.,delta),egui::style::ScrollAnimation::none());
                        ui.ctx().request_repaint();
                    }
                }else{pick.dragging=false;}
                if released{ui.ctx().request_repaint();}
            }
            if page_alpha<1. {ui.set_opacity(normal_alpha);}
            if v.height() >= 42. {
                let (mentions, missed) = if side {(0,0)}else{s.chat.navigator.counts()};
                let origin = origin - vec2(0., inset + rise);
                let mut y = origin.y + v.max.y - 31.;
                for (kind, count, show, hint) in [
                    (
                        0,
                        if thread {
                            0
                        } else {
                            if side {0} else {s.chat.extra.arrivals.len()}
                        },
                        v.max.y + 12. < extent || if thread{s.chat.thread_ui.after}else if side{side_older}else{s.chat.extra.context},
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
                    let id = Id::new(("latest", &s.chat.dm_scope, thread, channel, kind));
                    let (gap,opacity) = layout.buttons[kind].frame(ui.ctx(), id.with(lane), show);
                    let center = pos2(origin.x + width + 20., y);
                    y -= gap;
                    if opacity <= 0. || center.y < origin.y + v.min.y + 22. {
                        continue;
                    }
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
                            latest=true;
                        } else {
                            navigate = Some(kind == 2);
                        }
                    }
                }
            }
        });
        qa_rect(
            ui,
            s,
            if side {"qa_split_scroll"}else if thread {
                "qa_replies_scroll"
            } else {
                "qa_main_scroll"
            },
            out.inner_rect,
        );
        // Only paint in the unoccupied tail. Scrolling history uses the full viewport.
        if !side && bounds.height() >= 82.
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
        layout.selection=span.filter(|v|v.dragging||v.start.row!=v.end.row);
        layout.travel.offset = out.state.offset.y;
        if latest {
            if side {
                s.chat.split.tail=true;
            } else if thread {
                s.chat.thread_ui.jump = None;
                if s.chat.thread_ui.after {
                    s.latest_replies()
                } else {
                    s.chat.thread_ui.smooth_tail = true;
                }
            } else if s.chat.extra.context {
                s.latest_chat();
            } else {
                s.chat.go_end = true;
                s.chat.smooth_tail = true;
            }
            ui.ctx().request_repaint();
            return;
        }
        let ahead = !side && !thread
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
        let prefetch = !moving && near_start
            && available
            && !failed
            && jump.is_none()
            && out.inner_rect.is_positive()
            && ui.is_visible()
            && !ui.ctx().will_discard();
        if !moving
            && thread
            && !loading
            && !failed
            && s.chat.thread_ui.after
            && out.state.offset.y + out.inner_rect.height() + 120. >= out.content_size.y
        {
            s.next_replies();
        } else if side_older && !loading && !moving && !failed
            && out.state.offset.y + out.inner_rect.height() + 120. >= out.content_size.y {
            s.side_newer()
        }else if !moving && ahead {
            s.newer()
        } else if !loading && !wait && (retry || prefetch) {
            if side {s.side_page(true)} else if thread {
                s.thread_page(true)
            } else {
                s.page(true)
            }
        }
        layout.bottom = !moving && out.state.offset.y + out.inner_rect.height() + 3. >= out.content_size.y;
        if side {layout.anchor=visible;} else if thread {
            if !wait && !s.chat.thread_ui.fetching_tail && let Some(id)=&root {
                if layout.bottom && !s.chat.thread_ui.after{s.chat.thread_history.remove(id);}
                else if let Some((pid,d))=&visible && let Some(p)=s.chat.results.iter().find(|p|p.id==*pid){
                    if s.chat.thread_history.len()>64{s.chat.thread_history.clear();}
                    s.chat.thread_history.insert(id.clone(),(pid.clone(),*d,p.create_at));
                }
            }
            layout.anchor = visible
        } else {
            s.chat.browsing=!wait && (!layout.bottom || s.chat.extra.context);
            if layout.bottom && !s.chat.extra.context && !wait{s.chat.extra.arrivals.clear();}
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
        if let Some((ch,id))=missing{s.repair_files(ch,id);}
        // Do not consume mentions or acknowledge posts merely passing through.
        if moving {in_view.clear();}
        if side {
            let interacting=ui.input(|i| i.pointer.hover_pos().is_some_and(|p| bounds.contains(p)) &&
                (i.pointer.primary_clicked() || i.raw_scroll_delta.y != 0.));
            let writing=ui.memory(|m|m.has_focus(Id::new(("compose",&s.chat.dm_scope,&s.chat.split.id))));
            if focused && !moving && !wait && layout.bottom && s.chat.split.loaded && s.chat.split.error.is_none()
                && !s.chat.split.closing && (interacting || writing)
                && s.chat.channels.iter().find(|ch|ch.id==s.chat.split.id).is_some_and(|ch|s.chat.unread_count(ch)>0)
                && !side_older && (!in_view.is_empty() || removal_visible) {
                let id=s.chat.split.id.clone();
                s.read_side(&id);
            }
            if let Some(a)=action{super::split::handle_side(s,a,&mut self.side_pending); ui.ctx().request_repaint();}
            return
        }
        s.note_visible(thread, &in_view, focused && !moving);
        if let Some(at) = navigate {
            s.go_missed(at);
        }
        s.visible_posts(thread, &in_view, focused && !moving && !wait, layout.bottom,layout.rows.last().map(|r|r.index));
        if let Some(a) = action {
            if let Some(root) = root {
                thread_action(s, a, &root)
            } else {
                self.focus = !matches!(a, Action::Thread(_) | Action::DragFiles(..));
                handle(s, a)
            }
        }
    }
    pub(super) fn composer(&mut self, ctx: &Context) {
        self.compose(ctx, None, "")
    }
    pub(super) fn compose(&mut self, ctx: &Context, inside: Option<&mut Ui>, root: &str) {
        self.compose_lane(ctx,inside,root,false);
    }
    pub(super) fn compose_lane(&mut self,ctx:&Context,inside:Option<&mut Ui>,root:&str,side:bool){
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let s = &mut self.state;
        let thread = !root.is_empty();
        // Measure the viewport *before* opening the bottom panel. Measuring inside
        // it uses the previous frame and can make the editor oscillate in height.
        let zone=inside.as_ref().map_or_else(||ctx.available_rect(),|ui|ui.available_rect_before_wrap());
        let available=zone.height();
        let history = if thread { 194. } else { 84. };
        // Outer margins, padding, separator and the row with the send button.
        let budget = available - history - 94.;
        let ch = if side{s.chat.split.id.clone()}else{crate::controller::slot(&s.chat.current, root)};
        let lane = if thread { "thread-send" } else { "send" };
        let valid = s.chat.valid_slot(&ch) && !(side && s.chat.split.closing);
        let id = Id::new(("compose", &s.chat.dm_scope, &ch));
        let editor_focused = ctx.memory(|m| m.has_focus(id)) || (if side {
            s.chat.split.focus
        } else if thread {
            s.chat.thread_ui.editor_focus
        } else {
            self.focus
        }) && ctx.memory(|m| m.focused().is_none());
        let incoming = editor_focused && (ctx.input(|i| i.events.iter().any(|e| matches!(e,
            Event::Text(_) | Event::Paste(_) | Event::Ime(egui::ImeEvent::Commit(_))
        ))) || paste::requested());
        let restored = s.chat.begin_editor_frame(&ch, incoming);
        let dock_id=id.with(("box",s.serial_session,ctx.viewport_id()));
        let formatting=ctx.data(|d|d.get_temp::<bool>(id.with("format")).unwrap_or_default());
        let downloading = !side && !thread && s.running("download");
        let saved = if !side && !thread && !downloading {
            s.chat
                .download_notice(std::time::Instant::now())
                .and_then(|(id, remain)| {
                    ctx.request_repaint_after(remain);
                    s.chat.downloads.get(&id).is_some().then_some(id)
                })
        } else {
            None
        };
        let buttons = if downloading || saved.is_some() {
            156.
        } else {
            118.
        };
        let overhead_key = dock_id.with("extras");
        let previous = ctx
            .data(|d| d.get_temp::<f32>(overhead_key))
            .unwrap_or_default();
        let field_width = (zone.width() - 42.).max(60.);
        let line = ctx
            .fonts_mut(|f| f.row_height(&font(self.dock.cfg.text_size.into())))
            .ceil();
        let bar = editor::bar_height(ctx, dock_id, formatting);
        let reserved = if formatting { 32. } else { 0. };
        // Search already occupies its own rows above this viewport. Only
        // reserve the thread root and a visible reply inside the viewport.
        let min_history = if thread { 96. } else { MIN_LANE_HISTORY };
        let previous = previous.min((available - min_history - 70. - reserved - line).max(0.));
        let goal = editor::editor_lift(
            ctx,
            s.chat.drafts.get(&ch),
            &s.chat.extra.emoji,
            field_width,
            buttons,
            self.dock.cfg.text_size,
            budget - previous - reserved,
            formatting,
        );
        // A divider drag can reduce the available space in a single frame.
        // Clamp the animation, not the current text layout, so the controls
        // cannot trail behind the divider while the editor is shrinking.
        let growth = (available - 70. - previous - min_history).max(goal + reserved);
        let bar = bar.min(growth - goal);
        let lift=motion::composer_lift(ctx,dock_id.with(previous.to_bits()),goal,field_width)
            .min(growth - bar);
        ctx.data_mut(|d|d.insert_temp(dock_id.with("collapsing"),if goal==0. && !formatting{lift}else{0.}));
        let panel = TopBottomPanel::bottom(if side {"write-side"} else if thread { "write-thread" } else { "write" })
            .resizable(false)
            .frame(
                Frame::NONE
                    .fill(surface_color())
                    .inner_margin(Margin::symmetric(14, 11)),
            );
        let panel=panel.exact_height((70.+lift+bar+previous).min(available.max(1.)));
        let draw = |ui: &mut Ui| {
            let start_y = ui.cursor().top();
            let room_id=if side {ch.clone()}else{s.chat.current.clone()};
            let planned = s.chat.desk.queue(&room_id, root).count();
            if !thread {
                super::inbox::schedule_bar(ui, s, lang, root, &room_id);
            }
            let mut focus = if side {std::mem::take(&mut s.chat.split.focus)}else if thread {
                std::mem::take(&mut s.chat.thread_ui.editor_focus)
            } else {
                std::mem::take(&mut self.focus)
            };
            let preview = if side {s.chat.split.preview}else if thread {
                s.chat.thread_ui.preview
            } else {
                s.chat.desk.preview
            };
            if valid && !self.uploads.editing() && self.viewer.is_none() && self.media.movie.is_none()
                && ctx.memory(|m|m.top_modal_layer().is_none()) && !Popup::is_any_open(ctx){
                super::transfer::incoming(ctx,s,&ch,zone);
            }
            let mut transfer_clicked = false;
            // Only a real file transfer owns a progress bar. A text POST
            // also uses "send", and the lane can retain the previous file's progress.
            if s.chat.can_recover_draft(&ch)
                && ui.small_button(t("Вернуть предыдущий черновик", "Restore previous draft")).clicked()
            {
                s.chat.recover_draft(&ch);
                focus = true;
                ctx.request_discard("Restored draft");
            }
            let mut waiting = None;
            let mut uploading = false;
            if let Some(p) = s.chat.outbox.get(&ch) {
                let elapsed = p.started.elapsed();
                match p.state {
                    Delivery::Sending | Delivery::Retry => {
                        if let Some(wait) = Duration::from_millis(1500).checked_sub(elapsed) {
                            ctx.request_repaint_after(wait);
                        } else {
                            waiting = Some(if p.state == Delivery::Retry {
                                t("Повторная отправка…", "Retrying…")
                            } else {
                                t("Отправляется…", "Sending…")
                            });
                        }
                    }
                    Delivery::Uploading => {
                        if let Some(wait) = Duration::from_millis(600).checked_sub(elapsed) {
                            ctx.request_repaint_after(wait);
                        } else {
                            uploading = true;
                        }
                    }
                    _ => {}
                }
            }
            if uploading || downloading {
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
            let has_hints = s
                .chat
                .drafts
                .get(&ch)
                .rsplit(char::is_whitespace)
                .next()
                .is_some_and(|v| v.starts_with(['@', '#']));
            let gap = ui.spacing().item_spacing.y;
            let extras_room = available
                - min_history
                - 70.
                - reserved
                - line
                - 22.
                - gap
                - if has_hints { 34. + gap } else { 0. };
            let has_quote = s.chat.drafts.1.contains_key(&ch);
            let has_files = s.chat.attached.contains_key(&ch);
            // Side-by-side tiles keep both remove buttons visible above the editor.
            let file_row = if has_quote { 48. + gap + 62. } else { 62. };
            let compact_files = thread && has_files && extras_room < file_row;
            let has_notice = s.chat.outbox.get(&ch).is_some_and(|p| {
                matches!(
                    p.state,
                    Delivery::Failed(_)
                        | Delivery::Unknown
                        | Delivery::Recovered(_)
                        | Delivery::Cancelled
                )
            });
            let scroll_extras = has_notice || has_files || has_quote || planned > 0 || uploading;
            let mut extras = |ui: &mut Ui| {
                if has_notice {
                    delivery_controls(
                        ui,
                        s,
                        &ch,
                        lang,
                        extras_room < 128. || ui.available_width() < 280.,
                    );
                }
                let mut cards = |ui: &mut Ui| {
                    if let Some(id) = s.chat.drafts.1.get(&ch).cloned() {
                        // In a short lane the file strip and a two-line quote can
                        // otherwise displace the last message when Aa is expanded.
                        let quote_h = if compact_files
                            || (thread && extras_room < 48.)
                            || (available < 396. && has_files)
                        {
                            30.
                        } else {
                            48.
                        };
                        let mut width = ui.available_width();
                        if compact_files {
                            width -= (width * 0.48).min(190.) + ui.spacing().item_spacing.x;
                        }
                        let (r, _) = ui.allocate_exact_size(vec2(width, quote_h), Sense::hover());
                        if thread {
                            qa_rect(ui, s, "qa_thread_quote", r);
                        }
                        let (jump, clear) = quote_card(
                            ui,
                            &mut self.media,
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
                        } else if jump && side {
                            self.side_pending = Some((s.chat.split.token, Action::Quoted(id)));
                            ctx.request_repaint()
                        } else if jump {
                            s.quote_jump(id)
                        }
                    }
                    if compact_files && has_quote {
                        ui.vertical(|ui| self.uploads.strip(ui, s, &ch, lang, true))
                            .inner
                    } else {
                        self.uploads.strip(ui, s, &ch, lang, compact_files)
                    }
                };
                let invalid_files = if compact_files && has_quote {
                    ui.horizontal_top(cards).inner
                } else {
                    cards(ui)
                };
                if thread {
                    super::inbox::schedule_bar(ui, s, lang, root, &room_id);
                }
                if uploading {
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        ui.label(small(t("Загрузка файла…", "Uploading…")));
                        if ui.add(button(t("Отмена", "Cancel"))).clicked() {
                            s.cancel_upload(ch.clone());
                        }
                    });
                }
                invalid_files
            };
            let invalid_files = if scroll_extras {
                ScrollArea::vertical()
                    .id_salt(id.with("reply-extras"))
                    .min_scrolled_height(0.)
                    .max_height(extras_room.max(32.))
                    .auto_shrink([false, true])
                    .show(ui, extras)
                    .inner
            } else {
                extras(ui)
            };
            let locked = !valid
                || invalid_files.is_some()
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
            let mut composer_menu = false;
            let mut paste = false;
            let mut typed = false;
            let scheduled = s.chat.enabled("ScheduledPosts");
            let synced = s.chat.enabled("AllowSyncedDrafts");
            let mut plan = None;
            let mut queue = false;
            let ctrl = self.dock.cfg.ctrl_enter;
            let mut suggested = false;
            let mut accepted = false;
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
                let hints = (budget - (ui.cursor().top() - start_y) - reserved - 48.)
                    .clamp(34., 240.);
                ScrollArea::vertical()
                    .id_salt(id.with("suggestions"))
                    .min_scrolled_height(30.)
                    .max_height(hints)
                    .auto_shrink([false, true])
                    .show(ui, |ui| ui.horizontal_wrapped(|ui| {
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
                }));
            }
            // Markdown duplicates the draft. Yield that space before losing
            // the Aa toolbar, active mention suggestions or the editable row.
            let preview_room = available - (ui.cursor().top() - start_y)
                - 70. - reserved - line - 22. - min_history - ui.spacing().item_spacing.y;
            if preview && !draft.trim().is_empty() && preview_room >= 32. {
                ScrollArea::vertical()
                    .id_salt("md-preview")
                    .min_scrolled_height(32.)
                    .max_height((budget - (ui.cursor().top() - start_y) - reserved - 48.)
                        .clamp(32., 144.).min(preview_room))
                    .show(ui, |ui| {
                        let b = rich::render(draft, ui.available_width())
                            .scaled(self.dock.cfg.text_size);
                        let r = ui.label(b.job.clone());
                        rich::paint(ui, &r, &b, &mut self.media, &s.chat.extra.emoji);
                    });
            }
            let has_focus = ui.memory(|m| m.has_focus(id));
            let overhead = (ui.cursor().top() - start_y).max(0.);
            let hint = if thread {
                t("Ответ в обсуждении…", "Reply in thread…")
            } else {
                t("Написать сообщение…", "Write a message…")
            };
            if !(self.uploads.editing() || cfg!(test) && s.isolated) && paste::take(ui, has_focus) {
                paste = true
            }
            if (previous-overhead).abs()>0.5 {
                ctx.data_mut(|d|d.insert_temp(overhead_key,overhead));
                ctx.request_discard("composer accessories");
            }
            let mut input = |ui: &mut Ui, draft: &mut String, action:Option<usize>| {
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
                    budget - overhead - reserved,
                    &mut self.media,
                    &s.chat.extra.emoji,
                    action,
                );

                if s.isolated {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            Id::new(if side {"qa_split_editor"}else if thread { "qa_reply" } else { "qa_composer" }),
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
                    let action=editor::toolbar(ui,id,lang,bar);
                    let mut result = {
                        // One persistent TextEdit. The controls stay docked, even while
                        // the editor crosses the single-line wrapping threshold.
                        let origin = ui.cursor().min;
                        let slide = ((lift - line - 6.) / 15.).clamp(0., 1.);
                        let dx = 36. * (1. - slide);
                        let right = buttons * (1. - slide);
                        let w = (width - dx - right).max(20.);
                        let top = origin.y + (1. - slide);
                        let rect = place(origin.x + dx, top, w, goal.max(lift).max(38.));
                        let mut field = ui.new_child(
                            UiBuilder::new()
                                .id_salt(dock_id)
                                .max_rect(rect)
                                .layout(Layout::top_down(Align::Min)),
                        );
                        let bottom = if slide == 0. {
                            top + 8. + line
                        } else {
                            origin.y + (lift - 5.).max(8. + line)
                        };
                        field.shrink_clip_rect(Rect::from_min_max(
                            rect.min,
                            pos2(rect.right(), bottom),
                        ));
                        let result = input(&mut field, draft,action);
                        if lift > 0. {
                            ui.add_space(lift);
                        }
                        if slide > 0. && lift > line + 11. {
                            ui.painter().hline(
                                origin.x..=origin.x + width,
                                origin.y + lift - 3.,
                                Stroke::new(1_f32, line_color().gamma_multiply(slide * 0.8)),
                            );
                        }
                        Some(result)
                    };
                    ui.allocate_ui_with_layout(
                        vec2(width, 38.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            editor::toggle(ui, id, lang);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let out = result.take().unwrap();
                                let enter = out.submit;
                                paste |= out.image;
                                typed = out.response.changed();
                                let can = !locked && (file || !draft.trim().is_empty());
                                let file_error = waiting.is_none()
                                    && invalid_files.is_some_and(|issue| {
                                        issue != super::uploads::FileIssue::Checking
                                    });
                                let (rect, r) =
                                    ui.allocate_exact_size(Vec2::splat(36.), Sense::click());
                                ui.painter().rect_filled(
                                    rect,
                                    11,
                                    if can {
                                        if r.hovered() {
                                            button_color().gamma_multiply(0.82)
                                        } else {
                                            button_color()
                                        }
                                    } else {
                                        line_color()
                                    },
                                );
                                mark(
                                    ui,
                                    rect.center(),
                                    if waiting.is_some() {
                                        "clock-3"
                                    } else if file_error {
                                        "circle-alert"
                                    } else {
                                        "send"
                                    },
                                    20.,
                                    if can {
                                        Color32::WHITE
                                    } else if file_error {
                                        bad_color()
                                    } else {
                                        dim_color()
                                    },
                                );
                                if s.isolated {
                                    ctx.data_mut(|d| {
                                        d.insert_temp(
                                            Id::new(if side {"qa_split_send"}else if thread {
                                "qa_send_reply"
                                            } else {
                                                "qa_send_room"
                                            }),
                                            rect,
                                        )
                                    });
                                }
                                send = can && (r.clicked() || enter);
                                let tip = if let Some(status) = waiting {
                                    status
                                } else if let Some(issue) = invalid_files {
                                    issue.hint(lang)
                                } else if ctrl {
                                    t("Отправить · ⌘Enter", "Send · ⌘Enter")
                                } else {
                                    t("Отправить · Enter", "Send · Enter")
                                };
                                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, tip));
                                let mut menu = |ui: &mut Ui| {
                                    composer_menu = true;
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
                                    let toggle = if side {&mut s.chat.split.preview}else if thread {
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
                                if downloading {
                                    let pct = (s.saving.fraction() * 100.).round();
                                    let button = tool(ui,"x",&format!("{} · {pct}% · {}",t("Скачивание","Downloading"),t("Отменить","Cancel")),36.);
                                    ui.painter().circle_stroke(
                                        button.rect.center(),
                                        14.,
                                        Stroke::new(1.5_f32, acc_color()),
                                    );
                                    transfer_clicked = button.clicked();
                                } else if saved.is_some() {
                                    transfer_clicked = tool(ui,"folder-open",t("Скачано · Открыть папку", "Downloaded · Show in folder"),36.).clicked();
                                }
                                Popup::context_menu(&r).show(&mut menu);
                                if width < 285. {
                                    let more = tool(ui, "ellipsis", t("Файлы, эмодзи и другие действия", "Files, emoji and more"), 32.);
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d| d.insert_temp(id.with("qa-more"), more.rect));
                                    Popup::menu(&more).show(menu);
                                }
                                r.on_hover_text(format!("{tip}\n{}",t("ПКМ · Запланировать и другие действия","Right-click · Schedule and more")));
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
                                } else if ui.available_width() >= 36. {
                                    let add = tool(
                                        ui,
                                        "plus",
                                        t("Вложения и эмодзи", "Files and emoji"),
                                        36.,
                                    );
                                    if s.isolated {
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(Id::new("qa_compact_add"), add.rect)
                                        });
                                    }
                                    Popup::menu(&add).width(212.).show(|ui| {
                                        if ui
                                            .add_enabled_ui(!locked && !picking, |ui| {
                                                kit::command(
                                                    ui,
                                                    "paperclip",
                                                    t("Прикрепить файлы", "Attach files"),
                                                    false,
                                                    false,
                                                )
                                            })
                                            .inner
                                            .clicked()
                                        {
                                            pick = true;
                                            ui.close();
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
                                            ui.close();
                                        }
                                    });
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
                s.show_queue(root,room_id.clone());
            }
            if let Some(scheduled) = plan {
                s.error = None;
                s.chat.plan(scheduled, root.into(),room_id);
            }
            #[cfg(any(windows,target_os="macos"))]
            if pick {
                s.pick(ch.clone())
            }
            if typed {
                s.suggest(&ch);
                if side{s.typing_in(ch.clone(),String::new())}else{s.typing(root.into())}
            }
            // The first click outside an open menu can be consumed by the
            // popup. Keep its owner's editor as the fallback for typing.
            if valid && (emoji || composer_menu || ui.memory(|m| m.has_focus(id))) {
                let key = super::chats::last_composer(ctx, &s.chat);
                ctx.data_mut(|d| d.insert_temp(key, ch.clone()));
            }
            if emoji {
                s.chat.extra.picker = Some(format!("draft/{ch}"));
                s.chat.extra.picker_query.clear()
            }
            if paste && !locked {
                s.paste_image(ch.clone())
            }
            // The input events belong to the editor shown on the previous frame.
            // Never submit on the frame that restores a draft or resolves a conflict.
            if send && !restored {
                let msg = s.chat.drafts.text(&ch).clone();
                if msg.starts_with('/') && !file && !s.chat.drafts.1.contains_key(&ch) {
                    s.command(Command::Slash(if side {ch.clone()}else{s.chat.current.clone()}, root.into(), msg))
                } else {
                    s.send_to(ch.clone(), false);
                }
                focus = true;
            }
            if side {s.chat.split.focus=focus;} else if thread {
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
            s.chat.extra.viewer_lane = None;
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
            kit::detail_hint(&r, |ui| {
                ui.set_max_width(ui.available_width().min(290.));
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
                        ui, &mut media::Media::default(),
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
    fn resize_matches_fresh_layout_with_deletions_and_wrapping() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, false);
        app.state.chat.current = "a".into();
        let chat = &mut app.state.chat;
        chat.feed.page((1..=140).map(|i| {
            let mut item = post(i);
            if i % 4 == 0 { item.message = "Длинное сообщение **с форматированием** ".repeat(9); }
            item
        }).collect());
        chat.feed.mark("del", post(40).create_at + 100, "");
        chat.last_visible = Some(("p77".into(), 5.));
        let mut cached = LayoutCache::default();
        for width in [820., 360., 1100., 475.] {
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut fresh = LayoutCache::default();
                    let update = |layout:&mut LayoutCache| {
                        layout.update(ui,&app.state,width,Lang(false),false,&app.dock.cfg,None);
                    };
                    update(&mut cached);
                    update(&mut fresh);
                    assert_eq!(cached.rows[76].h, fresh.rows[76].h);
                    for _ in 0..150 {
                        if !cached.pending_wrap { break; }
                        update(&mut cached);
                    }
                    assert!(!cached.pending_wrap);
                    assert_eq!(cached.height, fresh.height);
                    assert_eq!(cached.deletions[0].y, fresh.deletions[0].y);
                    for (a,b) in cached.rows.iter().zip(&fresh.rows) {
                        assert_eq!((a.y,a.h,a.cap,a.inline),(b.y,b.h,b.cap,b.inline));
                    }
                });
            });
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
    fn compact_editor_opens_attachment_and_emoji_actions_with_primary_click() {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.isolated = true;
        a.state.chat.current = "a".into();
        a.lang = Lang(false);
        let id = Id::new(("compose", &a.state.chat.dm_scope, "a"));
        let rect = |key| ctx.data(|d| d.get_temp::<Rect>(key)).unwrap();
        let mut draw = |events| {
            let raw = RawInput { screen_rect: Some(place(0., 0., 260., 510.)), events, ..Default::default() };
            ctx.run(raw, |ctx| a.composer(ctx))
        };
        for _ in 0..5 { draw(vec![]); }
        let more = rect(id.with("qa-more"));
        assert!(!more.intersects(rect(id.with("qa-aa"))));
        assert!(!more.intersects(rect(Id::new("qa_send_room"))));
        let pos = more.center();
        for pressed in [true, false] {
            draw(vec![Event::PointerMoved(pos), Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::default(),
            }]);
        }
        let output = draw(vec![]);
        for label in ["Прикрепить файлы", "Эмодзи"] {
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                if t.galley.text() == label && s.clip_rect.contains(t.pos))), "{label}");
        }
    }

    #[test]
    fn formatting22_expansion_keeps_controls_and_selection() {
        for (width, scale, text) in [
            (640., 1., "пример"),
            (335., 1.25, "пример\nдругая строка"),
            (260., 1.5, "пример"),
            (770., 2., "пример"),
        ] {
            let ctx = Context::default();
            let mut a = App::new(&ctx, false);
            a.state.chat.current = "a".into();
            *a.state.chat.drafts.text("a") = text.into();
            let id = Id::new(("compose", &a.state.chat.dm_scope, "a"));
            let rect = |key| ctx.data(|d| d.get_temp::<Rect>(key)).unwrap();
            let mut panel = Vec::new();
            let mut buttons = Vec::new();
            for frame in 0..44 {
                let mut raw = RawInput {
                    screen_rect: Some(place(0., 0., width, 580.)),
                    time: Some(frame as f64 / 60.),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                if frame == 2 {
                    let mut state = TextEdit::load_state(&ctx, id).unwrap();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(6),
                        )));
                    state.store(&ctx, id);
                    ctx.memory_mut(|m| m.request_focus(id));
                }
                if matches!(frame, 4 | 5 | 18 | 19 | 23 | 24 | 38 | 39) {
                    let pos = rect(if matches!(frame, 18 | 19) {
                        id.with(("qa-tool", 0usize))
                    } else {
                        id.with("qa-aa")
                    })
                    .center();
                    raw.events = vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: matches!(frame, 4 | 18 | 23 | 38),
                            modifiers: Default::default(),
                        },
                    ];
                }
                let _ = ctx.run(raw, |ctx| {
                    ctx.style_mut(|v| v.animation_time = if frame < 37 { 0.125 } else { 0. });
                    a.composer(ctx);
                    panel.push(ctx.available_rect().bottom());
                });
                buttons.push(rect(Id::new("qa_send_room")).center());
                if frame == 15 {
                    assert_eq!(
                        TextEdit::load_state(&ctx, id)
                            .unwrap()
                            .cursor
                            .char_range()
                            .unwrap()
                            .as_sorted_char_range(),
                        0..6
                    );
                    assert!(
                        rect(id.with(("qa-tool", 0usize))).bottom()
                            < rect(Id::new("qa_composer")).top() + 0.5
                    );
                }
                if frame == 21 {
                    assert!(
                        a.state.chat.drafts.get("a").starts_with("**пример**"),
                        "width {width}"
                    );
                }
            }
            assert!(
                buttons.iter().all(|p| p.distance(buttons[2]) < 1.1),
                "{width}: {buttons:?}"
            );
            assert!(
                panel[3..17].windows(2).all(|p| p[1] <= p[0] + 1.)
                    && panel[3] > panel[8]
                    && panel[8] > panel[16],
                "{width}: {panel:?}"
            );
            assert!(
                panel[23..36].windows(2).all(|p| p[1] + 1. >= p[0])
                    && panel[23] < panel[27]
                    && panel[27] < panel[35],
                "{width}: {panel:?}"
            );
            assert!((panel[40] - panel[42]).abs() < 1.1);
        }
    }
    #[test]
    fn motion22_height_and_controls_track_typing_without_drift() {
        for (width,scale) in [(640.,1.),(830.,1.5),(365.,1.25)]{
            let ctx=Context::default();
            let mut app=App::new(&ctx,false);
            app.state.chat.current="a".into();
            let mut ys=Vec::new();
            let mut buttons=Vec::new();
            for frame in 0..=32{
                let mut raw=RawInput{
                    time:Some(frame as f64/60.),
                    screen_rect:Some(place(0.,0.,width,610.)),
                    ..Default::default()
                };
                raw.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point=Some(scale);
                *app.state.chat.drafts.text("a")=if (3..=15).contains(&frame)||frame==31 {
                    "Текст на нескольких строках\nВторая строка\nПроверка".into()
                }else{"OK".into()};
                let _=ctx.run(raw,|ctx|{
                    ctx.style_mut(|v|v.animation_time=if frame<30 {0.125}else{0.});
                    app.composer(ctx);
                });
                ys.push(ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_composer")).unwrap().top()));
                buttons.push(ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_send_room")).unwrap().center()));
            }
            assert!(buttons.iter().all(|p|p.distance(buttons[2])<1.1),"{buttons:?}");
            assert!(ys[2..=15].windows(2).all(|p|p[0]>=p[1]),"{ys:?}");
            assert!(ys[16..=29].windows(2).all(|p|p[0]<=p[1]),"{ys:?}");
            assert!(ys[2]>ys[5]&&ys[5]>ys[15]&&ys[16]<ys[19]&&ys[19]<ys[29],"{ys:?}");
            assert!((ys[31]-ys[15]).abs()<1.&&(ys[32]-ys[2]).abs()<1.,"{ys:?}");
        }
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
        assert!(membership(&p.kind));
        p.kind="system_remove_from_channel".into();
        p.message.clear();
        p.props=serde_json::json!({"removedUsername":"guest-test"});
        assert!(event_text(&p,&c,Lang(false)).contains("@guest-test"));
        p.kind="system_header_change".into();
        p.props=serde_json::json!({"new_header":"Объявления"});
        assert!(event_text(&p,&c,Lang(false)).contains("Объявления"));
        p.kind="system_leave_team".into();
        assert!(event_text(&p,&c,Lang(false)).contains("команду"));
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
            for fg in [sidebar_ink(true),sidebar_ink(false)] {
                for bg in [selected_color(),field_color(),surface_color(),bg_color()] {
                    check(fg,bg)
                }
            }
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
        IS_LIGHT.set(false);
        for i in 0..7{
            graphite::replace(Some(i));
            for base in [bg_color(),surface_color(),field_color(),selected_color(),incoming(),outgoing()]{
                for ink in [dim_color(),acc_color(),txt_color()]{check(ink,base);}
            }
            check(Color32::WHITE,button_color());
        }
        graphite::replace(None);
    }
    #[test]
    fn post_selection_edge_scroll_across_virtualized_posts() {
        for thread in [false,true] {
            let ctx=Context::default();
            let mut app=App::new(&ctx,false);
            let c=&mut app.state.chat;
            c.me.id="self".into();
            c.current="a".into();
            let rows=(1..81).map(|i|{
                let mut p=post(i);
                p.message=format!("Строка {i:03}. Пример сообщения");
                if thread && i>1 {p.root_id="p1".into();}
                p
            }).collect::<Vec<_>>();
            if thread{c.panel=Panel::Thread("p1".into());c.results=rows;}
            else{c.feed.page(rows);c.go_end=true;}
            let mut start=Pos2::ZERO;
            let mut before=String::new();
            for frame in 0..55{
                let pos=if frame<6{start}else{pos2(start.x,9.)};
                let mut events=vec![Event::PointerMoved(pos)];
                if matches!(frame,5|52){events.push(Event::PointerButton{pos,button:PointerButton::Primary,pressed:frame==5,modifiers:Default::default()})}
                if frame==54{events.push(Event::Copy)}
                let out=ctx.run(RawInput{time:Some(frame as f64/60.),screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(650.,310.))),events,..Default::default()},|ctx|{
                    CentralPanel::default().show(ctx,|ui|app.feed_view(ui,thread));
                });
                let layout=if thread{&app.thread_layout}else{&app.layout};
                if frame==3{
                    for item in &out.shapes{
                        if let Shape::Text(t)=&item.shape && t.galley.text().starts_with("Строка") && t.pos.y>start.y && t.pos.y<278.{
                            start=t.pos+vec2(136.,8.);
                        }
                    }
                    assert!(start.y>175.,"start {start:?}");
                    before=if thread{layout.anchor.as_ref()}else{app.state.chat.last_visible.as_ref()}.unwrap().0.clone();
                }
                if frame==54{
                    let span=layout.selection.unwrap();
                    let text=span.text(&layout.rows);
                    let after=if thread{layout.anchor.as_ref()}else{app.state.chat.last_visible.as_ref()}.unwrap();
                    println!("thread={thread} before={before} after={} lines={}",after.0,text.lines().count());
                    assert_ne!(before,after.0);
                    assert!(text.lines().count()>=10);
                    let copies=out.platform_output.commands.iter().filter_map(|cmd|if let egui::OutputCommand::CopyText(t)=cmd{Some(t)}else{None}).collect::<Vec<_>>();
                    assert_eq!(copies,[&text]);
                }
            }
        }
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
                if text.contains('\n') {
                    let ink=ctx.style().visuals.selection.stroke.color;
                    let g=out.shapes.iter().find_map(|s|match &s.shape{Shape::Text(t) if t.galley.text()==text=>Some(&t.galley),_=>None}).unwrap();
                    let row=&g.rows[0];
                    let last=row.glyphs.last().unwrap().first_vertex as usize;
                    assert!(row.visuals.mesh.vertices[last..row.visuals.glyph_vertex_range.end].iter().all(|v|v.color==ink),"missing selected row end at frame {i}");
                }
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
    fn live23_sending_keeps_editor_still(){
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        a.state.chat.current="room".into();
        let draw=|a:&mut App| {
            let mut panel=Rect::NOTHING;
            for _ in 0..4 {
                let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,700.,550.)),..Default::default()},|ctx|{
                    a.composer(ctx);
                    panel=ctx.available_rect();
                });
            }
            panel.height()
        };
        let normal=draw(&mut a);
        for (state,age,steady) in [
            (Delivery::Sending,700,true),(Delivery::Sending,2300,true),
            (Delivery::Retry,3200,true),(Delivery::Uploading,50,true),
            (Delivery::Uploading,2000,false),(Delivery::Failed(matterflow::api::Error::Network),0,false),
            (Delivery::Unknown,0,false)
        ] {
            a.state.chat.outbox.insert("room".into(),crate::controller::Pending{
                key:"send".into(),started:std::time::Instant::now()-Duration::from_millis(age),
                file:None,quote:None,wire:"example".into(),text:"example".into(),root:String::new(),state,
            });
            let height=draw(&mut a);
            if steady {assert_eq!(height,normal)}else{assert!(height<normal)}
            a.state.chat.outbox.clear();
            assert_eq!(draw(&mut a),normal);
        }
    }
    #[test]
    fn beta21_send_context_only(){
        let ctx=Context::default();
        let mut app=App::new(&ctx,false);
        app.state.chat.current="room".into();
        *app.state.chat.drafts.text("room")="не отправлять".into();
        let draw=|app:&mut App,events|{
            let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,700.,550.)),events,..Default::default()},|ctx|app.composer(ctx));
        };
        for _ in 0..3{draw(&mut app,vec![])}
        let pos=ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_send_room"))).unwrap().center();
        for pressed in [true,false]{
            draw(&mut app,vec![Event::PointerMoved(pos),Event::PointerButton{pos,button:PointerButton::Secondary,pressed,modifiers:Modifiers::NONE}]);
        }
        draw(&mut app,vec![]);
        assert!(Popup::is_any_open(&ctx));
        assert_eq!(app.state.chat.drafts.get("room"),"не отправлять");
        assert!(app.state.chat.outbox.is_empty());
    }
    #[test]
    fn events22_click_member_opens_profile(){
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        let c=&mut a.state.chat;
        c.current="a".into();
        c.me.id="self".into();
        c.channels.push(Channel{id:"a".into(),kind:"O".into(),..Default::default()});
        let mut p=post(1);p.kind="system_join_channel".into();
        p.props=serde_json::json!({"username":"demo"});
        c.feed.page(vec![p]);
        let mut frame=|events|{
            let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,600.,450.)),events,..Default::default()},|ctx|{
                CentralPanel::default().show(ctx,|ui|a.feed_view(ui,false));
            });
        };
        for _ in 0..3{frame(vec![])}
        let pos=ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_event_user"))).unwrap().center();
        for pressed in [true,false]{frame(vec![Event::PointerMoved(pos),Event::PointerButton{pos,pressed,button:PointerButton::Primary,modifiers:Modifiers::NONE}])}
        assert!(matches!(a.state.chat.panel,Panel::Profile(ref u) if u=="ivan"));
    }
    #[test]
    fn events22_profile_uses_target_and_never_guesses(){
        let mut p=post(1);p.user_id="actor".into();p.kind="system_join_channel".into();
        assert!(matches!(event_profile(&p),Some(Action::Profile(id)) if id=="actor"));
        p.kind="system_add_to_channel".into();p.props=serde_json::json!({"addedUserId":"other"});
        assert!(matches!(event_profile(&p),Some(Action::Profile(id)) if id=="other"));
        p.kind="system_remove_from_channel".into();
        assert!(event_profile(&p).is_none());
        p.props=serde_json::json!({"removedUsername":"@other.test"});
        assert!(matches!(event_profile(&p),Some(Action::Mention(login,false)) if login=="other.test"));
        p.delete_at=1;
        assert!(event_profile(&p).is_none());
    }
    #[test]
    fn team22_system_events_visible_with_server_default_off() {
        let ctx=Context::default();
        let mut app=App::new(&ctx,false);
        let c=&mut app.state.chat;c.current="a".into();c.me.id="self".into();
        c.channels.push(Channel{id:"a".into(),kind:"O".into(),..Default::default()});
        c.extra.cfg=serde_json::json!({"EnableJoinLeaveMessageByDefault":"false"});
        let mut events=vec![];
        for (i,key) in ["system_join_channel","system_leave_channel","system_header_change"].iter().enumerate(){
            let mut p=post(i as i64+1);
            p.kind=key.to_string();p.message.clear();
            p.props=serde_json::json!({"username":"demo","new_header":"Объявления"});
            events.push(p);
        }
        c.feed.page(events);
        for (hide,all) in [(false,false),(true,false),(false,true),(false,false)] {
            app.dock.cfg.hide_events=all;
            app.dock.cfg.hide_joins=hide;
            let frame=ctx.run(RawInput{screen_rect:Some(place(0.,0.,600.,450.)),..Default::default()},|ctx|{
                CentralPanel::default().show(ctx,|ui|app.feed_view(ui,false));
            });
            let has=|value:&str|frame.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text().contains(value)));
            assert_eq!(has("Объявления"),!all);
            assert_eq!(has("@demo теперь в канале"),!hide&&!all);
            assert_eq!(has("@demo покинул канал"),!hide&&!all);
        }
    }
    #[test]
    fn beta21_short_chat_aligns_bottom(){
        fn label_y(s:&Shape)->Option<f32>{
            match s{
                Shape::Text(t) if t.galley.text().contains("Добрый день!")=>Some(t.pos.y),
                Shape::Vec(v)=>v.iter().find_map(label_y),
                _=>None,
            }
        }
        let ctx=Context::default();
        let mut app=App::new(&ctx,false);
        let c=&mut app.state.chat;c.current="a".into();c.me.id="self".into();
        c.channels.push(Channel{id:"a".into(),kind:"D".into(),..Default::default()});
        c.just_opened=true;
        c.feed.page(vec![post(1)]);
        for h in [450.,690.,350.] {
            let frame=ctx.run(RawInput{screen_rect:Some(place(0.,0.,600.,h)),..Default::default()},|ctx|{
                CentralPanel::default().show(ctx,|ui|app.feed_view(ui,false));
            });
            let y=frame.shapes.iter().find_map(|s|label_y(&s.shape)).unwrap();
            assert!(y>h-125. && y<h-26.,"{h} {y}");
        }
    }
    #[test]
    fn loading22_slow_initial_cache_and_interruption() {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.chat.current = "a".into();
        a.state.chat.me.id = "me".into();
        a.state.chat.just_opened = true;
        a.state.chat.loading = true;
        let draw = |a: &mut App, time: f64, events| {
            let out = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(place(0., 0., 600., 420.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| a.feed_view(ui, false));
                },
            );
            let mut loading = false;
            let mut line = None;
            for s in &out.shapes {
                if let Shape::Text(t) = &s.shape {
                    if t.galley.text().contains("Загружаем") {
                        loading = true;
                    }
                    if t.galley.text() == "Добрый день!" {
                        line = Some(t.pos);
                    }
                }
            }
            (loading, line)
        };
        assert_eq!(draw(&mut a, 0., vec![]), (false, None));
        assert_eq!(draw(&mut a, 0.12, vec![]), (false, None));
        assert_eq!(draw(&mut a, 0.4, vec![]), (true, None));
        assert_eq!(draw(&mut a, 5., vec![]), (true, None));
        assert!(a.state.chat.just_opened && a.state.chat.last_visible.is_none());
        a.state.chat.loading = false;
        a.state.chat.feed.page(vec![post(1)]);
        let (busy, first) = draw(&mut a, 5.1, vec![]);
        assert!(!busy && a.layout.bottom);
        let middle = draw(&mut a, 5.16, vec![]).1.unwrap();
        let last = draw(&mut a, 5.32, vec![]).1.unwrap();
        let first = first.unwrap();
        assert_eq!(first.x, last.x);
        assert!(first.y > middle.y && middle.y >= last.y && (first.y - last.y - 8.).abs() < 1.1);
        a.state.chat.loading = true;
        assert_eq!(draw(&mut a, 6., vec![]), (false, Some(last)));
        a.state.chat.feed = Default::default();
        a.state.chat.epoch += 1;
        a.state.chat.current = "b".into();
        draw(&mut a, 6.1, vec![]);
        assert!(draw(&mut a, 6.5, vec![]).0);
        a.state.chat.current = "a".into();
        a.state.chat.epoch += 1;
        assert_eq!(draw(&mut a, 6.51, vec![]), (false, None));
        a.state.chat.loading = false;
        a.state.chat.feed.page(vec![post(1)]);
        let (busy, quick) = draw(&mut a, 6.54, vec![]);
        assert!(!busy && quick.unwrap().y == last.y);
        assert_eq!(
            draw(
                &mut a,
                6.56,
                vec![
                    Event::PointerMoved(pos2(80., 160.)),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0., 10.),
                        modifiers: Default::default()
                    }
                ]
            ),
            (false, Some(last))
        );
    }
    #[test]
    fn scroll22_room_switch_frames_are_stable() {
        for (w, h, dpi, light, classic) in [
            (720., 480., 1., true, false),
            (844., 542., 1.25, false, true),
            (1056., 690., 1.5, true, false),
            (1320., 745., 2., false, false),
        ] {
            let ctx = Context::default();
            let mut a = App::new(&ctx, false);
            a.light = light;
            palette(&ctx, light);
            a.dock.cfg.classic = classic;
            a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
            let c = &mut a.state.chat;
            c.me.id = "m".repeat(26);
            c.team = "z".repeat(26);
            c.dm_scope = "fixture".into();
            let mut rooms = Vec::new();
            for (i, key) in ["a", "b", "c"].into_iter().enumerate() {
                let id = key.repeat(26);
                c.channels.push(Channel {
                    id: id.clone(),
                    team_id: c.team.clone(),
                    name: key.into(),
                    kind: ["O", "G", "P"][i].into(),
                    display_name: format!("Канал {key}"),
                    last_post_at: 6000 - i as i64,
                    ..Default::default()
                });
                c.members.insert(
                    id.clone(),
                    Membership {
                        channel_id: id.clone(),
                        ..Default::default()
                    },
                );
                rooms.push(id);
            }
            c.current = rooms[0].clone();
            let page = |n: usize| {
                (1..=if n == 2 { 80 } else { 3 })
                    .map(|i| Post {
                        id: format!("room{n}p{i}"),
                        channel_id: rooms[n].clone(),
                        message: format!("Body-{n}-{i}"),
                        ..post(i)
                    })
                    .collect::<Vec<_>>()
            };
            c.feed.page(page(0));
            c.extra
                .cache
                .entry(rooms[1].clone())
                .or_default()
                .page(page(1));
            ctx.data_mut(|d| d.insert_temp(Id::new("qa_name"), "b".to_string()));
            let mut baseline = None;
            let mut shift = vec![];
            for frame in 0..66 {
                let mut raw = RawInput {
                    screen_rect: Some(place(0., 0., w, h)),
                    time: Some(frame as f64 / 60.),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                if frame == 6 || frame == 7 {
                    let pos = ctx
                        .data(|d| d.get_temp::<Rect>(Id::new("qa_channel")))
                        .unwrap()
                        .center();
                    raw.events = vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: frame == 6,
                            modifiers: Default::default(),
                        },
                    ];
                }
                if frame == 23 {
                    a.state.open(rooms[2].clone())
                }
                if frame == 33 {
                    a.state.chat.feed.page(page(2));
                }
                if matches!(frame, 8 | 33 | 47 | 49 | 51) {
                    a.state.chat.loading = false;
                }
                if frame == 47 || frame == 49 || frame == 51 {
                    let i = if frame == 49 { 1 } else { 0 };
                    a.state.open(rooms[i].clone());
                    a.state.chat.loading = false;
                    if a.state.chat.feed.posts.is_empty() {
                        a.state.chat.feed.page(page(i));
                    }
                }
                let output = ctx.run(raw, |ctx| a.workspace(ctx));
                if frame < 3 {
                    continue;
                }
                let get = |key| ctx.data(|d| d.get_temp::<Rect>(Id::new(key))).unwrap();
                let editor = get("qa_composer");
                let feed = get("qa_main_scroll");
                assert!(
                    feed.bottom() <= editor.top() + 1.
                        && editor.bottom() <= h + 1.
                        && feed.right() <= w + 1.
                        && feed.height() > 80.
                );
                let (old_edit, old_feed) = *baseline.get_or_insert((editor, feed));
                assert!(
                    (old_edit.top() - editor.top()).abs() <= 1.
                        && (old_feed.top() - feed.top()).abs() <= 1.,
                    "{frame}: editor {editor:?}, feed {feed:?}"
                );
                let room = match frame {
                    0..=6 | 47..=48 | 51.. => 0,
                    7..=22 | 49..=50 => 1,
                    _ => 2,
                };
                assert_eq!(
                    a.state.chat.current, rooms[room],
                    "frame {frame}, width {w}"
                );
                let mut bodies = 0;
                for item in &output.shapes {
                    if let Shape::Text(t) = &item.shape
                        && t.galley.text().starts_with("Body-")
                        && t.pos.x >= feed.left()
                    {
                        bodies += 1;
                        assert!(
                            t.galley.text().starts_with(&format!("Body-{room}-")),
                            "old chat painted at {frame}"
                        );
                        assert!(
                            item.clip_rect.top() >= feed.top() - 1.
                                && item.clip_rect.bottom() <= feed.bottom() + 1.
                        );
                        if (7..=21).contains(&frame) && t.galley.text() == "Body-1-2" {
                            shift.push(t.pos);
                        }
                    }
                }
                if (23..33).contains(&frame) {
                    assert_eq!(bodies, 0)
                } else {
                    assert!(bodies > 0, "{w} {frame}");
                }
            }
            assert_eq!(shift.len(), 15);
            assert!(
                shift[0].x - shift[14].x > 5. && shift[0].x - shift[14].x < 10.,
                "{shift:?}"
            );
            for pair in shift.windows(2) {
                assert!(
                    pair[0].x + 0.5 >= pair[1].x && (pair[0].y - pair[1].y).abs() <= 1.,
                    "{shift:?}"
                );
            }
            assert!(a.layout.bottom);
        }
    }
    #[test]
    fn scroll22_buttons_and_sends_in_real_scroll_area() {
        for thread in [false, true] {
            let ctx = Context::default();
            let mut a = App::new(&ctx, false);
            let c = &mut a.state.chat;
            c.current = "a".into();
            c.me.id = "self".into();
            c.channels.push(Channel {
                id: "a".into(),
                kind: "O".into(),
                ..Default::default()
            });
            let rows = (1..=100)
                .map(|i| {
                    let mut p = post(i);
                    if thread && i > 1 {
                        p.root_id = "p1".into();
                    }
                    p
                })
                .collect::<Vec<_>>();
            if thread {
                c.panel = Panel::Thread("p1".into());
                c.results = rows;
                c.thread_ui.jump = Some("p5".into());
            } else {
                c.feed.page(rows);
                c.extra.jump = Some("p5".into());
                c.navigator.qa_targets(&post(28), &post(70));
            }
            let mut time = 0.;
            let mut draw = |a: &mut App, events: Vec<Event>| {
                time += 1. / 60.;
                let _ = ctx.run(
                    RawInput {
                        time: Some(time),
                        screen_rect: Some(place(0., 0., 620., 360.)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| a.feed_view(ui, thread));
                    },
                );
                let lane = if thread { &a.thread_layout } else { &a.layout };
                (lane.travel.offset, lane.travel.active(), lane.bottom)
            };
            let click = |key: &str, pressed: bool| {
                let pos = ctx
                    .data(|d| d.get_temp::<Rect>(Id::new(key)))
                    .expect(key)
                    .center();
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            };
            for _ in 0..15 {
                draw(&mut a, vec![]);
            }
            for (key, goal) in [
                ("qa_latest", ""),
                ("qa_missed", "p28"),
                ("qa_mention", "p70"),
            ] {
                if thread && key != "qa_latest" {
                    break;
                }
                let (start, _, _) = draw(&mut a, click(key, true));
                draw(&mut a, click(key, false));
                let mut last = start;
                let mut progress = 0;
                for i in 0..20 {
                    let (y, moving, bottom) = draw(&mut a, vec![]);
                    if moving {
                        progress += 1;
                        assert!(!bottom, "{key} thread={thread} frame={i}");
                        if !goal.is_empty() {
                            assert!(
                                !a.state
                                    .chat
                                    .quotes
                                    .highlight
                                    .as_ref()
                                    .is_some_and(|(id, _)| id == goal)
                            );
                        }
                    }
                    assert!(
                        if key == "qa_missed" {
                            y <= last + 0.6
                        } else {
                            y >= last - 0.6
                        },
                        "{key} {thread} step {i}: {last} -> {y}"
                    );
                    last = y;
                }
                assert!(
                    progress >= 6 && (last - start).abs() > 100.,
                    "{key} {thread} frames={progress} {start}..{last}"
                );
                let (_, active, bottom) = draw(&mut a, vec![]);
                assert!(!active);
                if goal.is_empty() {
                    assert!(bottom)
                } else {
                    assert_eq!(a.state.chat.quotes.highlight.as_ref().unwrap().0, goal);
                    let row = a
                        .layout
                        .rows
                        .iter()
                        .find(|r| r.signature.0 == goal)
                        .unwrap();
                    assert!(
                        (row.y + row.h
                            - row.footer_h
                            - row.inner_h * 0.5
                            - last
                            - a.layout.viewport * 0.5)
                            .abs()
                            < 2.
                    );
                }
            }
            if thread {
                a.state.chat.thread_ui.jump = Some("p12".into())
            } else {
                a.state.chat.extra.jump = Some("p12".into())
            }
            for _ in 0..20 {
                draw(&mut a, vec![]);
            }
            let mut p = post(101);
            p.user_id = "self".into();
            p.pending_post_id = "send1".into();
            if thread {
                p.root_id = "p1".into();
            }
            let slot = crate::controller::slot("a", &p.root_id);
            a.state.chat.outbox.insert(
                slot,
                crate::controller::Pending {
                    key: p.pending_post_id.clone(),
                    started: std::time::Instant::now(),
                    file: None,
                    quote: None,
                    wire: p.message.clone(),
                    text: p.message.clone(),
                    root: p.root_id.clone(),
                    state: crate::controller::Delivery::Sending,
                },
            );
            a.state.qa_post(&p, !thread);
            assert!(draw(&mut a, vec![]).1);
            for i in 0..20 {
                if i == 4 {
                    a.state.qa_post(&p, thread);
                }
                if i == 7 && !thread {
                    a.state.chat.feed.upsert(post(102));
                }
                draw(&mut a, vec![]);
            }
            assert!(draw(&mut a, vec![]).2);
            if thread {
                continue;
            }
            a.state.chat.extra.jump = Some("p13".into());
            assert!(draw(&mut a, vec![]).1);
            let (_, active, _) = draw(
                &mut a,
                vec![
                    Event::PointerMoved(pos2(200., 120.)),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0., 43.),
                        modifiers: Default::default(),
                    },
                ],
            );
            assert!(!active);
            for _ in 0..30 {
                draw(&mut a, vec![]);
            }
            assert!(a.layout.travel.offset > a.layout.height * 0.8);
            ctx.style_mut(|s| s.animation_time = 0.);
            a.state.chat.extra.jump = Some("p13".into());
            assert!(!draw(&mut a, vec![]).1);
            assert!(a.layout.travel.offset < a.layout.height * 0.2);
        }
    }
    #[test]
    fn position_open_unread_rendered(){
        let ctx=Context::default();
        let mut app=App::new(&ctx,false);
        let draw=|a:&mut App,w:f32,h:f32,thread:bool|{
            let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,w,h)),..Default::default()},|ctx|{
                CentralPanel::default().show(ctx,|ui|a.feed_view(ui,thread));
            });
        };
        for (i,n) in [1,10,100,1000,1500].into_iter().enumerate(){
            let c=&mut app.state.chat;*c=Chat::default();c.current="a".into();c.me.id="me".into();c.epoch=10+i as u64;
            c.channels.push(Channel{id:"a".into(),kind:["D","G","P","O","G"][i].into(),..Default::default()});
            c.just_opened=true;c.extra.unread=post(40).create_at;c.loading=true;
            c.feed.page((1..=35).map(post).collect());
            draw(&mut app,710.,450.,false);
            assert!(app.state.chat.just_opened);
            let c=&mut app.state.chat;c.loading=false;c.feed.page((36..=40+n.min(1100)).map(post).collect());
            draw(&mut app,710.,450.,false);draw(&mut app,710.,450.,false);
            let (id,delta)=app.state.chat.last_visible.clone().unwrap();
            let y=app.layout.offset(&id,delta).unwrap();
            let row=app.layout.rows.iter().find(|r|r.unread).unwrap();
            assert_eq!(row.signature.0,"p41");
            let center=row.y+row.h-row.inner_h*0.5-row.footer_h-y;
            if n==1 { assert!(app.layout.bottom && center>app.layout.viewport*0.7); } else {assert!((center-app.layout.viewport*0.5).abs()<4.,"n={n} center={center} h={}",app.layout.viewport);}
            if n>1{
                let c=&mut app.state.chat;
                c.feed.posts[6].message="Переносы и изменения ".repeat(120);c.feed.posts[6].update_at+=1;c.feed.version+=1;
                draw(&mut app,500.,400.,false);
                assert_eq!(app.state.chat.last_visible.as_ref().unwrap().0,id);
            }
            app.state.chat.go_end=true;draw(&mut app,500.,400.,false);assert!(app.layout.bottom);
        }
        let c=&mut app.state.chat;c.panel=Panel::Thread("p1".into());c.thread_ui.opening=true;c.thread_ui.edge=post(38).create_at;
        c.results=(2..90).map(|i|Post{root_id:"p1".into(),..post(i)}).collect();
        draw(&mut app,360.,402.,true);
        assert_eq!(app.thread_layout.rows.iter().find(|r|r.unread).unwrap().signature.0,"p39");
        assert!(!app.thread_layout.bottom);
    }
    #[test]
    fn deleted_marker_uses_message_lane_and_responsive_time() {
        let ctx = Context::default();
        let mut c = Chat::default();
        c.me.id = "self".into();
        for (i,author) in ["other","self",""].into_iter().enumerate() {
            c.removals.record(matterflow::removals::Position {
                id: i.to_string(), channel_id:"test".into(), author:author.into(), create_at:12,
                ..Default::default()
            });
        }
        let _ = ctx.run(Default::default(),|ctx|{
            CentralPanel::default().show(ctx,|ui|{
                for (width,classic,direct) in [(380.,false,false),(380.,true,true),(170.,false,true)] {
                    let key=LayoutKey{classic,direct,..Default::default()};
                    let mut layout=LayoutCache::default();
                    for i in 0..3 {
                        layout.push_removed(ui,&c,&key,width,&i.to_string(),100);
                        let d=&layout.deletions[i];
                        let x=lane_x(0.,width,d.w,d.own,0.);
                        assert_eq!(d.own,i==1&&!classic);
                        assert_eq!(d.header,i!=2&&(classic||!direct&&i==0));
                        if d.own{assert_eq!(x+d.w,width)}else{assert_eq!(x,GUTTER)}
                        assert_eq!(d.split,width<200.);
                        if i>0{let prev=&layout.deletions[i-1];assert!(d.y>=prev.y+prev.h);}
                    }
                }
            });
        });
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
