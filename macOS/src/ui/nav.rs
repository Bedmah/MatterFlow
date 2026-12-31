//! Local views never change a channel's server category. Server order is authoritative.
use super::chats::{allowed, category_title, stamp};
use super::*;
use crate::controller::Chat;
use crate::controller::alerts::{Tally,Counts,Config};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
pub(super) type Folders = HashMap<String, Prefs>;
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Prefs {
    #[serde(default = "legacy_folders")]
    legacy: bool,
    pub(super) hide_filed: bool,
    pub(super) styles: HashMap<String,u8>,
    pub(super) skip_new: HashSet<String>,
    // Existing 0.2.3 configurations keep the previous transfer behaviour.
    pub(super) no_inbox_badge: bool,
    #[serde(skip)]
    ask_inbox: bool,
    #[serde(skip_serializing_if="Option::is_none")]
    pub(super) jira_by_issue:Option<bool>,
    #[serde(skip)] jira_folded:HashSet<Id>,
    enabled: HashSet<String>,
    active: String,
    hidden: HashSet<String>,
    pins: HashSet<String>,
    #[serde(skip)]
    server_pins: HashSet<String>,
    icons: HashMap<String, usize>,
    sort_version: u8,
    pin_order: Vec<String>,
    folder_pins: HashMap<String,Vec<String>>,
    favorite_home: HashMap<String,(String,usize)>,
    order: Vec<String>,
    sort: HashMap<String, String>,
    manual: HashMap<String, Vec<String>>,
    smart: Vec<Smart>,
    serial: u64,
}
fn legacy_folders() -> bool {
    true
}
#[path="jira_groups.rs"] mod jira_groups;
impl Prefs {
    #[cfg(test)]
    pub(super) fn qa_work(&mut self){
        self.active="work".into();
        self.show_folder("work",true);
    }
    pub(super) fn grouped(&self)->bool{self.jira_by_issue.unwrap_or(true)}
    pub(super) fn has_jira(&self)->bool{self.enabled.contains("jira")&&!self.hidden.contains("jira")}
    pub(super) fn toggle_jira(&mut self,on:bool){if on{self.add_jira()}else{self.hidden.insert("jira".into());self.enabled.remove("jira");}}
    pub(super) fn add_jira(&mut self){if !self.enabled.contains("jira")&&!self.hidden.contains("jira"){self.jira_by_issue=None;}self.hidden.remove("jira");self.enabled.insert("jira".into());}
    pub(super) fn local_title(&self, k: &str) -> Option<String> {
        self.smart
            .iter()
            .find(|v| v.id == k)
            .map(|v| v.title.clone())
    }
    pub(super) fn remove_local(&mut self, k: &str) {
        self.smart.retain(|v| v.id != k);
        self.order.retain(|v| v != k);
        self.hidden.remove(k);
        self.enabled.remove(k);
        self.sort.remove(k);
        self.icons.remove(k);
        self.manual.remove(k);
        self.folder_pins.remove(k);
        if self.active == k {
            self.active = "all".into()
        }
    }
    fn visible(&self, f: &Folder, c: &Chat) -> bool {
        if f.key == "all" {
            return true;
        }
        if self.hidden.contains(&f.key) {
            return false;
        }
        if f.key == "unread" {
            return true;
        }
        if self.legacy {
            return !matches!(f.key.as_str(),"muted"|"jira") || self.enabled.contains(&f.key);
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
    open_notifications: bool,
    pub(super) pending_team: Option<(String, String, String)>,
    list_position: Option<(Id, Vec<String>, usize)>,
    change: travel::FolderChange,
    jira_layout:jira_groups::Layout,
    jira_focus:Option<Id>,
    list_drag: Option<String>,
    pub(super) drag: Option<(String, usize)>,
    anchor: String,
    hover: Option<(String, std::time::Instant)>,
    pending: Option<(Vec<String>, Vec<String>)>,
    scope: String,
    category: Option<Category>,
    selected: HashSet<String>,
    held: String,
    inbox_row: Option<(String,usize)>,
    editor: Option<Smart>,
    search: String,
    pub(super) manage: bool,
    recommended: bool,
    return_page: Option<usize>,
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
    if i == usize::MAX { super::jira::badge(ui,p,21.); return; }
    if *name == "bell" {
        let stroke = Stroke::new(1.55_f32, tint);
        let r = Rect::from_center_size(p, vec2(18., 13.));
        ui.painter().rect_stroke(r, 3, stroke, StrokeKind::Inside);
        ui.painter().add(Shape::line(
            vec![
                r.left_top() + vec2(1., 2.),
                p + vec2(0., 1.5),
                r.right_top() + vec2(-1., 2.),
            ],
            stroke,
        ));
        return;
    }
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
    row_info(c, ch, fav, c.signals_for(ch)).0
}
fn row_info(c: &Chat, ch: &Channel, fav: bool, info: Counts) -> (u16, i64) {
    let (n,mentions,muted)=(info.total(),info.at,info.muted);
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
    (
        kind | ((n > 0) as u16) << 4
            | ((mentions > 0) as u16) << 5
            | (muted as u16) << 6
            | (fav as u16) << 7,
        n,
    )
}
// Centre the visible glyphs, not the font line box with its descender space.
fn badge_origin(rect: Rect, ink: Rect, scale: f32) -> Pos2 {
    let origin=rect.center()-ink.center().to_vec2();
    pos2((origin.x*scale).round()/scale,(origin.y*scale).round()/scale)
}
pub(super) fn pill(ui:&Ui,pos:Pos2,n:i64,red:bool,tag:bool,gray:bool,tiny:bool)->f32{
 if n<=0{return 0.}
 let label=format!("{}{}",if tag{"@"}else{""},if n>99{"99+".into()}else{n.to_string()});
 let g=ui.painter().layout_no_wrap(label,semibold(if tiny{10.}else{11.}),Color32::WHITE);
 let h=if tiny{16.}else{18.};
 let w=(g.size().x+if tiny{4.}else{8.}).max(h);
 let scale=ui.ctx().pixels_per_point();
 let snap=|v:f32|(v*scale).round()/scale;
 let rect=Rect::from_min_max(pos2(snap(pos.x-w),snap(pos.y-h*0.5)),pos2(snap(pos.x),snap(pos.y+h*0.5)));
 let bg=if gray{Color32::from_rgb(89,105,124)}else if red{Color32::from_rgb(184,49,78)}else{Color32::from_rgb(28,101,178)};
 ui.painter().rect_filled(rect,9,bg);
 ui.painter().galley(badge_origin(rect,g.mesh_bounds,scale),g,Color32::WHITE);rect.width()
}
fn avatar_badge_end(row:Rect)->Pos2{
    pos2(row.right()-2.,row.top()+10.)
}
fn regular_badge_end(row:Rect)->Pos2{
    pos2(row.center().x.min(row.left()+28.),row.bottom()-10.)
}
pub(super) fn pair(ui:&Ui,end:Pos2,mut v:Counts,cfg:&Config,avatar:Option<Rect>)->f32{
 let compact=avatar.is_some();
 if !cfg.badges||v.total()==0{return 0.}
 if v.muted&&!cfg.gray{v.regular=0}
 if !cfg.split{return pill(ui,end,v.total(),v.at>0||v.dm&&cfg.direct_red,false,v.muted&&v.at==0,compact)}
 let a=pill(ui,end,v.at,true,true,false,compact);
 let offset=if a>0.&&v.regular>0{a+2.}else{a};
 let b=pill(ui,if let Some(row)=avatar && a>0.{regular_badge_end(row)}else{end-vec2(offset,0.)},v.regular,v.dm&&cfg.direct_red,false,v.muted,compact);
 offset+b
}
impl Prefs {
    pub(super) fn inbox_in_all(&self) -> bool {
        self.hidden.contains("unread")
    }
    pub(super) fn suppress_all(&self) -> bool {
        self.hidden.contains("unread") && self.no_inbox_badge
    }
    pub(super) fn show_folder(&mut self, key: &str, visible: bool) {
        if key == "unread" {
            self.ask_inbox = !visible;
            if !visible { return }
        }
        if visible {
            self.hidden.remove(key);
            self.enabled.insert(key.to_owned());
        } else {
            self.hidden.insert(key.to_owned());
            self.enabled.remove(key);
        }
    }
    pub(super) fn resolve_inbox(&mut self, choice: Option<bool>) {
        self.ask_inbox = false;
        if let Some(transfer) = choice {
            self.no_inbox_badge = !transfer;
            self.hidden.insert("unread".into());
            self.enabled.remove("unread");
            if self.active == "unread" { self.active = "all".into(); }
        }
    }
    fn inbox_dialog(&mut self, ctx: &Context, l: Lang) {
        if !self.ask_inbox { return }
        let t = |a,b| l.t(a,b);
        let mut answer = None;
        let modal = kit::modal("hide-inbox").show(ctx, |ui| {
            kit::sheet(ctx, ui, 366.);
            ui.label(title(t("Скрыть папку «Новые»?", "Hide Unread?"), 18.));
            ui.add_space(4.);
            ui.label(t("Показывать её счётчики на папке «Все»?", "Show its counters on All?"));
            ui.label(small(t("Звуки и значки чатов сохранятся. Изменить выбор можно правой кнопкой мыши по папке «Все».", "Chats and sounds are kept. Right-click All to change this later.")));
            ui.add_space(6.);
            ui.separator();
            if kit::command(ui,"inbox",t("Показывать на «Все»","Show on All"),false,false).clicked() {answer=Some(true);}
            if kit::command(ui,"eye-off",t("Скрыть счётчики","Hide counters"),false,false).clicked() {answer=Some(false);}
            ui.separator();
            if kit::command(ui,"x",t("Отмена","Cancel"),false,false).clicked() {self.ask_inbox=false;}
        });
        if answer.is_some() || modal.should_close() {self.resolve_inbox(answer);}
    }
    fn inbox_host(&self) -> &'static str {
        if self.inbox_in_all() { "all" } else { "unread" }
    }
    fn counter_key<'a>(&self, key:&'a str) -> &'a str {
        if key == self.inbox_host() { "unread" } else { key }
    }
}

impl State {
    // The pinned row belongs only to the list presentation, never to the
    // filter, badge, drag payload of a folder, or the bulk mark-read action.
    fn keep_open_row(&mut self,c:&Chat,p:&Prefs,ids:&mut Vec<usize>) {
        let Some((id,position))=&self.inbox_row else {return};
        if c.current!=*id || c.parked_chat || p.skip_new.contains(id)
            || !c.members.contains_key(id) || c.desk.page!=Shelf::Chat {
            self.inbox_row=None;
            return;
        }
        let Some(index)=c.channels.iter().position(|ch|ch.id==*id && ch.delete_at==0)else{
            self.inbox_row=None;return;
        };
        if let Some(i)=ids.iter().position(|&i|i==index){
            if p.inbox_in_all(){return}
            ids.remove(i);
        }
        ids.insert((*position).min(ids.len()),index);
    }
}
fn rail_counts(ui:&Ui,r:Rect,f:&Folder,p:&Prefs,cfg:&Config){
 let a=f.tally;
 if a.total==0 || f.key=="all" && p.suppress_all(){return}
 let key=p.counter_key(&f.key);
 let style=p.styles.get(key).copied().unwrap_or(if key=="all"&&!cfg.all{3}else{cfg.style});
 let pos=r.right_top()+vec2(-2.,10.);
 match style{
 3=>{},
 2=>{ui.painter().circle_filled(pos-vec2(6.,0.),4.,if a.red>0{Color32::from_rgb(193,53,80)}else{button_color()});},
 1=>{pill(ui,pos,a.total,a.red>0,false,false,true);},
 _=>{let w=pill(ui,pos,a.blue,false,false,false,true);
 if a.red>0{pill(ui,pos-vec2(if w>0.{w+1.}else{0.},0.),a.red,true,false,false,true);}
 }
 }
}
pub(super) fn badge(ui: &Ui, pos: Pos2, n: i64, mention: bool, muted: bool) -> f32 {
    draw_badge(ui, pos, n, mention, muted, false)
}
fn draw_badge(ui: &Ui, pos: Pos2, n: i64, mention: bool, muted: bool, rail: bool) -> f32 {
    if n <= 0 && !mention {
        return 0.;
    }
    let label = format!(
        "{}{}",
        if mention && (!rail || n <= 0) {
            "@"
        } else {
            ""
        },
        if rail && n > 99 {
            "99+".into()
        } else if n > 999 {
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
            Color32::from_rgb(173, 51, 77)
        } else if muted {
            Color32::from_rgb(82, 102, 122)
        } else {
            if graphite::active(){button_color()}else{Color32::from_rgb(26, 99, 175)}
        },
    );
    ui.painter()
        .galley(badge_origin(rect,g.mesh_bounds,ui.ctx().pixels_per_point()), g, Color32::WHITE);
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
    tally:Tally,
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
            items: vec![],tally:Default::default(),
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
#[cfg(test)]
fn views(c: &Chat, l: Lang, p: &Prefs) -> Vec<Folder> { with_jira(c,l,p,None) }
fn with_jira(c:&Chat,l:Lang,p:&Prefs,jira:Option<&matterflow::jira::Board>)->Vec<Folder>{
    let names = labels(l);
    let mut v = vec![
        Folder::new("all", l.t("Все", "All"), 0),
        Folder::new("unread", l.t("Новые", "Unread"), 1),
        Folder::new("mention", l.t("Упоминания", "Mentions"), 2),
        Folder::new("dm", names[0], 3),
        Folder::new("groups", names[1], 4),
        Folder::new("channels", names[2], 5),
        Folder::new("bots", names[3], 6),
        Folder::new("muted", l.t("Без звука", "Muted"), 15),
    ];
    let mut dialogs = HashSet::new();
    let mut map = HashMap::with_capacity(c.channels.len());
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
                dialogs.extend(cat.channel_ids.iter().chain(p.projected(cat)).map(String::as_str));
                continue;
            }
            _ => {}
        }
        for id in cat.channel_ids.iter().chain(p.projected(cat)) {
            let slots = map.entry(id.as_str()).or_insert_with(Vec::new);
            if slots.last() != Some(&v.len()) {
                slots.push(v.len())
            }
        }
        v.push(f);
    }
    let start = v.len();
    for s in &p.smart {
        v.push(Folder::new(&s.id, &s.title, 14))
    }
    let cfg=&c.signals;
