//! Read-only Jira DC REST v2. No issue cache on disk, no remote rich content.
use reqwest::{
    Client,
    header::{AUTHORIZATION, HeaderValue},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};
use zeroize::Zeroize;

const TARGET: &str = "MatterFlow/Jira/v1";
const LIMIT: usize = 20000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Address,
    Policy,
    Token,
    Denied,
    Network,
    Limit(u64),
    Format,
    Size,
    Vault,
    Redirect,
    Missing,
}
type R<T> = Result<T, Fault>;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkMode {
    #[default]
    Both,
    Reporter,
    Users,
    Custom,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub links: LinkMode,
    pub custom_reporter: bool,
    pub custom_users: bool,
    pub enabled: bool,
    pub base: String,
    pub scope: String,
    pub slot: u8,
    pub minutes: u32,
    pub assigned: bool,
    pub comments: bool,
    pub field: String,
    pub projects: BTreeMap<String, String>,
    pub map: BTreeMap<String, String>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            links: LinkMode::Both,
            custom_reporter: true,
            custom_users: true,
            enabled: false,
            base: String::new(),
            scope: String::new(),
            slot: 0,
            minutes: 5,
            assigned: true,
            comments: false,
            field: String::new(),
            projects: Default::default(),
            map: BTreeMap::new(),
        }
    }
}
impl Config {
    pub fn use_users(&self) -> bool {
        self.links != LinkMode::Reporter && (self.links != LinkMode::Custom || self.custom_users)
    }
    pub fn use_reporter(&self) -> bool {
        self.links != LinkMode::Users && (self.links != LinkMode::Custom || self.custom_reporter)
    }
    pub fn login(&self, user: &str) -> String {
        let name = user.trim().to_ascii_lowercase();
        self.map.get(&name).cloned().unwrap_or(name)
    }
    pub fn same(&self, c: &Self) -> bool {
        self.scope == c.scope && self.slot == c.slot && self.base == c.base
    }
    pub fn url(&self, key: &str) -> String {
        format!("{}/browse/{key}", self.base)
    }
}
#[derive(Serialize, Deserialize)]
pub struct Secret {
    base: String,
    scope: String,
    slot: u8,
    pat: String,
}
impl Drop for Secret {
    fn drop(&mut self) {
        self.pat.zeroize()
    }
}
impl Secret {
    pub fn new(c: &Config, pat: String) -> R<Self> {
        let sec = Self {
            base: c.base.clone(),
            scope: c.scope.clone(),
            slot: c.slot,
            pat,
        };
        if sec.pat.is_empty()
            || sec.pat.len() > 1900
            || !sec.pat.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(Fault::Token);
        }
        Ok(sec)
    }
    fn matches(&self, c: &Config) -> bool {
        self.base == c.base && self.scope == c.scope && self.slot == c.slot && !c.scope.is_empty()
    }
    pub fn load(c: &Config) -> R<Self> {
        crate::vault::secrets::read::<Self>(TARGET)
            .map_err(|_| Fault::Vault)?
            .filter(|s| s.matches(c))
            .ok_or(Fault::Vault)
    }
    pub fn save(&self) -> R<()> {
        crate::vault::secrets::write(TARGET, self).map_err(|_| Fault::Vault)
    }
    pub fn erase() -> R<()> {
        crate::vault::secrets::clear(TARGET).map_err(|_| Fault::Vault)
    }
}
pub fn base(raw: &str) -> R<String> {
    let b = crate::api::normalize(raw).map_err(|_| Fault::Address)?;
    if !(b.starts_with("https://") || cfg!(test) && b.starts_with("http://127.0.0.1:"))
        || b.len() > 500
    {
        return Err(Fault::Address);
    }
    if !crate::policy::Policy::read().allows(&b) {
        return Err(Fault::Policy);
    }
    Ok(b)
}
pub fn token_url(raw: &str) -> R<String> {
    Ok(format!(
        "{}/secure/ViewProfile.jspa?selectedTab=com.atlassian.pats.pats-plugin:jira-user-personal-access-tokens",
        base(raw)?
    ))
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_owned()
}
pub fn login_ok(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'@' | b'+'))
}
pub fn issue_key(s: &str) -> bool {
    s.len() <= 100
        && s.rsplit_once('-').is_some_and(|(p, n)| {
            !p.is_empty()
                && !n.is_empty()
                && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                && n.bytes().all(|c| c.is_ascii_digit())
        })
}
fn custom(s: &str) -> bool {
    s.strip_prefix("customfield_")
        .is_some_and(|n| !n.is_empty() && n.len() < 18 && n.bytes().all(|x| x.is_ascii_digit()))
}
#[derive(Default, Clone)]
pub struct Person {
    pub login: String,
    pub display: String,
}
// Only explicit account logins are eligible. Never infer them from
// displayName, email, an opaque accountId or the Jira user key.
fn user_login(v: &Value) -> String {
    let name = text(&v["name"]);
    if name.is_empty() { text(&v["username"]) } else { name }
}
fn empty_picker(v: &Value) -> bool {
    v.is_null() || v.as_array().is_some_and(Vec::is_empty)
}
impl Person {
    fn read(v: &Value) -> Self {
        Self {
            login: user_login(v),
            display: text(&v["displayName"]),
        }
    }
    pub fn label(&self) -> String {
        match (self.login.is_empty(), self.display.is_empty()) {
            (true, true) => "—".into(),
            (false, false) => format!("{} · {}", self.display, self.login),
            (true, false) => self.display.clone(),
            _ => self.login.clone(),
        }
    }
}
#[derive(Default, Clone)]
pub struct Field {
    pub id: String,
    pub name: String,
    pub kind: String,
}
impl Field {
    pub fn picker(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "user" | "array<user>" | "?" | "array<?>"
        )
    }
}
fn fields(v: &Value) -> R<Vec<Field>> {
    let mut out: Vec<_> = v
        .as_array()
        .ok_or(Fault::Format)?
        .iter()
        .filter(|f| custom(&text(&f["id"])))
        .map(|f| {
            let s = &f["schema"];
            let kind = match s["type"].as_str() {
                _ if s["custom"] == "com.atlassian.jira.plugin.system.customfieldtypes:multiuserpicker" => "array<user>".into(),
                _ if s["custom"] == "com.atlassian.jira.plugin.system.customfieldtypes:userpicker" => "user".into(),
                Some("array") => format!("array<{}>", s["items"].as_str().unwrap_or("?")),
                Some(t) => t.into(),
                None => "?".into(),
            };
            Field {
                id: text(&f["id"]),
                name: text(&f["name"]),
                kind,
            }
        })
        .collect();
    out.sort_by_key(|a| (!a.picker(), a.name.to_lowercase()));
    Ok(out)
}
pub fn field_id(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let id = if raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("customfield_{raw}")
    } else {
        raw.to_owned()
    };
    custom(&id).then_some(id)
}
pub fn project(key: &str) -> &str {
    key.rsplit_once('-').map_or(key, |v| v.0)
}
fn candidates(fs: &[Field]) -> impl Iterator<Item = &Field> {
    fs.iter()
        .filter(|f| f.picker() && f.name.trim().eq_ignore_ascii_case("User"))
}
pub fn chosen<'a>(cfg: &'a Config, fs: &'a [Field]) -> Option<&'a str> {
    if !cfg.field.is_empty() {
        return custom(&cfg.field).then_some(cfg.field.as_str());
    }
    let mut it = candidates(fs);
    let id = it.next()?;
    it.next().is_none().then_some(id.id.as_str())
}
fn requested(c: &Config, fs: &[Field]) -> R<Vec<String>> {
    if !c.use_users() {
        return Ok(vec![]);
    }
    let mut ids = Vec::new();
    if c.field.is_empty() {
        ids.extend(candidates(fs).map(|f| f.id.clone()))
    }
    for field in std::iter::once(&c.field).chain(c.projects.values()) {
        if field.is_empty() || field == "-" {
            continue;
        }
        if !custom(field) {
            return Err(Fault::Format);
        }
        ids.push(field.clone())
    }
    ids.sort();
    ids.dedup();
    if ids.len() > 48 {
        return Err(Fault::Size);
    }
    Ok(ids)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Match {
    #[default]
    Off,
    Missing,
    Ambiguous,
    Empty,
    Invalid,
    Found,
}
fn resolve<'a>(key: &str, f: &Value, c: &'a Config, fs: &'a [Field]) -> (Option<&'a str>, Match) {
    if !c.use_users() {
        return (None, Match::Off);
    }
    let field = c.projects.get(project(key)).unwrap_or(&c.field);
    if field == "-" {
        return (None, Match::Off);
    }
    let id = if field.is_empty() {
        // Project contexts may return null for all other "User" fields.
        let mut present = candidates(fs).filter(|x| f.get(&x.id).is_some()).peekable();
        if present.peek().is_none() {
            return (None, Match::Missing);
        }
        let mut filled = present.filter(|x| !empty_picker(&f[&x.id]));
        let Some(id) = filled.next() else {
            return (chosen(c, fs), Match::Empty);
        };
        if filled.next().is_some() {
            return (None, Match::Ambiguous);
        }
        id.id.as_str()
    } else {
        field.as_str()
    };
    let Some(val) = f.get(id) else {
        return (None, Match::Missing);
    };
    if val.is_null() || val.as_array().is_some_and(Vec::is_empty) {
        return (Some(id), Match::Empty);
    }
    let typed = fs.iter().find(|x| x.id == id);
    if typed.is_some_and(|x| !x.picker()) {
        return (None, Match::Invalid);
    }
    let user = |u: &Value| {
        login_ok(&user_login(u))
            && (typed.is_some_and(|x| x.kind == "user" || x.kind == "array<user>")
                || u["displayName"].is_string()
                || u["self"].as_str().is_some_and(|s| s.contains("/user?")))
    };
    if val
        .as_array()
        .map_or_else(|| user(val), |v| v.iter().all(user))
    {
        (Some(id), Match::Found)
    } else if typed.is_some_and(|x| x.kind == "array<user>" || x.kind == "user")
        && val.as_array().is_some_and(|v| v.iter().any(user))
    {
        (Some(id), Match::Invalid)
    } else {
        (None, Match::Invalid)
    }
}
pub fn date(s: &str) -> String {
    s.parse::<jiff::Timestamp>()
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%d.%m.%Y %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| s.chars().take(16).collect::<String>().replace('T', " "))
}
fn stamp(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>()
        .map_or(0, |t| t.as_millisecond())
}
#[derive(Default)]
pub struct Issue {
    pub key: String,
    pub category: String,
    pub selection: Match,
    pub selected: String,
    // In automatic mode an omitted project picker is not an explicit clear.
    pub returned_pickers: Vec<String>,
    pub summary: String,
    pub state: String,
    pub done: bool,
    pub priority: String,
    pub priority_tone: String,
    pub rank: u64,
    pub author: Person,
    pub reporter_present:bool,
    pub users: Vec<Person>,
    pub created: String,
    pub updated: String,
    pub when: i64,
    pub born: i64,
    pub search: String,
}
impl Issue {
    fn parse(v: &Value, cf: Option<&str>) -> R<Self> {
        let key = text(&v["key"]);
        let f = &v["fields"];
        if !issue_key(&key) || !f.is_object() {
            return Err(Fault::Format);
        }
        let mut users = Vec::new();
        if let Some(id) = cf {
            let u = &f[id];
            for x in u
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(u))
            {
                if x.is_object() {
                    users.push(Person::read(x))
                }
            }
        }
        let author = Person::read(&f["reporter"]);
        let state = text(&f["status"]["name"]);
        let cat = &f["status"]["statusCategory"];
        let done = match cat["key"].as_str() {
            Some("done") => true,
            Some("new" | "indeterminate") => false,
            _ => cat["id"] == 3 || !f["resolution"].is_null(),
        };
        let summary = text(&f["summary"]);
        let priority = text(&f["priority"]["name"]);
        let created = text(&f["created"]);
        let updated = text(&f["updated"]);
        let people = std::iter::once(&author)
            .chain(&users)
            .map(Person::label)
            .collect::<Vec<_>>()
            .join(" ");
        let search = format!("{key} {summary} {state} {priority} {people}").to_lowercase();
        Ok(Self {
            key,
            category: text(&cat["key"]),
            selection: Match::Off,
            selected: String::new(),
            returned_pickers: Vec::new(),
            summary,
            state,
            done,
            priority,
            priority_tone: match text(&f["priority"]["iconUrl"])
                .rsplit('/')
                .next()
                .unwrap_or("")
                .split('.')
                .next()
                .unwrap_or("")
            {
                "highest" | "blocker" | "critical" => "red",
                "high" | "major" | "medium" => "orange",
                "low" | "lowest" | "minor" => "green",
                _ => "blue",
            }
            .into(),
            rank: text(&f["priority"]["id"]).parse().unwrap_or(u64::MAX),
            author,
            reporter_present: f
                .get("reporter")
                .is_some_and(|v| v.is_null() || login_ok(&user_login(v))),
            users,
            when: stamp(&updated),
            born: stamp(&created),
            created: date(&created),
            updated: date(&updated),
            search,
        })
    }
}
#[derive(Default)]
pub struct Board {
    pub items: Vec<Issue>,
    pub index: HashMap<String, Vec<usize>>,
    pub fields: Vec<Field>,
    pub who: Person,
    pub field_unavailable: bool,
    pub comments_limited: bool,
}
impl Board {
    pub fn complete_after(&self, previous: &Self) -> bool {
        if previous.items.is_empty() {
            return true;
        }
        let old = previous
            .items
            .iter()
            .map(|r| (&r.key, r))
            .collect::<HashMap<_, _>>();
        self.items.iter().all(|r| {
            let Some(p) = old.get(&r.key) else {
                return true;
            };
            if !r.done
                && !p.selected.is_empty()
                && (p.selection == Match::Found || p.users.iter().any(|u| login_ok(&u.login)))
                && matches!(r.selection, Match::Empty | Match::Found)
                && p.selected != r.selected
                && !r.returned_pickers.contains(&p.selected)
            {
                return false;
            }
            (r.done
                || ((!p.reporter_present || r.reporter_present)
                    && !(matches!(
                        r.selection,
                        Match::Invalid | Match::Missing | Match::Ambiguous
                    ) && (p.selection == Match::Found
                        || p.users.iter().any(|old| {
                            login_ok(&old.login)
                                && !r
                                    .users
                                    .iter()
                                    .any(|u| u.login.eq_ignore_ascii_case(&old.login))
                        })))))
                && (p.state.is_empty() || !r.state.is_empty())
                && (p.summary.is_empty() || !r.summary.is_empty())
        })
    }
    pub fn reindex(&mut self, cfg: &Config) {
        self.index.clear();
        for (i, t) in self.items.iter().enumerate().filter(|(_, t)| !t.done) {
            for p in std::iter::once(&t.author)
                .filter(|_| cfg.use_reporter())
                .chain(t.users.iter().filter(|_| cfg.use_users()))
                .filter(|p| login_ok(&p.login))
            {
                let rows = self.index.entry(cfg.login(&p.login)).or_default();
                if rows.last() != Some(&i) {
                    rows.push(i)
                }
            }
        }
    }
    pub fn snapshot(&self) -> HashMap<String, i64> {
        self.items.iter().map(|t| (t.key.clone(), t.when)).collect()
    }
}
pub struct Note {
    pub id: String,
    pub unsupported: bool,
    pub internal: bool,
    pub system: bool,
    pub user: Person,
    pub body: String,
    pub date: String,
    pub time: i64,
}
#[derive(Default)]
pub struct Detail {
    pub assignee:Person,
    pub files: Vec<Attachment>,
    pub extra: Vec<(String, String)>,
    pub partial: bool,
    pub body: String,
    pub notes: Vec<Note>,
    pub denied: bool,
    pub more: bool,
}
#[derive(Clone, Default)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub url: String,
    pub small: Option<String>,
    pub image: bool,
}
fn safe_file(root: &str, link: &str, id: &str, thumb: bool) -> bool {
    if id.is_empty()
        || !id.bytes().all(|b| b.is_ascii_digit())
        || link.contains(['\\', '?', '#'])
        || link.chars().any(|c| c.is_control())
    {
        return false;
    }
    let Ok(u) = url::Url::parse(link) else {
        return false;
    };
    let kind = if thumb { "thumbnail" } else { "attachment" };
    let prefix = format!("{root}/secure/{kind}/{id}/");
    let Some(tail) = u.as_str().strip_prefix(&prefix) else {
        return false;
    };
    !tail.is_empty()
        && !tail.contains('/')
        && !["%2f", "%5c", "%00"]
            .iter()
            .any(|s| tail.to_ascii_lowercase().contains(s))
}
fn thumbnail(buf: Vec<u8>) -> R<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(buf))
        .with_guessed_format()
        .map_err(|_| Fault::Format)?;
    if !matches!(
        reader.format(),
        Some(
            image::ImageFormat::Png
                | image::ImageFormat::Jpeg
                | image::ImageFormat::WebP
                | image::ImageFormat::Gif
        )
    ) {
        return Err(Fault::Format);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let im = reader.decode().map_err(|_| Fault::Format)?;
    Ok(if im.width() > 840 || im.height() > 560 {
        im.thumbnail(840, 560)
    } else {
        im
    }
    .to_rgba8())
}
fn flat(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(_) | Value::Number(_) => Some(v.to_string()),
        Value::Array(a) => a
            .iter()
            .map(flat)
            .collect::<Option<Vec<_>>>()
            .map(|ss| ss.join(", ")),
        Value::Object(_) => ["displayName", "value", "name", "key"]
            .iter()
            .find_map(|k| v[*k].as_str().map(str::to_owned)),
        _ => None,
    }
}
impl Detail {
    fn parse(payload: &Value, root: &str) -> R<Self> {
        let f = payload["fields"].as_object().ok_or(Fault::Format)?;
        let mut d = Self::default();
        d.assignee=Person::read(&payload["fields"]["assignee"]);
        let desc = f.get("description");
        d.partial = desc.is_none_or(|v| !v.is_null() && !v.is_string())
            || !f.get("attachment").is_some_and(Value::is_array);
        if let Some(v) = desc {
            d.body = text(v)
        }
        for (k, v) in f {
            if !custom(k) || v.is_null() || v.as_array().is_some_and(Vec::is_empty) {
                continue;
            }
            let label = payload["names"][k].as_str().unwrap_or(k);
            if let Some(val) = flat(v) {
                if !val.is_empty() {
                    d.extra.push((label.to_owned(), val))
                }
            } else {
                d.partial = true
            }
        }
        for file in f
            .get("attachment")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = text(&file["id"]);
            let url = text(&file["content"]);
            let small = text(&file["thumbnail"]);
            let allow = safe_file(root, &url, &id, false);
            if !allow {
                d.partial = true;
            }
            let thumb = safe_file(root, &small, &id, true).then_some(small);
            let name = text(&file["filename"]);
            d.files.push(Attachment {
                id,
                name,
                size: file["size"].as_u64().unwrap_or(0),
                url: if allow { url } else { String::new() },
                small: thumb,
                image: matches!(
                    text(&file["mimeType"]).as_str(),
                    "image/png" | "image/jpeg" | "image/webp" | "image/gif"
                ),
            });
        }
        Ok(d)
    }
}
pub struct ClientV2 {
    http: crate::api::trust::Pool,
    auth: HeaderValue,
    root: String,
}
impl ClientV2 {
    pub fn new(cfg: &Config, sec: &Secret) -> R<Self> {
        if !sec.matches(cfg) || base(&cfg.base)? != cfg.base {
            return Err(Fault::Address);
        }
        let mut raw = zeroize::Zeroizing::new(String::from("Bearer "));
        raw.push_str(&sec.pat);
        let mut auth = HeaderValue::from_str(&raw).map_err(|_| Fault::Token)?;
        auth.set_sensitive(true);
        let http = crate::api::trust::Pool::system(|| Client::builder()
            .https_only(!cfg!(test))
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(20)))
            .map_err(|_| Fault::Network)?;
        Ok(Self {
            http,
            auth,
            root: cfg.base.clone(),
        })
    }
    async fn get(&self, route: &str, q: &[(&str, &str)]) -> R<Value> {
        if !crate::policy::Policy::read().allows(&self.root) {
            return Err(Fault::Policy);
        }
        let mut r = self
            .http.current().map_err(|_| Fault::Network)?.0
            .get(format!("{}/rest/api/2/{route}", self.root))
            .query(q)
            .header(AUTHORIZATION, self.auth.clone())
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| Fault::Network)?;
        match r.status().as_u16() {
            200 => (),
            301..=399 => return Err(Fault::Redirect),
            401 => return Err(Fault::Token),
            403 => return Err(Fault::Denied),
            400 | 404 => return Err(Fault::Missing),
            429 => {
                return Err(Fault::Limit(
                    r.headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok()?.parse().ok())
                        .unwrap_or(120)
                        .clamp(1, 86400),
                ));
            }
            500..=599 => return Err(Fault::Network),
            _ => return Err(Fault::Format),
        }
        let mut buf = Vec::new();
        while let Some(bytes) = r.chunk().await.map_err(|_| Fault::Network)? {
            if buf.len() + bytes.len() > 8388608 {
                return Err(Fault::Size);
            }
            buf.extend_from_slice(&bytes)
        }
        serde_json::from_slice(&buf).map_err(|_| Fault::Format)
    }
    pub async fn probe(&self) -> R<(Person, Vec<Field>, bool)> {
        let who = Person::read(&self.get("myself", &[]).await?);
        if who.login.is_empty() {
            return Err(Fault::Format);
        }
        match self.get("field", &[]).await {
            Ok(list) => Ok((who, fields(&list)?, false)),
            Err(Fault::Denied | Fault::Missing) => Ok((who, vec![], true)),
            Err(e) => Err(e),
        }
    }
    pub async fn check(&self) -> R<(Person, Vec<Field>, bool)> {
        let identity = self.probe().await?;
        let results = self
            .get(
                "search",
                &[
                    ("jql", "assignee = currentUser()"),
                    ("fields", "summary"),
                    ("maxResults", "1"),
                ],
            )
            .await?;
        if !results["issues"].is_array() || !results["total"].is_u64() {
            return Err(Fault::Format);
        }
        Ok(identity)
    }
    pub async fn validate_connection(&self,cfg:&Config)->R<()> {
        let (_,fields,_) = self.check().await?;
        requested(cfg,&fields)?;
        Ok(())
    }
    pub async fn verify(&self, cfg: &Config) -> R<(Person, Vec<Field>, [usize; 9])> {
        let (who, fs, _) = self.probe().await?;
        let ids = requested(cfg, &fs)?;
        let mut names = String::from("summary,status,resolution,reporter");
        for id in ids {
            names.push(',');
            names.push_str(&id)
        }
        let result = self
            .get(
                "search",
                &[
                    ("jql", "assignee = currentUser() ORDER BY updated DESC"),
                    ("fields", &names),
                    ("maxResults", "50"),
                ],
            )
            .await?;
        let mut counts = [0usize; 9];
        let mut sample = Board::default();
        for row in result["issues"].as_array().ok_or(Fault::Format)? {
            let (id, state) = resolve(&text(&row["key"]), &row["fields"], cfg, &fs);
            let mut item = Issue::parse(row, id)?;
            item.selection = state;
            sample.items.push(item);
            counts[state as usize] += 1;
        }
        sample.reindex(cfg);
        counts[6] = sample
            .index
            .values()
            .flatten()
            .collect::<HashSet<_>>()
            .len();
        counts[7] = sample.index.len();
        counts[8] = sample.items.len();
        Ok((who, fs, counts))
    }
    async fn list(&self, cfg: &Config, fs: &[Field], include: bool) -> R<Vec<Issue>> {
        let mut out = vec![];
        let mut keys = HashSet::new();
        let mut offset = 0;
        let mut names = "summary,status,priority,reporter,created,updated,resolution".to_owned();
        let ids = if include { requested(cfg, fs)? } else { vec![] };
        for id in &ids {
            names.push(',');
            names.push_str(id)
        }
        let mut size = 0usize;
        let mut expected=None;
        loop {
            let page = self
                .get(
                    "search",
                    &[
                        ("jql", "assignee = currentUser() ORDER BY key ASC"),
                        ("startAt", &offset.to_string()),
                        ("maxResults", "100"),
                        ("fields", &names),
                    ],
                )
                .await?;
            let rows = page["issues"].as_array().ok_or(Fault::Format)?;
            let total = page["total"].as_u64().ok_or(Fault::Format)? as usize;
            if expected.replace(total).is_some_and(|n| n != total)
                || offset + rows.len() > total
                || page
                    .get("isLast")
                    .is_some_and(|last| last.as_bool() != Some(offset + rows.len() == total))
                || page["warningMessages"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
            {
                return Err(Fault::Format);
            }
            if total > LIMIT || offset + rows.len() > LIMIT {
                return Err(Fault::Size);
            }
            if page["startAt"].as_u64() != Some(offset as u64) || rows.is_empty() && offset < total
            {
                return Err(Fault::Format);
            }
            for row in rows {
                let (cf, selection) =
                    resolve(row["key"].as_str().unwrap_or(""), &row["fields"], cfg, fs);
                let mut item = Issue::parse(row, cf)?;
                item.selection = selection;
                item.selected = cf.unwrap_or_default().into();
                if matches!(selection, Match::Empty | Match::Found) {
                    item.returned_pickers = ids
                        .iter()
                        .filter(|id| row["fields"].get(id.as_str()).is_some())
                        .cloned()
                        .collect();
                }
                if !keys.insert(item.key.clone()) {
                    return Err(Fault::Format);
                }
                size += item.search.len() + item.users.len() * 128;
                if size > 24 * 1024 * 1024 {
                    return Err(Fault::Size);
                }
                out.push(item)
            }
            offset += rows.len();
            if offset >= total {
                break;
            }
        }
        out.sort_by_key(|i| std::cmp::Reverse(i.when));
        Ok(out)
    }
    async fn notes(
        &self,
        key: &str,
        start: usize,
        count: usize,
        newest: bool,
    ) -> R<(Vec<Note>, bool, bool)> {
        let data = self
            .get(
                &format!("issue/{key}/comment"),
                &[
                    ("startAt", &start.to_string()),
                    ("maxResults", &count.to_string()),
                    ("orderBy", if newest { "-created" } else { "+created" }),
                ],
            )
            .await?;
        let list = data["comments"].as_array().ok_or(Fault::Format)?;
        if data["startAt"].as_u64().is_some_and(|x| x != start as u64) {
            return Err(Fault::Format);
        }
        let total = data["total"].as_u64().ok_or(Fault::Format)?;
        if list.is_empty() && total > start as u64
            || start > 0
                && data["startAt"].as_u64().is_none()
                && list.iter().any(|n| n["id"].is_string())
        {
            return Err(Fault::Format);
        }
        let more = total > (start + list.len()) as u64;
        let mut unique = HashSet::new();
        let notes: Vec<_> = list
            .iter()
            .filter(|c| {
                let id = text(&c["id"]);
                id.is_empty() || unique.insert(id)
            })
            .map(|c| {
                let created = text(&c["created"]);
                Note {
                    id: text(&c["id"]),
                    unsupported: !c["body"].is_string(),
                    internal: !c["visibility"].is_null() || c["jsdPublic"] == false,
                    system: c["author"].is_null() || c["author"]["accountType"] == "app",
                    user: Person::read(&c["author"]),
                    body: text(&c["body"]),
                    date: date(&created),
                    time: stamp(&created),
                }
            })
            .collect();
        let partial = notes.len() != list.len() || (start + list.len()) as u64 > total;
        Ok((notes, more && !partial, partial))
    }
    pub async fn detail(&self, key: &str, start: usize) -> R<Detail> {
        if !issue_key(key) {
            return Err(Fault::Address);
        }
        let mut detail = Detail::default();
        if start == 0 {
            let payload = self
                .get(
                    &format!("issue/{key}"),
                    &[("fields", "*all"), ("expand", "names,schema")],
                )
                .await?;
            detail = Detail::parse(&payload, &self.root)?;
        }
        match self.notes(key, start, 25, false).await {
            Ok((notes, more, partial)) => {
                detail.partial |= partial;
                detail.notes = notes;
                detail.more = more;
            }
            Err(Fault::Denied | Fault::Missing) => detail.denied = true,
            Err(Fault::Format | Fault::Size) if start == 0 => detail.partial = true,
            Err(e) => return Err(e),
        }
        Ok(detail)
    }
    pub async fn original(&self,file:&Attachment)->R<Vec<u8>>{self.picture_bytes(file,false).await}
    async fn picture_bytes(&self,file:&Attachment,thumb:bool)->R<Vec<u8>>{
        let small=thumb && file.small.is_some();
        let src=if small {file.small.as_ref().unwrap()}else{&file.url};
        let limit=if thumb{10<<20}else{48<<20};
        if !file.image
            || !safe_file(&self.root, src, &file.id, small)
            || !crate::policy::Policy::read().allows(&self.root)
        {
            return Err(Fault::Address);
        }
        let mut r = self
            .http.current().map_err(|_| Fault::Network)?.0
            .get(src)
            .header(AUTHORIZATION, self.auth.clone())
            .send()
            .await
            .map_err(|_| Fault::Network)?;
        match r.status().as_u16() {
            200 => (),
            401 => return Err(Fault::Token),
            429 => return Err(Fault::Limit(120)),
            300..=399 => return Err(Fault::Redirect),
            _ => return Err(Fault::Denied),
        }
        let mut buf = vec![];
        while let Some(bytes) = r.chunk().await.map_err(|_| Fault::Network)? {
            if buf.len() + bytes.len() > limit {
                return Err(Fault::Size);
            }
            buf.extend_from_slice(&bytes)
        }
        if buf.is_empty() || (!thumb && file.size>0 && buf.len() as u64!=file.size){return Err(Fault::Format)}
        Ok(buf)
    }
    pub async fn preview(&self,file:&Attachment)->R<image::RgbaImage>{
        let buf=self.picture_bytes(file,true).await?;
        tokio::task::spawn_blocking(move || thumbnail(buf).map(|p|image::DynamicImage::ImageRgba8(p).thumbnail(300,220).into_rgba8()))
            .await
            .map_err(|_| Fault::Format)?
    }
    pub async fn sync(
        &self,
        cfg: &Config,
        prev: Option<HashMap<String, i64>>,
    ) -> R<(Board, Vec<String>, Vec<String>)> {
        let (who, fields, _) = self.probe().await?;
        let items = match self.list(cfg, &fields, true).await {
            Err(e @ (Fault::Missing | Fault::Denied)) if !requested(cfg, &fields)?.is_empty() => {
                if prev.is_some() {
                    return Err(e);
                }
                self.list(cfg, &fields, false).await?
            }
            r => r?,
        };
        let field_unavailable = items.iter().any(|i| {
            matches!(
                i.selection,
                Match::Missing | Match::Ambiguous | Match::Invalid
            )
        });
        let mut board = Board {
            items,
            who,
            fields,
            field_unavailable,
            ..Default::default()
        };
        board.reindex(cfg);
        let (mut new, mut comments) = (vec![], vec![]);
        if let Some(prev) = prev {
            let mut checked = 0;
            for item in &board.items {
                let Some(&then) = prev.get(&item.key) else {
                    if cfg.assigned && !item.done {
                        new.push(item.key.clone())
                    }
                    continue;
                };
                if cfg.comments && then > 0 && item.when > then {
                    if checked >= 20 {
                        board.comments_limited = true;
                        continue;
                    }
                    checked += 1;
                    match self.notes(&item.key, 0, 5, true).await {
                        Ok((notes, _, partial)) => {
                            board.comments_limited |= partial;
                            if notes.iter().any(|n| {
                                n.time > then
                                    && n.time <= item.when
                                    && !n.user.login.eq_ignore_ascii_case(&board.who.login)
                            }) {
                                comments.push(item.key.clone())
                            }
                        }
                        Err(Fault::Denied | Fault::Missing | Fault::Format) => {
                            board.comments_limited = true
                        }
                        Err(Fault::Network | Fault::Size) => {
                            board.comments_limited = true;
                            checked = 20;
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
        }
        Ok((board, new, comments))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    fn config() -> Config {
        Config {
            base: "https://jira.example.org".into(),
            scope: "synthetic".into(),
            enabled: true,
            comments: true,
            ..Default::default()
        }
    }
    fn secret(c: &Config) -> Secret {
        Secret::new(c, "synthetic-only".into()).unwrap()
    }
    fn field() -> Value {
        json!([{"id":"customfield_42","name":"User","schema":{"type":"array","items":"user"}}])
    }
    fn row(k: &str, cat: &str, when: &str) -> Value {
        json!({"key":k,"fields":{"summary":"Test","updated":when,"reporter":{"name":"Alice","displayName":"A"},"status":{"name":"Custom","statusCategory":{"key":cat}},"customfield_42":[{"name":"bob"},{"name":"alice"},{"name":"Clara"},{"displayName":"not_a_login"}]}})
    }
    #[tokio::test]
    async fn ambiguous_empty_picker_requires_original_key() {
        let mut fs = field();
        fs.as_array_mut()
            .unwrap()
            .push(json!({"id":"customfield_43","name":"User","schema":{"type":"user"}}));
        let fields = fields(&fs).unwrap();
        let mut orig = row("QA-2", "new", T1);
        orig["fields"]["customfield_43"] = Value::Null;
        let mut missing = orig.clone();
        missing["fields"]
            .as_object_mut()
            .unwrap()
            .remove("customfield_42");
        let mut clear = orig.clone();
        clear["fields"]["customfield_42"] = Value::Null;
        let steps = [orig, missing, clear]
            .into_iter()
            .map(|issue| {
                (
                    "search?",
                    200,
                    json!({"startAt":0,"total":1,"issues":[issue]}),
                )
            })
            .collect();
        let (cfg, client, job) = fixture(steps).await;
        let mut prev = Board::default();
        prev.items = client.list(&cfg, &fields, true).await.unwrap();
        assert_eq!(prev.items[0].selected, "customfield_42");
        assert!(!prev.items[0].users.is_empty());
        let mut next = Board::default();
        next.items = client.list(&cfg, &fields, true).await.unwrap();
        assert!(!next.complete_after(&prev));
        next.items = client.list(&cfg, &fields, true).await.unwrap();
        assert!(next.complete_after(&prev));
        assert!(next.items[0].users.is_empty());
        job.await.unwrap();
    }
    #[tokio::test]
    async fn repeated_comment_id_warns_and_stops_paging() {
        let (_, client, job) = fixture(vec![
            ("issue/QA-1?",200,json!({"fields":{"description":"Demo","attachment":[]}})),
            ("comment?",200,json!({"startAt":0,"total":4,"comments":[{"id":"11","body":"one"},{"id":"11","body":"one"},{"id":"12","body":"two"}]}))
        ]).await;
        let d = client.detail("QA-1", 0).await.unwrap();
        assert!(d.partial && !d.more);
        assert_eq!(d.notes.len(), 2);
        job.await.unwrap();
    }
    #[tokio::test]
    async fn project_picker_verification() {
        let catalog = json!([
            {"id":"customfield_10","name":"User","schema":{"type":"user"}},
            {"id":"customfield_11","name":"User","schema":{"type":"array","items":"user"}},
            {"id":"customfield_12","name":"User","schema":{"type":"string"}}
        ]);
        let both = json!({"customfield_10":{"name":"first"},"customfield_11":[{"name":"second"},{"name":"third"}]});
        let (mut c,client,job)=fixture(vec![
            ("myself",200,json!({"name":"tester"})),("field",200,catalog),
            ("search?",200,json!({"issues":[{"key":"QA-10","fields":both},{"key":"DEMO-2","fields":both},{"key":"ABC-1","fields":{"customfield_10":null}}]}))
        ]).await;
        c.projects.insert("QA".into(), "customfield_11".into());
        let (_, fs, stats) = client.verify(&c).await.unwrap();
        job.await.unwrap();
        assert_eq!(
            requested(&c, &fs).unwrap(),
            ["customfield_10", "customfield_11"]
        );
        for k in [Match::Found, Match::Empty, Match::Ambiguous] {
            assert_eq!(stats[k as usize], 1);
        }
        assert_eq!(resolve("QA-1", &both, &c, &fs).0, Some("customfield_11"));
        c.field = "customfield_999".into();
        assert_eq!(
            resolve(
                "ABC-1",
                &json!({"customfield_999":{"name":"a","displayName":"A"}}),
                &c,
                &fs
            )
            .1,
            Match::Found
        );
        assert_eq!(
            resolve("ABC-1", &json!({"customfield_999":"test"}), &c, &fs).1,
            Match::Invalid
        );
        c.field = "customfield_1,description".into();
        assert!(requested(&c, &fs).is_err());
    }
    #[tokio::test]
    async fn comments_preserve_restricted_and_unrenderable() {
        let (_,client,job)=fixture(vec![
            ("issue/QA-1?",200,json!({"fields":{"description":"Demo","attachment":[]}})),
            ("comment?",200,json!({"startAt":0,"total":2,"comments":[{"id":"11","body":"Headline".repeat(250),"author":{"accountType":"app"}}]})),
            ("startAt=1",200,json!({"startAt":1,"total":2,"comments":[{"id":"12","body":{"type":"doc"},"jsdPublic":false}]}))
        ]).await;
        let first = client.detail("QA-1", 0).await.unwrap();
        assert!(first.more && first.notes[0].system && first.notes[0].body.len() == 2000);
        let last = client.detail("QA-1", 1).await.unwrap();
        assert!(!last.more && last.notes[0].internal && last.notes[0].unsupported);
        job.await.unwrap();
    }
    #[test]
    fn bounded_attachments_and_missing_data() {
        let root = "https://jira.example.org/context";
        let url = format!("{root}/secure/attachment/12/test.png");
        let thumb = format!("{root}/secure/thumbnail/12/test.png");
        assert!(safe_file(root, &url, "12", false) && safe_file(root, &thumb, "12", true));
        for unsafe_url in [
            url.replace(".org", ".org.invalid"),
            url.replace("test", "%2fother"),
            format!("{url}?redirect"),
            url.replace("12/", "13/"),
            url.replace("https:", "http:"),
        ] {
            assert!(!safe_file(root, &unsafe_url, "12", false));
        }
        let d=Detail::parse(&json!({"fields":{"description":"*ok*","attachment":[{"id":"12","filename":"test.png","mimeType":"image/png","content":url,"thumbnail":thumb}],"customfield_12":{"value":"Example"}},"names":{"customfield_12":"Label"}}),root).unwrap();
        assert!(!d.partial && d.files[0].image && d.files[0].small.is_some());
        assert_eq!(d.extra[0].1, "Example");
        assert!(
            Detail::parse(&json!({"fields":{"description":{"type":"doc"}}}), root)
                .unwrap()
                .partial
        );
        assert!(thumbnail(vec![0; 100]).is_err());
    }
    const T1: &str = "2026-03-08T11:22:35.000+0300";
    const T2: &str = "2026-03-08T11:25:35.000+0300";
    type Step = (&'static str, u16, Value);
    async fn fixture(steps: Vec<Step>) -> (Config, ClientV2, tokio::task::JoinHandle<()>) {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let c = Config {
            base: format!("http://{}/jira", socket.local_addr().unwrap()),
            ..config()
        };
        let client = ClientV2::new(&c, &secret(&c)).unwrap();
        let job = tokio::spawn(async move {
            for (path, status, body) in steps {
                let (mut stream, _) = tokio::time::timeout(Duration::from_secs(5), socket.accept())
                    .await
                    .unwrap()
                    .unwrap();
                let mut head = vec![];
                loop {
                    let mut buf = [0; 512];
                    let n = stream.read(&mut buf).await.unwrap();
                    assert!(n > 0);
                    head.extend_from_slice(&buf[..n]);
                    if head.windows(4).any(|s| s == b"\r\n\r\n") {
                        break;
                    }
                }
                let req = String::from_utf8(head).unwrap();
                assert!(
                    req.starts_with("GET /jira/rest/api/2/")
                        && req.lines().next().unwrap().contains(path)
                );
                assert!(
                    req.to_lowercase()
                        .contains("authorization: bearer synthetic-only")
                );
                if req.contains("/search?") {
                    assert!(req.contains("assignee+%3D+currentUser%28%29"))
                }
                let data = body.to_string();
                stream.write_all(format!("HTTP/1.1 {status} test\r\nConnection: close\r\nContent-Type: application/json\r\nRetry-After: 65\r\nLocation: http://127.0.0.1:1/stop\r\nContent-Length: {}\r\n\r\n{data}",data.len()).as_bytes()).await.unwrap();
            }
        });
        (c, client, job)
    }
    #[test]
    fn credentials_and_destination() {
        let c = config();
        let sec = secret(&c);
        assert!(base("http://jira.example.org").is_err());
        assert!(base("https://user@jira.example.org").is_err());
        assert!(base("https://jira.example.org?next=1").is_err());
        assert!(!sec.matches(&Config {
            slot: 1,
            ..c.clone()
        }));
        assert!(!sec.matches(&Config {
            scope: "another".into(),
            ..c.clone()
        }));
        assert!(
            ClientV2::new(
                &Config {
                    base: "https://jira.example.com".into(),
                    ..c.clone()
                },
                &sec
            )
            .is_err()
        );
        assert!(
            !serde_json::to_string(&c)
                .unwrap()
                .contains("synthetic-only")
        );
        let key = format!("MatterFlow/Test/{:032x}", rand::random::<u128>());
        use crate::vault::secrets as vault;
        vault::write(&key, &sec).unwrap();
        let back = vault::read::<Secret>(&key);
        vault::clear(&key).unwrap();
        assert!(
            back.unwrap()
                .is_some_and(|v| v.matches(&c) && v.pat == sec.pat)
        );
        assert!(vault::read::<Secret>(&key).unwrap().is_none());
    }
    #[test]
    fn beta25_user_with_empty_sibling_field() {
        let fs=fields(&json!([
                {"id":"customfield_2","name":"User","schema":{"type":"user"}},
                {"id":"customfield_3","name":"User","schema":{"type":"any","custom":"com.atlassian.jira.plugin.system.customfieldtypes:multiuserpicker"}}
            ])).unwrap();
        let mut cfg = Config::default();
        let mut row = json!({"key":"QA-10","fields":{"reporter":{"name":"owner"},"customfield_2":null,
                "customfield_3":[{"username":"Tester"},{"name":"helper"},{"name":"tester"}]}});
        let (field, status) = resolve("QA-10", &row["fields"], &cfg, &fs);
        assert!(status == Match::Found);
        let mut board = Board::default();
        board.items.push(Issue::parse(&row, field).unwrap());
        board.reindex(&cfg);
        for id in ["owner", "helper", "tester"] {
            assert_eq!(board.index[id], [0]);
        }
        cfg.links = LinkMode::Users;
        board.reindex(&cfg);
        assert!(!board.index.contains_key("owner"));
        assert_eq!(board.index["tester"], [0]);
        row["fields"]["customfield_2"] = json!({"name":"other"});
        assert!(resolve("QA-10", &row["fields"], &cfg, &fs).1 == Match::Ambiguous);
        cfg.projects.insert("QA".into(), "customfield_3".into());
        assert_eq!(
            resolve("QA-10", &row["fields"], &cfg, &fs).0,
            Some("customfield_3")
        );
        assert!(
            user_login(&json!({"key":"other","displayName":"other","accountId":"other"})).is_empty()
        );
    }
    #[test]
    fn jira_source_modes_cover_reporter_users_custom_and_empty() {
        let mut b = Board::default();
        let mut c = config();
        let person = |login: &str| Person {
            login: login.into(),
            ..Default::default()
        };
        b.items.push(Issue {
            author: person("reporter"),
            users: vec![person("user"), person("user")],
            ..Default::default()
        });
        for (mode, author, users) in [
            (LinkMode::Both, true, true),
            (LinkMode::Reporter, true, false),
            (LinkMode::Users, false, true),
            (LinkMode::Custom, false, true),
        ] {
            c.links = mode;
            c.custom_reporter = false;
            b.reindex(&c);
            assert_eq!(b.index.contains_key("reporter"), author);
            assert_eq!(b.index.contains_key("user"), users);
            if users {
                assert_eq!(b.index["user"], [0]);
            }
        }
        b.items[0].users.clear();
        c.links = LinkMode::Users;
        b.reindex(&c);
        assert!(b.index.is_empty());
    }
    #[test]
    fn field_and_people() {
        assert_eq!(stamp(T2) - stamp(T1), 180000);
        let mut c = config();
        let mut fs = fields(&field()).unwrap();
        assert_eq!(chosen(&c, &fs), Some("customfield_42"));
        fs.push(Field {
            id: "customfield_91".into(),
            name: "USER".into(),
            kind: "user".into(),
        });
        assert_eq!(chosen(&c, &fs), None);
        c.field = "customfield_42".into();
        c.map.insert("clara".into(), "m.smith".into());
        let id = chosen(&c, &fs);
        let mut b = Board::default();
        for (key, cat) in [
            ("DEV-1", "done"),
            ("DEV-2", "new"),
            ("DEV-3", "indeterminate"),
        ] {
            b.items.push(Issue::parse(&row(key, cat, T1), id).unwrap())
        }
        b.reindex(&c);
        assert_eq!(b.index["alice"], [1, 2]);
        assert_eq!(b.index["m.smith"], [1, 2]);
        assert_eq!(b.index["bob"], [1, 2]);
        assert_eq!(b.index.len(), 3);
        b.items[1].done = true;
        b.items.pop();
        b.reindex(&c);
        assert!(b.index.is_empty());
        b.items[0].done = false;
        b.reindex(&c);
        assert_eq!(b.index["alice"], [0]);
        let mut v = row("DEV-4", "new", T1);
        v["fields"]["customfield_42"] = json!({"name":"other"});
        assert_eq!(Issue::parse(&v, id).unwrap().users[0].login, "other");
    }
    #[tokio::test]
    async fn probe_requires_search_access() {
        let (cfg, client, server) = fixture(vec![
            ("/myself", 200, json!({"name":"unit"})),
            ("/field", 200, field()),
            ("maxResults=1", 403, Value::Null),
            ("/myself", 200, json!({"name":"unit"})),
            ("/field", 200, field()),
            ("maxResults=1", 200, json!({"total":0,"issues":[]})),
        ])
        .await;
        assert_eq!(client.validate_connection(&cfg).await.err(), Some(Fault::Denied));
        client.validate_connection(&cfg).await.unwrap();
        server.await.unwrap();
    }
    #[tokio::test]
    async fn access_and_rate_limit() {
        let (c, client, j) = fixture(vec![
            ("/myself", 401, Value::Null),
            ("/myself", 403, Value::Null),
            ("/myself", 302, Value::Null),
            ("/myself", 429, Value::Null),
            ("/myself", 503, Value::Null),
            ("/myself", 200, json!({"name":"unit"})),
            ("/field", 403, Value::Null),
            (
                "/search",
                200,
                json!({"startAt":0,"total":1,"issues":[row("OPS-1","new",T1)]}),
            ),
            ("/issue/OPS-1?", 200, json!({"fields":{"description":"A"}})),
            ("/comment", 403, Value::Null),
        ])
        .await;
        for e in [
            Fault::Token,
            Fault::Denied,
            Fault::Redirect,
            Fault::Limit(65),
            Fault::Network,
        ] {
            assert_eq!(client.probe().await.err(), Some(e))
        }
        let (b, _, _) = client.sync(&c, None).await.unwrap();
        assert!(
            b.field_unavailable && b.index.contains_key("alice") && !b.index.contains_key("bob")
        );
        let d = client.detail("OPS-1", 0).await.unwrap();
        assert!(d.denied && d.body == "A");
        j.await.unwrap();
        assert!(client.detail("../escape", 0).await.is_err());
        assert_eq!(client.probe().await.err(), Some(Fault::Network));
    }

    fn check_j_steps(issues: Vec<Value>, status: u16) -> Vec<Step> {
        vec![
            ("/myself", 200, json!({"name":"qa_owner"})),
            ("/field", 200, field()),
            (
                "startAt=0",
                status,
                json!({"startAt":0,"total":issues.len(),"issues":issues}),
            ),
        ]
    }
    fn check_j_item(reporter: Value, users: Value) -> Value {
        let mut item = row("SYN-1", "new", T1);
        item["fields"]["reporter"] = reporter;
        item["fields"]["customfield_42"] = users;
        item
    }
    #[tokio::test]
    async fn check_jira_mixed_user_field_retains_confirmed_on_partial() {
        let orig = check_j_item(
            json!({"name":"orig"}),
            json!([{"name":"employee1"},{"displayName":"opaque"}]),
        );
        let mut removed = orig.clone();
        removed["fields"]
            .as_object_mut()
            .unwrap()
            .remove("customfield_42");
        let mut steps = check_j_steps(vec![orig], 200);
        steps.extend(check_j_steps(vec![removed], 200));
        let (mut c, client, job) = fixture(steps).await;
        c.comments = false;
        let (first, _, _) = client.sync(&c, None).await.unwrap();
        assert_eq!(first.index["employee1"], [0]);
        assert!(!first.index.contains_key("opaque"));
        assert!(first.field_unavailable);
        let (second, _, _) = client.sync(&c, Some(first.snapshot())).await.unwrap();
        job.await.unwrap();

        assert!(
            !second.complete_after(&first),
            "partial API response dropped previously confirmed User"
        );
    }
    #[tokio::test]
    async fn check_jira_malformed_reporter_keeps_board() {
        let orig = check_j_item(json!({"name":"orig"}), json!([{"name":"employee1"}]));
        let malformed = check_j_item(
            json!({"displayName":"name only"}),
            json!([{"name":"employee1"}]),
        );
        let mut steps = check_j_steps(vec![orig], 200);
        steps.extend(check_j_steps(vec![malformed], 200));
        let (mut c, client, job) = fixture(steps).await;
        c.comments = false;
        let (first, _, _) = client.sync(&c, None).await.unwrap();
        assert_eq!(first.index["orig"], [0]);
        let (second, _, _) = client.sync(&c, Some(first.snapshot())).await.unwrap();
        job.await.unwrap();
        assert!(!second.index.contains_key("orig"));
        assert!(
            !second.complete_after(&first) || second.field_unavailable,
            "disappearance of reporter login went unnoticed"
        );
    }
    #[tokio::test]
    async fn check_jira_403_and_503_are_distinct() {
        let orig = check_j_item(json!({"name":"orig"}), json!([{"name":"employee1"}]));
        let mut steps = check_j_steps(vec![orig.clone()], 200);
        for code in [503u16, 429, 403, 401] {
            steps.extend(check_j_steps(vec![], code));
        }
        steps.extend(check_j_steps(vec![orig], 200));
        let (mut c, client, job) = fixture(steps).await;
        c.comments = false;
        let (first, _, _) = client.sync(&c, None).await.unwrap();
        assert_eq!(first.index["employee1"], [0]);
        let mut errors = vec![];
        for _ in 0..4 {
            errors.push(client.sync(&c, Some(first.snapshot())).await.err().unwrap());
        }
        let (last, _, _) = client.sync(&c, Some(first.snapshot())).await.unwrap();
        job.await.unwrap();
        assert!(last.complete_after(&first));
        assert_eq!(last.index, first.index);

        assert!(
            matches!(
                errors[..],
                [
                    Fault::Network,
                    Fault::Limit(65),
                    Fault::Denied,
                    Fault::Token
                ]
            ),
            "403 from /search should not become a format error"
        );
    }

    #[tokio::test]
    async fn sync_changes_and_partial_pages_keep_last_complete_index() {
        let first=row("OPS-1","new",T1);
        let mut revised=row("OPS-1","new",T2);
        revised["fields"]["summary"]=json!("Updated");
        revised["fields"]["reporter"]=json!({"name":"lead"});
        revised["fields"]["customfield_42"]=json!([{"name":"lead"},{"name":"helper"}]);
        let mut partial=revised.clone();
        partial["fields"].as_object_mut().unwrap().remove("customfield_42");
        let mut none=revised.clone();
        none["fields"]["customfield_42"]=Value::Null;
        let mut steps=vec![];
        for (i,rows) in [
            vec![first.clone()],vec![row("OPS-1","done",T2)],vec![first.clone()],
            vec![first.clone(),row("OPS-2","new",T2)],vec![revised.clone()],vec![partial],
            vec![],vec![],vec![none],vec![]
        ].into_iter().enumerate(){
            steps.push(("/myself",200,json!({"name":"unit"})));
            steps.push(("/field",200,field()));
            steps.push(("startAt=0",if i==7{503}else{200},json!({"startAt":0,"total":if i==6{1}else{rows.len()},"issues":rows})));
        }
        let (mut c, client, job)=fixture(steps).await;
        c.comments=false;
        let mut board=Board::default();
        for i in 0..10{
            let result=client.sync(&c,Some(board.snapshot())).await;
            if matches!(i,6|7){assert!(result.is_err());assert!(board.index.contains_key("helper"));continue}
            let (next,_,_)=result.unwrap();
            if i==5{assert!(!next.complete_after(&board));continue}
            assert!(next.complete_after(&board),"{i}");
            board=next;
            match i {
                0|2=>assert_eq!(board.index["alice"],[0]),
                1|9=>assert!(board.index.is_empty()),
                3=>assert_eq!(board.index["bob"].len(),2),
                4=>{assert_eq!(board.items[0].summary,"Updated");assert_eq!(board.index["lead"],[0]);assert!(!board.index.contains_key("bob"));},
                8=>{assert!(board.index.contains_key("lead"));assert!(!board.index.contains_key("helper"));},
                _=>unreachable!()
            }
        }
        job.await.unwrap();
    }
    #[tokio::test]
    async fn paging_and_notifications() {
        let mut steps = vec![];
        for i in 0..3 {
            steps.push(("/myself", 200, json!({"name":"unit"})));
            steps.push(("/field", 200, field()));
            steps.push((
                "startAt=0",
                200,
                json!({"startAt":0,"total":2,"issues":[row("OPS-1","new",if i==0{T1}else{T2})]}),
            ));
            steps.push(("startAt=1",200,json!({"startAt":1,"total":2,"issues":[row(if i==0{"OPS-2"}else{"OPS-3"},"new",T1)]})));
            if i == 1 {
                steps.push(("orderBy=-created",200,json!({"total":1,"comments":[{"created":T2,"author":{"name":"alice"},"body":"Comment"}]})))
            }
        }
        steps.push((
            "/issue/OPS-1?",
            200,
            json!({"fields":{"description":"One"}}),
        ));
        steps.push((
            "startAt=0",
            200,
            json!({"total":2,"comments":[{"body":"First"}]}),
        ));
        steps.push((
            "startAt=1",
            200,
            json!({"total":2,"comments":[{"body":"Second"}]}),
        ));
        let (c, client, job) = fixture(steps).await;
        let mut prev = None;
        for i in 0..3 {
            let (b, a, n) = client.sync(&c, prev).await.unwrap();
            assert_eq!(b.items.len(), 2);
            if i == 1 {
                assert_eq!(a, ["OPS-3"]);
                assert_eq!(n, ["OPS-1"]);
                assert!(!b.snapshot().contains_key("OPS-2"))
            } else {
                assert!(a.is_empty() && n.is_empty())
            }
            prev = Some(b.snapshot());
        }
        let d = client.detail("OPS-1", 0).await.unwrap();
        assert!(d.more && d.body == "One");
        let d = client.detail("OPS-1", 1).await.unwrap();
        assert!(!d.more && d.notes[0].body == "Second");
        job.await.unwrap();
    }
    #[tokio::test]
    async fn jira27_inconsistent_last_page_preserves_board() {
        let mut steps = Vec::new();
        let mut initial = row("QA-2", "new", T2);
        initial["fields"]["customfield_42"] = json!([{"name":"lab.user"}]);
        let mut second = initial.clone();
        second["key"] = json!("QA-3");
        let mut no_login = initial.clone();
        no_login["fields"]["reporter"] = json!({});
        for data in [
            json!({"startAt":0,"total":2,"issues":[initial,second]}),
            json!({"startAt":0,"total":1,"isLast":false,"issues":[initial]}),
            json!({"startAt":0,"total":2,"issues":[no_login,second]}),
            json!({"startAt":0,"total":0,"isLast":false,"issues":[]}),
        ] {
            steps.push(("/myself", 200, json!({"name":"synthetic"})));
            steps.push(("/field", 200, field()));
            steps.push(("startAt=0", 200, data));
        }
        let (mut c, client, job) = fixture(steps).await;
        c.comments = false;
        let mut board = Board::default();
        for rev in 0..4 {
            match client.sync(&c, Some(board.snapshot())).await {
                Err(_) => {
                    assert!(matches!(rev, 1 | 3));
                }
                Ok((next, _, _)) => {
                    assert!(matches!(rev, 0 | 2));
                    if rev == 0 {
                        board = next;
                    }
                }
            }
        }
        job.await.unwrap();
        assert_eq!(board.items.len(), 2);
    }
    #[test]
    fn large_index() {
        let mut b = Board::default();
        for n in 0..LIMIT {
            b.items.push(Issue {
                key: format!("OPS-{n}"),
                author: Person {
                    login: format!("user{}", n % 2000),
                    ..Default::default()
                },
                ..Default::default()
            })
        }
        let start = std::time::Instant::now();
        b.reindex(&config());
        let build = start.elapsed();
        let now = std::time::Instant::now();
        for _ in 0..100000 {
            assert_eq!(b.index["user55"].len(), 10)
        }
        println!("20k build {build:?}, 100k lookups {:?}", now.elapsed());
    }
}
