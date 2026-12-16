use serde::Deserialize;
use std::collections::HashMap;

#[derive(Clone, Deserialize, Default)]
#[serde(default)]
pub struct User {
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
thread_local! { static NAMES: std::cell::Cell<(u8,bool,bool)> = const { std::cell::Cell::new((1,false,true)) }; }
pub fn display_names(mode: u8, transliterate: bool, full: bool) {
    NAMES.set((mode, transliterate, full))
}
fn russian(first: &str, last: &str) -> Option<String> {
    // Deliberately small allow-list. A romanized spelling rarely has a unique inverse.
    let first = match first.trim().to_ascii_lowercase().as_str() {
        "ivan" => "Иван",
        "alexey" | "aleksei" | "aleksey" => "Алексей",
        "dmitry" | "dmitriy" | "dmitrii" => "Дмитрий",
        "andrey" | "andrei" => "Андрей",
        "sergey" | "sergei" => "Сергей",
        "pavel" => "Павел",
        "alexander" | "aleksandr" => "Александр",
        "nikolay" | "nikolai" => "Николай",
        "anna" => "Анна",
        "daria" | "darya" => "Дарья",
        "maria" | "mariya" => "Мария",
        "olga" => "Ольга",
        "elena" => "Елена",
        "ekaterina" => "Екатерина",
        "natalia" | "natalya" => "Наталья",
        "irina" => "Ирина",
        "vera" => "Вера",
        "svetlana" => "Светлана",
        "tatiana" | "tatyana" => "Татьяна",
        _ => return None,
    };
    let lower = last.trim().to_ascii_lowercase();
    let (surname, suffix) = lower
        .strip_suffix('a')
        .map_or((lower.as_str(), ""), |s| (s, "а"));
    let surname = match surname {
        "ivanov" => "Иванов",
        "petrov" => "Петров",
        "smirnov" => "Смирнов",
        "sidorov" => "Сидоров",
        "popov" => "Попов",
        "volkov" => "Волков",
        "orlov" => "Орлов",
        "novikov" => "Новиков",
        "pavlov" => "Павлов",
        "morozov" => "Морозов",
        "sokolov" => "Соколов",
        "kuznetsov" => "Кузнецов",
        "lebedev" => "Лебедев",
        "kozlov" => "Козлов",
        "nikolaev" => "Николаев",
        "frolov" => "Фролов",
        "vasiliev" => "Васильев",
        "egorov" => "Егоров",
        "makarov" => "Макаров",
        "alekseev" => "Алексеев",
        "andreev" => "Андреев",
        "mikhailov" => "Михайлов",
        _ => return None,
    };
    Some(format!("{first} {surname}{suffix}"))
}
impl User {
    pub fn title(&self) -> String {
        let (mode, local, full) = NAMES.get();
        if mode == 2 && !self.nickname.trim().is_empty() {
            return self.nickname.trim().to_owned();
        }
        if mode == 3 || !full {
            return self.username.clone();
        }
        if local && let Some(s) = russian(&self.first_name, &self.last_name) {
            return s;
        }
        self.full_name()
    }
    pub fn matches_local(&self, lower: &str) -> bool {
        let (mode, _, full) = NAMES.get();
        self.username
            .to_lowercase()
            .contains(lower.trim_start_matches('@'))
            || self.title().to_lowercase().contains(lower)
            || (full && mode != 3 && self.full_name().to_lowercase().contains(lower))
    }
    pub fn original_spelling(&self) -> Option<String> {
        let (mode, local, full) = NAMES.get();
        (mode != 3
            && full
            && local
            && self.title() != self.full_name()
            && russian(&self.first_name, &self.last_name).is_some())
        .then(|| self.full_name())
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
#[derive(Deserialize, Default)]
pub struct Membership {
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
    pub user_id: String,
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
    pub files: Option<Vec<FileInfo>>,
}
#[derive(Deserialize, Clone, Default)]
pub struct FileInfo {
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
    pub fn files(&self) -> &[FileInfo] {
        self.metadata
            .as_ref()
            .and_then(|m| m.files.as_deref())
            .unwrap_or_default()
    }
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
