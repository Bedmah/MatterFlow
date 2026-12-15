//! Local views never change a channel's server category. Server order is authoritative.
use super::chats::{allowed, category_title, stamp, unread};
use super::*;
use crate::controller::Chat;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
pub(super) type Folders = HashMap<String, Prefs>;
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Prefs {
    #[serde(default = "legacy_folders")]
    legacy: bool,
    enabled: HashSet<String>,
    active: String,
    hidden: HashSet<String>,
    pins: HashSet<String>,
    icons: HashMap<String, usize>,
    order: Vec<String>,
    sort: HashMap<String, String>,
    manual: HashMap<String, Vec<String>>,
    smart: Vec<Smart>,
    serial: u64,
}
fn legacy_folders() -> bool {
    true
}
impl Prefs {
    fn visible(&self, f: &Folder, c: &Chat) -> bool {
        if f.key == "all" {
            return true;
        }
        if self.hidden.contains(&f.key) {
            return false;
        }
        if self.legacy {
            return f.key != "muted" || self.enabled.contains(&f.key);
        }
        self.enabled.contains(&f.key)
            || f.key.starts_with("local-")
            || f.server
                .is_some_and(|i| c.extra.categories[i].kind == "custom")
    }
    fn mine(&mut self, c: &Chat) {
        self.legacy = false;
        self.enabled.clear();
        self.hidden.retain(|key| {
            !key.starts_with("local-")
                && !c
                    .extra
                    .categories
                    .iter()
                    .any(|a| a.id == *key && a.kind == "custom")
        });
        self.active = "all".into()
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Smart {
    id: String,
    title: String,
    any: u16,
    except: u16,
    include: HashSet<String>,
    exclude: HashSet<String>,
}
impl Smart {
    fn matches(&self, id: &str, bits: u16) -> bool {
        !self.exclude.contains(id)
            && (self.include.contains(id)
                || (self.any == 0 && self.include.is_empty() || self.any & bits != 0)
                    && self.except & bits == 0)
    }
    fn add(&mut self, ids: &[String]) {
        for id in ids {
            self.exclude.remove(id);
            self.include.insert(id.clone());
        }
    }
}
#[derive(Default)]
pub(super) struct State {
    pub(super) drag: Option<(String, usize)>,
    pending: Option<(Vec<String>, Vec<String>)>,
    scope: String,
    category: Option<Category>,
    selected: HashSet<String>,
    held: String,
    editor: Option<Smart>,
    search: String,
    pub(super) manage: bool,
    from_list: bool,
    picker: Option<Picker>,
    icon: Option<usize>,
    pub(super) discussion_filter: u8,
}
const ICONS: &[&str] = &[
    "inbox",
    "bell",
    "at-sign",
    "message-circle",
    "users-round",
    "hash",
    "code",
    "star",
    "messages-square",
    "folder-open",
    "pin",
    "calendar-days",
    "bookmark",
    "life-buoy",
    "list-filter",
    "lock",
    ":rocket",
    ":heart",
    ":fire",
    ":eyes",
    ":tada",
    ":coffee",
    ":bulb",
    ":zap",
    ":sparkles",
    ":house",
    ":white_check_mark",
    ":globe_with_meridians",
];
fn icon(ui: &Ui, m: &mut media::Media, c: &Chat, i: usize, p: Pos2, tint: Color32) {
    let name = ICONS.get(i).unwrap_or(&"folder-open");
    if let Some(key) = name.strip_prefix(':') {
        popup::glyph(ui, m, c, key, p, 21.)
    } else {
        mark(ui, p, name, 21., tint)
    }
}
fn labels(l: Lang) -> [&'static str; 8] {
    [
        l.t("Личные", "Direct"),
        l.t("Группы", "Groups"),
        l.t("Каналы", "Channels"),
        l.t("Боты", "Bots"),
        l.t("Непрочитанные", "Unread"),
        l.t("Упоминания", "Mentions"),
        l.t("Без звука", "Muted"),
        l.t("Избранное", "Favorites"),
    ]
}
fn bits(c: &Chat, ch: &Channel, fav: bool) -> u16 {
    let m = c.members.get(&ch.id);
    let bot = ch
        .peer(&c.me.id)
        .and_then(|u| c.users.get(u))
        .is_some_and(|u| u.is_bot);
    let kind = match ch.kind.as_str() {
        "D" => {
            if bot {
                8
            } else {
                1
            }
        }
        "G" => 2,
        _ => 4,
    };
    kind | (unread(c, ch) as u16) << 4
        | (m.is_some_and(|v| v.mention_count > 0) as u16) << 5
        | (m.is_some_and(|v| v.notify_props["mark_unread"] == "mention") as u16) << 6
        | (fav as u16) << 7
}
pub(super) fn badge(ui: &Ui, pos: Pos2, n: i64, mention: bool, muted: bool) -> f32 {
    if n <= 0 && !mention {
        return 0.;
    }
    let label = format!(
        "{}{}",
        if mention { "@" } else { "" },
        if n > 999 {
            "999+".into()
        } else if n > 0 {
            n.to_string()
        } else {
            String::new()
        }
    );
    let g = ui
        .painter()
        .layout_no_wrap(label, semibold(11.), Color32::WHITE);
    let w = (g.size().x + 10.).max(18.);
    let rect = place(pos.x - w, pos.y - 9., w, 18.);
    ui.painter().rect_filled(
        rect,
        9,
        if mention {
            Color32::from_rgb(188, 71, 91)
        } else if muted {
            Color32::from_rgb(101, 119, 135)
        } else {
            Color32::from_rgb(30, 119, 193)
        },
    );
    ui.painter()
        .galley(rect.center() - g.size() * 0.5, g, Color32::WHITE);
    w
}
pub(super) fn time(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let date = stamp(ms, true);
    if date == stamp(jiff::Timestamp::now().as_millisecond(), true) {
        stamp(ms, false)
    } else {
        date
    }
}
struct Folder {
    key: String,
    title: String,
    icon: usize,
    server: Option<usize>,
    items: Vec<usize>,
    unread: i64,
    mentioned: bool,
}
impl Folder {
    fn new(key: &str, title: &str, icon: usize) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            icon,
            server: None,
            items: vec![],
            unread: 0,
            mentioned: false,
        }
    }
    fn push(&mut self, i: usize, n: i64, mention: bool) {
        self.items.push(i);
        self.unread += n;
        self.mentioned |= mention
    }
}
fn views(c: &Chat, l: Lang, p: &Prefs) -> Vec<Folder> {
    let names = labels(l);
    let mut v = vec![
        Folder::new("all", l.t("Все", "All"), 0),
        Folder::new("unread", l.t("Непрочитанные", "Unread"), 1),
        Folder::new("mention", l.t("Упоминания", "Mentions"), 2),
        Folder::new("dm", names[0], 3),
        Folder::new("groups", names[1], 4),
        Folder::new("channels", names[2], 5),
        Folder::new("bots", names[3], 6),
        Folder::new("muted", l.t("Без звука", "Muted"), 15),
    ];
    let mut map = HashMap::new();
    for (i, cat) in c.extra.categories.iter().enumerate() {
        let mut f = Folder::new(&cat.id, &category_title(l, cat), 9);
        f.server = Some(i);
        match cat.kind.as_str() {
            "favorites" => f.icon = 7,
            "channels" => {
                f.title = l.t("Без папки", "Unsorted").into();
                f.icon = 9
            }
            "direct_messages" => {
                f.title = l.t("Диалоги", "Dialogs").into();
                f.icon = 3
            }
            _ => {}
        }
        for id in &cat.channel_ids {
            map.entry(id.as_str())
                .or_insert_with(Vec::new)
                .push(v.len())
        }
        v.push(f);
    }
    let start = v.len();
    for s in &p.smart {
        v.push(Folder::new(&s.id, &s.title, 14))
    }
    for (i, ch) in c.channels.iter().enumerate() {
        let slots = map.get(ch.id.as_str()).map_or(&[][..], Vec::as_slice);
        let b = bits(c, ch, slots.iter().any(|k| v[*k].icon == 7));
        let hidden = match ch.peer(&c.me.id) {
            Some(u) => c.extra.pref("direct_channel_show", u) == Some("false"),
            None => ch.kind == "G" && c.extra.pref("group_channel_show", &ch.id) == Some("false"),
        };
        if hidden && b & 16 == 0 && ch.id != c.current {
            continue;
        }
        let n = c.unread_count(ch);
        let mut add = |k: usize| v[k].push(i, n, b & 32 != 0);
        add(0);
        for (k, flag) in [16, 32, 1 | 8, 2, 4, 8, 64].into_iter().enumerate() {
            if b & flag != 0 {
                add(k + 1)
            }
        }
        for k in slots {
            add(*k)
        }
        for (k, s) in p.smart.iter().enumerate() {
            if s.matches(&ch.id, b) {
                add(start + k)
            }
        }
    }
    if c.extra.crt {
        let mut f = Folder::new("threads", l.t("Обсуждения", "Threads"), 8);
        f.unread = c.thread_unread();
        f.mentioned = c.extra.tracked.iter().any(|t| {
            t.unread_mentions > 0 && !t.post.as_ref().is_some_and(|p| c.inline(&p.channel_id))
        });
        v.insert(1, f)
    }
    // Saved order has anonymous server slots, filled with the latest server order.
    v.sort_by_key(|f| match f.key.as_str() {
        "all" => 0,
        "threads" => 1,
        "unread" => 2,
        "mention" => 3,
        _ if f.key.starts_with("local-") => 4,
        _ if f.server.is_some() => 5,
        _ => 6,
    });
    let mut order = p.order.iter().enumerate().filter(|(_, s)| s.is_empty());
    let mut rank = HashMap::new();
    for (i, f) in v.iter().enumerate() {
        let pos = if f.server.is_some() {
            order.next().map(|(i, _)| i)
        } else {
            p.order.iter().position(|k| k == &f.key)
        };
        rank.insert(f.key.clone(), pos.unwrap_or(p.order.len() + i));
    }
    v.sort_by_key(|f| rank[&f.key]);
    v
}
#[derive(Clone)]
struct Chats(Vec<String>);
#[derive(Clone)]
struct Tab(String);
fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_owned());
    }
}
fn sort(f: &Folder, c: &Chat, p: &Prefs, ids: &mut [usize]) {
    let cat = f.server.map(|i| &c.extra.categories[i]);
    let order = cat
        .map(|a| a.sorting.as_str())
        .or_else(|| p.sort.get(&f.key).map(String::as_str))
        .unwrap_or("recent");
    match order {
        "manual" => {
            if let Some(list) = cat.map(|v| &v.channel_ids).or_else(|| p.manual.get(&f.key)) {
                let rank: HashMap<_, _> = list.iter().enumerate().map(|(i, k)| (k, i)).collect();
                ids.sort_by_key(|i| rank.get(&c.channels[*i].id).copied().unwrap_or(usize::MAX))
            }
        }
        "recent" => ids.sort_by_key(|i| {
            std::cmp::Reverse(
                if c.channels[*i].last_post_at == 0 && c.channels[*i].id == c.current {
                    i64::MAX
                } else {
                    c.channels[*i].last_post_at
                },
            )
        }),
        _ if order.is_empty() && cat.is_some_and(|v| v.kind == "direct_messages") => ids
            .sort_by_key(|i| {
                std::cmp::Reverse(
                    if c.channels[*i].last_post_at == 0 && c.channels[*i].id == c.current {
                        i64::MAX
                    } else {
                        c.channels[*i].last_post_at
                    },
                )
            }),
        _ => ids.sort_by_cached_key(|i| c.channels[*i].title(&c.me.id, &c.users).to_lowercase()),
    }
    if !p.pins.is_empty() {
        ids.sort_by_key(|i| !p.pins.contains(&c.channels[*i].id))
    }
}
fn target(cat: &Category, c: &Chat, ids: &[String]) -> bool {
    !ids.is_empty()
        && ids.iter().all(|id| {
            c.channels
                .iter()
                .find(|ch| ch.id == *id)
                .is_some_and(|ch| allowed(cat, ch))
        })
}
fn move_menu(
    ui: &mut Ui,
    l: Lang,
    c: &Chat,
    p: &mut Prefs,
    ids: &[String],
    cmd: &mut Option<Command>,
) {
    ui.menu_button(l.t("Переместить", "Move to"), |ui| {
        ScrollArea::vertical().max_height(290.).show(ui, |ui| {
            for a in c.extra.categories.iter().filter(|a| target(a, c, ids)) {
                if ui.button(category_title(l, a)).clicked() {
                    *cmd = Some(c.extra.moved_many(ids, &a.id, None));
                    ui.close()
                }
            }
        });
    });
    if !p.smart.is_empty() {
        ui.menu_button(
            l.t("Добавить в фильтр", "Include in filter"),
            |ui| {
                ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                    for a in &mut p.smart {
                        if ui.button(&a.title).clicked() {
                            a.add(ids);
                            ui.close()
                        }
                    }
                });
            },
        );
    }
}
#[allow(clippy::too_many_arguments)]
fn folder_menu(
    ui: &mut Ui,
    l: Lang,
    f: &Folder,
    c: &Chat,
    p: &mut Prefs,
    nav: &mut State,
    m: &mut media::Media,
    cmd: &mut Option<Command>,
) {
    let t = |a, b| l.t(a, b);
    let cat = f.server.map(|i| &c.extra.categories[i]);
    ui.set_max_width(260.);
    ui.label(title(&f.title, 14.));
    if !f.items.is_empty() && cat.is_none_or(|a| a.kind != "managed") {
        if ui.button(t("Прочитать всё", "Mark all read")).clicked() {
            *cmd = Some(Command::ReadChannels(
                f.items.iter().map(|i| c.channels[*i].id.clone()).collect(),
            ));
            ui.close()
        }
        ui.menu_button(t("Сортировка", "Sort"), |ui| {
            for (k, label) in [
                ("recent", t("По активности", "Recent")),
                ("alpha", t("По алфавиту", "Name")),
                ("manual", t("Вручную", "Manual")),
            ] {
                if ui
                    .selectable_label(
                        cat.map(|a| &a.sorting)
                            .or_else(|| p.sort.get(&f.key))
                            .map_or("recent", String::as_str)
                            == k,
                        label,
                    )
                    .clicked()
                {
                    if let Some(a) = cat {
                        let mut a = a.clone();
                        a.sorting = k.into();
                        *cmd = Some(Command::Category(a))
                    } else {
                        p.sort.insert(f.key.clone(), k.into());
                    }
                    ui.close()
                }
            }
        });
    }
    if let Some(a) = cat
        && a.kind != "managed"
    {
        if a.kind != "direct_messages"
            && ui
                .button(if a.muted {
                    t("Включить уведомления", "Unmute")
                } else {
                    t("Выключить уведомления", "Mute folder")
                })
                .clicked()
        {
            let mut a = a.clone();
            a.muted = !a.muted;
            *cmd = Some(Command::Category(a));
            ui.close()
        }
        if a.kind == "custom"
            && ui
                .button(t("Название и удаление", "Rename or delete"))
                .clicked()
        {
            nav.category = Some(a.clone());
            ui.close()
        }
    }
    if let Some(a) = p.smart.iter().find(|s| s.id == f.key)
        && ui.button(t("Изменить фильтр", "Edit filter")).clicked()
    {
        nav.editor = Some(a.clone());
        ui.close()
    }
    ui.menu_button(t("Значок", "Icon"), |ui| {
        for row in 0..ICONS.len().div_ceil(7) {
            ui.horizontal(|ui| {
                for i in row * 7..((row + 1) * 7).min(ICONS.len()) {
                    let (r, b) = ui.allocate_exact_size(Vec2::splat(27.), Sense::click());
                    if b.hovered() {
                        ui.painter().rect_filled(r, 5, selected_color());
                    }
                    icon(ui, m, c, i, r.center(), txt_color());
                    if b.clicked() {
                        p.icons.insert(f.key.clone(), i);
                        ui.close()
                    }
                }
            });
        }
    });
    if f.key != "all" && ui.button(t("Скрыть", "Hide")).clicked() {
        p.hidden.insert(f.key.clone());
        ui.close()
    }
    if ui.button(t("Настроить папки", "Manage folders")).clicked() {
        nav.manage = true;
        ui.close()
    }
}

