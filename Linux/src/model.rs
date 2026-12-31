use serde::Deserialize;
use std::collections::HashMap;

#[derive(Clone, Deserialize, Default)]
#[serde(default)]
pub struct User {
    #[serde(skip)]
    pub local: Option<std::sync::Arc<crate::directory::Identity>>,
    pub delete_at: i64,
    pub roles: String,
    pub email: String,
    pub nickname: String,
    pub position: String,
    pub last_picture_update: i64,
    pub props: serde_json::Value,
    pub notify_props: serde_json::Value,
    pub timezone: serde_json::Value,
    pub is_bot: bool,
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub terms_of_service_id: String,
    #[serde(default)]
    pub terms_of_service_create_at: i64,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
}
// The UI and desktop alerts share the same per-UI-thread display policy.
// No replacement ever enters a server payload, mention or account identifier.
type NamePolicy = (u8, bool, bool);
#[derive(Clone, Copy, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NameRules {
    pub order: [u8;3], // Directory, local transliteration, server
    #[serde(skip)] pub directory: bool,
    #[serde(rename="extended")] pub force: bool,
}
impl Default for NameRules {
    fn default()->Self {Self{order:[0,1,2],directory:true,force:true}}
}
impl NameRules {
    pub fn valid(mut self)->Self {
        let mut keys=self.order;
        keys.sort_unstable();
        if keys!=[0,1,2]{self.order=[0,1,2];}
        self
    }
}
thread_local! {
    static NAMES: std::cell::Cell<(NamePolicy,NameRules)> = std::cell::Cell::new(((1,false,true),NameRules::default()));
    // Pure spelling pairs only. No account IDs, directory data or messages.
    static SPELLINGS: std::cell::RefCell<std::collections::HashMap<(String,String,bool),Option<String>>> = Default::default();
}
pub fn display_names(mode:u8, transliterate:bool, full:bool) {
    display_names_with_force((mode,transliterate,full),false);
}
pub fn display_names_with_force(policy:NamePolicy,force:bool){
    set_name_rules(policy,NameRules{force,..Default::default()});
}
pub fn set_name_rules(policy:NamePolicy,rules:NameRules) {
    NAMES.set((policy,rules.valid()))
}
pub fn with_name_rules<T>(policy:NamePolicy,rules:NameRules, f:impl FnOnce()->T)->T{
    let old=NAMES.replace((policy,rules.valid()));
    let result=f();
    NAMES.set(old);
    result
}
mod russian_names;
pub fn preview_russian_name(input:&str)->Option<String>{localized_name(input,"",false)}
pub fn localized_name(first:&str,last:&str,force:bool)->Option<String>{
    if first.len()+last.len()>512 || first.is_empty()&&last.is_empty(){return None}
    SPELLINGS.with_borrow_mut(|cache|{
        let key=(first.to_owned(),last.to_owned(),force);
        if let Some(result)=cache.get(&key){return result.clone()}
        let result=russian_names::russian(first,last,force)
            .or_else(||force.then(||russian_names::forced(first,last)).flatten());
        if cache.len()>=4096{cache.clear()}
        cache.insert(key,result.clone());
        result
    })
}
impl User {
    pub fn title(&self) -> String {
        let ((mode,local,full),rules)=NAMES.get();
        if !full || mode==3 {return self.standard()}
        let identity=self.local.as_ref().filter(|v|!v.label.trim().is_empty());
        if let Some(v)=identity.filter(|v|v.manual){return v.label.clone()}
        if self.is_bot || (mode==2&&!self.nickname.trim().is_empty()){
            return self.standard();
        }
        for source in rules.order {
            match source {
                0 if rules.directory => if let Some(v)=identity{return v.label.clone()},
                1 if local => if let Some(v)=localized_name(&self.first_name,&self.last_name,rules.force){return v},
                2 if !self.first_name.trim().is_empty()||!self.last_name.trim().is_empty()=>return self.full_name(),
                _=>{}
            }
        }
        self.full_name()
    }
    pub fn standard(&self)->String {
        let (policy,rules)=NAMES.get();
        self.standard_with_force(policy,rules.force)
    }
    pub fn standard_for(&self,policy:NamePolicy)->String{self.standard_with_force(policy,false)}
    pub fn standard_with_force(&self,(mode,local,full):NamePolicy,force:bool)->String{
        if mode==2&&!self.nickname.trim().is_empty(){return self.nickname.trim().into()}
        if mode==3||!full{return self.username.clone()}
        if local&&!self.is_bot&&let Some(s)=localized_name(&self.first_name,&self.last_name,force){return s}
        self.full_name()
    }
    pub fn contactable(&self) -> bool {
        !self.id.is_empty() && !self.username.is_empty() && self.delete_at == 0 && !self.is_bot
    }
    /// Inputs of title(), matches_local() and the participant filter.
    /// Include the directory index even when its visible label hasn't changed.
    pub fn hash_search_name(&self, hash: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        NAMES.get().hash(hash);
        self.username.hash(hash);
        self.first_name.hash(hash);
        self.last_name.hash(hash);
        self.nickname.hash(hash);
        self.is_bot.hash(hash);
        self.local.hash(hash);
    }
    pub fn matches_local(&self, lower: &str) -> bool {
        let ((mode,local,full),rules)=NAMES.get();
        let allowed=full&&mode!=3;
        if allowed&&self.local.as_ref().is_some_and(|v|(rules.directory||v.manual)&&v.matches(lower)){return true}
        let current=fold(&self.title());
        let login=fold(&self.username);
        let name=if allowed{fold(&self.full_name())}else{String::new()};
        let ru=if allowed&&local&&!self.is_bot&&!(mode==2&&!self.nickname.trim().is_empty()){
            self.standard_with_force((mode,true,full),rules.force)
        }else{String::new()};
        let ru=fold(&ru);
        let test=|q:&str|q.split_whitespace().all(|w|login.contains(w)||current.contains(w)||name.contains(w)||ru.contains(w));
        let q=fold(lower.trim_start_matches('@'));
        !q.is_empty() && (test(&q)||crate::directory::latin(&q).is_some_and(|s|test(&s)))
    }
    pub fn original_spelling(&self) -> Option<String> {
        let ((mode,_,full),_)=NAMES.get();
        (full && mode!=3 && !(mode==2&&!self.nickname.trim().is_empty()) && !self.is_bot &&
            self.title()!=self.full_name()).then(||self.full_name())
    }
    pub fn full_name(&self) -> String {
        let name = format!("{} {}", self.first_name, self.last_name);
        if name.trim().is_empty() {
            self.username.clone()
        } else {
            name.trim().into()
        }
    }
}
#[derive(Clone, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub display_name: String,
}
#[derive(Clone, Deserialize, Default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub display_name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub team_id: String,
    #[serde(default)]
    pub last_post_at: i64,
    #[serde(default)]
    pub last_root_post_at: i64,
    #[serde(default)]
    pub total_msg_count: i64,
    #[serde(default)]
    pub delete_at: i64,
    #[serde(default)]
    pub header: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub total_msg_count_root: i64,
}
impl Channel {
    pub fn peer<'a>(&'a self, me: &str) -> Option<&'a str> {
        if self.kind != "D" {
            return None;
        }
        let (a, b) = self.name.split_once("__")?;
        if a == me {
            Some(b)
        } else if b == me {
            Some(a)
        } else {
            None
        }
    }
    pub fn title(&self, me: &str, users: &HashMap<String, User>) -> String {
        if let Some(id) = self.peer(me) {
            return users
                .get(id)
                .map(User::title)
                .unwrap_or_else(|| format!("@{}", short(id)));
        }
        if self.kind == "G" {
            let group: Vec<_> = self
                .display_name
                .split(", ")
                .filter_map(|name| match users.values().find(|u| u.username == name) {
                    Some(u) if u.id == me => None,
                    Some(u) => Some(u.title()),
                    None => Some(name.to_owned()),
                })
                .collect();
            if !group.is_empty() {
                return group.join(", ");
            }
        }
        if self.display_name.is_empty() {
            self.name.clone()
        } else {
            self.display_name.clone()
        }
    }
}
pub fn short(id: &str) -> String {
    id.chars().take(7).collect()
}
#[derive(Deserialize, Default, Clone)]
pub struct Membership {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub scheme_admin:bool,
    #[serde(default)]
    pub roles:String,
    pub channel_id: String,
    pub msg_count: i64,
    pub mention_count: i64,
    #[serde(default)]
    pub mention_count_root: Option<i64>,
    #[serde(default)]
    pub last_viewed_at: i64,
    #[serde(default)]
    pub notify_props: serde_json::Value,
    #[serde(default)]
    pub msg_count_root: i64,
}
impl Membership {
    pub fn muted(&self) -> bool {
        self.notify_props["mark_unread"] == "mention"
    }
}
impl Membership {
    pub fn valid_for(&self, user: &str) -> bool {
        !self.channel_id.is_empty()
            && (self.user_id.is_empty() || self.user_id == user)
            && self.last_viewed_at >= 0
            && self.msg_count >= 0
            && self.msg_count_root >= 0
            && self.mention_count >= 0
            && self.mention_count_root.is_none_or(|n| n >= 0)
    }
}
#[derive(Deserialize, Clone, Default)]
pub struct Post {
    #[serde(skip)]
    pub direct_event: bool,
    #[serde(default)]
    pub reply_count: i64,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub props: serde_json::Value,
    #[serde(default)]
    pub is_following: Option<bool>,
    pub id: String,
    pub channel_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub message: String,
    pub create_at: i64,
    #[serde(default)]
    pub update_at: i64,
    #[serde(default)]
    pub edit_at: i64,
    #[serde(default)]
    pub delete_at: i64,
    #[serde(default)]
    pub root_id: String,
    #[serde(default)]
    pub pending_post_id: String,
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub file_ids: Option<Vec<String>>,
    #[serde(default)]
    pub metadata: Option<Metadata>,
}
impl Post {
    /// Mattermost reserves system_ for generated events. Custom/integration
    /// types, file-only messages and /me are still conversation activity.
    pub fn event_target(&self) -> Option<(&str,&str)> {
        let (id,login) = match self.kind.as_str() {
            "system_add_to_channel" | "system_add_guest_to_chan" | "system_add_to_team" | "system_team_abac_addition" => ("addedUserId","addedUsername"),
            "system_remove_from_channel" | "system_remove_from_team" | "system_team_abac_removal" => ("removedUserId","removedUsername"),
            _ => return None,
        };
        Some((self.props[id].as_str().unwrap_or_default(), self.props[login].as_str().unwrap_or_default()))
    }
    pub fn system_notice(&self) -> bool {
        self.kind.starts_with("system_") || self.kind == "add_bot_teams_channels"
    }
    pub fn sidebar_post(&self, roots_only: bool) -> bool {
        !self.id.is_empty()
            && self.create_at > 0
            && self.delete_at == 0
            && !self.system_notice()
            && (!roots_only || self.root_id.is_empty())
    }
}
#[derive(Deserialize, Clone, Default)]
pub struct Metadata {
    pub acknowledgements: Option<Vec<crate::peer_progress::Ack>>,
    pub reactions: Option<Vec<Reaction>>,
    #[serde(default, deserialize_with = "ordered_files")]
    pub files: Option<Vec<FileInfo>>,
}
#[derive(Deserialize, Clone, Default)]
pub struct FileInfo {
    #[serde(default)]
    pub has_preview_image: bool,
    #[serde(default)]
    pub create_at: i64,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub post_id: String,
    pub id: String,
    pub name: String,
    pub size: i64,
}
#[derive(Deserialize, Clone, PartialEq, Eq)]
pub struct Reaction {
    pub user_id: String,
    pub post_id: String,
    pub emoji_name: String,
}
#[derive(Deserialize)]
pub struct PostList {
    pub prev_post_id: Option<String>,
    pub has_next: Option<bool>,
    pub order: Vec<String>,
    pub posts: HashMap<String, Post>,
}
impl PostList {
    pub fn ordered(mut self) -> Vec<Post> {
        self.order
            .iter()
            .rev()
            .filter_map(|id| self.posts.remove(id).filter(|p| p.id == *id))
            .collect()
    }
}