let threads=c.thread_totals();
let mut unique=HashSet::with_capacity(c.channels.len());
for (i,ch) in c.channels.iter().enumerate(){
 if !unique.insert(ch.id.as_str()){continue}
 let slots=map.get(ch.id.as_str()).map_or(&[][..],Vec::as_slice);
 let root=c.signals_for(ch);
 let (mut b,n)=row_info(c,ch,slots.iter().any(|k|v[*k].icon==7),root);
 let mut combined=root;
 if let Some(t)=threads.get(ch.id.as_str()){combined.combine(*t)}
 if combined.at>0{b|=32}
 let hidden=match ch.peer(&c.me.id){
 Some(u)=>c.extra.pref("direct_channel_show",u)==Some("false"),
 None=>ch.kind=="G"&&c.extra.pref("group_channel_show",&ch.id)==Some("false")
 };
 if hidden&&combined.total()==0&&ch.id!=c.current{continue}
 let filed=p.hide_filed&&!p.pinned(&ch.id)&&slots.iter().any(|k|v[*k].server.is_some_and(|j|c.extra.categories[j].kind=="custom"));
 let local=c.policy(&ch.id);
 let mut add=|k:usize|{
 let mut counts=if k==1&&!cfg.thread_new{root}else{combined};
 if k==2{counts.regular=0}
 let visible=counts.visible(cfg);
 if k==1&&(p.skip_new.contains(&ch.id)||visible.total()==0){return}
 if !local.skip_counts {
 let f=&mut v[k];
 f.tally.add(visible,cfg);
 f.unread+=i64::from(visible.total()>0);
 f.mentioned|=visible.at>0;
 }
 if k!=0||!filed{v[k].items.push(i);}
 };
 add(0);
 if n>0||combined.total()>0{add(1)}
 // The All tab keeps its own sort even when it hosts the inbox.
 for(k,flag)in [32,1|8,2,4,8,64].into_iter().enumerate(){if b&flag!=0{add(k+2)}}
 if ch.kind=="G"&&dialogs.contains(ch.id.as_str()){add(3)}
 for k in slots{add(*k)}
 for(k,s)in p.smart.iter().enumerate(){if s.matches(&ch.id,b){add(start+k)}}
 if filed && p.inbox_in_all() && v[1].items.last()==Some(&i) {v[0].items.push(i);}
}
if p.inbox_in_all(){
    v[0].tally=v[1].tally;
    v[0].unread=v[1].unread;
    v[0].mentioned=v[1].mentioned;
}
if c.extra.crt{
 let mut f=Folder::new("threads",l.t("Обсуждения","Threads"),8);
 let mut seen=HashSet::new();
 for t in c.extra.unread_topics(){
 if let Some(post)=&t.post && c.members.contains_key(&post.channel_id)&& threads.contains_key(post.channel_id.as_str())&&seen.insert(&t.id)&&!c.policy(&post.channel_id).skip_counts{
 let r=c.thread_signals(t).visible(cfg);
 f.tally.add(r,cfg); f.unread+=i64::from(r.total()>0);f.mentioned|=r.at>0;
 }}
 v.insert(1,f)
}
if let Some(board)=jira {
        let mut f=Folder::new("jira","Jira",usize::MAX);
        let mut seen=HashSet::new();
        for (i,ch) in c.channels.iter().enumerate(){
            let Some(user)=ch.peer(&c.me.id).and_then(|id|c.users.get(id)) else{continue};
            if user.contactable() && user.id!=c.me.id && board.index.contains_key(&user.username.to_ascii_lowercase())&&seen.insert(&user.id){
               let mut v=c.signals_for(ch);
               let (bits,n)=row_info(c,ch,false,v);
 if !c.policy(&ch.id).skip_counts{if let Some(t)=threads.get(ch.id.as_str()){v.combine(*t)}f.tally.add(v.visible(cfg),cfg);}
               f.push(i,if bits&64==0{n}else{0},bits&32!=0 && bits&64==0);
            }
        }
        v.push(f);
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
    let filter = v.remove(v.iter().position(|f| f.key == "unread").unwrap());
    let after = v.iter().position(|f| f.key == "all").unwrap() + 1;
    v.insert(after, filter);
    v
}
#[derive(Clone)]
pub(super) struct Chats(Vec<String>, String, Option<Box<User>>, ViewportId);
pub(super) fn scope(c: &Chat) -> String {
    format!("{}-{}-{}-{}", c.dm_scope, c.me.id, c.team, c.drag_nonce)
}
impl Chats {
    pub(super) fn channels(&self) -> Option<&[String]> {
        (self.2.is_none() && !self.0.is_empty()).then_some(&self.0)
    }
    pub(super) fn single(&self)->Option<&str>{
        (self.0.len()==1 && self.2.is_none()).then(||self.0[0].as_str())
    }
    pub(super) fn begin(b: &Response, c: &Chat, ids: Vec<String>, user: Option<&User>) {
        if b.drag_started_by(PointerButton::Primary) {
            DragAndDrop::set_payload(
                &b.ctx,
                Self(
                    ids,
                    scope(c),
                    user.cloned().map(Box::new),
                    b.ctx.viewport_id(),
                ),
            );
        }
    }
    pub(super) fn person(b: &Response, owner: &str, u: &User) {
        if b.drag_started_by(PointerButton::Primary) {
            DragAndDrop::set_payload(
                &b.ctx,
                Self(
                    vec![],
                    owner.into(),
                    Some(Box::new(u.clone())),
                    b.ctx.viewport_id(),
                ),
            );
        }
    }
    pub(super) fn current(ctx: &Context, c: &Chat) -> Option<std::sync::Arc<Self>> {
        DragAndDrop::payload::<Self>(ctx).filter(|v| v.1 == scope(c) && v.3 == ctx.viewport_id())
    }
    fn allowed(&self, a: &Category, c: &Chat) -> bool {
        if self.2.is_some() {
            matches!(a.kind.as_str(), "custom" | "favorites" | "direct_messages")
        } else {
            target(a, c, &self.0)
        }
    }
}
fn ghost(ctx: &Context, id: &str, mouse: Pos2, size: Vec2) -> (Ui, Rect) {
    let view = ctx.content_rect().shrink(6.);
    let size = size.min(view.size().max(Vec2::splat(1.)));
    let corner = (mouse + vec2(13., -size.y * 0.68))
        .max(view.min)
        .min(view.max - size);
    let r = Rect::from_min_size(corner, size);
    let key = Id::new((id, ctx.viewport_id()));
    let mut ui = Ui::new(
        ctx.clone(),
        key,
        UiBuilder::new()
            .layer_id(LayerId::new(Order::Tooltip, key))
            .max_rect(r)
            .sense(Sense::hover()),
    );
    ui.set_clip_rect(ctx.content_rect());
    ui.painter()
        .rect_filled(r.translate(vec2(1., 4.)), 11, Color32::from_black_alpha(60));
    ui.painter()
        .rect_filled(r, 11, surface_color().gamma_multiply(0.94));
    ui.painter()
        .rect_stroke(r, 11, Stroke::new(1_f32, acc_color()), StrokeKind::Inside);
    (ui, r)
}
fn chip_preview(ctx: &Context, payload: &Chats, m: &mut media::Media, c: &Chat) {
    let Some(mouse) = ctx.pointer_interact_pos() else {
        return;
    };
    let ch = payload
        .0
        .first()
        .and_then(|id| c.channels.iter().find(|ch| &ch.id == id));
    let person = payload
        .2
        .as_deref()
        .or_else(|| ch?.peer(&c.me.id).and_then(|id| c.users.get(id)));
    let name = if let Some(c2) = ch {
        c2.title(&c.me.id, &c.users)
    } else if let Some(u) = person {
        u.title()
    } else {
        return;
    };
    let (ui, r) = ghost(ctx, "chat-preview", mouse, vec2(226., 48.));
    let at = r.left_center() + vec2(24., 0.);
    if let Some(u) = person {
        m.face(&ui, at, 16., u, None)
    } else {
        chats::avatar(&ui, at, 16., &name, &name)
    }
    let multi = payload.0.len() > 1;
    truncated(
        &ui,
        at + vec2(24., 0.),
        &name,
        semibold(14.),
        txt_color(),
        r.width() - if multi { 93. } else { 60. },
    );
    if multi {
        badge(
            &ui,
            r.right_center() - vec2(10., 0.),
            payload.0.len() as i64,
            false,
            false,
        );
    }
    ctx.set_cursor_icon(CursorIcon::Grabbing);
}

fn movable(k: &str) -> bool {
    !matches!(k, "all" | "unread")
}
fn drop_slot(start: usize, at: usize, from: usize, n: usize) -> usize {
    let slot = at.clamp(start.min(n), n);
    slot.saturating_sub(usize::from(slot > from))
}
fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_owned());
    }
}
impl Prefs {
    pub(super) fn migrate(&mut self, c: &Chat) {
        // Keep legacy local pins until explicitly removed or confirmed by MM.
        let favorites = c.extra.categories.iter().find(|f| f.kind == "favorites");
        let ids = favorites.map_or(&[][..], |v| v.channel_ids.as_slice());
        if favorites.is_some() && !c.extra.category_stale && (ids.len() != self.server_pins.len()
            || !ids.iter().all(|id| self.server_pins.contains(id)))
        {
            if favorites.is_some() && !c.extra.category_stale {
                self.favorite_home.retain(|id,_|!self.server_pins.contains(id)||ids.contains(id));
            }
            self.server_pins = ids.iter().cloned().collect();
            self.pins.retain(|id| !self.server_pins.contains(id));
        }
        if let Some(dm) = c
            .extra
            .categories
            .iter()
            .find(|f| f.kind == "direct_messages")
        {
            if self.active == dm.id {
                self.active = "dm".into()
            }
            if self.enabled.remove(&dm.id) {
                self.enabled.insert("dm".into());
            }
        }
        if self.sort_version != 0 {
            if favorites.is_some() && !c.extra.category_stale && (self.pin_order.len()!=self.pins.len()+self.server_pins.len() || self.pin_order.iter().any(|id|!self.pinned(id))){
                self.sync_pin_order(ids);
            }
            return;
        }
        // The old release wrote "manual" on drop only in local lists. Server
        // folders only got an override from the menu. A saved local sequence
        // could also have been generated by an unintended drop.
        self.sort.retain(|key, mode| {
            key!="all" && !fixed(key) && (mode == "alpha" || mode == "manual" && !self.manual.contains_key(key))
        });
        self.manual.remove("all");
        self.manual.remove("unread");
        let mut pins: Vec<_> = c
            .channels
            .iter()
            .filter(|ch| self.pins.contains(&ch.id))
            .collect();
        pins.sort_by_cached_key(|ch| (std::cmp::Reverse(c.row_time(ch)), &ch.id));
        self.pin_order = pins.iter().map(|ch| ch.id.clone()).collect();
        let mut rest: Vec<_> = self
            .pins
            .iter()
            .filter(|v| !self.pin_order.contains(v))
            .cloned()
            .collect();
        rest.sort();
        self.pin_order.extend(rest);
        self.sort_version = 1;
        self.sync_pin_order(ids);
    }
    fn sync_pin_order(&mut self,ids:&[String]){
        let mut seen=HashSet::new();
        self.pin_order.retain(|id|(self.pins.contains(id)||self.server_pins.contains(id))&&seen.insert(id.clone()));
        self.pin_order.extend(ids.iter().filter(|id|seen.insert((*id).clone())).cloned());
    }
    pub(super) fn use_recent(&mut self){self.sort.remove("all");}
    pub(super) fn enable_jira_default(&mut self){if !self.hidden.contains("jira"){self.add_jira()}}
    pub(super) fn mode(&self, key: &str) -> &'static str {
        if !fixed(key) {
            match self.sort.get(key).map(String::as_str) {
                Some("alpha") => return "alpha",
                Some("manual") => return "manual",
                _ => {}
            }
        }
        "recent"
    }
    fn pinned(&self, id: &str) -> bool {
        self.pins.contains(id) || self.server_pins.contains(id)
    }
    fn pin(&mut self, id: &str) {
        self.pin_order.retain(|v| v != id);
        if !self.pins.remove(id) {
            self.pins.insert(id.into());
            self.pin_order.push(id.into());
        }
    }
    pub(super) fn pinned_here(&self,key:&str,id:&str)->bool{
        if key=="all"{self.pinned(id)}
        else{self.folder_pins.get(key).is_some_and(|ids|ids.iter().any(|v|v==id))}
    }
    fn toggle_here(&mut self,key:&str,id:&str){
        if key=="all" {return}
        let order=self.folder_pins.entry(key.to_owned()).or_default();
        if order.iter().any(|v|v==id){order.retain(|v|v!=id)}else{order.push(id.to_owned())}
        if order.is_empty(){self.folder_pins.remove(key);}
    }
    // A server favorite occupies its own category. Keep its former membership
    // locally only while the server actually reports it as a favorite.
    pub(super) fn projected<'a>(&'a self,cat:&'a Category)->impl Iterator<Item=&'a String>{
        self.favorite_home.iter().filter_map(move |(id,(folder,_))|{
            (folder==&cat.id && self.server_pins.contains(id) && !cat.channel_ids.contains(id)).then_some(id)
        })
    }
    fn favorite_command(&mut self,c:&Chat,ch:&Channel)->Option<Command>{
        let id=&ch.id;
        let fav=c.extra.categories.iter().find(|f| f.kind=="favorites")?;
        if !fav.channel_ids.contains(id){
            self.favorite_home.remove(id);
            if let Some((folder,index))=c.extra.categories.iter().filter(|a|allowed(a,ch)&&a.kind!="favorites")
                .find_map(|a|a.channel_ids.iter().position(|v|v==id).map(|pos|(a.id.clone(),pos))){
                self.favorite_home.insert(id.clone(),(folder,index));
            }
            return Some(c.extra.moved(id,&fav.id,None));
        }
        // Do not remove another physical membership if a server permits both.
        if c.extra.categories.iter().any(|a|a.kind!="favorites"&&allowed(a,ch)&&a.channel_ids.contains(id)){
            let mut list=fav.clone();
            list.channel_ids.retain(|v|v!=id);
            return Some(Command::Move(vec![list]));
        }
        if let Some((home,pos))=self.favorite_home.get(id)
            && let Some(dest)=c.extra.categories.iter().find(|a|&a.id==home && a.kind!="favorites"&&allowed(a,ch)){
            let mut src=fav.clone();
            src.channel_ids.retain(|v|v!=id);
            let mut restored=dest.clone();
            restored.channel_ids.insert((*pos).min(restored.channel_ids.len()),id.clone());
            return Some(Command::Move(vec![src,restored]));
        }
        unfile(c,std::slice::from_ref(id))
    }
    pub(super) fn pin_menu(&mut self,ui:&mut Ui,l:Lang,c:&Chat,key:&str,ch:&Channel,busy:bool,cmd:&mut Option<Command>){
        let t=|a,b|l.t(a,b);
        let id=&ch.id;
        if key!="all" {
            let yes=self.pinned_here(key,id);
            let pin=kit::command(ui,"pin",if yes{t("Открепить","Unpin")}else{t("Закрепить","Pin")},false,false)
                .on_hover_text(t("Только в этой папке на этом устройстве","Only in this folder on this device"));
            #[cfg(test)]
            ui.ctx().data_mut(|d|d.insert_temp(Id::new("qa_local_pin"),pin.rect));
            if pin.clicked(){self.toggle_here(key,id);ui.close();}
        }
        let server=self.server_pins.contains(id);
        let legacy=self.pins.contains(id);
        let available=c.extra.categories.iter().any(|a|a.kind=="favorites");
        if available{
            let enabled=!busy&&!c.extra.category_stale;
            let b=ui.add_enabled_ui(enabled,|ui|{
                kit::command(ui,"star",if server{t("Открепить из «Все»","Unpin from All")}else{t("Закрепить во «Все»","Pin in All")},false,false)
            }).inner.on_hover_text(t("Синхронизируется с избранным Mattermost","Sync with Mattermost Favorites"));
            #[cfg(any(test,feature="lab"))]
            ui.ctx().data_mut(|d|d.insert_temp(Id::new("qa_pin"),b.rect));
            if b.clicked(){*cmd=self.favorite_command(c,ch);ui.close();}
        }
        if legacy || (!available && key=="all"){
            let local=kit::command(ui,"pin",if legacy{t("Снять локальное закрепление во «Все»","Remove local pin from All")}else{t("Закрепить локально","Pin locally")},false,false);
            if local.clicked(){self.pin(id);ui.close();}
        }
    }
    pub(super) fn can_move(&self, key: &str, group: &[String], to: &str) -> bool {
        let pinned = self.pinned_here(key,to);
        (pinned || self.mode(key) == "manual")
            && !group.is_empty()
            && group.iter().all(|id| id != to && self.pinned_here(key,id) == pinned)
    }
    pub(super) fn move_rows(
        &mut self,
        key: &str,
        c: &Chat,
        ids: &[usize],
        group: &[String],
        to: &str,
        below: bool,
    ) {
        if !self.can_move(key, group, to) {
            return;
        }
        if !ids.iter().any(|&i|c.channels[i].id==to) ||
            group.iter().any(|id|!ids.iter().any(|&i|&c.channels[i].id==id)){return}
        let pins=self.pinned_here(key,to);
        let visible=ids.iter().map(|&i|&c.channels[i].id)
            .filter(|id|self.pinned_here(key,id)==pins).cloned().collect::<Vec<_>>();
        let order=if !pins {self.manual.entry(key.into()).or_default()}
            else if key=="all"{&mut self.pin_order}
            else{self.folder_pins.entry(key.into()).or_default()};
        for id in visible {if !order.contains(&id){order.push(id)}}
        order.retain(|id| !group.contains(id));
        if let Some(at) = order.iter().position(|v| v == to) {
            order.splice(
                at + usize::from(below)..at + usize::from(below),
                group.iter().cloned(),
            );
        }
    }
}
// Keep a neighbour in place when the first row itself moves to the top.
fn nearest_anchor(c: &Chat, ids: &[usize], old: &[String], top: usize) -> Option<(usize, usize)> {
    old.iter()
        .enumerate()
        .filter_map(|(k, id)| {
            let at = top + k;
            let new = if ids.get(at).is_some_and(|&i| c.channels[i].id == *id) {
                at
            } else {
                ids.iter().position(|&i| c.channels[i].id == *id)?
            };
            Some((new, at))
        })
        .min_by_key(|(i, j)| i.abs_diff(*j))
}
fn fixed(key: &str) -> bool {
    matches!(key, "unread" | "jira")
}
pub(super) fn sort_key(key: &str, server: Option<usize>, c: &Chat, p: &Prefs, ids: &mut [usize]) {
    sort_base(key,server,c,p,ids);
    apply_pins(key,c,p,ids);
}
fn sort_base(key:&str,server:Option<usize>,c:&Chat,p:&Prefs,ids:&mut [usize]){
    match p.mode(key) {
        "alpha" => ids.sort_by_cached_key(|&i| {
            (
                c.channels[i].title(&c.me.id, &c.users).to_lowercase(),
                &c.channels[i].id,
            )
        }),
        "manual" => {
            let order = p
                .manual
                .get(key)
                .or_else(|| server.map(|k| &c.extra.categories[k].channel_ids));
            let ranks: HashMap<_, _> = order
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(i, id)| (id, i))
                .collect();
            ids.sort_by_key(|i| {
                (
                    ranks.get(&c.channels[*i].id).copied().unwrap_or(usize::MAX),
                    &c.channels[*i].id,
                )
            })
        }
        _ => ids.sort_by_cached_key(|&i| {
            (
                std::cmp::Reverse(c.row_time(&c.channels[i])),
                &c.channels[i].id,
            )
        }),
    }
    }