fn reorder(
    views: &[Folder],
    c: &Chat,
    p: &mut Prefs,
    from: &str,
    to: &str,
    cmd: &mut Option<Command>,
) {
    let mut order: Vec<_> = views.iter().collect();
    if let (Some(a), Some(b)) = (
        order.iter().position(|v| v.key == from),
        order.iter().position(|v| v.key == to),
    ) {
        let item = order.remove(a);
        order.insert(b, item);
        let ids: Vec<_> = order
            .iter()
            .filter(|v| v.server.is_some())
            .map(|v| v.key.clone())
            .collect();
        if ids.iter().ne(c.extra.categories.iter().map(|a| &a.id)) {
            *cmd = Some(Command::Order(ids))
        }
        p.order = order
            .iter()
            .map(|v| {
                if v.server.is_some() {
                    String::new()
                } else {
                    v.key.clone()
                }
            })
            .collect();
    }
}
struct Picker {
    minus: bool,
    copy: Smart,
}
const TYPES: [usize; 8] = [3, 4, 5, 6, 1, 2, 15, 7];
fn chip(
    ui: &mut Ui,
    m: &mut media::Media,
    c: &Chat,
    name: &str,
    index: usize,
    ch: Option<&Channel>,
    checked: Option<bool>,
) -> bool {
    let (r, b) = kit::line(ui, 36.);
    let at = r.left_center() + vec2(18., 0.);
    if let Some(ch) = ch {
        if let Some(u) = ch.peer(&c.me.id).and_then(|id| c.users.get(id)) {
            m.face(ui, at, 14., u, None)
        } else {
            chats::avatar(ui, at, 14., name, &ch.id)
        }
    } else {
        icon(ui, m, c, index, at, acc_color());
    }
    truncated(
        ui,
        r.left_center() + vec2(42., 0.),
        name,
        font(15.),
        txt_color(),
        r.width() - 84.,
    );
    let right = r.right_center() - vec2(17., 0.);
    if let Some(on) = checked {
        kit::check(ui, right, on)
    } else {
        mark(ui, right, "x", 16., dim_color())
    }
    b.on_hover_text(name).clicked()
}
fn picker(ctx: &Context, l: Lang, s: &Controller, nav: &mut State, m: &mut media::Media) {
    let Some(mut pending) = nav.picker.take() else {
        return;
    };
    let c = &s.chat;
    let minus = pending.minus;
    let t = |a, b| l.t(a, b);
    let mut back = false;
    let mut save = false;
    let modal = kit::modal("pick-chats").show(ctx, |ui| {
        kit::sheet(ctx, ui, 456.);
        let (a, b) = kit::heading(
            ui,
            l,
            if minus {
                t("Исключения", "Exclusions")
            } else {
                t("Добавить чаты", "Add chats")
            },
            true,
        );
        back = a || b;
        kit::search(ui, &mut nav.search, t("Поиск по чатам", "Find chats"));
        let q = nav.search.trim().to_lowercase();
        let copy = &mut pending.copy;
        let (set, other, flags) = if minus {
            (&mut copy.exclude, &mut copy.include, &mut copy.except)
        } else {
            (&mut copy.include, &mut copy.exclude, &mut copy.any)
        };
        let list: Vec<_> = c
            .channels
            .iter()
            .filter(|ch| {
                q.is_empty()
                    || ch.title(&c.me.id, &c.users).to_lowercase().contains(&q)
                    || ch.name.to_lowercase().contains(&q)
                    || ch
                        .peer(&c.me.id)
                        .and_then(|id| c.users.get(id))
                        .is_some_and(|u| u.username.to_lowercase().contains(&q))
            })
            .collect();
        let types = if q.is_empty() { 8 } else { 0 };
        kit::scroll(ctx, ("select", minus, &q), 216.).show_rows(
            ui,
            36.,
            list.len() + types,
            |ui, range| {
                for i in range {
                    if i < types {
                        if i == 0 || i == 6 {
                            qa_rect(
                                ui,
                                s,
                                if i == 0 { "qa_dm_rule" } else { "qa_mute_rule" },
                                Rect::from_min_size(
                                    ui.cursor().min,
                                    vec2(ui.available_width(), 36.),
                                ),
                            );
                        }

                        if chip(
                            ui,
                            m,
                            c,
                            labels(l)[i],
                            TYPES[i],
                            None,
                            Some(*flags & (1 << i) != 0),
                        ) {
                            *flags ^= 1 << i;
                        }
                    } else {
                        let ch = list[i - types];
                        if chip(
                            ui,
                            m,
                            c,
                            &ch.title(&c.me.id, &c.users),
                            0,
                            Some(ch),
                            Some(set.contains(&ch.id)),
                        ) {
                            other.remove(&ch.id);
                            toggle(set, &ch.id)
                        }
                    }
                }
            },
        );
        if list.is_empty() && types == 0 {
            kit::empty(ui, "search", t("Чаты не найдены", "No matches"))
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(small(format!(
                "{}  {}",
                t("Выбрано", "Selected"),
                set.len() + flags.count_ones() as usize
            )));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = ui.add(primary(t("Готово", "Done")));
                qa_rect(ui, s, "qa_picked", ok.rect);
                save = ok.clicked();
            });
        });
    });
    if save {
        nav.editor = Some(pending.copy)
    } else if !back && !modal.should_close() {
        nav.picker = Some(pending);
        return;
    }
    nav.search.clear();
}
fn editor(
    ctx: &Context,
    l: Lang,
    s: &Controller,
    p: &mut Prefs,
    nav: &mut State,
    m: &mut media::Media,
) {
    if nav.picker.is_some() {
        picker(ctx, l, s, nav, m);
        return;
    }
    let Some(mut smart) = nav.editor.take() else {
        return;
    };
    let c = &s.chat;
    let t = |a, b| l.t(a, b);
    let mut close = false;
    let mut save = false;
    let mut ico = nav
        .icon
        .unwrap_or_else(|| *p.icons.get(&smart.id).unwrap_or(&14));
    let modal=kit::modal("smart-folder").show(ctx,|ui|{
 kit::sheet(ctx,ui,464.);
 ui.horizontal(|ui|{
 close=tool(ui,"arrow-left",t("Назад","Back"),32.).clicked();
 let(r,_)=ui.allocate_exact_size(vec2(ui.available_width()-122.,36.),Sense::hover());
 truncated(ui,r.left_center(),if smart.id.is_empty(){t("Новая папка","New folder")}else{t("Редактирование папки","Edit folder")},semibold(18.),txt_color(),r.width());
 save=ui.add_enabled(!smart.title.trim().is_empty(),primary(t("Сохранить","Save"))).clicked();
 });
 kit::scroll(ctx,"rules",130.).show(ui,|ui|{
 ui.horizontal(|ui|{
 let(r,b)=ui.allocate_exact_size(Vec2::splat(38.),Sense::click());
 ui.painter().rect_filled(r,10,selected_color());icon(ui,m,c,ico,r.center(),acc_color());
 Popup::menu(&b).show(|ui|{
 for j in 0..ICONS.len().div_ceil(7){ui.horizontal(|ui|{
 for i in j*7..((j+1)*7).min(ICONS.len()){
 let(r,b)=ui.allocate_exact_size(Vec2::splat(26.),Sense::click());
 icon(ui,m,c,i,r.center(),if b.hovered(){acc_color()}else{txt_color()});if b.clicked(){ico=i;ui.close()}
 }});}
 });
 let edit=ui.add(TextEdit::singleline(&mut smart.title).char_limit(90).margin(10).desired_width(f32::INFINITY).hint_text(t("Название папки","Folder name")));
 qa_rect(ui,s,"qa_folder_title",edit.rect);
 });
 for minus in [false,true]{
 kit::section(ui,if minus{t("Исключённые чаты","Excluded chats")}else{t("Включённые чаты","Included chats")});
 let b=kit::row(ui,"plus",if minus{t("Добавить исключения","Add exclusions")}else{t("Добавить чаты","Add chats")},"");
 qa_rect(ui,s,if minus{"qa_except"}else{"qa_include"},b.rect);
 if b.clicked(){nav.picker=Some(Picker{minus,copy:smart.clone()})}
 let(flags,set)=if minus{(&mut smart.except,&mut smart.exclude)}else{(&mut smart.any,&mut smart.include)};
 for (i,label) in labels(l).iter().enumerate(){if *flags&(1<<i)!=0&&chip(ui,m,c,label,TYPES[i],None,None){*flags^=1<<i;}}
 set.retain(|id|c.channels.iter().find(|ch|ch.id==*id).is_none_or(|ch|!chip(ui,m,c,&ch.title(&c.me.id,&c.users),0,Some(ch),None)));
 ui.separator();
 }
 ui.label(small(t("Подходит любое из условий. Исключения по типу не влияют на чаты, добавленные вручную. Папка хранится на этом устройстве.","Matches any rule. Explicit chats override type exclusions. Stored on this device.")));
 let fav=c.extra.categories.iter().find(|a|a.kind=="favorites");
 let matching:Vec<_>=c.channels.iter().filter(|ch|smart.matches(&ch.id,bits(c,ch,fav.is_some_and(|a|a.channel_ids.contains(&ch.id))))).collect();
 ui.collapsing(format!("{}  ·  {}",t("Просмотр результата","Preview"),matching.len()),|ui|{
 for ch in matching.iter().take(30){ui.add(Label::new(ch.title(&c.me.id,&c.users)).truncate());}
 if matching.len()>30{ui.label(small(format!("+ {}",matching.len()-30)));}
 });
 if !smart.id.is_empty(){ui.menu_button(RichText::new(t("Удалить папку","Delete folder")).color(bad_color()),|ui|{
 ui.label(t("Чаты останутся на месте.","Chats will be kept."));
 if ui.add(button(t("Подтвердить удаление","Confirm deletion"))).clicked(){
 p.smart.retain(|a|a.id!=smart.id);p.order.retain(|k|k!=&smart.id);
 p.manual.remove(&smart.id);p.sort.remove(&smart.id);p.icons.remove(&smart.id);p.hidden.remove(&smart.id);
 if p.active==smart.id{p.active="all".into()}
 close=true;ui.close();}
 });}
 });});
    if save {
        if smart.id.is_empty() {
            p.serial += 1;
            smart.id = format!("local-{}", p.serial);
        }
        smart.title = smart.title.trim().to_owned();
        p.icons.insert(smart.id.clone(), ico);
        if let Some(old) = p.smart.iter_mut().find(|a| a.id == smart.id) {
            *old = smart
        } else {
            p.active = smart.id.clone();
            p.smart.push(smart)
        }
    } else if !close && !modal.should_close() {
        nav.icon = Some(ico);
        nav.editor = Some(smart);
        return;
    }
    nav.icon = None;
    nav.manage = nav.from_list && !save;
    nav.from_list = false;
}
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    m: &mut media::Media,
    s: &Controller,
    l: Lang,
    ch: &Channel,
    p: &Prefs,
    selected: bool,
    avatar: bool,
    cards: bool,
    h: f32,
) -> Response {
    let c = &s.chat;
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), h));
    let b = ui
        .interact(
            r,
            ui.make_persistent_id(("chat", &ch.id)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let title = ch.title(&c.me.id, &c.users);
    let peer = ch.peer(&c.me.id);
    if peer.is_some() {
        qa_rect(ui, s, "qa_dm", r)
    }
    if s.isolated
        && ui
            .ctx()
            .data(|d| d.get_temp::<String>(Id::new("qa_name")))
            .as_ref()
            == Some(&ch.name)
    {
        qa_rect(ui, s, "qa_channel", r)
    }
    let active = !c.parked_chat && ch.id == c.current;
    let flags = bits(c, ch, false);
    let muted = flags & 64 != 0;
    if active || selected || b.hovered() {
        ui.painter().rect_filled(
            r.shrink2(vec2(4., 1.)),
            8,
            if active || selected {
                selected_color()
            } else {
                field_color()
            },
        );
    }
    let mid = r.center().y;
    let at = pos2(if avatar { r.center().x } else { r.left() + 31. }, mid);
    let radius = (h * 0.34).min(20.);
    if selected {
        ui.painter().circle_filled(at, radius, acc_color());
        mark(ui, at, "check", 18., surface_color())
    } else if let Some(u) = peer.and_then(|id| c.users.get(id)) {
        m.face(ui, at, radius, u, c.extra.presence.get(&u.id))
    } else if avatar {
        chats::avatar(ui, at, radius, &title, &ch.id);
        if ch.kind == "P" && c.unread_count(ch) == 0 {
            let lock = at + vec2(14., 12.);
            ui.painter().circle_filled(lock, 8., surface_color());
            mark(ui, lock, "lock", 12., dim_color())
        }
    } else {
        ui.painter().circle_filled(
            at,
            radius,
            if active {
                surface_color()
            } else {
                field_color()
            },
        );
        mark(
            ui,
            at,
            match ch.kind.as_str() {
                "G" => "users-round",
                "P" => "lock",
                _ => "hash",
            },
            18.,
            if active { acc_color() } else { dim_color() },
        );
    }
    let n = c.unread_count(ch);
    if avatar {
        badge(
            ui,
            pos2(r.right() - 4., mid + 13.),
            n,
            flags & 32 != 0,
            muted,
        );
        return b.on_hover_text(title);
    }
    let x = r.left() + 62.;
    let end = r.right() - 14.;
    let y = mid - 10.;
    let clock = time(ch.last_post_at);
    let clock_rect = ui.painter().text(
        pos2(end, y),
        Align2::RIGHT_CENTER,
        clock,
        font(11.5),
        if n > 0 && !muted {
            acc_color()
        } else {
            dim_color()
        },
    );
    let mut right = clock_rect.left() - 7.;
    for (flag, key) in [(muted, "bell-off"), (p.pins.contains(&ch.id), "pin")] {
        if flag {
            right -= 16.;
            mark(ui, pos2(right + 7., y), key, 13., dim_color())
        }
    }
    super::status::name(
        ui,
        m,
        c,
        peer.and_then(|id| c.users.get(id)),
        l,
        pos2(x, y),
        &title,
        semibold(14.5),
        txt_color(),
        right - x,
    );
    let w = badge(ui, pos2(end, mid + 11.), n, flags & 32 != 0, muted);
    let draft = c.drafts.get(&ch.id);
    let cached = if active {
        Some(&c.feed)
    } else {
        c.extra.cache.get(&ch.id)
    }
    .and_then(|v| v.posts.last())
    .filter(|v| v.create_at >= ch.last_post_at || active && !c.extra.context && !c.loading);
    let last = cached
        .into_iter()
        .chain(
            c.extra
                .snippets
                .get(&ch.id)
                .filter(|v| v.create_at >= ch.last_post_at),
        )
        .max_by_key(|v| v.create_at);
    let preview = if !draft.is_empty() {
        format!("{}  {}", l.t("Черновик", "Draft"), snippet(draft))
    } else if let Some(post) = last {
        let value = post_snippet(s, post, l, cards);
        if peer.is_some() || post.user_id.is_empty() {
            value
        } else {
            format!("{} · {value}", c.name(&post.user_id))
        }
    } else if ch.kind == "D" {
        peer.and_then(|u| c.users.get(u))
            .map_or_else(String::new, |u| format!("@{}", u.username))
    } else if !ch.header.is_empty() {
        snippet(&ch.header)
    } else if ch.kind == "G" {
        l.t("Группа", "Group").into()
    } else {
        format!("#{}", ch.name)
    };
    truncated(
        ui,
        pos2(x, mid + 11.),
        &preview,
        font(13.),
        if draft.is_empty() {
            dim_color()
        } else {
            bad_color()
        },
        end - x - w - 4.,
    );
    b
}
pub(super) fn post_snippet(s: &Controller, post: &Post, l: Lang, cards: bool) -> String {
    let c = &s.chat;
    let message = s
        .api
        .as_ref()
        .and_then(|a| crate::controller::quote::display(c, &a.base, post, cards))
        .map_or(post.message.as_str(), |(_, body)| body);
    if message.is_empty() && post.files().is_empty() && !post.message.is_empty() {
        l.t("Цитата", "Quote").into()
    } else if message.is_empty() {
        let files = post.files();
        if files.is_empty() {
            return l.t("Вложение", "Attachment").into();
        }
        let kind = if files.iter().all(FileInfo::picture) {
            l.t("Фото", "Photo")
        } else if files.iter().all(FileInfo::video) {
            l.t("Видео", "Video")
        } else if files.iter().all(|f| f.mime_type.starts_with("audio/")) {
            l.t("Аудио", "Audio")
        } else if files.len() > 1 {
            l.t("Вложения", "Attachments")
        } else {
            l.t("Файл", "File")
        };
        if files.len() > 1 {
            format!("{kind} · {}", files.len())
        } else {
            format!(
                "{kind} · {}",
                files[0]
                    .name
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(96)
                    .collect::<String>()
            )
        }
    } else {
        snippet(message)
    }
}
pub(super) fn snippet(s: &str) -> String {
    let plain;
    let s = if s.contains(['*', '_', '`', '[', '~']) {
        plain = rich::render(&s.chars().take(2048).collect::<String>(), 640.)
            .job
            .text;
        &plain
    } else {
        s
    };
    s.chars()
        .take(105)
        .collect::<String>()
        .replace(['\n', '\r', '\t'], " ")
}
impl App {
    pub(super) fn navigation(&mut self, ctx: &Context, w: f32, panel: bool) {
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let cfg = &mut self.dock.cfg;
        let m = &mut self.media;
        let nav = &mut self.nav;
        let scope = format!("{}-{}", s.chat.me.id, s.chat.team);
        if nav.scope != scope {
            *nav = State {
                scope: scope.clone(),
                ..State::default()
            }
        }
        let p = self.desktop.folders().entry(scope).or_default();
        #[cfg(feature = "lab")]
        if s.isolated && ctx.data_mut(|d| d.remove_temp::<bool>(Id::new("qa_many"))) == Some(true) {
            for i in 1..=35 {
                p.smart.push(Smart {
                    id: format!("local-{i}"),
                    title: if i == 1 {
                        "Дизайн продукта и исследование поведения пользователей".to_string()
                    } else {
                        format!("Команда {i}")
                    },
                    any: 8,
                    ..Default::default()
                })
            }
            p.serial = 35;
            p.icons.insert("local-1".into(), 16);
            p.icons.insert("local-2".into(), 17);
            p.active = "local-1".into();
        }
        #[cfg(feature = "lab")]
        if s.isolated {
            ctx.data_mut(|d| {
                d.insert_temp(
                    Id::new("qa_included"),
                    p.smart.first().map_or(0, |f| f.include.len()),
                )
            });
        }
        p.hidden.remove("all");
        if !s.running("command")
            && let Some((ids, order)) = nav.pending.take()
            && s.chat.order_ack.take() == Some(ids)
        {
            p.order = order;
        }
        let before = p.order.clone();
        let views = views(&s.chat, l, p);
        if p.hidden.contains(&p.active) {
            p.active = "all".into()
        }
        nav.selected
            .retain(|id| s.chat.channels.iter().any(|ch| ch.id == *id));
        let list: Vec<_> = views
            .iter()
            .filter(|f| {
                p.visible(f, &s.chat)
                    && (!cfg.hide_empty
                        || p.enabled.contains(&f.key)
                        || f.server.is_none()
                        || !f.items.is_empty()
                        || f.key == p.active)
            })
            .collect();
        let threads = s.chat.desk.page == Shelf::Discussion;
        let current = if threads { "threads" } else { &p.active };
        let index = list
            .iter()
            .position(|f| f.key == current)
            .unwrap_or_else(|| list.iter().position(|f| f.key == "all").unwrap_or(0));
        let mut choose = None;
        let mut cmd = None;
        let mut panel_to = None;
        let mut team = None;
        let mut profile = None;
        let mut drafts = false;
        let mut logout = false;
        let delta = ctx.input_mut(|i| {
            if i.consume_key(Modifiers::ALT, Key::ArrowDown) {
                1
            } else if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
                list.len() - 1
            } else {
                0
            }
        });
        if delta > 0 {
            choose = Some(list[(index + delta) % list.len()].key.clone())
        }
        let narrow = cfg.narrow_folders || w < 960.;
        let width = if narrow { 54. } else { 80. };
        SidePanel::left("folders")
            .exact_width(width)
            .resizable(false)
            .frame(Frame::NONE.fill(rail_color()))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let (r, b) = ui.allocate_exact_size(vec2(width, 54.), Sense::click());
                let c = &s.chat;
                let name = c
                    .teams
                    .iter()
                    .find(|a| a.id == c.team)
                    .map_or("MatterFlow", |a| &a.display_name);
                chats::avatar(ui, r.center(), 17., name, &c.team);
                let arrow = r.center() + vec2(14., 13.);
                ui.painter().circle_filled(arrow, 8., rail_color());
                mark(ui, arrow, "chevron-down", 14., acc_color());
                qa_rect(ui, s, "qa_teams", b.rect);
                Popup::menu(&b).show(|ui| {
                    ui.set_width(276.);
                    kit::section(ui, t("Команды", "Teams"));
                    ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                        for a in &c.teams {
                            let (r, b) = kit::line(ui, 44.);
                            chats::avatar(
                                ui,
                                r.left_center() + vec2(20., 0.),
                                15.,
                                &a.display_name,
                                &a.id,
                            );
                            truncated(
                                ui,
                                r.left_center() + vec2(44., 0.),
                                &a.display_name,
                                font(15.),
                                txt_color(),
                                r.width() - 76.,
                            );
                            if a.id == c.team {
                                mark(
                                    ui,
                                    r.right_center() - vec2(15., 0.),
                                    "check",
                                    18.,
                                    acc_color(),
                                )
                            }
                            if b.on_hover_text(&a.display_name).clicked() {
                                if a.id != c.team {
                                    team = Some(a.id.clone());
                                }
                                ui.close();
                            }
                        }
                    });
                });
                b.on_hover_text(name);
                let h = if narrow { 46. } else { 58. };
                let height = (ui.available_height() - 176.).max(60.);
                let start = ui.cursor().min;
                let pos = ctx.pointer_latest_pos();
                let clip = place(start.x, start.y, width, height);
                let mut rail = ScrollArea::vertical()
                    .id_salt(("rail", &c.team))
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: false,
                        ..Default::default()
                    });
                let rail_id = ui.make_persistent_id(("rail", &c.team));
                if (nav.drag.is_some() || DragAndDrop::has_payload_of_type::<Chats>(ctx))
                    && let Some(mouse) = pos
                    && mouse.x >= start.x - 22.
                    && mouse.x < start.x + width + 28.
                {
                    let dy = if mouse.y < start.y + 26. {
                        -1.
                    } else if mouse.y > clip.bottom() - 26. {
                        1.
                    } else {
                        0.
                    };
                    if dy != 0. {
                        let offset = egui::scroll_area::State::load(ctx, rail_id)
                            .unwrap_or_default()
                            .offset
                            .y;
                        rail = rail.vertical_scroll_offset(
                            (offset + dy * ctx.input(|i| i.stable_dt.min(0.04)) * 385.).max(0.),
                        );
                        ctx.request_repaint();
                    }
                }
                if delta > 0 {
                    let pos = ((index + delta) % list.len()) as f32 * h;
                    rail = rail.vertical_scroll_offset((pos - height * 0.5).max(0.))
                }
                rail.max_height(height)
                    .auto_shrink([false, false])
                    .show_rows(ui, h, list.len(), |ui, range| {
                        let base = ui.cursor().min.y - range.start as f32 * h;
                        if let Some((_, target)) = &mut nav.drag
                            && let Some(mouse) = pos
                        {
                            *target = (((mouse.y - base) / h).floor().max(0.) as usize)
                                .min(list.len() - 1);
                        }
                        let movement = nav.drag.as_ref().and_then(|(key, to)| {
                            list.iter()
                                .position(|v| v.key == *key)
                                .map(|from| (from, *to))
                        });
                        for i in range {
                            let f = list[i];
                            let (_, r) = ui.allocate_space(vec2(width, h));
                            let b = ui
                                .interact(
                                    r,
                                    ui.make_persistent_id(("tab", &f.key)),
                                    Sense::click_and_drag(),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if b.drag_started() {
                                nav.drag = Some((f.key.clone(), i))
                            }
                            let shift = match movement {
                                Some((from, _)) if i == from => continue,
                                Some((from, to)) if i > from && i <= to => -h,
                                Some((from, to)) if i < from && i >= to => h,
                                _ => 0.,
                            };
                            let dy = ctx.animate_value_with_time(
                                b.id.with("slide"),
                                shift,
                                if movement.is_some() { 0.12 } else { 0. },
                            );
                            let r = r.translate(vec2(0., dy));
                            let active = index == i
                                && matches!(c.desk.page, Shelf::Chat | Shelf::Discussion);
                            let hover = nav.drag.is_none() && b.contains_pointer();
                            let fg = if active {
                                acc_color()
                            } else if hover {
                                txt_color()
                            } else {
                                dim_color()
                            };
                            if active || hover {
                                ui.painter().rect_filled(
                                    r.shrink2(vec2(4., 2.)),
                                    9,
                                    if active {
                                        selected_color()
                                    } else {
                                        field_color()
                                    },
                                );
                            }
                            let at = r.center() - vec2(0., if narrow { 0. } else { 8. });
                            icon(ui, m, c, *p.icons.get(&f.key).unwrap_or(&f.icon), at, fg);
                            if !narrow {
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    f.title.clone(),
                                    font(11.5),
                                    fg,
                                );
                                job.wrap.max_width = width - 9.;
                                job.wrap.max_rows = 1;
                                job.wrap.break_anywhere = true;
                                let g = ui.fonts_mut(|f| f.layout_job(job));
                                ui.painter().galley(at + vec2(-g.size().x / 2., 12.), g, fg);
                            }
                            badge(
                                ui,
                                pos2(r.right() - 3., r.top() + 12.),
                                f.unread,
                                f.mentioned,
                                false,
                            );
                            if f.key == "unread" {
                                qa_rect(ui, s, "qa_unread", r)
                            }
                            if f.key == "all" {
                                qa_rect(ui, s, "qa_all", r)
                            }
                            if f.key == "local-1" {
                                qa_rect(ui, s, "qa_smart", r)
                            }
                            if f.key == "threads" {
                                qa_rect(ui, s, "qa_discussions", r)
                            }
                            if b.clicked() {
                                choose = Some(f.key.clone())
                            }
                            if let Some(ids) = b.dnd_hover_payload::<Chats>() {
                                let server = f
                                    .server
                                    .map(|i| &c.extra.categories[i])
                                    .filter(|a| target(a, c, &ids.0));
                                if server.is_some() || p.smart.iter().any(|a| a.id == f.key) {
                                    ui.painter().rect_stroke(
                                        r.shrink(2.),
                                        7,
                                        Stroke::new(1.5_f32, acc_color()),
                                        StrokeKind::Inside,
                                    );
                                    if b.dnd_release_payload::<Chats>().is_some() {
                                        if let Some(a) = server {
                                            cmd = Some(c.extra.moved_many(&ids.0, &a.id, None))
                                        } else if let Some(a) =
                                            p.smart.iter_mut().find(|a| a.id == f.key)
                                        {
                                            a.add(&ids.0);
                                            nav.selected.clear()
                                        }
                                    }
                                }
                            }
                            b.context_menu(|ui| folder_menu(ui, l, f, c, p, nav, m, &mut cmd));
                            if nav.drag.is_none() {
                                b.on_hover_text(if f.key == "threads" {
                                    t("Обсуждения", "Threads")
                                } else {
                                    &f.title
                                });
                            }
                        }
                        if let Some((_, to)) = movement {
                            let y = base + h * to as f32;
                            ui.painter().rect_filled(
                                place(start.x + 4., y + 2., width - 9., h - 4.),
                                10,
                                selected_color(),
                            );
                            ui.painter().rect_filled(
                                place(start.x + 5., y + 1., width - 11., 2.),
                                1,
                                acc_color(),
                            );
                        }
                    });
                if let Some((key, to)) = nav.drag.clone() {
                    if let Some(mouse) = pos
                        && let Some(f) = list.iter().find(|f| f.key == key)
                    {
                        let layer = LayerId::new(Order::Tooltip, Id::new("folder-ghost"));
                        let ghost = Rect::from_center_size(
                            mouse + vec2(width * 0.37, -h * 0.42),
                            vec2(width - 14., h - 10.),
                        );
                        let floating =
                            ui.new_child(UiBuilder::new().layer_id(layer).max_rect(ghost));
                        floating.painter().rect_filled(
                            ghost.translate(vec2(1., 4.)),
                            12,
                            Color32::from_black_alpha(65),
                        );
                        floating.painter().rect_filled(ghost, 12, surface_color());
                        floating.painter().rect_stroke(
                            ghost,
                            12,
                            Stroke::new(1_f32, acc_color()),
                            StrokeKind::Inside,
                        );
                        icon(
                            &floating,
                            m,
                            c,
                            *p.icons.get(&key).unwrap_or(&f.icon),
                            mouse,
                            acc_color(),
                        );
                    }
                    if !ctx.input(|i| i.pointer.primary_down()) {
                        if pos.is_some_and(|mouse| clip.expand(12.).contains(mouse))
                            && let Some(f) = list.get(to)
                            && f.key != key
                        {
                            reorder(&views, c, p, &key, &f.key, &mut cmd);
                        }
                        nav.drag = None;
                        ctx.request_repaint();
                    }
                }
                ui.vertical_centered(|ui| {
                    ui.add_space(10.);
                    let badge = width >= 68.
                        && matterflow::status::enabled(&c.extra.cfg)
                        && matterflow::status::Status::read(&c.me, jiff::Timestamp::now())
                            .is_some();
                    let (r, user) = ui.allocate_exact_size(
                        vec2(if badge { 62. } else { 40. }, 40.),
                        Sense::click(),
                    );
                    let center = r.left_center() + vec2(20., 0.);
                    m.face(ui, center, 15., &c.me, c.extra.presence.get(&c.me.id));
                    if badge {
                        super::status::name(
                            ui,
                            m,
                            c,
                            Some(&c.me),
                            l,
                            r.left_center() + vec2(38., 0.),
                            "",
                            font(13.),
                            txt_color(),
                            28.,
                        );
                    }
                    qa_rect(ui, s, "qa_me", user.rect);
                    Popup::menu(&user).show(|ui| {
                        ui.set_width(276.);
                        let (area, person) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::click());
                        ui.painter().rect_filled(
                            area,
                            12,
                            if person.hovered() {
                                selected_color()
                            } else {
                                field_color()
                            },
                        );
                        m.face(
                            ui,
                            area.left_center() + vec2(29., 0.),
                            21.,
                            &c.me,
                            c.extra.presence.get(&c.me.id),
                        );
                        let left = area.left_center() + vec2(60., -10.);
                        super::status::name(
                            ui,
                            m,
                            c,
                            Some(&c.me),
                            l,
                            left,
                            &c.me.title(),
                            semibold(15.),
                            txt_color(),
                            area.width() - 69.,
                        );
                        truncated(
                            ui,
                            left + vec2(0., 21.),
                            &format!("@{}", c.me.username),
                            font(13.),
                            dim_color(),
                            area.width() - 69.,
                        );
                        if person.clicked() {
                            profile = Some(c.me.id.clone());
                            ui.close()
                        }
                        if c.extra.crt
                            && kit::row(ui, "messages-square", t("Обсуждения", "Threads"), "")
                                .clicked()
                        {
                            choose = Some("threads".into());
                            ui.close()
                        }
                        if kit::row(ui, "users-round", t("Сотрудники", "People"), "").clicked()
                        {
                            panel_to = Some(Panel::People);
                            ui.close()
                        }
                        if kit::row(ui, "bookmark", t("Сохранённые", "Saved"), "").clicked()
                        {
                            panel_to = Some(Panel::Saved);
                            ui.close()
                        }
                        ui.separator();
                        if kit::row(ui, "log-out", t("Выйти из аккаунта", "Sign out"), "").clicked()
                        {
                            logout = true;
                            ui.close()
                        }
                    });
                    user.on_hover_text(c.me.title());
                    let manage = tool(
                        ui,
                        "list-filter",
                        t("Управление папками", "Manage folders"),
                        40.,
                    );
                    qa_rect(ui, s, "qa_manage", manage.rect);
                    if manage.clicked() {
                        nav.manage = true
                    }
                    let d = tool(
                        ui,
                        "square-pen",
                        t("Черновики и запланированные", "Drafts and scheduled"),
                        40.,
                    );
                    qa_rect(ui, s, "qa_drafts", d.rect);
                    if d.clicked() {
                        drafts = true
                    }
                    let b = tool(ui, "settings", t("Настройки", "Settings"), 40.);
                    qa_rect(ui, s, "qa_settings", b.rect);
                    if b.clicked() {
                        panel_to = Some(Panel::Settings)
                    }
                });
            });

        if logout {
            s.confirm_logout = true;
        }
        if nav.manage {
            let mut close = false;
            let modal = kit::modal("manage-folders").show(ctx, |ui| {
                kit::sheet(ctx, ui, 462.);
                close = kit::heading(
                    ui,
                    l,
                    t("Папки и навигация", "Folders and navigation"),
                    false,
                )
                .1;
                let add = kit::row(ui, "plus", t("Добавить папку", "Add folder"), "");
                qa_rect(ui, s, "qa_add", add.rect);
                Popup::menu(&add).show(|ui| {
                    ui.set_width(240.);
                    if kit::row(
                        ui,
                        "folder-open",
                        t("Категория Mattermost", "Mattermost category"),
                        "",
                    )
                    .clicked()
                    {
                        nav.category = Some(Category::default());
                        ui.close();
                    }
                    let b = kit::row(ui, "list-filter", t("Умная папка", "Smart folder"), "");
                    qa_rect(ui, s, "qa_make", b.rect);
                    if b.clicked() {
                        nav.editor = Some(Smart::default());
                        ui.close();
                    }
                });
                ui.separator();
                let recommendations = ui.collapsing(
                    t("Рекомендуемые папки", "Recommended folders"),
                    |ui| {
                        ScrollArea::vertical()
                            .id_salt("recommend")
                            .max_height(153.)
                            .show(ui, |ui| {
                                for f in &views {
                                    if f.key == "all"
                                        || f.key.starts_with("local-")
                                        || p.visible(f, &s.chat)
                                        || f.server.is_some_and(|i| {
                                            s.chat.extra.categories[i].kind == "custom"
                                        })
                                    {
                                        continue;
                                    }
                                    let tip = match f.key.as_str() {
                                        "threads" => t("Отслеживаемые треды", "Followed threads"),
                                        "mention" => {
                                            t("Чаты, где вас упомянули", "Chats mentioning you")
                                        }
                                        "unread" => t(
                                            "Чаты с новыми сообщениями",
                                            "Chats with new messages",
                                        ),
                                        "bots" => t("Диалоги с ботами", "Bot conversations"),
                                        "muted" => t(
                                            "Чаты с отключёнными уведомлениями",
                                            "Chats with muted alerts",
                                        ),
                                        "dm" => t("Личные переписки", "One-to-one conversations"),
                                        "groups" => t("Групповые переписки", "Group conversations"),
                                        "channels" => t(
                                            "Открытые и закрытые каналы",
                                            "Public and private channels",
                                        ),
                                        _ => t("Категория Mattermost", "Mattermost category"),
                                    };
                                    let (r, b) = kit::line(ui, 48.);
                                    icon(
                                        ui,
                                        m,
                                        &s.chat,
                                        f.icon,
                                        r.left_center() + vec2(17., 0.),
                                        acc_color(),
                                    );
                                    truncated(
                                        ui,
                                        r.min + vec2(40., 14.),
                                        &f.title,
                                        semibold(14.),
                                        txt_color(),
                                        r.width() - 82.,
                                    );
                                    truncated(
                                        ui,
                                        r.min + vec2(40., 33.),
                                        tip,
                                        font(12.),
                                        dim_color(),
                                        r.width() - 82.,
                                    );
                                    mark(
                                        ui,
                                        r.right_center() - vec2(18., 0.),
                                        "plus",
                                        18.,
                                        acc_color(),
                                    );
                                    if f.key == "threads" {
                                        qa_rect(ui, s, "qa_recommend_thread", r)
                                    }
                                    if b.on_hover_text(t("Добавить", "Add")).clicked() {
                                        p.hidden.remove(&f.key);
                                        p.enabled.insert(f.key.clone());
                                    }
                                }
                            });
                    },
                );
                qa_rect(ui, s, "qa_recommend", recommendations.header_response.rect);
                let mine = ui.link(t("Оставить только мои папки", "Keep only my folders"));
                qa_rect(ui, s, "qa_mine", mine.rect);
                Popup::menu(&mine).show(|ui|{
 ui.set_width(290.);
 let mut next=p.clone();next.mine(&s.chat);
 let changed=views.iter().filter(|f|p.visible(f,&s.chat)!=next.visible(f,&s.chat)).map(|f|format!("{} {}",if next.visible(f,&s.chat){"+"}else{"−"},f.title)).collect::<Vec<_>>();
 ui.label(t("«Все» всегда доступна. Останутся ваши папки и категории. Фильтры можно вернуть в рекомендациях.","All stays available along with custom folders and categories. Restore filters in recommendations."));
 ScrollArea::vertical().max_height(155.).show(ui,|ui|{for row in &changed{ui.label(row);}});
 if ui.add_enabled(!changed.is_empty(),primary(t("Применить","Apply"))).clicked(){p.mine(&s.chat);ui.close()}
 });
                let shown: Vec<_> = views
                    .iter()
                    .filter(|f| {
                        p.visible(f, &s.chat)
                            || f.key.starts_with("local-")
                            || f.server
                                .is_some_and(|i| s.chat.extra.categories[i].kind == "custom")
                    })
                    .collect();
                kit::scroll(
                    ctx,
                    "folders",
                    if recommendations.fully_open() {
                        467.
                    } else {
                        298.
                    },
                )
                .show_rows(ui, 40., shown.len(), |ui, range| {
                    for i in range {
                        let f = shown[i];
                        ui.push_id(&f.key, |ui| {
                            ui.horizontal(|ui| {
                                let (r, drag) = ui.allocate_exact_size(
                                    vec2(ui.available_width() - 92., 40.),
                                    Sense::click_and_drag(),
                                );
                                if drag.hovered() || drag.dnd_hover_payload::<Tab>().is_some() {
                                    ui.painter().rect_filled(r, 8, field_color());
                                }
                                mark(
                                    ui,
                                    r.left_center() + vec2(8., 0.),
                                    "grip-vertical",
                                    16.,
                                    dim_color(),
                                );
                                icon(
                                    ui,
                                    m,
                                    &s.chat,
                                    *p.icons.get(&f.key).unwrap_or(&f.icon),
                                    r.left_center() + vec2(38., 0.),
                                    acc_color(),
                                );
                                truncated(
                                    ui,
                                    r.left_center() + vec2(60., 0.),
                                    &f.title,
                                    font(15.),
                                    txt_color(),
                                    r.width() - 106.,
                                );
                                let n = if f.key == "threads" {
                                    s.chat.extra.tracked.len()
                                } else {
                                    f.items.len()
                                };
                                ui.painter().text(
                                    r.right_center() - vec2(4., 0.),
                                    Align2::RIGHT_CENTER,
                                    n.to_string(),
                                    font(13.),
                                    dim_color(),
                                );
                                drag.dnd_set_drag_payload(Tab(f.key.clone()));
                                if let Some(from) = drag.dnd_release_payload::<Tab>() {
                                    reorder(&views, &s.chat, p, &from.0, &f.key, &mut cmd);
                                }
                                if drag.clicked()
                                    && let Some(smart) = p.smart.iter().find(|a| a.id == f.key)
                                {
                                    nav.editor = Some(smart.clone());
                                }
                                drag.context_menu(|ui| {
                                    folder_menu(ui, l, f, &s.chat, p, nav, m, &mut cmd)
                                });
                                drag.on_hover_text(&f.title);
                                if ui
                                    .add_enabled_ui(f.key != "all", |ui| {
                                        kit::switch(ui, p.visible(f, &s.chat))
                                    })
                                    .inner
                                    .on_hover_text(t("Показывать на панели", "Show on sidebar"))
                                    .clicked()
                                {
                                    if p.visible(f, &s.chat) {
                                        p.hidden.insert(f.key.clone());
                                        p.enabled.remove(&f.key);
                                    } else {
                                        p.hidden.remove(&f.key);
                                        p.enabled.insert(f.key.clone());
                                    }
                                }
                                let menu = tool(ui, "ellipsis", t("Ещё", "More"), 30.);
                                Popup::menu(&menu)
                                    .show(|ui| folder_menu(ui, l, f, &s.chat, p, nav, m, &mut cmd));
                            });
                        });
                    }
                });
                ui.separator();
                ui.collapsing(t("Вид панели", "Sidebar appearance"), |ui| {
                    kit::toggle(
                        ui,
                        &mut cfg.narrow_folders,
                        t("Только значки", "Icons only"),
                    );
                    kit::toggle(
                        ui,
                        &mut cfg.hide_empty,
                        t("Скрывать пустые категории", "Hide empty categories"),
                    );
                    ui.label(small(t(
                        "Alt + ↑ / ↓   Переключение папок",
                        "Alt + ↑ / ↓   Switch folders",
                    )));
                });
            });
            if nav.editor.is_some() {
                nav.from_list = true;
            }
            if close
                || modal.should_close()
                || nav.category.is_some()
                || nav.editor.is_some()
                || cmd.is_some()
            {
                nav.manage = false
            }
        } else {
            editor(ctx, l, s, p, nav, m);
        }
        if let Some(key) = choose {
            nav.selected.clear();
            nav.held.clear();
            s.close_lookup();
            if key == "threads" {
                if !threads {
                    s.shelf(Shelf::Discussion)
                }
            } else {
                p.active = key;
                if s.chat.desk.page != Shelf::Chat || panel && w <= 1060. {
                    s.dismiss()
                }
            }
        }
        if drafts {
            s.shelf(Shelf::Drafts)
        }
        if let Some(id) = team {
            s.team(id);
            return;
        }
        if s.chat.desk.page == Shelf::Chat && (!panel || w > 1060. || s.chat.lookup.active) {
            let f = list
                .iter()
                .find(|f| f.key == p.active)
                .copied()
                .unwrap_or_else(|| list.iter().find(|f| f.key == "all").copied().unwrap());
            let avatar = cfg.avatars && !s.chat.lookup.active;
            let side = if avatar {
                SidePanel::left("avatars")
                    .exact_width(66.)
                    .frame(Frame::NONE.fill(surface_color()))
            } else {
                chats::list_panel("conversations", cfg.list_width, w, false)
            };
            let mut open = None;
            side.show_separator_line(avatar)
                .resizable(false)
                .show(ctx, |ui| {
                    if !avatar {
                        chats::divider(ui, &mut cfg.list_width, w, false);
                    }
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.horizontal(|ui| {
                        ui.add_space(if avatar { 12. } else { 5. });
                        if tool(
                            ui,
                            "panel-left",
                            t("Свернуть или развернуть список", "Toggle chat list"),
                            32.,
                        )
                        .clicked()
                        {
                            cfg.avatars = !avatar
                        }
                        if avatar {
                            return;
                        }
                        let (r, b) = ui.allocate_exact_size(
                            vec2((ui.available_width() - 49.).max(40.), 44.),
                            Sense::click(),
                        );
                        truncated(
                            ui,
                            r.left_center(),
                            &f.title,
                            semibold(17.),
                            txt_color(),
                            r.width(),
                        );
                        b.context_menu(|ui| folder_menu(ui, l, f, &s.chat, p, nav, m, &mut cmd));
                        let plus = tool(ui, "plus", t("Создать", "New"), 32.);
                        Popup::menu(&plus).show(|ui| {
                            for (label, k) in [
                                (t("Новый диалог", "New conversation"), Panel::People),
                                (
                                    t("Найти или создать канал", "Browse channels"),
                                    Panel::Directory,
                                ),
                                (t("Сохранённые", "Saved"), Panel::Saved),
                            ] {
                                if ui.button(label).clicked() {
                                    panel_to = Some(k);
                                    ui.close()
                                }
                            }
                            if ui.button(t("Создать категорию", "New category")).clicked()
                            {
                                nav.category = Some(Category::default());
                                ui.close()
                            }
                            if ui
                                .button(t("Создать умную папку", "New smart folder"))
                                .clicked()
                            {
                                nav.editor = Some(Smart::default());
                                ui.close()
                            }
                        });
                    });
                    if !avatar {
                        if nav.selected.is_empty() {
                            Frame::NONE
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    lookup::field(ui, s, l, &mut self.focus);
                                });
                        } else {
                            ui.horizontal(|ui| {
                                ui.add_space(6.);
                                ui.label(title(nav.selected.len().to_string(), 14.));
                                let ids: Vec<_> = s
                                    .chat
                                    .channels
                                    .iter()
                                    .filter(|ch| nav.selected.contains(&ch.id))
                                    .map(|ch| ch.id.clone())
                                    .collect();
                                move_menu(ui, l, &s.chat, p, &ids, &mut cmd);
                                if tool(ui, "x", t("Отмена", "Cancel"), 26.).clicked() {
                                    nav.selected.clear()
                                }
                            });
                        }
                    }
                    ui.add_space(4.);
                    if s.chat.lookup.active {
                        lookup::results(ui, s, l, m, cfg.link_cards);
                        return;
                    }
                    let c = &s.chat;
                    let q = c.filter.trim().to_lowercase();
                    let mut ids = if q.is_empty() {
                        f.items.clone()
                    } else {
                        c.channels
                            .iter()
                            .enumerate()
                            .filter(|(_, ch)| {
                                ch.title(&c.me.id, &c.users).to_lowercase().contains(&q)
                                    || ch.name.contains(&q)
                                    || ch
                                        .peer(&c.me.id)
                                        .and_then(|u| c.users.get(u))
                                        .is_some_and(|u| u.matches_local(&q))
                            })
                            .map(|(i, _)| i)
                            .collect()
                    };
                    if !nav.held.is_empty() && nav.held != c.current {
                        nav.held.clear()
                    }
                    if q.is_empty()
                        && !nav.held.is_empty()
                        && let Some(i) = c.channels.iter().position(|ch| ch.id == nav.held)
                        && !ids.contains(&i)
                    {
                        ids.push(i)
                    }
                    sort(f, c, p, &mut ids);
                    if ids.is_empty() && !avatar {
                        ui.vertical_centered(|ui| {
                            ui.add_space(28.);
                            ui.label(small(if q.is_empty() {
                                t("В папке пока нет чатов", "This folder is empty")
                            } else {
                                t("Ничего не найдено", "No matches")
                            }));
                        });
                    }
                    let h = if cfg.compact_rows { 50. } else { 60. };
                    ui.spacing_mut().item_spacing.y = 0.;
                    ScrollArea::vertical()
                        .id_salt(("chat-rows", &c.team, &f.key, q.is_empty()))
                        .auto_shrink([false, false])
                        .show_rows(ui, h, ids.len(), |ui, range| {
                            for j in range {
                                let ch = &c.channels[ids[j]];
                                let selected = nav.selected.contains(&ch.id);
                                let b =
                                    row(ui, m, s, l, ch, p, selected, avatar, cfg.link_cards, h);
                                if b.clicked() {
                                    if ui.input(|i| i.modifiers.ctrl) || !nav.selected.is_empty() {
                                        toggle(&mut nav.selected, &ch.id);
                                        cfg.avatars = false;
                                    } else {
                                        open = Some(ch.id.clone());
                                        if q.is_empty()
                                            && (matches!(f.key.as_str(), "unread" | "mention")
                                                || f.key.starts_with("local-"))
                                        {
                                            nav.held = ch.id.clone()
                                        }
                                    }
                                }
                                let group = if selected {
                                    ids.iter()
                                        .map(|i| &c.channels[*i].id)
                                        .filter(|id| nav.selected.contains(*id))
                                        .cloned()
                                        .collect()
                                } else {
                                    vec![ch.id.clone()]
                                };
                                b.dnd_set_drag_payload(Chats(group.clone()));
                                if let Some(g) = b.dnd_hover_payload::<Chats>()
                                    && !g.0.contains(&ch.id)
                                    && q.is_empty()
                                    && f.server
                                        .is_none_or(|k| target(&c.extra.categories[k], c, &g.0))
                                {
                                    ui.painter().hline(
                                        b.rect.x_range(),
                                        b.rect.top(),
                                        Stroke::new(2_f32, acc_color()),
                                    );
                                    if b.dnd_release_payload::<Chats>().is_some() {
                                        if let Some(k) = f.server {
                                            cmd = Some(c.extra.moved_many(
                                                &g.0,
                                                &c.extra.categories[k].id,
                                                Some(&ch.id),
                                            ))
                                        } else {
                                            let mut order: Vec<_> = ids
                                                .iter()
                                                .map(|i| c.channels[*i].id.clone())
                                                .filter(|v| !g.0.contains(v))
                                                .collect();
                                            let at = order
                                                .iter()
                                                .position(|v| v == &ch.id)
                                                .unwrap_or(order.len());
                                            order.splice(at..at, g.0.clone());
                                            p.sort.insert(f.key.clone(), "manual".into());
                                            p.manual.insert(f.key.clone(), order);
                                        }
                                    }
                                }
                                b.context_menu(|ui| {
                                    if ui
                                        .button(if p.pins.contains(&ch.id) {
                                            t("Открепить", "Unpin")
                                        } else {
                                            t("Закрепить", "Pin")
                                        })
                                        .clicked()
                                    {
                                        toggle(&mut p.pins, &ch.id);
                                        ui.close()
                                    }
                                    if ui
                                        .button(t("Выбрать  ·  Ctrl", "Select  ·  Ctrl"))
                                        .clicked()
                                    {
                                        toggle(&mut nav.selected, &ch.id);
                                        cfg.avatars = false;
                                        ui.close()
                                    }
                                    if let Some(fav) =
                                        c.extra.categories.iter().find(|a| a.kind == "favorites")
                                    {
                                        let yes = fav.channel_ids.contains(&ch.id);
                                        let kind = if matches!(ch.kind.as_str(), "G" | "D") {
                                            "direct_messages"
                                        } else {
                                            "channels"
                                        };
                                        if ui
                                            .button(if yes {
                                                t("Убрать из избранного", "Unfavorite")
                                            } else {
                                                t("В избранное", "Favorite")
                                            })
                                            .clicked()
                                            && let Some(a) = if yes {
                                                c.extra.categories.iter().find(|a| a.kind == kind)
                                            } else {
                                                Some(fav)
                                            }
                                        {
                                            cmd = Some(c.extra.moved(&ch.id, &a.id, None));
                                            ui.close()
                                        }
                                    }
                                    move_menu(ui, l, c, p, &group, &mut cmd);
                                    let muted = bits(c, ch, false) & 64 != 0;
                                    if ui
                                        .button(if muted {
                                            t("Включить уведомления", "Unmute")
                                        } else {
                                            t("Отключить уведомления", "Mute")
                                        })
                                        .clicked()
                                    {
                                        cmd = Some(Command::Mute(ch.id.clone(), !muted));
                                        ui.close()
                                    }
                                    if let Some(u) = ch.peer(&c.me.id)
                                        && ui.button(t("Профиль", "Profile")).clicked()
                                    {
                                        profile = Some(u.to_string());
                                        ui.close()
                                    }
                                    if matches!(ch.kind.as_str(), "D" | "G")
                                        && ui.button(t("Скрыть диалог", "Hide chat")).clicked()
                                    {
                                        let peer = ch.peer(&c.me.id);
                                        cmd = Some(Command::Preference(
                                            if peer.is_some() {
                                                "direct_channel_show"
                                            } else {
                                                "group_channel_show"
                                            }
                                            .into(),
                                            peer.unwrap_or(&ch.id).into(),
                                            Some("false".into()),
                                        ));
                                        ui.close()
                                    }
                                });
                            }
                        });
                });
            if let Some(id) = open {
                s.dismiss();
                if id != s.chat.current || s.chat.parked_chat {
                    s.open(id)
                }
                self.focus = true;
            }
        }
        if let Some(id) = profile {
            s.profile(&id)
        }
        if let Some(a) = panel_to {
            s.collection(a)
        }
        if let Some(cat) = nav.category.take() {
            s.chat.extra.category = Some(cat)
        }
        if let Some(Command::Order(ids)) = &cmd {
            let order = std::mem::replace(&mut p.order, before);
            if !s.running("command") {
                s.chat.order_ack = None;
                nav.pending = Some((ids.clone(), order));
            }
        }
        if let Some(a) = cmd
            && !s.running("command")
        {
            s.command(a);
            nav.selected.clear()
        }
    }
}
impl State {
    pub(super) fn clear_selection(&mut self) -> bool {
        !std::mem::take(&mut self.selected).is_empty()
    }
    pub(super) fn modal(&self) -> bool {
        self.manage || self.editor.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn chat() -> Chat {
        let mut c = Chat::default();
        for (i, key) in ["a", "b", "c"].into_iter().enumerate() {
            c.channels.push(Channel {
                id: key.into(),
                name: key.into(),
                kind: if i < 2 { "O" } else { "G" }.into(),
                total_msg_count: 3,
                ..Default::default()
            });
            c.members.insert(
                key.into(),
                Membership {
                    msg_count: i as i64,
                    mention_count: if i == 0 { 1 } else { 0 },
                    ..Default::default()
                },
            );
        }
        c.extra.categories = vec![
            Category {
                id: "x".into(),
                kind: "custom".into(),
                channel_ids: vec!["a".into(), "b".into()],
                ..Default::default()
            },
            Category {
                id: "y".into(),
                kind: "custom".into(),
                channel_ids: vec!["c".into()],
                ..Default::default()
            },
        ];
        c
    }
    #[test]
    fn old_filter_choices_survive_until_explicit_cleanup() {
        let c = chat();
        let visible = |p: &Prefs| {
            views(&c, Lang(false), p)
                .into_iter()
                .filter(|f| p.visible(f, &c))
                .map(|f| f.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(visible(&Prefs::default()), ["all", "x", "y"]);
        let mut p: Prefs = serde_json::from_str(
            r#"{"order":["all","","local-1",""],"icons":{"local-1":8},"hidden":["groups"]}"#,
        )
        .unwrap();
        p.smart.push(Smart {
            id: "local-1".into(),
            title: "Local".into(),
            any: 16,
            ..Default::default()
        });
        assert!(visible(&p).contains(&"dm".into()));
        assert!(!visible(&p).contains(&"groups".into()));
        p.mine(&c);
        let p: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(visible(&p), ["all", "x", "local-1", "y"]);
        assert_eq!(p.icons["local-1"], 8);
        assert_eq!(p.smart[0].any, 16);
        assert_eq!(p.smart[0].title, "Local");
    }
    #[test]
    fn rule_priority_badges_and_roundtrip() {
        let c = chat();
        let mut f = Smart {
            id: "local-1".into(),
            any: 4,
            except: 32,
            ..Default::default()
        };
        assert!(!f.matches("a", bits(&c, &c.channels[0], false)));
        f.add(&["a".into()]);
        f.exclude.insert("b".into());
        let p = Prefs {
            smart: vec![f],
            ..Default::default()
        };
        let loaded: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        let v = views(&c, Lang(false), &loaded);
        let get = |key: &str| v.iter().find(|f| f.key == key).unwrap();
        assert_eq!(get("local-1").items, [0]);
        assert_eq!(get("x").items, [0, 1]);
        assert_eq!(get("mention").items, [0]);
        assert_eq!(get("all").unread, 6);
        assert_eq!(get("unread").unread, 6);
        assert!(get("all").mentioned);
    }
    #[test]
    fn bulk_move_does_not_mutate_confirmed_state() {
        let c = chat();
        let ids = ["a".to_string(), "b".into()];
        let Command::Move(change) = c.extra.moved_many(&ids, "y", Some("c")) else {
            panic!()
        };
        assert_eq!(change.len(), 2);
        assert!(change[0].channel_ids.is_empty());
        assert_eq!(change[1].channel_ids, ["a", "b", "c"]);
        assert_eq!(change[1].sorting, "manual");
        assert_eq!(c.extra.categories[0].channel_ids, ids);
        assert_eq!(c.extra.categories[1].channel_ids, ["c"]);
        assert!(matches!(c.extra.moved_many(&ids,"gone",None),Command::Move(x) if x.is_empty()));
    }
    #[test]
    fn remote_reorder_survives_local_slots() {
        let mut c = chat();
        let p = Prefs {
            order: vec![String::new(), "all".into(), String::new()],
            ..Default::default()
        };
        c.extra.categories.reverse();
        let f = views(&c, Lang(false), &p);
        assert_eq!(
            f.iter().take(3).map(|a| a.key.as_str()).collect::<Vec<_>>(),
            ["y", "all", "x"]
        );
    }
}