#[derive(Deserialize, serde::Serialize, Default, Clone)]
#[serde(default)]
pub struct Category {
    pub id: String,
    pub user_id: String,
    pub team_id: String,
    pub sort_order: i64,
    pub sorting: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub display_name: String,
    pub muted: bool,
    pub collapsed: bool,
    #[serde(deserialize_with = "nullable_vec")]
    pub channel_ids: Vec<String>,
}
fn nullable_vec<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}
#[derive(Deserialize, Default)]
pub struct Sidebar {
    pub categories: Vec<Category>,
    pub order: Vec<String>,
}
#[derive(Deserialize, Clone)]
pub struct Preference {
    pub category: String,
    pub name: String,
    pub value: String,
}
#[derive(Deserialize, Clone)]
pub struct Emoji {
    pub id: String,
    pub name: String,
}
#[derive(Deserialize)]
pub struct Presence {
    #[serde(default)]
    pub last_activity_at: i64,
    pub user_id: String,
    pub status: String,
}
#[derive(Deserialize, Clone)]
pub struct Thread {
    #[serde(default)]
    pub last_viewed_at:i64,
    #[serde(default)]
    pub last_reply_at: i64,
    #[serde(default)]
    pub participants: Option<Vec<User>>,
    pub id: String,
    pub post: Option<Post>,
    #[serde(default)]
    pub unread_replies: i64,
    #[serde(default)]
    pub unread_mentions: i64,
    #[serde(default)]
    pub reply_count: i64,
}
#[derive(Deserialize)]
pub struct Threads {
    #[serde(default)]
    pub total_unread_threads: i64,
    pub total: Option<usize>,
    pub threads: Option<Vec<Thread>>,
}
#[derive(Deserialize)]
pub struct FileList {
    pub file_infos: Option<HashMap<String, FileInfo>>,
    pub order: Option<Vec<String>>,
}
impl Post {
    pub fn reactions(&self) -> &[Reaction] {
        self.metadata
            .as_ref()
            .and_then(|m| m.reactions.as_deref())
            .unwrap_or_default()
    }
    pub fn react(&mut self, r: &Reaction, remove: bool) {
        if self.id != r.post_id {
            return;
        }
        let list = self
            .metadata
            .get_or_insert_default()
            .reactions
            .get_or_insert_default();
        if remove {
            list.retain(|v| v != r)
        } else if !list.contains(r) {
            list.push(r.clone())
        }
    }
    pub fn incomplete_files(&self) -> bool {
        self.delete_at==0 && !self.id.is_empty() && self.props["is_sensitive"]!=true
            && self.props["is_burn_on_read"]!=true && !self.kind.contains("burn_on_read")
            && self.file_ids.as_ref().is_some_and(|ids|ids.iter().any(|id|!self.files().iter().any(|f|f.id==*id)))
    }
    pub fn files(&self) -> &[FileInfo] {
        self.metadata
            .as_ref()
            .and_then(|m| m.files.as_deref())
            .unwrap_or_default()
    }
}
// The server can return both file_ids and metadata.files in storage order.
// Upload timestamps survive a reload and are shared by the grid and viewer.
fn ordered_files<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Vec<FileInfo>>, D::Error> {
    let mut files = Option::<Vec<FileInfo>>::deserialize(input)?;
    if let Some(list) = files.as_mut()
        && list.len() > 1
        && list.iter().all(|f| f.create_at > 0)
    {
        list.sort_by(|a, b| {
            a.create_at
                .cmp(&b.create_at)
                .then_with(|| file_name_order(&a.name, &b.name))
        });
    }
    Ok(files)
}