fn apply_pins(key:&str,c:&Chat,p:&Prefs,ids:&mut [usize]){
    let order=if key=="all"{
        if p.pins.is_empty()&&p.server_pins.is_empty(){return}
        &p.pin_order
    }else if let Some(v)=p.folder_pins.get(key){v}else{return};
    let ranks:HashMap<_,_>=order.iter().enumerate().map(|(i,k)|(k,i)).collect();
    ids.sort_by_key(|&i|{
        let id=&c.channels[i].id;
        if key=="all" && !p.pinned(id){return usize::MAX}
        ranks.get(id).copied().unwrap_or(if key=="all"{usize::MAX-1}else{usize::MAX})
    });
}
fn sort(f: &Folder, c: &Chat, p: &Prefs, ids: &mut [usize]) {
    sort_key(&f.key, f.server, c, p, ids);
 if f.key=="unread"{let threads=c.thread_totals(); ids.sort_by_cached_key(|&i|{let ch=&c.channels[i];let a=c.signals_for(ch);
 (!(a.at>0||c.signals.thread_new&&threads.get(ch.id.as_str()).is_some_and(|t|t.at>0)),!a.dm,std::cmp::Reverse(c.row_time(ch)))});apply_pins(&f.key,c,p,ids)}
}
fn mode_name(l: Lang, k: &str) -> &'static str {
    match k {
        "alpha" => l.t("По алфавиту", "Alphabetical"),
        "manual" => l.t("Вручную", "Manual"),
        _ => l.t("По активности", "Recent activity"),
    }
}
pub(super) fn sort_choices(
    ui: &mut Ui,
    l: Lang,
    key: &str,
    server: Option<usize>,
    items: &[usize],
    c: &Chat,
    p: &mut Prefs,
) {
    ui.set_width(222.);
    if key=="jira"{
        for (on,label,icon) in [(false,l.t("По сотрудникам","By person"),"users-round"),(true,l.t("По заявкам","By issue"),"list")]{
            if kit::command(ui,icon,label,false,p.grouped()==on).clicked(){p.jira_by_issue=Some(on);ui.close()}
        }
        return
    }
    for (k, icon) in [
        ("recent", "clock-3"),
        ("alpha", "list"),
        ("manual", "grip-vertical"),
    ] {
        if key=="jira" && k!="recent"{continue}
        let b = kit::command(ui, icon, mode_name(l, k), false, p.mode(key) == k);
        #[cfg(feature = "lab")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new(format!("qa_sort_{k}")), b.rect));
        if b.clicked() {
            if !fixed(key) {
                if k == "manual" && !p.manual.contains_key(key) {
                    let mut ids = items.to_vec();
                    sort_base(key, server, c, p, &mut ids);
                    p.manual.insert(
                        key.into(),
                        ids.iter().map(|&i| c.channels[i].id.clone()).collect(),
                    );
                }
                p.sort.insert(key.into(), k.into());
            }
            ui.close()
        }
        if fixed(key) {
            ui.separator();
            ui.add(
                Label::new(small(l.t(
                    "Другие режимы доступны в папках",
                    "Other modes are available in folders",
                )))
                .wrap(),
            );
            break;
        }
    }
}
pub(super) fn unfile(c: &Chat, ids: &[String]) -> Option<Command> {
    let mut list = c.extra.categories.clone();
    let mut changed = HashSet::new();
    for id in ids {
        let ch = c.channels.iter().find(|ch| &ch.id == id)?;
        let dest = if matches!(ch.kind.as_str(), "G" | "D") {
            "direct_messages"
        } else {
            "channels"
        };
        let mut found = false;
        for cat in &mut list {
            if matches!(cat.kind.as_str(), "custom" | "favorites") && cat.channel_ids.contains(id) {
                cat.channel_ids.retain(|v| v != id);
                changed.insert(cat.id.clone());
                found = true
            }
        }
        if found {
            let cat = list.iter_mut().find(|cat| cat.kind == dest)?;
            if !cat.channel_ids.contains(id) {
                cat.channel_ids.push(id.clone());
                changed.insert(cat.id.clone());
            }
        }
    }
    list.retain(|cat| changed.contains(&cat.id));
    (!list.is_empty()).then_some(Command::Move(list))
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
pub(super) fn move_menu(
    ui: &mut Ui,
    l: Lang,
    c: &Chat,
    p: &mut Prefs,
    ids: &[String],
    cmd: &mut Option<Command>,
    new_folder: &mut Option<Category>,
) {
    ui.separator();
    kit::submenu(
        ui,
        "folder-open",
        l.t("Переместить в папку", "Move to folder"),
        |ui| {
            ScrollArea::vertical().max_height(290.).show(ui, |ui| {
                for a in c.extra.categories.iter().filter(|a| target(a, c, ids)) {
                    if ui.button(category_title(l, a)).clicked() {
                        *cmd = Some(c.extra.moved_many(ids, &a.id, None));
                        ui.close()
                    }
                }
            });
        },
    );
    if let Some(reset) = unfile(c, ids)
        && kit::command(
            ui,
            "x",
            l.t("Убрать из папки", "Remove from folder"),
            false,
            false,
        )
        .clicked()
    {
        *cmd = Some(reset);
        ui.close();
    }
    if !ids.is_empty()
        && kit::command(
            ui,
            "plus",
            l.t("Создать папку с выбранными…", "New folder with selection…"),
            false,
            false,
        )
        .clicked()
    {
        *new_folder = Some(Category {
            channel_ids: ids.to_vec(),
            ..Default::default()
        });
        ui.close();
    }
    if !p.smart.is_empty() {
        kit::submenu(
            ui,
            "list-filter",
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
pub(super) const GUIDE_KEYS: [&str; 5] = ["unread", "mention", "dm", "groups", "channels"];
impl Prefs {
    pub(super) fn guide_flags(&self) -> [bool; 5] {
        GUIDE_KEYS.map(|key| {
            !self.hidden.contains(key)
                && (key == "unread" || self.legacy || self.enabled.contains(key))
        })
    }
    pub(super) fn apply_flags(&mut self, values: [bool; 5]) {
        for ((k, v), old) in GUIDE_KEYS.into_iter().zip(values).zip(self.guide_flags()) {
            if old == v {
                continue;
            }
            if v {
                self.hidden.remove(k);
                self.enabled.insert(k.into());
            } else {
                self.hidden.insert(k.into());
                self.enabled.remove(k);
                if self.active == k {
                    self.active = "all".into()
                }
            }
        }
    }
}
pub(super) fn filed_switch(ui: &mut Ui, p: &mut Prefs, l: Lang) {
    kit::setting(
        ui,
        "list-filter",
        l.t(
            "Скрывать чаты из папок в разделе „Все“",
            "Hide filed chats in All",
        ),
        "",
        &mut p.hide_filed,
    );
}
fn rail_menu(ui: &mut Ui, l: Lang, p: &mut Prefs, nav: &mut State) {
    let t = |a, b| l.t(a, b);
    ui.set_width(248.);
    ui.spacing_mut().item_spacing.y = 2.;
    for (i, label) in [
        t("Создать папку", "New folder"),
        t("Управление папками", "Manage folders"),
        t("Рекомендуемые папки", "Recommended folders"),
        t("Скрывать в «Все»", "Hide in All"),
    ]
    .into_iter()
    .enumerate()
    {
        if i == 3 {
            ui.separator();
        }
        let mut b = kit::command(
            ui,
            ["plus", "settings-2", "star", "list-filter"][i],
            label,
            false,
            i == 3 && p.hide_filed,
        );
        #[cfg(feature = "lab")]
        if i == 0 {
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::new("qa_create_server"), b.rect))
        }
        if i == 3 {
            b = b.on_hover_text(t(
                "Скрывать в разделе „Все“ чаты, уже добавленные в папки",
                "Hide chats already in folders from All",
            ));
        }
        if b.clicked() {
            match i {
                0 => nav.category = Some(Category::default()),
                1 | 2 => nav.show_folders(i == 2, None),
                _ => p.hide_filed = !p.hide_filed,
            }
            ui.close();
        }
    }
    let alerts = kit::command(ui, "bell", t("Уведомления и звуки", "Notifications and sounds"), false, false);
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(Id::new("qa_folder_alerts"), alerts.rect));
    if alerts.clicked() {
        nav.open_notifications = true;
        ui.close();
    }
}
fn folder_menu(
    ui: &mut Ui,
    l: Lang,
    (f, c): (&Folder, &Chat),
    p: &mut Prefs,
    nav: &mut State,
    m: &mut media::Media,
    cmd: &mut Option<Command>,
) {
    let t = |a, b| l.t(a, b);
    let cat = f.server.map(|i| &c.extra.categories[i]);
    ui.set_max_width(260.);
    ui.add(Label::new(title(&f.title, 14.)).truncate())
        .on_hover_text(&f.title);
    rail_menu(ui, l, p, nav);
 if f.key=="all" && p.hidden.contains("unread") {
    let mut show=!p.suppress_all();
    if kit::toggle(ui,&mut show,t("Счётчики «Новых»","Unread counters")).clicked(){
        p.no_inbox_badge=!show;
    }
 }
 let counter=p.counter_key(&f.key);
 if !(f.key=="all" && p.suppress_all()){ui.menu_button(t("Счётчик папки","Folder badge"),|ui|{
 for (i,name) in [t("Раздельный","Split"),t("Общий","Combined"),t("Точка","Dot"),t("Скрыть","Hide"),t("По умолчанию","Default")].iter().enumerate(){
 if ui.selectable_label(p.styles.get(counter).copied().unwrap_or(4)==i as u8,*name).clicked(){
 if i==4{p.styles.remove(counter);}else{p.styles.insert(counter.to_owned(),i as u8);}ui.close();
 }}
 });
    }
    ui.separator();
    if !f.items.is_empty()
        && cat.is_none_or(|a| a.kind != "managed")
        && kit::command(
            ui,
            "check-check",
            t("Прочитать всё", "Mark all read"),
            false,
            false,
        )
        .clicked()
    {
        *cmd = Some(Command::ReadChannels(
            f.items.iter().map(|i| c.channels[*i].id.clone()).collect(),
        ));
        ui.close()
    }
    if f.key != "threads" {
        kit::submenu(ui, "list", t("Сортировка", "Sort"), |ui| {
            sort_choices(ui, l, &f.key, f.server, &f.items, c, p)
        });
    }
    if let Some(a) = cat
        && a.kind != "managed"
    {
        if a.kind != "direct_messages"
            && kit::command(
                ui,
                if a.muted { "bell" } else { "bell-off" },
                if a.muted {
                    t("Включить уведомления", "Unmute")
                } else {
                    t("Выключить уведомления", "Mute folder")
                },
                false,
                false,
            )
            .clicked()
        {
            let mut a = a.clone();
            a.muted = !a.muted;
            *cmd = Some(Command::Category(a));
            ui.close()
        }
        if a.kind == "custom"
            && kit::command(ui, "pencil", t("Переименовать", "Rename"), false, false).clicked()
        {
            nav.category = Some(a.clone());
            ui.close()
        }
    }
    if let Some(a) = p.smart.iter().find(|s| s.id == f.key)
        && kit::command(
            ui,
            "list-filter",
            t("Изменить фильтр", "Edit filter"),
            false,
            false,
        )
        .clicked()
    {
        nav.editor = Some(a.clone());
        ui.close()
    }
    kit::submenu(ui, "layout-grid", t("Значок", "Icon"), |ui| {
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
    let local = p.local_title(&f.key).is_some();
    let own = local
        || cat.is_some_and(|v| v.kind == "custom" && v.user_id == c.me.id && v.team_id == c.team);
    if f.key != "all"
        && kit::command(
            ui,
            "eye-off",
            if own {
                t("Скрыть", "Hide")
            } else {
                t("Убрать с панели", "Remove from sidebar")
            },
            false,
            false,
        )
        .clicked()
    {
        if f.key=="unread"{p.show_folder(&f.key,false)}else{p.hidden.insert(f.key.clone());}
        ui.close()
    }
    if own {
        ui.separator();
        let b = kit::command(
            ui,
            "trash-2",
            t("Удалить папку", "Delete folder"),
            true,
            false,
        );
        #[cfg(feature = "lab")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("qa_remove_folder"), b.rect));
        if b.clicked() {
            nav.manage = false;
            choices::remove(ui, c, &f.key, local)
        }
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
    if !movable(from) || !movable(to) || from == to {
        return;
    }
    let mut order: Vec<_> = views.iter().collect();
    if let (Some(a), Some(b)) = (
        order.iter().position(|v| v.key == from),
        order.iter().position(|v| v.key == to),
    ) {
        let item = order.remove(a);
        order.insert(b.min(order.len()), item);
        let mut ids: Vec<_> = order
            .iter()
            .filter(|v| v.server.is_some())
            .map(|v| v.key.clone())
            .collect();
        for (i, cat) in c.extra.categories.iter().enumerate() {
            if cat.kind == "direct_messages" {
                ids.insert(i.min(ids.len()), cat.id.clone());
            }
        }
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
 let(r,_)=ui.allocate_exact_size(vec2((ui.available_width()-122.).max(0.),36.),Sense::hover());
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
 p.manual.remove(&smart.id);p.folder_pins.remove(&smart.id);p.sort.remove(&smart.id);p.icons.remove(&smart.id);p.hidden.remove(&smart.id);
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
pub(super) fn receipt_at(ui:&Ui,row:&Response,at:Pos2,s:&Controller,ch:&Channel,last:Option<&Post>,l:Lang)->bool {
    let Some(value) = last.and_then(|post|s.receipts.preview_mark(&s.chat,ch,post)) else {return false};
    super::feed::checks(ui,at,&value,true);
    let hit=Rect::from_center_size(at,vec2(19.,20.)).intersect(row.rect);
    if value!=crate::controller::receipts::Mark::Sent {qa_rect(ui,s,"qa_read_mark",hit);}
    if row.hovered() && ui.rect_contains_pointer(hit) {
        let mut glyph=row.clone();
        glyph.rect=hit;
        glyph.interact_rect=hit;
        super::feed::receipt_tip(glyph,super::feed::receipt_hint(&value,l,s.chat.peer_dialog(ch)));
    }
    true
}
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    m: &mut media::Media,
    s: &Controller,
    l: Lang,
    ch: &Channel,
    p: &Prefs,
    folder: &str,
    selected: bool,
    avatar: bool,
    cards: bool,
    h: f32,
    unread_view: bool,
    role:&str,
    primary:bool,
    jira: &super::jira::Manager,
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
    if ui.is_rect_visible(r)&&let Some(id)=peer{c.view.seen(ui.ctx(),id,0)}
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
    let active = primary && !c.parked_chat && ch.id == c.current;
    let mut info=c.signals_for(ch); let muted=info.muted;
 if c.extra.crt&&(!unread_view||c.signals.thread_new)&&!c.inline_channel(ch){
 let mut seen = HashSet::new();
        for t in c.extra.unread_topics().filter(|t|t.post.as_ref().is_some_and(|p|p.channel_id==ch.id)) {
            if seen.insert(&t.id) { info.combine(c.thread_signals(t)) }
        }
 }
 let n=info.total();
 if c.policy(&ch.id).hide_badge{info=Counts::default();}
    if selected {
        ui.painter().rect_filled(r.shrink2(vec2(4., 1.)), 8, selected_color());
    } else {
        motion::selection(ui,b.id.with("room-selection"),r.shrink2(vec2(4.,1.)),8,active,b.hovered());
    }
    let mid = r.center().y;
    let at = pos2(if avatar { r.center().x } else { r.left() + 31. }, mid);
    let radius = (h * 0.34).min(20.);
    if selected {
        if ch.kind=="D"{ui.painter().circle_filled(at,radius,acc_color());}else{ui.painter().rect_filled(Rect::from_center_size(at,Vec2::splat(2.*radius)),radius*0.52,acc_color());}
        mark(ui, at, "check", 18., surface_color())
    } else if let Some(u) = peer.and_then(|id| c.users.get(id)) {
        m.face(ui, at, radius, u, c.extra.presence.get(&u.id))
    } else if ch.kind=="D" {
        chats::avatar(ui, at, radius, &title, &ch.id);
    } else {
        ui.painter().rect_filled(
            Rect::from_center_size(at,Vec2::splat(2.*radius)),
            radius*0.52,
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

    if let Some(user)=peer.and_then(|id|c.users.get(id)) {
        jira.avatar_button(ui,s,user,at,radius,l);
    }
    if avatar {
 if primary{pair(ui,avatar_badge_end(r),info,&c.signals,Some(r));}
 kit::avatar_hint(ui, &b, at, radius, &title, peer.and_then(|id| c.extra.presence.get(id)).filter(|_| !selected), l);
 return b;
    }
    let x = r.left() + 62.;
    let end = r.right() - 14.;
    let y = mid - 10.;
    let mut clock = time(c.row_time(ch));
    // Keep the full year in the existing date tooltip.
    if clock.len() == 10 && clock.is_ascii() && clock.as_bytes()[5] == b'.' {
        clock.replace_range(6..8, "");
    }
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
    if b.hovered() && ui.rect_contains_pointer(clock_rect.expand(2.)) {
        let ms = c.row_time(ch);
        if ms > 0 {
            b.clone()
                .on_hover_text(format!("{} {}", stamp(ms, true), stamp(ms, false)));
        }
    }
    let last = c.preview_post(ch);
    let mut right = clock_rect.left() - 7.;
    if right-x>=40. && receipt_at(ui,&b,pos2(right-6.,y),s,ch,last,l) {
        right-=19.;
    }
    for (flag, key) in [(muted, "bell-off"), (p.pinned_here(folder,&ch.id), "pin")] {
        if flag {
            right -= 16.;
            mark(ui, pos2(right + 7., y), key, 13., dim_color())
        }
    }

    super::status::list_name(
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
    let w = if primary {pair(ui,pos2(end,mid+11.),info,&c.signals,None)}else{0.};
    let draft = c.drafts.get(&ch.id);
    let attached = c.attached.get(&ch.id).map_or(0, Vec::len);
    let preview = if !draft.is_empty() {
        format!("{}  {}", l.t("Черновик", "Draft"), snippet(draft))
    } else if attached > 0 {
        format!(
            "{} · {} {}",
            l.t("Черновик", "Draft"),
            l.t("Вложения", "Attachments"),
            attached
        )
    } else if c.deleted_tail(ch).is_some() {
        l.t("Сообщение удалено", "Message deleted").into()
    } else if let Some(post) = last {
        let value = post_snippet(s, post, l, cards);
        if ch.kind!="D" && post.user_id!=c.me.id && ui.is_rect_visible(r) && !post.user_id.is_empty(){c.view.seen(ui.ctx(),&post.user_id,0)}
        preview_author(c,ch,post,l,value)
    } else if c.preview_empty(ch) {
        l.t("Нет сообщений", "No messages").into()
    } else {
        String::new()
    };
    let preview=if role.is_empty(){preview}else{format!("{role}  ·  {preview}")};
    preview_line(ui,m,c,
        pos2(x, mid + 11.),
        &preview,
        font(13.),
        if draft.is_empty() && attached == 0 {
            dim_color()
        } else {
            bad_color()
        },
        end - x - w - 4.,
    );
    b
}
fn preview_author(c:&Chat,ch:&Channel,p:&Post,l:Lang,value:String)->String{
    if !p.user_id.is_empty() && p.user_id==c.me.id{return format!("{} · {value}",l.t("Вы","You"))}
    if ch.kind!="D" && let Some(u)=c.users.get(&p.user_id){
        let name=u.title();if !name.is_empty(){return format!("{name} · {value}")}
    }
    value
}
#[test]
fn preview_author_all_modes(){
    let mut c=Chat::default();c.me.id="self".into();
    c.users.insert("peer".into(),User{username:"peer".into(),first_name:"Иван".into(),..Default::default()});
    for kind in ["D","G","O","P"]{
        let ch=Channel{kind:kind.into(),..Default::default()};
        let mut p=Post{user_id:"self".into(),..Default::default()};
        assert_eq!(preview_author(&c,&ch,&p,Lang(false),"Фото".into()),"Вы · Фото");
        p.user_id="peer".into();
        let name=c.users["peer"].title();
        assert_eq!(preview_author(&c,&ch,&p,Lang(false),"📷".into()),if kind=="D"{"📷".to_owned()}else{format!("{name} · 📷")});
    }
}
pub(super) fn post_snippet(s: &Controller, post: &Post, l: Lang, cards: bool) -> String {
    let c = &s.chat;
    let _ = cards;
    if matterflow::api::ktalk::card(post) {return l.t("Встреча в Толке","Kontur Talk meeting").into();}
    if post.props["is_sensitive"] == true
        || post.props["is_burn_on_read"] == true
        || post.kind.contains("burn_on_read")
    {
        return l.t("Сообщение", "Message").into();
    }
    let message = s
        .api
        .as_ref()
        .and_then(|a| crate::controller::quote::display(c, &a.base, post, true))
        .map_or(post.message.as_str(), |(_, body)| body)
        .trim();
    if message.is_empty() && post.files().is_empty() && !post.message.is_empty() {
        l.t("Цитата", "Quote").into()
    } else if message.is_empty() {
        let files = post.files();
        if files.is_empty() {
            return l.t("Файл", "File").into();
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
        let b=rich::render(&s.chars().take(2048).collect::<String>(),640.);
        // Markdown uses invisible spacers which only make sense with its icon layer.
        let mut icons=b.icons.into_iter().peekable();
        let mut out=String::new();
        for (i,ch) in b.job.text.chars().enumerate(){
            if icons.peek().is_some_and(|x| x.0==i){
                out.push_str(&rich::emoji(&icons.next().unwrap().1));
            }else{out.push(ch)}
        }
        plain=out;
        &plain
    } else {s};
    use unicode_segmentation::UnicodeSegmentation;
    s.graphemes(true).take(105).collect::<String>().replace(['\n','\r','\t']," ")
}
fn row_symbols(mut tail:&str)->(String,Vec<(usize,String)>){
    use unicode_segmentation::UnicodeSegmentation;
    let mut out=String::new();let mut icons=vec![];let mut index=0;
    while !tail.is_empty(){
        let g=tail.graphemes(true).next().unwrap();
        let code=rich::shortcode(tail);
if let Some(name)=code.or_else(||(!g.is_ascii()&&emojis::get(g).is_some()).then_some(g)){
            icons.push((index,name.into()));out.push('\u{2003}');index+=1;
            tail=&tail[if code.is_some(){name.len()+2}else{g.len()}..];
        }else{out.push_str(g);index+=g.chars().count();tail=&tail[g.len()..];}
    }
    (out,icons)
}
pub(super) fn preview_line(ui:&Ui,m:&mut media::Media,c:&Chat,at:Pos2,s:&str,f:FontId,color:Color32,w:f32){
    if w<8.||!ui.is_rect_visible(Rect::from_center_size(at+vec2(w/2.,0.),vec2(w,18.))){return}
    if !s.contains(':')&&!s.chars().any(|ch|ch as u32>=0x2000){return truncated(ui,at,s,f,color,w)}
    let (line,icons)=row_symbols(s);
    if icons.is_empty(){return truncated(ui,at,s,f,color,w)}
    let mut job=egui::text::LayoutJob::simple_singleline(line,f,color);
    job.wrap.max_width=w;job.wrap.max_rows=1;job.wrap.break_anywhere=true;
    let layout=ui.fonts_mut(|f|f.layout_job(job));
    for (i,name) in icons{
        let left=layout.pos_from_cursor(egui::text::CCursor::new(i)).left();
        let right=layout.pos_from_cursor(egui::text::CCursor::new(i+1)).left();
        if right-left>6.&&right<=w&&(!layout.elided||right<layout.size().x-1.){
            popup::glyph(ui,m,c,&name,at+vec2((left+right)*0.5,0.),(right-left).min(16.));
        }
    }
    ui.painter().galley(at-vec2(0.,layout.size().y*0.5),layout,color);
}
#[test]
fn preview_emoji_keeps_text_and_custom_icons(){
    for s in ["😀","👍🏾",":wave_hand:","**привет** :team_ok:","Вы · :heart:","🙂🙂"] {
        let text=snippet(s);
        assert!(!text.trim().is_empty(),"{s}");
        let (row,icons)=row_symbols(&text);
        assert!(!icons.is_empty(),"{s} {text}");
        if s.contains("привет"){assert!(row.contains("привет")&&icons[0].1=="team_ok")}
    }
}
impl App {
    pub(super) fn navigation(&mut self, ctx: &Context, w: f32, panel: bool) {
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &mut self.state;
        let cfg = &mut self.dock.cfg;
        let m = &mut self.media;
        let nav = &mut self.nav;
        let legacy = format!("{}-{}", s.chat.me.id, s.chat.team);
        let scope = format!("{}-{}-{}", s.slot, s.chat.dm_scope, s.chat.team);
        let folders = self.desktop.folders();
        if !folders.contains_key(&scope)
            && let Some(old) = folders.remove(&legacy)
        {
            folders.insert(scope.clone(), old);
        }
        let mut visible_chats = Vec::new();
        let mut receipt_rows=Vec::new();
        let mut unread_root = None;
 let mut mention_jump=None;
        let mut mark_read = None;
        let mut transfer = None;
        let mut new_folder = None;
        let mut new_person = None;
        let focused = ctx.input(|i| i.focused);
        if !focused && Chats::current(ctx, &s.chat).is_some() {
            DragAndDrop::clear_payload(ctx);
        }
        let payload = Chats::current(ctx, &s.chat);
        if !focused || nav.list_drag.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            nav.drag = None;
            nav.list_drag = None;
            nav.hover = None;
        }
        let mut over = false;
        if nav.scope != scope {
            *nav = State {
                scope: scope.clone(),
                ..State::default()
            }
        }
        let mut carry = s.relay.drag.take();
        let p = folders.entry(scope).or_default();
        let prompt_was_open = p.ask_inbox;
        p.migrate(&s.chat);
        if let Some((key, id)) = s.chat.folder_ack.take()
            && let Some(smart) = p.smart.iter_mut().find(|f| f.id == key)
        {
            smart.add(&[id]);
        }
        if payload.is_none() {
            nav.hover = None
        }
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
            && !s.running("categories")
            && let Some((ids, order)) = nav.pending.take()
            && s.chat
                .extra
                .categories
                .iter()
                .map(|cat| &cat.id)
                .eq(ids.iter())
            && s.chat.order_ack.take() == Some(ids)
        {
            p.order = order;
        }
        let before = p.order.clone();
        let board=self.dock.jira.for_user(s);
        let views = with_jira(&s.chat,l,p,board.map(|b|b.as_ref()));
 if p.active!=p.inbox_host() || s.chat.desk.page!=Shelf::Chat || s.chat.parked_chat || nav.inbox_row.as_ref().is_some_and(|(id,_)|id!=&s.chat.current){nav.inbox_row=None;}
        if board.is_none(){nav.jira_layout=Default::default();nav.jira_focus=None;}
        let mut jira_direct=None;
        let mut jira_check=Vec::new();
        if p.hidden.contains(&p.active)
            || (!s.running("categories")
                && !s.chat.extra.categories.is_empty()
                && !views.iter().any(|f| f.key == p.active))
        {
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
                        || f.server
                            .is_some_and(|k| s.chat.extra.categories[k].kind == "custom")
                        || !f.items.is_empty()
                        || payload.is_some()
                            && f.server.is_some_and(|k| {
                                matches!(
                                    s.chat.extra.categories[k].kind.as_str(),
                                    "favorites" | "custom"
                                )
                            })
                        || f.key == p.active)
            })
            .collect();
        let threads = s.chat.desk.page == Shelf::Discussion;
        let current = carry.as_ref().and_then(|d|d.preview.as_deref()).unwrap_or(if threads { "threads" } else { &p.active });
        let index = list
            .iter()
            .position(|f| f.key == current)
            .unwrap_or_else(|| list.iter().position(|f| f.key == "all").unwrap_or(0));
        let animate_switch = focused && payload.is_none() && carry.is_none() && nav.drag.is_none()
            && nav.hover.is_none() && !s.chat.lookup.active && !nav.manage;
        let (mut list_alpha, accent_offset) = nav.change.update(ctx, Id::new(current), index, animate_switch);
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
                            if b.clicked() {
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
                let pos = ctx.input(|i| i.pointer.hover_pos());
                let clip = place(start.x, start.y, width, height.min(h * list.len() as f32));
                let target_rect = place(start.x + 3., start.y + height - 53., width - 6., 50.);
                let over_new = payload.is_some() && pos.is_some_and(|p| target_rect.contains(p));
                if let Some(g) = payload.as_ref() {
                    let p = ctx
                        .layer_painter(LayerId::new(Order::Tooltip, Id::new("folder-new-target")));
                    let mix = motion::level(ctx, Id::new("folder-create-glow"), over_new, false);
                    p.rect_filled(target_rect, 10, field_color());
                    p.rect_filled(
                        target_rect,
                        10,
                        acc_color().gamma_multiply(0.13 + 0.25 * mix),
                    );
                    p.rect_stroke(
                        target_rect,
                        10,
                        Stroke::new(1. + mix, acc_color()),
                        StrokeKind::Inside,
                    );
                    let at = target_rect.center_top() + vec2(0., 11.);
                    p.hline(
                        at.x - 5.0..=at.x + 5.,
                        at.y,
                        Stroke::new(1.7_f32, acc_color()),
                    );
                    p.vline(
                        at.x,
                        at.y - 5.0..=at.y + 5.,
                        Stroke::new(1.7_f32, acc_color()),
                    );
                    p.text(
                        target_rect.center() + vec2(0., 7.),
                        Align2::CENTER_CENTER,
                        t("Создать\nпапку", "New\nfolder"),
                        semibold(if narrow { 10. } else { 11. }),
                        txt_color(),
                    );
                    qa_rect(ui, s, "qa_new_folder", target_rect);
                    if over_new {
                        over = true;
                        nav.hover = None;
                        if focused
                            && !s.running("command")
                            && ctx.input(|i| {
                                i.pointer.button_released(PointerButton::Primary)
                                    && !i.key_pressed(Key::Escape)
                            })
                        {
                            new_person = g.2.clone();
                            new_folder = Some(Category {
                                channel_ids: g.0.clone(),
                                ..Default::default()
                            });
                            DragAndDrop::clear_payload(ctx);
                        }
                    }
                }
                if clip.bottom() < start.y + height - 1. {
                    ui.interact(
                        place(
                            start.x,
                            clip.bottom(),
                            width,
                            start.y + height - clip.bottom(),
                        ),
                        ui.id().with("free-rail"),
                        Sense::click(),
                    )
                    .context_menu(|ui| {
                        rail_menu(ui, l, p, nav);
                    });
                }
                let mut rail = ScrollArea::vertical()
                    .id_salt(("rail", &c.team))
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: false,
                        ..Default::default()
                    });
                let rail_id = ui.make_persistent_id(("rail", &c.team));
                if !over_new
                    && (carry.is_some() || nav.drag.is_some() || DragAndDrop::has_payload_of_type::<Chats>(ctx))
                    && let Some(mouse) = pos
                    && mouse.x >= start.x - 22.
                    && mouse.x < start.x + width + 28.
                {
                    let dy = if mouse.y < start.y + 26. {
                        -1.
                    } else if mouse.y > clip.bottom() - 26. && !over_new {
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
                        if let Some((source, target)) = &mut nav.drag
                            && let Some(mouse) = pos
                        {
                            let boundary =
                                (((mouse.y - base) / h).round().max(0.) as usize).min(list.len());
                            let start = list.iter().position(|f| movable(&f.key)).unwrap_or(0);
                            *target = drop_slot(
                                start,
                                boundary,
                                list.iter()
                                    .position(|f| f.key == *source)
                                    .unwrap_or(*target),
                                list.len(),
                            );
                        }
                        let movement = nav.drag.as_ref().and_then(|(key, to)| {
                            list.iter()
                                .position(|v| v.key == *key)
                                .map(|from| (from, *to))
                        });
                        for i in range {
                            let Some(&f) = list.get(i) else { continue };
                            let (_, r) = ui.allocate_space(vec2(width, h));
                            let b = ui
                                .interact(
                                    r,
                                    ui.make_persistent_id(("tab", &f.key)),
                                    Sense::click_and_drag(),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if b.drag_started_by(PointerButton::Primary)
                                && focused
                                && movable(&f.key)
                                && !s.running("command")
                            {
                                nav.drag = Some((f.key.clone(), i))
                            }
                            if nav.drag.as_ref().is_some_and(|(key, _)| *key == f.key) {
                                ui.painter().rect_filled(r.shrink(5.), 8, field_color());
                                continue;
                            }
                            let active = index == i
                                && matches!(c.desk.page, Shelf::Chat | Shelf::Discussion);
                            let hover =
                                nav.drag.is_none() && payload.is_none() && b.contains_pointer();
                            let fg = if active {
                                acc_color()
                            } else if hover {
                                txt_color()
                            } else {
                                dim_color()
                            };
                            motion::selection(ui, b.id, r.shrink2(vec2(4., 2.)), 9, active, hover);
                            if active && accent_offset!=0. {
                                let center=r.left_center()+vec2(2.,accent_offset*h*0.68);
                                let strength=(accent_offset.abs()*3.).min(1.);
                                ui.painter().rect_filled(Rect::from_center_size(center,vec2(2.5,20.)),2,acc_color().gamma_multiply(strength));
                            }
                            let at = r.center() + if narrow {vec2(0.,3.)} else {vec2(0.,-7.)};
                            icon(ui, m, c, *p.icons.get(&f.key).unwrap_or(&f.icon), at, fg);
                            let mut needs_tip = narrow;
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
                                needs_tip=g.elided;
                                ui.painter().galley(at + vec2(-g.size().x / 2., 12.), g, fg);
                            }
                            rail_counts(ui,r,f,p,&c.signals);
                            if f.key == "unread" {
                                qa_rect(ui, s, "qa_unread", r)
                            }
                            if f.key == "all" {
                                qa_rect(ui, s, "qa_all", r)
                            }
                            if f.server
                                .is_some_and(|j| c.extra.categories[j].kind == "custom")
                            {
                                qa_rect(ui, s, "qa_folder_rail", r);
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
                            if f.key!="threads" && let Some(d)=&mut carry {d.folder(ui,r.intersect(clip),&f.key);}
                            let can_drop = payload.as_ref().is_some_and(|g| {
                                f.server
                                    .is_some_and(|k| g.allowed(&c.extra.categories[k], c))
                                    || p.smart.iter().any(|a| a.id == f.key)
                            });
                            let here = can_drop
                                && b.contains_pointer()
                                && pos.is_some_and(|v| clip.contains(v));
                            let glow = motion::level(ctx, b.id.with("drop"), here, false);
                            if glow > 0. {
                                ui.painter().rect_filled(
                                    r.shrink(3.),
                                    9,
                                    acc_color().gamma_multiply(glow * 0.15),
                                );
                                ui.painter().rect_stroke(
                                    r.shrink(3.),
                                    9,
                                    Stroke::new(1.5_f32, acc_color().gamma_multiply(glow)),
                                    StrokeKind::Inside,
                                );
                            }
                            if here && let Some(ids) = &payload {
                                over = true;
                                if nav.hover.as_ref().is_none_or(|(last, _)| last != &f.key) {
                                    nav.hover = Some((f.key.clone(), std::time::Instant::now()));
                                    ctx.request_repaint_after(Duration::from_millis(460));
                                }
                                if ctx.input(|i| i.pointer.button_released(PointerButton::Primary))
                                    && focused
                                    && !s.running("command")
                                {
                                    let local = f.server.is_none();
                                    if let Some(person) = &ids.2 {
                                        transfer = Some(((**person).clone(), f.key.clone(), local));
                                    } else if let Some(k) = f.server {
                                        cmd = Some(c.extra.moved_many(
                                            &ids.0,
                                            &c.extra.categories[k].id,
                                            None,
                                        ));
                                    } else if let Some(a) =
                                        p.smart.iter_mut().find(|a| a.id == f.key)
                                    {
                                        a.add(&ids.0);
                                        nav.selected.clear();
                                    }
                                    DragAndDrop::clear_payload(ctx);
                                    nav.hover = None;
                                }
                            }
                            b.context_menu(|ui| folder_menu(ui, l, (f, c), p, nav, m, &mut cmd));
                            if needs_tip && nav.drag.is_none() && payload.is_none() {
                                b.on_hover_text(f.title.clone());
                            }
                        }
                        if let Some((from, to)) = movement
                            && from != to
                            && pos.is_some_and(|mouse| clip.contains(mouse))
                        {
                            let y = (base + h * (to + usize::from(to > from)) as f32)
                                .clamp(clip.top() + 1., clip.bottom() - 1.);
                            ui.painter().rect_filled(
                                place(start.x + 5., y - 1., width - 11., 2.),
                                1,
                                acc_color(),
                            );
                        }
                    });

                if let Some((key, to)) = nav.drag.clone() {
                    if ctx.input(|i| i.pointer.primary_down())
                        && let Some(mouse) = pos
                        && let Some(f) = list.iter().find(|f| f.key == key)
                    {
                        let (floating, card) = ghost(
                            ctx,
                            "folder-ghost",
                            mouse,
                            vec2((width - 14.).max(40.), h - 10.),
                        );
                        icon(
                            &floating,
                            m,
                            c,
                            *p.icons.get(&key).unwrap_or(&f.icon),
                            card.center(),
                            acc_color(),
                        );
                        qa_rect(ui, s, "qa_drag_preview", card);
                        ctx.set_cursor_icon(CursorIcon::Grabbing);
                    }
                    if !ctx.input(|i| i.pointer.primary_down()) {
                        if focused
                            && ctx.input(|i| i.pointer.button_released(PointerButton::Primary))
                            && pos.is_some_and(|mouse| clip.contains(mouse))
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
                    if user.hovered() && (!badge || ui.rect_contains_pointer(Rect::from_center_size(center, Vec2::splat(40.)))) {
                        kit::avatar_hint(ui, &user, center, 15., &c.me.title(), c.extra.presence.get(&c.me.id), l);
                    }
                    let manage = tool(
                        ui,
                        "list-filter",
                        t("Управление папками", "Manage folders"),
                        40.,
                    );
                    qa_rect(ui, s, "qa_manage", manage.rect);
                    if manage.clicked() {
                        nav.show_folders(false, None);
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
                    let b = tool(ui, "settings", t("Настройки MatterFlow", "MatterFlow settings"), 40.);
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
            let escape_drag = nav.list_drag.is_some()
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if escape_drag {
                nav.list_drag = None;
            }
            let mut close = false;
            let modal = kit::modal("manage-folders").show(ctx, |ui| {
                kit::sheet(ctx, ui, 462.);
let (back,x)=kit::heading(ui,l,t("Папки и навигация","Folders and navigation"),nav.return_page.is_some());
close=x||back;
if back && let Some(n)=nav.return_page.take(){panel_to=Some(Panel::Settings);self.settings_page=n;}
ui.horizontal(|ui|{
 let width=(ui.available_width()-ui.spacing().item_spacing.x)/2.;
 for (n,title) in [(false,t("Мои папки","My folders")),(true,t("Рекомендуемые","Recommended"))]{
 let b=ui.add_sized([width,32.],Button::new(title).selected(nav.recommended==n));
 if n{qa_rect(ui,s,"qa_recommend",b.rect)}
 if b.clicked(){nav.recommended=n}
 }
});
ui.separator();
if nav.recommended {
 ui.label(small(t("Фильтры видны на этом устройстве. Категории синхронизируются с Mattermost.","Filters stay on this device. Categories sync with Mattermost.")));
 kit::scroll(ctx,"recommended-folders",224.).show(ui,|ui|{
 for f in &views{
 if f.key=="all" || f.key.starts_with("local-") || f.server.is_some_and(|i|s.chat.extra.categories[i].kind=="custom"){continue}
 let tip = match f.key.as_str() {
                                        "jira"=>t("Авторы и сотрудники активных заявок","People linked to active issues"),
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
                                        "dm" => t("Личные переписки и диалоги Mattermost", "Direct messages and Mattermost conversations"),
                                        "groups" => t("Групповые переписки", "Group conversations"),
                                        "channels" => t(
                                            "Открытые и закрытые каналы",
                                            "Public and private channels",
                                        ),
                                        _ => t("Категория Mattermost", "Mattermost category"),
                                    };

 let active=p.visible(f,&s.chat);
 let (r,b)=kit::line(ui,56.);
 let at=r.left_center();icon(ui,m,&s.chat,f.icon,at+vec2(19.,0.),acc_color());
 let narrow=r.width()<363.;let reserve=if narrow{38.}else{122.};
 let max=(r.width()-reserve-53.).max(40.);
 truncated(ui,at+vec2(41.,-10.),&f.title,semibold(15.),txt_color(),max);
 truncated(ui,at+vec2(41.,11.),tip,font(13.),dim_color(),max);
 let caption=if active{t("Добавлено ✓","Added ✓")}else{t("Добавить","Add")};
 let badge=Rect::from_center_size(r.right_center()-vec2(reserve/2.+4.,0.),vec2(reserve-5.,30.));
 ui.painter().rect_filled(badge,9,if active{field_color()}else{selected_color()});
 ui.painter().text(badge.center(),Align2::CENTER_CENTER,if narrow{if active{"✓"}else{"+"}}else{caption},semibold(13.),acc_color());
 if f.key=="threads"{qa_rect(ui,s,"qa_recommend_thread",r);}
 if f.key=="mention"{qa_rect(ui,s,"qa_rec_mention",r);}
 if b.on_hover_text(format!("{tip} · {}",if active{t("Убрать с панели","Remove from sidebar")}else{caption})).clicked(){
 p.show_folder(&f.key,!active);
 }

 }
 });
 return
}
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
300.,
                )
.scroll_source(egui::scroll_area::ScrollSource{drag:false,..Default::default()})
                .show_rows(ui,40.,shown.len(),|ui,range|{
                    let clip=ui.clip_rect().intersect(ui.max_rect());
                    let pos=ctx.input(|i|i.pointer.interact_pos());
                    let gap=ui.spacing().item_spacing.y;
                    let top=ui.cursor().min.y-range.start as f32*(40.+gap);
                    for i in range {
                        let Some(&f) = shown.get(i) else { continue };
                        ui.push_id(&f.key, |ui| {
                            ui.horizontal(|ui| {
let yes=movable(&f.key)&&!s.running("command")&&!s.running("categories");
                            let (grip,h)=ui.allocate_exact_size(vec2(32.,40.),if yes{Sense::drag()}else{Sense::hover()});
                            if yes{
                                mark(ui,grip.center(),"grip-vertical",18.,if h.hovered(){acc_color()}else{dim_color()});
                                if h.drag_started_by(PointerButton::Primary){nav.list_drag=Some(f.key.clone())}
                                h.on_hover_cursor(CursorIcon::Grab);
                            }
                            let(r,drag)=ui.allocate_exact_size(vec2((ui.available_width()-92.).max(40.),40.),Sense::click());
                            if drag.hovered()||nav.list_drag.as_ref()==Some(&f.key){ui.painter().rect_filled(r,8,field_color());}
                                icon(
                                    ui,
                                    m,
                                    &s.chat,
                                    *p.icons.get(&f.key).unwrap_or(&f.icon),
                                    r.left_center() + vec2(13., 0.),
                                    acc_color(),
                                );
                                truncated(
                                    ui,
                                    r.left_center() + vec2(35., 0.),
                                    &f.title,
                                    font(15.),
                                    txt_color(),
                                    (r.width()-71.).max(1.),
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

                                if drag.clicked()
                                    && let Some(smart) = p.smart.iter().find(|a| a.id == f.key)
                                {
                                    nav.editor = Some(smart.clone());
                                }
                                drag.context_menu(|ui| {
                                    folder_menu(ui, l, (f, &s.chat), p, nav, m, &mut cmd)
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
                                    p.show_folder(&f.key,!p.visible(f,&s.chat));
                                }
                                let menu = tool(ui, "ellipsis", t("Ещё", "More"), 30.);
                            if f.server.is_some_and(|j|s.chat.extra.categories[j].kind=="custom"){qa_rect(ui,s,"qa_folder_menu",menu.rect);qa_rect(ui,s,"qa_folder_grip",grip);}
                            if i==2{qa_rect(ui,s,"qa_drop_top",grip);}
                                Popup::menu(&menu)
                                    .show(|ui| folder_menu(ui, l, (f, &s.chat), p, nav, m, &mut cmd));
                            });
                        });
                    }
if !focused{nav.list_drag=None;}
 if let Some(key)=nav.list_drag.clone(){
                        let down=ctx.input(|i|i.pointer.primary_down());
                        if let Some(mouse)=pos && let Some(from)=shown.iter().position(|f|f.key==key){
                            let start=shown.iter().position(|f|movable(&f.key)).unwrap_or(0);
                            let at=(((mouse.y-top)/(40.+gap)).round().max(0.) as usize).clamp(start,shown.len());
                            if clip.contains(mouse){
                                let y=(top+at as f32*(40.+gap)-gap*0.5).clamp(clip.top()+1.,clip.bottom().max(clip.top()+2.)-1.);
                                ui.painter().line_segment([pos2(clip.left()+6.,y),pos2(clip.right()-6.,y)],Stroke::new(2_f32,acc_color()));
                                if down && (mouse.y<clip.top()+24.||mouse.y>clip.bottom()-24.){ui.scroll_with_delta(vec2(0.,if mouse.y<clip.top()+24.{9.}else{-9.}));ctx.request_repaint();}
                                if !down && focused && ctx.input(|i|i.pointer.primary_released()){
                                    let to=drop_slot(start,at,from,shown.len());
                                    if let Some(dst)=shown.get(to){reorder(&views,&s.chat,p,&key,&dst.key,&mut cmd)}
                                }
                            }
                            if down{let (layer,card)=ghost(ctx,"list-folder",mouse,vec2(210.,40.));let f=shown[from];
                                icon(&layer,m,&s.chat,*p.icons.get(&key).unwrap_or(&f.icon),card.left_center()+vec2(21.,0.),acc_color());
                                truncated(&layer,card.left_center()+vec2(42.,0.),&f.title,semibold(14.),txt_color(),card.width()-53.);
                                ctx.set_cursor_icon(CursorIcon::Grabbing);}
                        }
                        if !down{nav.list_drag=None;}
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
                        "⌥ + ↑ / ↓   Переключение папок",
                        "⌥ + ↑ / ↓   Switch folders",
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
                || (cmd.is_some() && !matches!(&cmd, Some(Command::Order(_))))
            {
                nav.list_drag = None;
                nav.manage = false
            }
        } else {
            editor(ctx, l, s, p, nav, m);
        }
        if let Some(key) = choose {
            if let Some(i)=list.iter().position(|f| f.key==key) {
                list_alpha=nav.change.update(ctx, Id::new(key.as_str()), i, animate_switch).0;
            }
            nav.selected.clear();
            nav.held.clear();
            if key!=p.active || key=="threads"{nav.inbox_row=None;}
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
            nav.pending_team=Some((s.chat.dm_scope.clone(),s.chat.team.clone(),id));
            ctx.request_repaint();
        }
        if s.chat.desk.page == Shelf::Chat
            && (!panel
                || w > 1060.
                || carry.is_some()
                || s.chat.lookup.active
                || payload.is_some()
                    && nav
                        .hover
                        .as_ref()
                        .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(450)))
        {
            if !over {
                nav.hover = None;
            }
            let preview = nav
                .hover
                .as_ref()
                .filter(|(_, t)| t.elapsed() >= Duration::from_millis(450))
                .map(|(key, _)| key.clone());
            let f = list
                .iter()
                .find(|f| &f.key == carry.as_ref().and_then(|d|d.preview.as_ref()).or(preview.as_ref()).unwrap_or(&p.active))
                .copied()
                .unwrap_or_else(|| list.iter().find(|f| f.key == "all").copied().unwrap());
            let avatar = cfg.avatars && !s.chat.lookup.active;
            let side = if avatar {
                SidePanel::left("conversations")
                    .exact_width(66.)
                    .frame(Frame::NONE.fill(surface_color()).inner_margin(Margin{right:8,..Default::default()}))
            } else {
                chats::list_panel("conversations", cfg.list_width, w, false)
            };
            let mut open = None;
            side.show_separator_line(avatar)
                .resizable(false)
                .show(ctx, |ui| {
                    if !s.chat.lookup.active {
                            chats::list_handle(ui,&mut cfg.list_width,&mut cfg.avatars,w);
                        }else{chats::divider(ui, &mut cfg.list_width, w, false);}
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), if avatar {32.} else {44.}),Layout::left_to_right(Align::Center),|ui| {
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
                        if f.key == "all" && p.hide_filed {
                            mark(
                                ui,
                                r.right_center() - vec2(12., 0.),
                                "list-filter",
                                16.,
                                acc_color(),
                            );
                            b.clone()
                                .on_hover_text(t("Чаты из папок скрыты", "Filed chats hidden"));
                        }
                        b.context_menu(|ui| folder_menu(ui, l, (f, &s.chat), p, nav, m, &mut cmd));
                        let plus = tool(ui, "plus", t("Создать", "New"), 32.);
                        qa_rect(ui, s, "qa_nav_plus", plus.rect);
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
                            let cat_btn = ui.button(t("Создать категорию", "New category"));
                            qa_rect(ui, s, "qa_plus_cat", cat_btn.rect);
                            if cat_btn.clicked() {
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
                                    ui.horizontal(|ui| {
                                        let width = (ui.available_width()
                                            - ui.spacing().item_spacing.x
                                            - 34.)
                                            .max(40.);
                                        ui.allocate_ui_with_layout(
                                            vec2(width, 36.),
                                            Layout::top_down(Align::Min),
                                            |ui| lookup::field(ui, s, l, &mut self.focus),
                                        );
                                        let b = tool(
                                            ui,
                                            "list-filter",
                                            &format!(
                                                "{} · {}",
                                                t("Сортировка", "Sort"),
                                                if f.key=="jira"{if p.grouped(){"По заявкам"}else{"По сотрудникам"}}else{mode_name(l,p.mode(&f.key))}
                                            ),
                                            34.,
                                        );
                                        qa_rect(ui, s, "qa_sort", b.rect);
                                        Popup::menu(&b).show(|ui| {
                                            sort_choices(
                                                ui, l, &f.key, f.server, &f.items, &s.chat, p,
                                            )
                                        });
                                    });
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
                                ui.menu_button(t("Действия", "Actions"), |ui| {
                                    ui.set_width(276_f32.min((ui.ctx().content_rect().width()-28.).max(156.)));
                                    move_menu(ui, l, &s.chat, p, &ids, &mut cmd, &mut new_folder)
                                });
                                if tool(ui, "x", t("Отмена", "Cancel"), 26.).clicked() {
                                    nav.selected.clear()
                                }
                            });
                        }
                    }
                    ui.add_space(4.);
                    if s.chat.lookup.active && preview.is_none() {
                        lookup::results(ui, s, l, m, cfg.link_cards);
                        return;
                    }
                    let c = &s.chat;
                    let q = if preview.is_some() {
                        String::new()
                    } else {
                        c.filter.trim().to_lowercase()
                    };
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
                        && f.key != "all"
                        && f.key != "unread" && f.key!="jira"
                        && !nav.held.is_empty()
                        && let Some(i) = c.channels.iter().position(|ch| ch.id == nav.held)
                        && !ids.contains(&i)
                    {
                        ids.push(i)
                    }
                    sort(f, c, p, &mut ids);
 if q.is_empty() && f.key==p.inbox_host() && p.active==f.key && preview.is_none() && carry.is_none(){nav.keep_open_row(c,p,&mut ids);if nav.inbox_row.is_some(){apply_pins(&f.key,c,p,&mut ids);}}
                    let grouped=f.key=="jira" && q.is_empty() && p.grouped() && !avatar && board.is_some();
                    let mut contacts=Vec::new();
                    let mut roster=Vec::new();
                    if f.key=="jira" && q.is_empty() && let Some(board)=board{
                        let shown:HashSet<_>=ids.iter().filter_map(|&i|c.channels[i].peer(&c.me.id).and_then(|u|c.users.get(u)).map(|u|u.username.to_ascii_lowercase())).collect();
                        let people:HashMap<_,_>=c.users.values().filter(|u|u.contactable()&&u.id!=c.me.id&&board.index.contains_key(&u.username.to_ascii_lowercase())).map(|u|(u.username.to_ascii_lowercase(),u)).collect();
                        for name in board.index.keys(){
                            if let Some(&u)=people.get(name){
                                if !shown.contains(name){contacts.push(u)}
                            }else if name!=&c.me.username && c.jira_people.state(name)==crate::controller::jira_people::State::Unknown && jira_check.len()<30 && matterflow::directory::valid_login(name){
                                jira_check.push(name.clone());
                            }
                        }
                        contacts.sort_by_cached_key(|u|u.title().to_lowercase());
                        if grouped{
                            roster.extend(ids.iter().filter_map(|&i|c.channels[i].peer(&c.me.id).and_then(|key|c.users.get(key))));
                            roster.extend(contacts.iter().copied());
                        }
                    }
                    // Fade only the rows. The title, search, scroll anchors and hit boxes stay fixed.
                    if list_alpha < 1. && q.is_empty() && preview.is_none() && carry.is_none() {
                        ui.multiply_opacity(list_alpha);
                    }
                    if ids.is_empty() && contacts.is_empty() && !avatar {
                        ui.vertical_centered(|ui| {
                            ui.add_space(28.);
                            ui.label(small(if q.is_empty() && f.key == "unread" {
                                t("Все сообщения прочитаны", "All messages read")
                            } else if q.is_empty() {
                                t("В папке пока нет чатов", "This folder is empty")
                            } else {
                                t("Ничего не найдено", "No matches")
                            }));
                        });
                    }
                    let h = if cfg.compact_rows { 50. } else { 60. };
                    ui.spacing_mut().item_spacing.y = 0.;
                    let anchor_id = ui.id().with((
                        "chat-rows",
                        &nav.scope,
                        &f.key,
                        q.is_empty(),
                        p.mode(&f.key),grouped,
                        h as i32,
                    ));
                    let mut area = ScrollArea::vertical().id_salt(anchor_id);
                    if let Some((id, old, j)) = &nav.list_position
                        && !grouped && *id == anchor_id
                        && q.is_empty()
                        && payload.is_none()
                        && let Some(mut state) = egui::scroll_area::State::load(
                            ctx,
                            ui.make_persistent_id(Id::new(anchor_id)),
                        )
                        && state.offset.y > 0.
                        && let Some((i, j)) = nearest_anchor(c, &ids, old, *j)
                        && i != j
                    {
                        state.offset.y = (state.offset.y + (i as f32 - j as f32) * h).max(0.);
                        area = area.vertical_scroll_offset(state.offset.y);
                    }
                    let mut folding=false;
                    let mut focus=nav.jira_focus;
                    let groups=if let Some(board)=board.filter(|_|grouped){
                        let pinned=ids.iter().take_while(|&&idx|p.pinned_here("jira",&c.channels[idx].id)).count();
                        if let Some(y)=nav.jira_layout.refresh(board,&cfg.jira,&roster,&mut p.jira_folded,h,pinned){
                            area=area.vertical_scroll_offset(y);
                        }
                        Some(&nav.jira_layout)
                    }else{None};
                    if let Some(d)=&mut carry{area=d.scroll_area(ui,area,ui.make_persistent_id(Id::new(anchor_id)));}
                    let laid_out = jira_groups::show(groups,area.auto_shrink([false,false]),ui,h,ids.len()+contacts.len(),
                        |ui,range|{
                            for pos in range {
                                let (j,role,gid)=if let Some(layout)=groups{
                                    let Some(row)=layout.member(pos,l)else{
                                        folding|=layout.header(ui,pos,board.unwrap(),&cfg.jira,&roster,&mut p.jira_folded,&self.dock.jira,l);
                                        continue
                                    };
                                    row
                                }else{(pos,"",Id::NULL)};
                                if j>=ids.len(){
                                    let Some(&user)=contacts.get(j-ids.len()) else {continue};
                                    let (r,b)=kit::line(ui,h);
                                    if b.hovered(){ui.painter().rect_filled(r.shrink2(vec2(4.,1.)),8,field_color());}
                                    let at=pos2(if avatar{r.center().x}else{r.left()+31.},r.center().y);
                                    c.view.seen(ctx,&user.id,0);
                                    m.face(ui,at,(h*0.34).min(20.),user,c.extra.presence.get(&user.id));
                                    ui.push_id(("jira-only",gid,&user.id),|ui|self.dock.jira.avatar_button(ui,s,user,at,17.,l));
                                    if !avatar{
                                        let offset=vec2(62.,-10.);
                                        truncated(ui,r.left_center()+offset,&user.title(),semibold(14.),txt_color(),r.width()-72.);
                                        let caption=if role.is_empty(){format!("@{}",user.username)}else{format!("{role}  ·  @{}",user.username)};
                                        truncated(ui,r.left_center()+vec2(62.,11.),&caption,font(13.),dim_color(),r.width()-72.);
                                    }
                                    let b=if avatar{b.on_hover_text(format!("Написать · @{}",user.username))}else{b};if b.clicked(){focus=Some(gid);jira_direct=Some(user.username.clone())}
                                    continue
                                }
                                let Some(ch)=c.channels.get(ids[j]) else {continue};
                                if !avatar {
                                    visible_chats.push(ch.id.clone());
                                }
                                let selected = nav.selected.contains(&ch.id);
                                let primary=groups.is_none_or(|g|g.active_group(j,focus)==Some(gid));
                                let b = ui.push_id(("thread-row",gid,&ch.id),|ui|row(
                                    ui,
                                    m,
                                    s,
                                    l,
                                    ch,
                                    p,
                                    &f.key,
                                    selected,
                                    avatar,
                                    cfg.link_cards,
                                    h,
                                    f.key == p.inbox_host(),role,primary,
                                    &self.dock.jira,
                                )).inner;
                                if !avatar && ch.kind=="D" && ui.is_rect_visible(b.rect){receipt_rows.push(ids[j])}
                                    if let Some(d)=&mut carry{d.chat(ui,&b,s,&ch.id);}
                                let center=if avatar{b.rect.center()}else{b.rect.left_center()+vec2(31.,0.)};
                                let peeking=peek::hold(&b,c,ch,center,(h*0.34).min(20.));
                                if !peeking && b.clicked() && carry.is_none() && payload.is_none() && nav.drag.is_none() {
                                    if State::update_selection(&mut nav.selected, &mut nav.anchor, c, &ids, j, ui.input(|i| i.modifiers)) {
                                        cfg.avatars = false;
                                    } else {
                                        if grouped{focus=Some(gid);}
                                        open = Some(ch.id.clone());
 if f.key==p.inbox_host() && q.is_empty(){
    nav.inbox_row=Some((ch.id.clone(),j));
 }
 let hit_tag=b.interact_pointer_pos().is_some_and(|p|{
 let end=if avatar{avatar_badge_end(b.rect)}else{pos2(b.rect.right()-14.,b.rect.center().y+11.)};
 let count=c.signals_for(ch).at.saturating_add(c.thread_totals().get(ch.id.as_str()).map_or(0,|t|t.at));
 let label=if count>99{"@99+".into()}else{format!("@{count}")};
 let width=ui.painter().layout_no_wrap(label,semibold(if avatar{10.}else{11.}),Color32::WHITE).size().x+if avatar{5.}else{9.};
 count>0&&place(end.x-width,end.y-9.,width,18.).contains(p)
 });
 if f.key=="mention"||hit_tag&&c.signals.split&&c.signals.badges&&!c.policy(&ch.id).hide_badge{
 mention_jump=c.mention_target(ch);
 }
 if (f.key==p.inbox_host() || f.key=="mention") && (f.key=="mention" || c.signals.thread_new&&!p.skip_new.contains(&ch.id))
                                            && q.is_empty()
                                            && c.unread_count(ch) == 0
                                        {
                                            unread_root = c
                                                .extra
                                                .unread_topics()
                                                .filter(|v| {
                                                    v.post
                                                        .as_ref()
                                                        .is_some_and(|p| p.channel_id == ch.id)
                                                })
                                                .min_by_key(|v| {
                                                    (c.thread_signals(v).at == 0, v.last_reply_at)
                                                })
                                                .map(|v| v.id.clone());
                                        }
                                        if q.is_empty()
                                            && (matches!(f.key.as_str(), "mention")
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
                                if !peeking {Chats::begin(&b, c, group.clone(), None);}
                                if let Some(g) = payload.as_ref().filter(|g| {
                                    g.2.is_none() && preview.is_none() && b.contains_pointer()
                                }) && !g.0.contains(&ch.id)
                                    && q.is_empty()
                                    && p.can_move(&f.key, &g.0, &ch.id)
                                {
                                    let below = ui
                                        .ctx()
                                        .pointer_interact_pos()
                                        .is_some_and(|at| at.y > b.rect.center().y);
                                    ui.painter().hline(
                                        b.rect.x_range(),
                                        if below { b.rect.bottom() } else { b.rect.top() },
                                        Stroke::new(2_f32, acc_color()),
                                    );
                                    if b.dnd_release_payload::<Chats>().is_some() {
                                        p.move_rows(&f.key, c, &ids, &g.0, &ch.id, below)
                                    }
                                }
                                b.context_menu(|ui| {
                                    ui.set_width(276_f32.min((ui.ctx().content_rect().width()-28.).max(156.)));
                                    ui.spacing_mut().item_spacing.y=2.;
                                    peek::entry(ui,c,ch,l);
                                    if let Some(read)=chats::read_menu(ui,l,c,ch){mark_read=Some((ch.id.clone(),read));ui.close();}
                                    p.pin_menu(ui,l,c,&f.key,ch,s.running("command")||s.running("categories"),&mut cmd);
                                    if kit::command(ui,"check",t("Выбрать  ·  ⌘", "Select  ·  ⌘"),false,nav.selected.contains(&ch.id))
                                        .clicked()
                                    {
                                        toggle(&mut nav.selected, &ch.id);
                                        cfg.avatars = false;
                                        ui.close()
                                    }
                                    move_menu(ui, l, c, p, &group, &mut cmd, &mut new_folder);
                                    if let Some(smart) = p.smart.iter_mut().find(|a| a.id == f.key)
                                        && kit::command(ui,"list-filter",t("Исключить из фильтра","Exclude from filter"),false,false)
                                            .clicked()
                                    {
                                        for id in &group {
                                            smart.include.remove(id);
                                            smart.exclude.insert(id.clone());
                                        }
                                        ui.close();
                                    }

                                    if let Some(u) = ch.peer(&c.me.id)
                                        && kit::command(ui,"users-round",t("Профиль", "Profile"),false,false).clicked()
                                    {
                                        profile = Some(u.to_string());
                                        ui.close()
                                    }
                                    if let Some(a) = super::chats::leave_menu(ui, c, ch, l, s.api.as_ref().map(|a|a.base.as_str())) {
                                        cmd = Some(a)
                                    }
                                });
                            }
                        },
                    );
                    if grouped{
                        nav.jira_focus=focus;
                        nav.jira_layout.anchor(laid_out.state.offset.y);
                        nav.jira_layout.dirty|=folding;
                    }
                    let top = (laid_out.state.offset.y / h) as usize;
                    nav.list_position = (!grouped && laid_out.state.offset.y > 0.
                        && top < ids.len()
                        && q.is_empty())
                    .then(|| {
                        (
                            anchor_id,
                            ids[top..]
                                .iter()
                                .take(3)
                                .map(|&i| c.channels[i].id.clone())
                                .collect(),
                            top,
                        )
                    });
                });
            s.fetch_previews(&visible_chats);
            s.sidebar_receipts(&receipt_rows);
            if let Some(name)=jira_direct {s.jira_direct(name)}else if !jira_check.is_empty(){s.jira_batch(jira_check)}
            if let Some(id) = open {
                s.dismiss();
                if mention_jump.is_none() && unread_root.is_none() && split::focus_pinned(ctx,s,&id){self.focus=false;}
                else {
                if id != s.chat.current || s.chat.parked_chat || s.chat.extra.context || s.chat.keep_unread {
                    s.open(id)
                } else {
                    s.began_reading();
                }
                self.focus = true;
                }
            }
        }
        if let Some((id,read)) = mark_read {s.set_read(&id,read);
        }
        if let Some(post)=mention_jump{s.jump(post);}else if let Some(root) = unread_root {
            s.thread(root);
        }
        if let Some(id) = profile {
            s.profile(&id)
        }
        if std::mem::take(&mut nav.open_notifications) {
            nav.manage = false;
            nav.list_drag = None;
            self.settings_page = 6;
            panel_to = Some(Panel::Settings);
        }
        if let Some(a) = panel_to {
            s.collection(a)
        }
        if let Some((person, key, local)) = transfer {
            s.place_person(person, key, local)
        }
        if let Some(g) = Chats::current(ctx, &s.chat)
            && ctx.input(|i| i.pointer.primary_down())
        {
            chip_preview(ctx, &g, m, &s.chat);
        }
        if let Some(cat) = new_folder.or_else(|| nav.category.take()) {
            s.chat.extra.folder_person = new_person;
            s.chat.extra.folder_partial = false;
            s.chat.extra.folder_focus = true;
            s.chat.extra.category = Some(cat);
            s.error = None;
        }
        if ctx.input(|i|i.pointer.primary_released()) && let Some(d)=&carry && d.target.is_some() && let Some(key)=&d.preview{p.active=key.clone();}
        s.relay.drag=carry;
        if prompt_was_open {p.inbox_dialog(ctx,l);} else if p.ask_inbox {ctx.request_repaint();}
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
    fn update_selection(selected: &mut HashSet<String>, anchor: &mut String, c: &Chat, order: &[usize], j: usize, keys: Modifiers) -> bool {
        let id = &c.channels[order[j]].id;
        let extend = keys.command || keys.ctrl;
        if keys.shift {
            let at = order.iter().position(|k| c.channels[*k].id == *anchor)
                .or_else(|| order.iter().position(|k| c.channels[*k].id == c.current))
                .unwrap_or(j);
            if !extend { selected.clear(); }
            selected.extend(order[at.min(j)..=at.max(j)].iter().map(|k| c.channels[*k].id.clone()));
            return true;
        }
        anchor.clone_from(id);
        if extend || !selected.is_empty() {
            toggle(selected, id);
            return true;
        }
        false
    }
    pub(super) fn select_row(&mut self, c: &Chat, order: &[usize], j: usize, keys: Modifiers) -> bool {
        Self::update_selection(&mut self.selected, &mut self.anchor, c, order, j, keys)
    }
    pub(super) fn classic_selection(&mut self, scope: &str, c: &Chat) -> Vec<String> {
        if self.scope != scope {
            *self = Self { scope: scope.to_owned(), ..Default::default() };
        }
        if self.selected.is_empty() { return Vec::new(); }
        let ids = c.channels.iter().filter(|ch| self.selected.contains(&ch.id))
            .map(|ch| ch.id.clone()).collect::<Vec<_>>();
        self.selected.retain(|id| ids.contains(id));
        ids
    }
    pub(super) fn clear_selection(&mut self) -> bool {
        !std::mem::take(&mut self.selected).is_empty()
    }
    pub(super) fn show_folders(&mut self, recommended: bool, from: Option<usize>) {
        self.manage = true;
        self.recommended = recommended;
        self.return_page = from;
    }
    pub(super) fn modal(&self) -> bool {
        self.manage || self.editor.is_some()
    }
}
#[cfg(test)]
#[path = "activity_tests.rs"]
mod activity_tests;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sidebar_quote_attachment_and_mention_text() {
        let mut s = Controller::new(Default::default(), false);
        s.isolated = true;
        s.api = Some(matterflow::api::Api::new("https://chat.example.invalid").unwrap());
        let mut post = Post {
            message: "> https://chat.example.invalid/pl/aaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            ..Default::default()
        };
        assert_eq!(post_snippet(&s, &post, Lang(false), true), "Цитата");
        post.message.push_str("\n**hello**");
        assert_eq!(post_snippet(&s, &post, Lang(true), true), "hello");
        post.message = "@team_member".into();
        assert_eq!(post_snippet(&s, &post, Lang(true), true), "@team_member");
        post.message.clear();
        for (mime, label) in [
            ("audio/ogg", "Аудио"),
            ("video/mp4", "Видео"),
            ("image/png", "Фото"),
            ("application/pdf", "Файл"),
        ] {
            post.metadata = Some(matterflow::model::Metadata {
                files: Some(vec![FileInfo {
                    mime_type: mime.into(),
                    name: "file".into(),
                    ..Default::default()
                }]),
                ..Default::default()
            });
            assert_eq!(
                post_snippet(&s, &post, Lang(false), true),
                format!("{label} · file")
            );
        }
    }
    #[test]
    fn jira_is_a_local_opt_in_view(){
        let mut c=Chat::default();
        c.me.id="self".into();
        c.users.insert("u".into(),User{id:"u".into(),username:"member".into(),..Default::default()});
        for (i,k) in ["G","D","D","O"].into_iter().enumerate(){
            c.channels.push(Channel{id:format!("ch{i}"),kind:k.into(),name:"self__u".into(),..Default::default()});
        }
        let mut b=matterflow::jira::Board::default();b.index.insert("member".into(),vec![0,1]);
        let mut p=Prefs::default();
        assert!(views(&c,Lang(false),&p).iter().all(|f|f.key!="jira"));
        let view=with_jira(&c,Lang(false),&p,Some(&b));
        let f=view.iter().find(|f|f.key=="jira").unwrap();
        assert_eq!(f.items,[1]);assert!(f.server.is_none()&&!p.visible(f,&c));
        p.enabled.insert("jira".into());assert!(p.visible(f,&c));
        b.index.clear();assert!(with_jira(&c,Lang(false),&p,Some(&b)).iter().find(|f|f.key=="jira").unwrap().items.is_empty());
    }
    #[test]
    #[ignore = "short synthetic profile with --nocapture"]
    fn profile24() {
        use std::{hint::black_box,time::Instant};
        fn run(label:&str,mut work:impl FnMut()){
            let mut timings=Vec::new();
            for batch in 0..10 {
                let t=Instant::now();
                for _ in 0..10 {work()}
                if batch>0 {timings.push(t.elapsed().as_micros()/10)}
            }
            timings.sort_unstable();
            println!("PROFILE {label} us median={} min={} max={}",timings[4],timings[0],timings[8]);
        }
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        a.state.isolated=true;
        let c=&mut a.state.chat;
        c.me.id="m".repeat(26); c.dm_scope="synthetic".into(); c.team="z".repeat(26);
        c.extra.crt=true;
        for i in 0..500 {
            let id=format!("{i:026}");
            c.channels.push(Channel{id:id.clone(),name:id.clone(),display_name:format!("Канал {i}"),kind:"O".into(),total_msg_count_root:100,total_msg_count:100,..Default::default()});
            c.members.insert(id.clone(),Membership{channel_id:id.clone(),msg_count_root: i%101,msg_count:i%101,..Default::default()});
            if i%5==0{
                c.extra.tracked.push(matterflow::model::Thread{id:format!("t{i}"),last_viewed_at:0,last_reply_at:30,participants:None,unread_mentions:0,unread_replies:2,reply_count:4,post:Some(Post{id:format!("t{i}"),channel_id:id.clone(),..Default::default()})});
            }
        }
        c.current=c.channels[0].id.clone();
        let p=Prefs::default();
        run("folders",|| {black_box(views(c,Lang(false),&p));});
        run("shell",|| {black_box(c.shell_totals(None,true));});
        let mut frame=0usize;
        run("workspace",|| {
            let _=ctx.run(RawInput{time:Some(frame as f64/60.),screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(1100.,720.))),..Default::default()},|ctx| {
                palette(ctx,false); a.workspace(ctx);
            });frame+=1;
        });
    }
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
    fn live23_selected_read_row_survives_without_count(){
 let mut c=chat();c.current="b".into();
 let p=Prefs{active:"unread".into(),..Default::default()};
 let mut n=State{inbox_row:Some(("b".into(),1)),..Default::default()};
 c.members.get_mut("b").unwrap().msg_count=3;
 let v=views(&c,Lang(false),&p);let f=&v[1];assert_eq!(f.items,[0,2]);assert_eq!(f.tally.total,2);
 let mut ids=f.items.clone();n.keep_open_row(&c,&p,&mut ids);assert_eq!(ids,[0,1,2]);
 n.keep_open_row(&c,&p,&mut ids);assert_eq!(ids,[0,1,2]);
 c.current="c".into();let mut ids=f.items.clone();n.keep_open_row(&c,&p,&mut ids);
 assert_eq!(ids,[0,2]);assert!(n.inbox_row.is_none());
}
#[test]
fn live23_last_row_keeps_context_menu_and_expires_on_loss(){
 let mut c=chat();c.current="a".into();
 let p=Prefs::default();
 let mut n=State{inbox_row:Some(("a".into(),4)),..Default::default()};
 let mut ids=Vec::new();n.keep_open_row(&c,&p,&mut ids);assert_eq!(ids,[0]);
 c.members.remove("a");ids.clear();n.keep_open_row(&c,&p,&mut ids);
 assert!(n.inbox_row.is_none()&&ids.is_empty());
}
#[test]
fn live23_confirm_inbox_and_restore(){
    let mut p=Prefs{active:"unread".into(),..Default::default()};
    p.show_folder("unread",false);
    assert!(p.ask_inbox && p.guide_flags()[0]);
    p.resolve_inbox(None);
    assert!(!p.ask_inbox && p.guide_flags()[0]);
    p.show_folder("unread",false);p.resolve_inbox(Some(false));
    assert!(p.suppress_all() && p.inbox_in_all());
    // Hiding only the badge must not lose filed unread channels.
    p.hide_filed=true;
    let c=chat();
    let hidden=views(&c,Lang(false),&p);
    p.no_inbox_badge=false;
    let visible=views(&c,Lang(false),&p);
    assert_eq!(hidden[0].items,visible[0].items);
    assert_eq!(hidden[0].tally,visible[0].tally);
    p.no_inbox_badge=true;
    let mut p:Prefs=serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(p.suppress_all() && !p.ask_inbox && p.active=="all");
    p.show_folder("unread",true);
    assert!(!p.suppress_all() && p.guide_flags()[0]);
    p.show_folder("unread",false);p.resolve_inbox(Some(true));
    assert!(p.inbox_in_all() && !p.suppress_all());
}
#[test]
fn live23_dialog_clicks(){
    for (label,expected) in [("Показывать на «Все»",Some(true)),("Скрыть счётчики",Some(false)),("Отмена",None)] {
        let ctx=Context::default();
        let _app=App::new(&ctx,false);
        let mut p=Prefs::default();
        p.show_folder("unread",false);
        let draw=|p:&mut Prefs,events|ctx.run(RawInput{
            screen_rect:Some(place(0.,0.,560.,510.)),events,..Default::default()
        },|ctx|p.inbox_dialog(ctx,Lang(false)));
        for _ in 0..4{draw(&mut p,vec![]);}
        let frame=draw(&mut p,vec![]);
        let pos=frame.shapes.iter().find_map(|s|match &s.shape{
            Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),
            _=>None
        }).expect(label);
        for pressed in [true,false]{
            draw(&mut p,vec![Event::PointerMoved(pos),Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Default::default()}]);
        }
        assert!(!p.ask_inbox);
        assert_eq!(p.inbox_in_all(),expected.is_some());
        assert_eq!(p.suppress_all(),expected==Some(false));
    }
}
#[test]
fn live23_ink_is_centered(){
    let ctx=Context::default();
    let _app=App::new(&ctx,false);
    for scale in [1.,1.25,1.5,1.75,2.] {
        ctx.set_pixels_per_point(scale);
        let _=ctx.run(RawInput::default(),|ctx|{
            CentralPanel::default().show(ctx,|ui|{
                for label in ["1","2","8","12","99+","@1","@99+"] {
                    let g=ui.painter().layout_no_wrap(label.into(),semibold(11.),Color32::WHITE);
                    let r=place(41.3,20.2,g.size().x+8.,18.);
                    let origin=badge_origin(r,g.mesh_bounds,scale);
                    let error=(origin+g.mesh_bounds.center().to_vec2()-r.center())*scale;
                    assert!(error.x.abs()<=0.501 && error.y.abs()<=0.501);
                }
            });
        });
    }
}
#[test]
fn live23_all_inherits_new_rules_without_losing_sort(){
 let mut c=chat();c.me.id="self".into();c.me.username="demo".into();
 c.track_signal(&Post{id:"p1".into(),channel_id:"a".into(),user_id:"other".into(),create_at:1,message:"@demo".into(),..Default::default()});
 let mut p=Prefs{active:"unread".into(),..Default::default()};
 p.sort.insert("all".into(),"alpha".into());p.skip_new.insert("b".into());p.styles.insert("unread".into(),2);
 let baseline=views(&c,Lang(false),&p);assert_eq!(baseline[1].tally.total,2);
 p.apply_flags([false,true,true,false,false]);
 let hidden=views(&c,Lang(false),&p);
 assert_eq!(p.active,"all");assert_eq!(p.mode("all"),"alpha");
 assert_eq!(hidden[0].tally,baseline[1].tally);assert_eq!(p.styles[p.counter_key("all")],2);
 assert_eq!(hidden[0].items,[0,1,2]);
 p.hide_filed=true;assert_eq!(views(&c,Lang(false),&p)[0].items,[0,2]);
 p.apply_flags([true,true,true,false,false]);assert_eq!(p.counter_key("all"),"all");
 let restored=views(&c,Lang(false),&p);assert!(restored[0].items.is_empty());
 assert_eq!(restored[1].tally,baseline[1].tally);assert_eq!(restored[1].items,[0,2]);
}
#[test]
fn live23_threads_fallback(){
 let mut c=chat(); c.extra.crt=true;c.members.values_mut().for_each(|v|v.mention_count=0);
 c.extra.tracked.push(matterflow::model::Thread{id:"root".into(),last_viewed_at:0,last_reply_at:123,participants:None,unread_replies:3,unread_mentions:0,reply_count:3,post:Some(Post{channel_id:"b".into(),..Default::default()})});
 let mut p=Prefs::default();p.hidden.insert("unread".into());
 assert_eq!(views(&c,Lang(false),&p)[0].tally.total,1);
 c.signals.thread_new=false;
 assert_eq!(views(&c,Lang(false),&p)[0].tally.total,0);
 assert_eq!(views(&c,Lang(false),&p)[0].items.len(),3);
}
#[test]
fn split23_mention_folder_ignores_direct_server_hints(){
 let mut c=chat();c.channels[0].kind="D".into();
 let mut p=Prefs::default();
 let has=|p:&Prefs,c:&Chat,id:&str|views(c,Lang(false),p).iter().find(|f|f.key==id).unwrap().items.contains(&0);
 assert!(!has(&p,&c,"mention"));assert!(has(&p,&c,"unread"));
 c.me.id="self".into();c.me.username="demo".into();
 c.track_signal(&Post{id:"p1".into(),channel_id:"a".into(),user_id:"other".into(),create_at:1,message:"@demo".into(),..Default::default()});
 assert!(has(&p,&c,"mention"));p.skip_new.insert("a".into());
 assert!(!has(&p,&c,"unread"));assert!(has(&p,&c,"mention"));
 c.members.get_mut("a").unwrap().notify_props=serde_json::json!({"mark_unread":"mention"});
 c.signals.muted_at=false;assert!(!has(&p,&c,"mention"));
 }
 #[test]
 fn split23_work_and_dedup(){
 let mut c=chat();c.me.id="self".into();c.me.username="demo".into();
 c.channels[0].total_msg_count=21;c.channels[1].total_msg_count=51;
 c.extra.categories[0].channel_ids.push("a".into());
 c.track_signal(&Post{id:"p1".into(),channel_id:"a".into(),user_id:"other".into(),create_at:1,message:"@demo".into(),..Default::default()});
 let tally=|c:&Chat|views(c,Lang(false),&Prefs::default()).into_iter().find(|f|f.key=="x").unwrap().tally;
 let v=tally(&c);assert_eq!((v.red,v.blue,v.total),(1,2,2));
 c.signals.messages=true;let v=tally(&c);assert_eq!((v.red,v.blue,v.total),(1,70,71));
 c.signals.messages=false;c.channels[0].kind="D".into();let v=tally(&c);assert_eq!((v.red,v.blue,v.total),(1,1,2));
 c.members.get_mut("a").unwrap().last_viewed_at=1;
 let v=tally(&c);assert_eq!(v.tags,0);
 }
 #[test]
 fn merge_dialogs_and_keep_sort_payload() {
        let mut c = chat();
        c.channels[0].kind = "D".into();
        c.extra.categories.insert(
            1,
            Category {
                id: "dialogs".into(),
                kind: "direct_messages".into(),
                channel_ids: vec!["a".into(), "c".into()],
                ..Default::default()
            },
        );
        let mut p = Prefs {
            active: "dialogs".into(),
            ..Default::default()
        };
        p.migrate(&c);
        assert_eq!(p.active, "dm");
        let v = views(&c, Lang(false), &p);
        assert_eq!(v.iter().find(|f| f.key == "dm").unwrap().items, [0, 2]);
        let mut command = None;
        reorder(&v, &c, &mut p, "y", "x", &mut command);
        let Some(Command::Order(ids)) = command else {
            panic!()
        };
        assert_eq!(ids, ["y", "dialogs", "x"]);
    }
    #[test]
    fn classic_range_selection_follows_display_order_and_stays_in_team() {
        let c = chat();
        let mut nav = State::default();
        let order = [2, 0, 1];
        assert!(nav.classic_selection("team", &c).is_empty());
        assert!(!nav.select_row(&c, &order, 0, Modifiers::NONE));
        assert!(nav.select_row(&c, &order, 1, Modifiers::SHIFT));
        assert_eq!(nav.classic_selection("team", &c), ["a", "c"]);
        assert!(nav.select_row(&c, &order, 2, Modifiers::COMMAND));
        assert_eq!(nav.classic_selection("team", &c), ["a", "b", "c"]);
        assert!(nav.select_row(&c, &order, 1, Modifiers::COMMAND));
        assert_eq!(nav.classic_selection("team", &c), ["b", "c"]);
        assert!(nav.classic_selection("other", &c).is_empty());
    }
    #[test]
    fn pin23_context_and_drag_in_real_list(){
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        a.state.chat=chat();
        a.state.chat.dm_scope="sample".into();
        a.state.chat.team="team".into();
        a.state.chat.me.id="self".into();
        a.state.chat.extra.categories[0].display_name="Example".into();
        a.state.chat.extra.categories.push(Category{id:"fav".into(),kind:"favorites".into(),..Default::default()});
        let key=format!("{}-sample-team",a.state.slot);
        let pref=a.desktop.folders().entry(key.clone()).or_default();
        pref.active="x".into();
        pref.show_folder("x",true);
        pref.sort_version=1;
        pref.sort.insert("x".into(),"alpha".into());
        let frame=|app:&mut App,events:Vec<Event>|{
            let _=ctx.run(RawInput{screen_rect:Some(place(0.,0.,1050.,720.)),events,..Default::default()},|ctx|app.navigation(ctx,1050.,false));
        };
        let row=|app:&mut App,name:&str|{
            ctx.data_mut(|d|{d.insert_temp(Id::new("qa_name"),name.to_owned());d.remove::<Rect>(Id::new("qa_channel"));});
            for _ in 0..5{frame(app,vec![]);}
            ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_channel"))).expect("chat row")
        };
        let press=|app:&mut App,pos:Pos2,button:PointerButton,pressed:bool|{
            frame(app,vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed,modifiers:Default::default()}]);
        };
        for name in ["a","b"]{
            let at=row(&mut a,name).center();
            for down in [true,false]{press(&mut a,at,PointerButton::Secondary,down);}
            for _ in 0..6{frame(&mut a,vec![]);}
            let at=ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_local_pin"))).expect("pin action").center();
            for down in [true,false]{press(&mut a,at,PointerButton::Primary,down);}
            assert!(a.desktop.folders()[&key].pinned_here("x",name));
        }
        let start=row(&mut a,"b").center();
        let dest=row(&mut a,"a").center()-vec2(0.,12.);
        press(&mut a,start,PointerButton::Primary,true);
        for i in 1..=8{frame(&mut a,vec![Event::PointerMoved(start.lerp(dest,i as f32/8.))]);}
        press(&mut a,dest,PointerButton::Primary,false);
        let prefs=&a.desktop.folders()[&key];
        assert_eq!(prefs.folder_pins["x"],["b","a"]);
        assert_eq!(prefs.mode("x"),"alpha");
        assert!(!prefs.pinned("a")&&!prefs.pinned("b"));
        assert!(row(&mut a,"b").center().y<row(&mut a,"a").center().y);
    }
    #[test]
    fn pin23_independent_order_across_sort_and_restart(){
        let mut c=chat();
        for (i,ch) in c.channels.iter_mut().enumerate(){ch.last_post_at=i as i64*100;ch.last_root_post_at=ch.last_post_at;}
        let mut p=Prefs::default();
        p.migrate(&c);
        p.manual.insert("local-1".into(),vec!["b".into(),"a".into(),"c".into()]);
        let original=p.manual.clone();
        for key in ["local-1","channels","unread","jira"]{
            p.toggle_here(key,"c");p.toggle_here(key,"a");
        }
        let mut ids=[0,1,2];
        assert!(!p.can_move("local-1",&["c".into()],"b"));
        assert!(!p.can_move("local-1",&["c".into(),"b".into()],"a"));
        p.move_rows("local-1",&c,&ids,&["a".into()],"c",false);
        let mut baseline=[0,1,2];
        sort_base("local-1",None,&c,&p,&mut baseline);
        assert_eq!(baseline,[2,1,0]);
        for mode in ["recent","alpha","manual","recent"]{
            p.sort.insert("local-1".into(),mode.into());
            sort_key("local-1",None,&c,&p,&mut ids);
            assert_eq!(ids,[0,2,1]);
            assert_eq!(p.mode("local-1"),mode);
            assert_eq!(p.manual,original);
            p=serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
            p.migrate(&c);
        }
        for key in ["channels","unread","jira"]{
            let f=Folder::new(key,"",1);
            sort(&f,&c,&p,&mut ids);
            assert_eq!(ids,[2,0,1]);
        }
        sort_key("all",None,&c,&p,&mut ids);
        assert_eq!(ids,[2,1,0]);
        p.toggle_here("local-1","a");p.toggle_here("local-1","c");
        p.sort.insert("local-1".into(),"manual".into());
        sort_key("local-1",None,&c,&p,&mut ids);
        assert_eq!(ids,[1,0,2]);
        assert!(!p.folder_pins.contains_key("local-1"));
    }
    #[test]
    fn pin23_favorite_keeps_original_folder_and_counters(){
        let mut c=chat();
        c.extra.categories.push(Category{id:"fav".into(),kind:"favorites".into(),..Default::default()});
        let mut p=Prefs::default();
        p.hide_filed=true;
        p.migrate(&c);
        p.toggle_here("x","b");
        let before=views(&c,Lang(false),&p);
        let all=before[0].tally;
        let work=before.iter().find(|f|f.key=="x").unwrap().tally;
        let apply=|c:&mut Chat,command:Command|{
            let Command::Move(changes)=command else{panic!()};
            for cat in changes{
                let target=c.extra.categories.iter_mut().find(|a|a.id==cat.id).unwrap();
                assert_eq!(target.sorting,cat.sorting);
                *target=cat;
            }
        };
        let request=p.favorite_command(&c,&c.channels[0]).unwrap();
        p.migrate(&c);
        assert!(!p.pinned_here("all","a"));
        apply(&mut c,request);
        p.migrate(&c);
        assert!(p.pinned_here("all","a")&&!p.pinned_here("x","a"));
        let saved=std::mem::take(&mut c.extra.categories);
        p.migrate(&c);
        assert!(p.pinned_here("all","a"));
        c.extra.categories=saved;
        assert!(p.pinned_here("x","b")&&!p.pinned_here("all","b"));
        let mut p:Prefs=serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        p.migrate(&c);
        let v=views(&c,Lang(false),&p);
        let f=v.iter().find(|f|f.key=="x").unwrap();
        assert_eq!(f.items,[0,1]);assert_eq!(f.tally,work);
        assert_eq!(v[0].items,[0]);assert_eq!(v[0].tally,all);
        let cmd=p.favorite_command(&c,&c.channels[0]).unwrap();
        apply(&mut c,cmd);p.migrate(&c);
        assert_eq!(c.extra.categories[0].channel_ids,["a","b"]);
        assert!(p.favorite_home.is_empty()&&!p.pinned_here("all","a"));
        assert!(p.pinned_here("x","b"));
    }
    #[test]
    fn pin23_compact_status_has_clearance(){
        for h in [50.,60.]{
            for w in [48.,58.,66.]{
                let row=place(0.,0.,w,h);
                let center=row.center()+Vec2::splat((h*0.34).min(20.)*0.72);
                let status=Rect::from_center_size(center,Vec2::splat(11.));
                for at in [avatar_badge_end(row),regular_badge_end(row)]{
                    assert!(!place(at.x-32.,at.y-8.,32.,16.).intersects(status.expand(2.)));
                }
            }
        }
    }
    #[test]
    fn muted_folder_and_server_pins() {
        let mut c = chat();
        c.members.get_mut("a").unwrap().notify_props = serde_json::json!({"desktop":"none"});
        c.extra.categories.push(Category {
            id: "dms".into(),
            kind: "direct_messages".into(),
            ..Default::default()
        });
        c.extra.categories.push(Category {
            id: "fav".into(),
            kind: "favorites".into(),
            channel_ids: vec!["c".into()],
            ..Default::default()
        });
        let mut p = Prefs::default();
        p.migrate(&c);
        let v = views(&c, Lang(false), &p);
        assert!(!v.iter().any(|f| f.key == "dms"));
        assert_eq!(v[1].items.len(), 3);
        assert_eq!(v[1].unread,3,"Turning desktop alerts off does not mute a channel");
 c.members.get_mut("a").unwrap().notify_props=serde_json::json!({"mark_unread":"mention"});
 let v=views(&c,Lang(false),&p);
 assert_eq!(v[1].items,[1,2]);assert_eq!(v[1].unread,2);
        let x = v.iter().find(|f| f.key == "x").unwrap();
        assert!(!x.mentioned);
        assert_eq!(x.unread, 1);
        let mut ids = vec![0, 1, 2];
        sort_key("all", None, &c, &p, &mut ids);
        assert_eq!(ids[0], 2);
        c.extra.categories.last_mut().unwrap().channel_ids.clear();
        p.migrate(&c);
        assert!(!p.pinned("c"));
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
        assert_eq!(visible(&Prefs::default()), ["all", "unread", "x", "y"]);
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
        assert_eq!(visible(&p), ["all", "unread", "x", "local-1", "y"]);
        assert_eq!(p.icons["local-1"], 8);
        assert_eq!(p.smart[0].any, 16);
        assert_eq!(p.smart[0].title, "Local");
    }
    #[test]
    fn menu_matches_unread_folder() {
        let mut c = chat();
        let mut p = Prefs::default();
        p.skip_new.insert("b".into());
        c.members.get_mut("a").unwrap().notify_props = serde_json::json!({"mark_unread":"mention"});
        c.members.get_mut("c").unwrap().notify_props = serde_json::json!({"desktop":"none"});
        c.channels.push(c.channels[2].clone());
        assert_eq!(c.shell_totals(None,true)[0], 2);
        assert_eq!(c.shell_totals(Some(&p.skip_new),true)[0], 1);
        assert_eq!(views(&c, Lang(false), &p)[1].unread, 1);
        c.extra.crt = true;
        c.channels[2].total_msg_count = 0;
        c.extra.tracked.push(serde_json::from_value(serde_json::json!({
            "id":"t","post":null,"unread_replies":3
        })).unwrap());
        c.extra.tracked[0].post = Some(matterflow::model::Post {channel_id:"c".into(), ..Default::default()});
        let folders = views(&c, Lang(false), &p);
        assert_eq!(c.shell_totals(Some(&p.skip_new),true)[0], 1);
        assert_eq!(c.shell_totals(Some(&p.skip_new),true)[0], folders.iter().find(|f| f.key=="unread").unwrap().unread);
    }
    #[test]
    fn beta21_folder_options(){
        let c=chat();
        let mut p:Prefs=serde_json::from_str("{}").unwrap();
        p.migrate(&c);
        p.sort.insert("all".into(),"alpha".into());
        p.skip_new.insert("b".into());
        let mut p:Prefs=serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        let v=views(&c,Lang(false),&p);
        assert_eq!((v[0].unread,v[1].unread),(3,2));
        assert_eq!(v[1].items,[0,2]);
        assert_eq!(v[0].items,[0,1,2]);
        assert_eq!(p.mode("all"),"alpha");
        p.move_rows("all",&c,&[0,1,2],&["a".into()],"c",true);
        assert_eq!(p.mode("all"),"alpha");
        assert_eq!(p.mode("x"),"recent");
        p.sort.insert("all".into(),"manual".into());
        assert!(p.can_move("all",&["a".into()],"b"));
    }
    #[test]
    fn unread_and_filed_are_independent() {
        let mut c = chat();
        c.channels[1].last_post_at = 555;
        let mut p: Prefs = serde_json::from_str("{}").unwrap();
        assert!(!p.hide_filed);
        c.current = "b".into();
        p.smart.push(Smart {
            id: "local-1".into(),
            any: 16,
            ..Default::default()
        });
        assert_eq!(views(&c, Lang(false), &p)[0].items, [0, 1, 2]);
        p.hide_filed = true;
        let p: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert!(p.hide_filed);
        let v = views(&c, Lang(false), &p);
        assert!(v[0].items.is_empty());
        assert_eq!(v[0].unread, 3);
        assert_eq!(v[1].items, [0, 1, 2]);
        assert_eq!(v[1].unread, 3);
        c.extra.categories[1].channel_ids.push("b".into());
        c.extra.categories[0].display_name = "Changed".into();
        assert!(views(&c, Lang(false), &p)[0].items.is_empty());
        c.extra.categories.remove(0);
        assert_eq!(c.current, "b");
        assert_eq!(views(&c, Lang(false), &p)[1].items, [0, 1, 2]);
        assert_eq!(views(&c, Lang(false), &p)[0].items, [0]);
        c.extra.categories[0].kind = "favorites".into();
        assert_eq!(views(&c, Lang(false), &p)[0].items, [0, 1, 2]);
        c.extra.crt = true;
        c.members.values_mut().for_each(|m| m.mention_count = 0);
        let root = Post {
            channel_id: "a".into(),
            ..Default::default()
        };
        for id in ["one", "two"] {
            c.extra.tracked.push(matterflow::model::Thread {
                id: id.into(),
                post: Some(root.clone()),
                participants: None,
                last_viewed_at:0, last_reply_at: 123,
                unread_replies: 5,
                unread_mentions: 1,
                reply_count: 5,
            });
        }
        let v = views(&c, Lang(false), &p);
        assert_eq!(v[1].unread, 1);
        assert_eq!(v[0].unread, 1);
        assert_eq!(v[1].items, [0]);
        c.extra.tracked.clear();
        assert!(views(&c, Lang(false), &p)[1].items.is_empty());
    }
    #[test]
    fn rule_priority_badges_and_roundtrip() {
 let mut c = chat();
 assert_eq!(bits(&c,&c.channels[0],false)&32,0,"a server aggregate is not an explicit tag");
 c.me.id="self".into();c.me.username="demo".into();
 c.track_signal(&Post{id:"p1".into(),channel_id:"a".into(),user_id:"other".into(),create_at:1,message:"@demo".into(),..Default::default()});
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
        assert_eq!(get("all").unread, 3);
        assert_eq!(get("unread").unread, 3);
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
    fn folder_boundaries_keep_hidden_categories_and_filters() {
        let c = chat();
        let mut p = Prefs::default();
        let mut out = None;
        p.apply_flags([true, true, false, true, false]);
        assert_eq!(p.guide_flags(), [true, true, false, true, false]);
        let folders = views(&c, Lang(false), &p);
        assert_eq!(drop_slot(2, 0, 4, 5), 2);
        assert_eq!(drop_slot(2, 5, 2, 5), 4);
        reorder(&folders, &c, &mut p, "unread", "x", &mut out);
        assert!(out.is_none());
        reorder(&folders, &c, &mut p, "y", "x", &mut out);
        let Some(Command::Order(ids)) = out else {
            panic!()
        };
        assert_eq!(ids, ["y", "x"]);
        assert_eq!(c.extra.categories[0].id, "x");
        let p: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(p.guide_flags(), [true, true, false, true, false]);
    }
    #[test]
    fn scroll_anchor_stays_with_neighbours_of_a_promoted_row() {
        let c = chat();
        let ids = ["b".to_string(), "c".to_string()];
        assert_eq!(nearest_anchor(&c, &[1, 0, 2], &ids, 1), Some((2, 2)));
        assert_eq!(nearest_anchor(&c, &[1, 2], &ids, 1), Some((0, 1)));
        assert_eq!(nearest_anchor(&c, &[0], &ids, 1), None);
    }
    #[test]
    fn explicit_sort_and_pin_migration() {
        let mut c = chat();
        for (i, ch) in c.channels.iter_mut().enumerate() {
            ch.last_root_post_at = (i as i64 + 1) * 100
        }
        let mut p:Prefs=serde_json::from_str(r#"{"sort":{"all":"alpha","unread":"manual","x":"manual","local-1":"manual","y":"alpha"},"manual":{"local-1":["a","c","b"]},"pins":["a","b"]}"#).unwrap();
        p.migrate(&c);
        assert_eq!(p.mode("all"), "recent");
        assert_eq!(p.mode("unread"), "recent");
        assert_eq!(p.mode("local-1"), "recent");
        assert_eq!(p.mode("x"), "manual");
        assert_eq!(p.mode("y"), "alpha");
        assert!(!p.can_move("all", &["a".into()], "c"));
        let mut ids = [0, 1, 2];
        sort_key("all", None, &c, &p, &mut ids);
        assert_eq!(ids, [1, 0, 2]);
        p.move_rows("all", &c, &ids, &["a".into()], "b", false);
        sort_key("all", None, &c, &p, &mut ids);
        assert_eq!(ids, [0, 1, 2]);
        p.pin("a");
        p.pin("b");
        let pair = ["a".to_owned(), "b".into()];
        p.move_rows("local-1", &c, &ids, &pair, "c", false);
        assert_eq!(p.manual["local-1"], ["a", "c", "b"]);
        p.sort.insert("local-1".into(), "manual".into());
        p.move_rows("local-1", &c, &ids, &pair, "c", true);
        let mut p: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        p.migrate(&c);
        sort_key("local-1", None, &c, &p, &mut ids);
        assert_eq!(ids, [2, 0, 1]);
        sort_key("all", None, &c, &p, &mut ids);
        assert_eq!(ids, [2, 1, 0]);
    }
    #[test]
    fn distinct_dialog_badges_follow_partial_and_remote_reads() {
        let mut c = chat();
        c.channels.clear();
        c.members.clear();
        for (i, n) in [2, 1, 1, 3, 2, 2].into_iter().enumerate() {
            let id = i.to_string();
            c.channels.push(Channel {
                id: id.clone(),
                total_msg_count: n,
                kind: ["O", "G", "P", "D"][i % 4].into(),
                ..Default::default()
            });
            c.members.insert(id, Membership::default());
        }
        c.channels.push(c.channels[0].clone());
        c.filter = "no matches".into();
        let check = |c: &Chat, n| {
            let v = views(c, Lang(false), &Prefs::default());
            assert_eq!(
                (v[0].unread, v[1].unread, v[1].items.len()),
                (n, n, n as usize)
            );
        };
        check(&c, 6);
        c.members.get_mut("0").unwrap().msg_count = 1;
        check(&c, 6);
        c.members.get_mut("0").unwrap().msg_count = 2;
        check(&c, 5);
        for m in c.members.values_mut() {
            m.msg_count = 3
        }
        check(&c, 0);
    }
    #[test]
    fn root_time_and_pin_order_survive_threads() {
        let mut c = chat();
        c.channels[0].last_root_post_at = 40;
        c.channels[0].last_post_at = 999;
        c.channels[1].last_root_post_at = 45;
        c.channels[2].last_root_post_at = 52;
        let mut p = Prefs::default();
        let f = views(&c, Lang(false), &p);
        for folder in f
            .iter()
            .filter(|v| matches!(v.key.as_str(), "all" | "unread" | "x"))
        {
            let mut ids = folder.items.clone();
            sort(folder, &c, &p, &mut ids);
            if folder.key == "x" {
                assert_eq!(ids, [1, 0])
            } else {
                assert_eq!(ids, [2, 1, 0])
            }
        }
        p.pins.insert("a".into());
        let mut x = f[0].items.clone();
        sort(&f[0], &c, &p, &mut x);
        assert_eq!(x, [0, 2, 1]);
        c.me.id = "self".into();
        c.channels[0].name = "self__other".into();
        c.channels[0].kind = "D".into();
        for on in [true, false] {
            c.inline_dm = on;
            assert_eq!(c.row_time(&c.channels[0]), 999)
        }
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
            ["y", "all", "unread"]
        );
    }
}