// Compare digit sequences without parsing an unbounded number. Equal keys
// retain their server order. No dependency on machine locale or filesystem.
fn file_name_order(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    while let (Some(i), Some(j)) = (x.first(), y.first()) {
        if i.is_ascii_digit() && j.is_ascii_digit() {
            let digit_run = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit()).count();
            let (left, rest_x) = x.split_at(digit_run(x));
            let (right, rest_y) = y.split_at(digit_run(y));
            let left = &left[left.iter().take_while(|&&d| d == b'0').count()..];
            let right = &right[right.iter().take_while(|&&d| d == b'0').count()..];
            let order = left.len().cmp(&right.len()).then_with(|| left.cmp(right));
            if !order.is_eq() {
                return order;
            }
            (x, y) = (rest_x, rest_y);
        } else {
            if i != j {
                return i.cmp(j);
            }
            x = &x[1..];
            y = &y[1..];
        }
    }
    x.len().cmp(&y.len())
}
impl FileInfo {
    pub fn video(&self) -> bool {
        self.mime_type.starts_with("video/")
            || (matches!(self.mime_type.as_str(), "" | "application/octet-stream")
                && self.video_format().is_some())
    }
    pub fn video_format(&self) -> Option<(&'static str, &'static str)> {
        match self.name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" => Some(("mp4", "video/mp4")),
            "mov" => Some(("mov", "video/quicktime")),
            "webm" => Some(("webm", "video/webm")),
            "mkv" => Some(("mkv", "video/x-matroska")),
            "avi" => Some(("avi", "video/x-msvideo")),
            _ => None,
        }
    }
    pub fn picture(&self) -> bool {
        if matches!(self.mime_type.as_str(),""|"application/octet-stream"){
            return self.name.rsplit_once('.').is_some_and(|(_,ext)|
                matches!(ext.to_ascii_lowercase().as_str(),"png"|"jpg"|"jpeg"|"gif"|"webp"));
        }
        matches!(
            self.mime_type.as_str(),
            "image/jpeg" | "image/png" | "image/webp" | "image/gif"
        )
    }
}
#[derive(Hash, Eq, PartialEq, Clone)]
pub enum MediaKey {
    Standard(String),
    Named(String),
    Avatar(String, i64),
    Emoji(String),
    Thumbnail(String),
    Preview(String),
    Full(String),
}
#[derive(Clone)]
pub enum Command {
    ReadChannels(Vec<String>),
    Category(Category),
    Move(Vec<Category>),
    Order(Vec<String>),
    RemoveCategory(String),
    ChatAlerts(String, String),
    ChatSound(String, String),
    Preference(String, String, Option<String>),
    Mute(String, bool),
    Join(String, String, bool),
    Create(String, String, bool),
    Group(Vec<String>),
    Profile(Box<User>),
    Status(String),
    Custom(Option<serde_json::Value>),
    Pin(String, bool),
    Follow(String, bool),
    Action(String, String, String),
    Slash(String, String, String),
    Notify(String),
}
#[derive(Default, Clone, Deserialize, serde::Serialize, Debug)]
#[serde(default)]
pub struct WorkingPost {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub channel_id: String,
    pub root_id: String,
    pub message: String,
    pub create_at: i64,
    pub update_at: i64,
    pub scheduled_at: i64,
    pub processed_at: i64,
    pub error_code: String,
    pub file_ids: Option<Vec<String>>,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}
impl WorkingPost {
    pub fn recurring(&self) -> bool {
        self.fields
            .get("repeat_type")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty() && s != "none")
    }
}
fn fold(s: &str) -> String {
    s.to_lowercase()
        .replace('ё', "е")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn people_score(u: &User, term: &str) -> u8 {
    let q = fold(term.trim_start_matches('@'));
    if q.is_empty() {
        return 5;
    }
    let fields = [
        &u.username,
        &u.email,
        &u.first_name,
        &u.last_name,
        &u.nickname,
        &u.full_name(),
    ]
    .map(|s| fold(s));
    if fields[..2].contains(&q) {
        0
    } else if fields.contains(&q) {
        1
    } else if fields.iter().any(|s| s.starts_with(&q)) {
        2
    } else if fields.iter().any(|s| s.contains(&q)) {
        3
    } else {
        4
    }
}
pub fn swap_layout(term: &str) -> Option<String> {
    let a = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    let b = "йцукенгшщзхъфывапролджэячсмитьбю";
    if term.chars().count() < 3 || term.contains('@') {
        return None;
    }
    let (from, to) = if term.chars().any(|c| c.is_ascii_alphabetic()) {
        (a, b)
    } else {
        (b, a)
    };
    let result: String = term
        .to_lowercase()
        .chars()
        .map(|c| {
            from.chars()
                .position(|v| v == c)
                .and_then(|i| to.chars().nth(i))
                .unwrap_or(c)
        })
        .collect();
    (result != term).then_some(result)
}
#[test]
fn fio23_priority_fallback_alias_and_rules(){
    use crate::directory::{Person,Settings};
    let mut u=User{username:"demo".into(),first_name:"Alexey".into(),last_name:"Petrov".into(),..Default::default()};
    let dir=Person{russian:"Петров Алексей Иванович".into(),..Default::default()};
    let cfg=Settings{format:1,..Default::default()};
    let rules=NameRules::default();
    let policy=(1,true,true);
    assert_eq!(with_name_rules(policy,rules,||u.title()),"Алексей Петров");
    u.local=Some(std::sync::Arc::new(dir.identity(&cfg,&u,"")));
    for (order,expected) in [
        ([0,1,2],"Петров Алексей Иванович"),([0,2,1],"Петров Алексей Иванович"),
        ([1,0,2],"Алексей Петров"),([1,2,0],"Алексей Петров"),
        ([2,1,0],"Alexey Petrov"),([2,0,1],"Alexey Petrov")]{
        let r=NameRules{order,..rules};
        with_name_rules(policy,r,||{
            assert_eq!(u.title(),expected);
            assert!(u.matches_local("петров алексей")&&u.matches_local("@demo")&&u.matches_local("Alexey Pe"));
        })
    }
    assert_eq!(with_name_rules(policy,NameRules{directory:false,..rules},||u.title()),"Алексей Петров");
    assert_eq!(with_name_rules((3,false,false),rules,||u.title()),"demo");
    u.local=Some(std::sync::Arc::new(dir.identity(&cfg,&u,"Личная подпись")));
    assert_eq!(with_name_rules(policy,NameRules{order:[2,0,1],..rules},||u.title()),"Личная подпись");
    with_name_rules((3,false,false),rules,||{
        assert_eq!(u.title(),"demo");
        assert!(!u.matches_local("подпись"));
    });
    assert_eq!(NameRules{order:[1,1,255],..rules}.valid().order,[0,1,2]);
}
#[test]
fn fio23_only_visible_person_names(){
    let mut u=User{username:"bot".into(),is_bot:true,first_name:"Chris".into(),last_name:"Black".into(),..Default::default()};
    let rules=NameRules{force:true,..Default::default()};
    assert_eq!(with_name_rules((1,true,true),rules,||u.title()),"Chris Black");
    u.is_bot=false;
    assert_eq!(with_name_rules((1,true,true),rules,||u.title()),"Крис Блэк");
    assert_eq!(with_name_rules((1,false,true),rules,||u.title()),"Chris Black");
    with_name_rules((3,false,false),rules,||{
        assert_eq!(u.title(),"bot");assert!(!u.matches_local("Chris"));assert!(u.original_spelling().is_none());
    });
}
#[test]
fn local_display_names_never_guess_a_login() {
    let mut u = User {
        username: "i.ivanov".into(),
        ..Default::default()
    };
    display_names(1, true, true);
    assert_eq!(u.title(), "i.ivanov");
    for (a, b, expected) in [
        ("Ivan", "Ivanov", "Иван Иванов"),
        ("Alexey", "Petrov", "Алексей Петров"),
        ("Dmitry", "Smirnov", "Дмитрий Смирнов"),
        ("Юлия", "Чен", "Юлия Чен"),
        ("Chris", "Ivanov", "Chris Ivanov"),
        ("Ivan", "Black", "Ivan Black"),
    ] {
        u.first_name = a.into();
        u.last_name = b.into();
        assert_eq!(u.title(), expected);
        assert_eq!(u.full_name(), format!("{a} {b}"));
    }
    display_names(1, true, false);
    assert_eq!(u.title(), "i.ivanov");
    assert!(u.original_spelling().is_none());
    u.nickname = "Sky".into();
    display_names(2, true, true);
    assert_eq!(u.title(), "Sky");
    display_names(1, false, true);
}

#[derive(Default, Clone, Deserialize)]
#[serde(default)]
pub struct GroupRef {
    pub id: String,
    pub name: Option<String>,
    pub display_name: String,
    pub allow_reference: bool,
    pub member_count: Option<usize>,
}

#[cfg(test)]
mod attachment_order {
    use super::*;
    use serde_json::json;

    fn item(name: &str, time: i64) -> serde_json::Value {
        json!({"id":name,"name":name,"size":1,"create_at":time})
    }

    fn order(input: Vec<serde_json::Value>) -> Vec<String> {
        let data: Metadata = serde_json::from_value(json!({"files":input})).unwrap();
        data.files.unwrap().into_iter().map(|f| f.id).collect()
    }

    #[test]
    fn upload_sequence_survives_server_permutation() {
        for positions in [[1, 2, 0], [0, 2, 1], [2, 1, 0], [0, 1, 2]] {
            let uploads = [item("z.png", 100), item("a.gif", 101), item("b.png", 102)];
            assert_eq!(
                order(positions.map(|i| uploads[i].clone()).into()),
                ["z.png", "a.gif", "b.png"]
            );
        }
    }

    #[test]
    fn same_tick_uses_numeric_file_names_and_preserves_ties() {
        let a = json!({"id":"first","name":"Кадр 2.png","size":1,"create_at":400});
        assert_eq!(
            order(vec![item("Кадр 10.png", 400), a, item("Кадр 2.png", 400)]),
            ["first", "Кадр 2.png", "Кадр 10.png"]
        );
        assert_eq!(
            order(vec![item("z", 3), item("a", 0), item("b", 2)]),
            ["z", "a", "b"]
        );
        for v in [json!({}), json!({"files":null}), json!({"files":[]})] {
            assert!(
                serde_json::from_value::<Metadata>(v)
                    .unwrap()
                    .files
                    .unwrap_or_default()
                    .is_empty()
            );
        }
    }
}
