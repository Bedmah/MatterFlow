use super::*;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering::Relaxed},
};
#[derive(Clone, Default)]
pub struct Progress(Arc<(AtomicU64, AtomicU64)>);
impl Progress {
    pub fn reset(&mut self) -> Self {
        *self = Self::default();
        self.clone()
    }
    pub fn set(&self, n: u64, m: u64) {
        self.0.0.store(n, Relaxed);
        self.0.1.store(m, Relaxed)
    }
    pub fn fraction(&self) -> f32 {
        self.0.0.load(Relaxed) as f32 / self.0.1.load(Relaxed).max(1) as f32
    }
}
#[derive(Default)]
pub struct Extra {
    pub trigger: Option<(String, Instant)>,
    pub waiting_form: Option<Value>,
    pub form: Option<Value>,
    pub submission: Value,
    pub form_errors: Value,
    pub plugins: Vec<String>,
    pub call_state: Option<(String, matterflow::api::CallSnapshot)>,
    pub books: Option<(bool, usize, bool, Value)>,
    pub reaction_log: VecDeque<(Reaction, bool)>,
    pub categories: Vec<Category>,
    pub prefs: Vec<Preference>,
    pub presence: HashMap<String, String>,
    pub emoji: Vec<Emoji>,
    pub recent: Vec<String>,
    pub directory: Vec<Channel>,
    pub files: Vec<FileInfo>,
    pub tracked: Vec<Thread>,
    pub unread_threads: i64,
    pub more_tracked: bool,
    pub result_page: usize,
    pub result_next: bool,
    pub result_term: Option<String>,
    pub typing: HashMap<String, Instant>,
    pub more_thread: bool,
    pub cache: HashMap<String, Timeline>,
    pub snippets: HashMap<String, Post>,
    pub jump: Option<String>,
    pub context: bool,
    pub unread: i64,
    pub crt: bool,
    pub generation: u64,
    pub mention: Option<String>,
    pub alerts: VecDeque<(String, String, Alert)>,
    seen: VecDeque<String>,
    last_type: Option<Instant>,
    pub cfg: Value,
    pub edit_user: Option<User>,
    pub editor: matterflow::status::Editor,
    pub group: Vec<String>,
    pub members_page: usize,
    pub new_title: String,
    pub new_slug: String,
    pub private: bool,
    pub category: Option<Category>,
    pub picker: Option<String>,
    pub picker_query: String,
    pub picker_group: usize,
    pub more_custom: Option<usize>,
    pub tone: usize,
    pub viewer_thread: bool,
    pub viewer: Option<(Vec<FileInfo>, usize, f32)>,
    pub link: Option<String>,
}
impl Extra {
    pub fn clear_panel(&mut self) {
        self.result_term = None;
        self.result_next = false;
        self.result_page = 0;
        self.books = None;
        self.call_state = None;
        self.directory.clear();
        self.files.clear();
        self.edit_user = None;
        self.group.clear();
        self.members_page = 0;
        self.more_thread = false;
    }
    pub fn team_reset(&mut self) {
        self.categories.clear();
        self.tracked.clear();
        self.unread_threads = 0;
        self.more_tracked = false;
        self.cache.clear();
        self.snippets.clear();
        self.alerts.clear();
        self.trigger = None;
        self.form = None;
        self.submission = Value::Null;
        self.category = None;
        self.viewer = None;
        self.picker = None;
        self.generation += 1;
    }
    pub fn pref(&self, c: &str, n: &str) -> Option<&str> {
        self.prefs
            .iter()
            .find(|p| p.category == c && p.name == n)
            .map(|p| p.value.as_str())
    }
    pub fn moved(&self, ch: &str, to: &str, before: Option<&str>) -> Command {
        self.moved_many(&[ch.to_string()], to, before)
    }
    pub fn moved_many(&self, ids: &[String], to: &str, before: Option<&str>) -> Command {
        if !self
            .categories
            .iter()
            .any(|a| a.id == to && a.kind != "managed")
        {
            return Command::Move(vec![]);
        }
        let picked: std::collections::HashSet<_> = ids.iter().collect();
        let mut changed = Vec::new();
        for cat in &self.categories {
            if cat.kind == "managed" {
                continue;
            }
            let mut next = cat.clone();
            next.channel_ids.retain(|v| !picked.contains(v));
            if next.id == to {
                let i = before
                    .and_then(|id| next.channel_ids.iter().position(|v| v == id))
                    .unwrap_or(next.channel_ids.len());
                next.channel_ids.splice(i..i, ids.iter().cloned());
                if before.is_some() {
                    next.sorting = "manual".into()
                }
            }
            if next.channel_ids != cat.channel_ids || next.sorting != cat.sorting {
                changed.push(next)
            }
        }
        Command::Move(changed)
    }
}
pub(super) enum Update {
    Trigger(Value, Box<Command>),
    Form(Value),
    Plugins(Vec<String>),
    CallState(String, matterflow::api::CallSnapshot),
    Books(String, bool, usize, bool, Value),
    Avatar,
    Categories(String, Vec<Category>),
    Settings(Vec<Preference>, Value),
    Custom(usize, Vec<Emoji>),
    Presence(Vec<Presence>),
    Me(Box<User>),
    Profile(Box<User>),
    Changed(Box<Command>, Option<Channel>),
    Members(usize, Vec<User>),
    Directory(Vec<Channel>),
    Files(Vec<FileInfo>),
    Thread(String, bool, Vec<Post>),
    Tracked(String, Option<String>, Threads),
    Jump(String, String, Vec<Post>),
    MissingOriginal(String),
    Clipboard(Vec<u8>, String),
}
impl Controller {
    pub(super) fn group_profiles(&mut self) {
        let names: HashSet<_> = self
            .chat
            .channels
            .iter()
            .filter(|v| v.kind == "G")
            .flat_map(|v| v.display_name.split(", "))
            .filter(|n| !self.chat.users.values().any(|u| &u.username == n))
            .map(str::to_owned)
            .take(100)
            .collect();
        if !names.is_empty()
            && let Some(a) = self.api.clone()
        {
            self.run("groups", async move {
                Ok(Reply::Profiles(
                    a.usernames(&names.into_iter().collect::<Vec<_>>()).await?,
                ))
            })
        }
    }
    pub fn photo(&mut self) {
        let Some(a) = self.api.clone() else { return };
        let uid = self.chat.me.id.clone();
        self.run("photo", async move {
            let path = tokio::task::spawn_blocking(|| {
                rfd::FileDialog::new()
                    .add_filter("PNG / JPEG", &["png", "jpg", "jpeg"])
                    .pick_file()
            })
            .await
            .map_err(|_| Error::LocalFile)?;
            let Some(path) = path else {
                return Ok(Reply::Checked);
            };
            a.upload_avatar(&uid, &path).await?;
            Ok(Reply::Extra(Update::Avatar))
        })
    }
    pub fn submit_form(&mut self, cancel: bool) {
        let Some(a) = self.api.clone() else { return };
        let c = &mut self.chat;
        let Some(open) = &c.extra.form else { return };
        let d = &open["dialog"];
        if cancel && d["notify_on_cancel"] != true {
            c.extra.form = None;
            c.extra.submission = Value::Null;
            return;
        }
        let data = serde_json::json!({"type":"dialog_submission","channel_id":open["channel_id"].as_str().filter(|v|!v.is_empty()).unwrap_or(&c.current),"team_id":c.team,"user_id":c.me.id,"callback_id":d["callback_id"],"url":open["url"],"state":d["state"],"cancelled":cancel,"submission":if cancel{serde_json::json!({})}else{c.extra.submission.clone()}});
        self.run("submit", async move {
            Ok(Reply::Extra(Update::Form(a.submit_form(data).await?)))
        })
    }
    pub(super) fn dialog_event(&mut self, v: Value) {
        let ex = &mut self.chat.extra;
        if ex.trigger.as_ref().is_some_and(|(key, start)| {
            !key.is_empty() && v["trigger_id"] == key.as_str() && start.elapsed().as_secs() < 30
        }) {
            ex.trigger = None;
            ex.form = Some(v);
            ex.form_errors = Value::Null;
            ex.submission = serde_json::json!({});
        } else if self.running("command") {
            self.chat.extra.waiting_form = Some(v)
        }
    }
    pub fn switch(&mut self, slot: u8) {
        if self.isolated || slot > 7 || self.running("send") || self.running("thread-send") {
            return;
        }
        if !self.saved_ok
            && let Some(a) = self.api.clone()
        {
            self.rt.spawn(async move {
                let _ = a.logout().await;
            });
        }
        self.store_drafts();
        self.stop();
        self.slot = slot;
        self.form = Form {
            remember: true,
            ..Default::default()
        };
        self.saved_ok = false;
        self.restore()
    }
    pub fn cancel_download(&mut self) {
        self.cancel("download")
    }
    pub fn paste_image(&mut self, ch: String) {
        self.run("clipboard", async move {
            let data = tokio::task::spawn_blocking(|| -> Result<Vec<u8>> {
                let img = arboard::Clipboard::new()
                    .and_then(|mut b| b.get_image())
                    .map_err(|_| Error::LocalFile)?;
                if img.width.saturating_mul(img.height) > 16_000_000 {
                    return Err(Error::TooLarge);
                }
                let mut buf = Vec::new();
                use image::ImageEncoder;
                image::codecs::png::PngEncoder::new(&mut buf)
                    .write_image(
                        &img.bytes,
                        img.width as u32,
                        img.height as u32,
                        image::ExtendedColorType::Rgba8,
                    )
                    .map_err(|_| Error::LocalFile)?;
                Ok(buf)
            })
            .await
            .map_err(|_| Error::LocalFile)??;
            Ok(Reply::Extra(Update::Clipboard(data, ch)))
        })
    }
    pub fn suggest(&mut self, slot: &str) {
        self.cancel("suggest");
        let Some(a) = self.api.clone() else { return };
        let draft = self.chat.drafts.text(slot);
        if draft.ends_with(char::is_whitespace) {
            return;
        }
        let Some(term) = draft
            .split_whitespace()
            .next_back()
            .and_then(|v| v.strip_prefix('@'))
            .filter(|v| v.len() >= 2 && v.len() <= 64)
        else {
            return;
        };
        let q = term.to_owned();
        self.run("suggest", async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            Ok(Reply::Profiles(a.people(&q).await?))
        })
    }
    pub fn typing(&mut self, root: String) {
        if self
            .chat
            .extra
            .last_type
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
            || self.chat.extra.cfg["EnableUserTypingMessages"] == "false"
        {
            return;
        }
        self.chat.extra.last_type = Some(Instant::now());
        if let Some(tx) = &self.typing {
            let _ = tx.try_send((self.chat.current.clone(), root));
        }
    }
    pub fn profile(&mut self, id: &str) {
        self.dismiss();
        let uid = id.to_owned();
        self.chat.panel = Panel::Profile(uid.clone());
        self.presence(vec![uid.clone()]);
        if let Some(a) = self.api.clone() {
            let own = uid == self.chat.me.id;
            self.run("panel", async move {
                let u = if own {
                    a.me().await?
                } else {
                    a.profiles(&[uid]).await?.pop().ok_or(Error::Missing)?
                };
                Ok(Reply::Extra(Update::Profile(Box::new(u))))
            })
        }
    }
    pub fn members(&mut self, more: bool) {
        if let Some(a) = self.api.clone() {
            if !more {
                self.dismiss();
                self.chat.panel = Panel::Info
            }
            let page = if more {
                self.chat.extra.members_page + 1
            } else {
                0
            };
            let ch = self.chat.current.clone();
            self.run("panel", async move {
                Ok(Reply::Extra(Update::Members(
                    page,
                    a.participants(&ch, page).await?,
                )))
            })
        }
    }
    pub fn check_call(&mut self) {
        if !matches!(self.chat.panel, Panel::Info)
            || !self
                .chat
                .extra
                .plugins
                .iter()
                .any(|id| id == "com.mattermost.calls")
        {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let channel = self.chat.current.clone();
        self.chat.extra.call_state = None;
        self.run("callstate", async move {
            let info = api.call_snapshot(&channel).await?;
            Ok(Reply::Extra(Update::CallState(channel, info)))
        });
    }
    pub fn playbooks(&mut self, runs: bool, page: usize, key: Option<String>) {
        if !self.chat.extra.plugins.iter().any(|id| id == "playbooks") {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        if team.is_empty() {
            return;
        }
        if !matches!(self.chat.panel, Panel::Books) {
            self.collection(Panel::Books)
        }
        self.run("panel", async move {
            let data = a.playbooks(&team, runs, page, key.as_deref()).await?;
            Ok(Reply::Extra(Update::Books(
                team,
                runs,
                page,
                key.is_some(),
                data,
            )))
        });
    }
    pub fn collection(&mut self, panel: Panel) {
        if matches!(panel, Panel::Settings) {
            self.park_thread()
        }
        self.dismiss();
        self.chat.panel = panel;
        let Some(a) = self.api.clone() else { return };
        let ch = self.chat.current.clone();
        match self.chat.panel {
            Panel::Pinned => self.run("panel", async move {
                Ok(Reply::Results(a.pinned(&ch).await?, 0, false, None))
            }),
            Panel::Saved => self.result_page(0),
            Panel::Tracked => self.tracked(),
            _ => {}
        }
    }
    pub fn result_page(&mut self, page: usize) {
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        match self.chat.panel {
            Panel::Saved => self.run("panel", async move {
                let (posts, next) = a.saved_page(&team, page, PAGE).await?;
                Ok(Reply::Results(posts, page, next, None))
            }),
            Panel::Search => {
                let q = self.chat.query.trim().to_owned();
                if q.is_empty() || page != 0 && self.chat.extra.result_term.as_ref() != Some(&q) {
                    return;
                }
                self.run("panel", async move {
                    let (posts, next) = a
                        .search_page(&team, &planner::search_terms(&q), page)
                        .await?;
                    Ok(Reply::Results(posts, page, next, Some(q)))
                });
            }
            Panel::Tracked => {
                let ex = &mut self.chat.extra;
                if page.saturating_mul(PAGE) < ex.tracked.len() {
                    ex.result_page = page;
                } else if ex.more_tracked
                    && page == ex.result_page + 1
                    && let Some(last) = ex.tracked.last()
                {
                    let cursor = last.id.clone();
                    self.run("panel", async move {
                        let items = a.tracked_page(&team, Some(&cursor), PAGE).await?;
                        Ok(Reply::Extra(Update::Tracked(team, Some(cursor), items)))
                    });
                }
            }
            _ => {}
        }
    }
    pub fn jump(&mut self, pid: String) {
        if self
            .chat
            .feed
            .posts
            .iter()
            .any(|p| p.id == pid && p.channel_id == self.chat.current && p.delete_at == 0)
            && !self.chat.parked_chat
            && matches!(self.chat.desk.page, Shelf::Chat)
        {
            self.cancel("jump");
            self.chat.extra.jump = Some(pid);
            self.ctx.request_repaint();
            return;
        }
        let Some(a) = self.api.clone() else { return };
        self.run("jump", async move {
            let (ch, posts) = match a.around(&pid).await {
                Err(Error::Missing | Error::Forbidden) => {
                    return Ok(Reply::Extra(Update::MissingOriginal(pid)));
                }
                result => result?,
            };
            Ok(Reply::Extra(Update::Jump(pid, ch, posts)))
        })
    }
    pub fn command(&mut self, c: Command) {
        if self.running("command") {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        let uid = self.chat.me.id.clone();
        self.chat.extra.waiting_form = None;
        self.chat.extra.trigger = None;
        self.run("command", async move {
            if matches!(c, Command::Slash(..) | Command::Action(..)) {
                let resp = a.integration(&team, &c).await?;
                return Ok(Reply::Extra(Update::Trigger(resp, Box::new(c))));
            }
            let channel = a.command(&team, &uid, &c).await?;
            Ok(Reply::Extra(Update::Changed(Box::new(c), channel)))
        })
    }
    pub(super) fn reload_me(&mut self) {
        if let Some(a) = self.api.clone() {
            self.run("me", async move {
                Ok(Reply::Extra(Update::Me(Box::new(a.me().await?))))
            })
        }
    }
    pub(super) fn presence(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        if let Some(a) = self.api.clone() {
            self.run("presence", async move {
                Ok(Reply::Extra(Update::Presence(a.statuses(&ids).await?)))
            })
        }
    }
    pub(super) fn settings(&mut self) {
        let Some(a) = self.api.clone() else { return };
        if self.chat.extra.cfg.is_null() {
            let client = a.clone();
            self.run("plugins", async move {
                Ok(Reply::Extra(Update::Plugins(client.plugin_names().await?)))
            })
        }
        self.run("settings", async move {
            let (p, c) = tokio::try_join!(a.preferences(), a.config())?;
            Ok(Reply::Extra(Update::Settings(p, c)))
        });
        self.presence(vec![self.chat.me.id.clone()])
    }
    pub(super) fn categories(&mut self) {
        let team = self.chat.team.clone();
        if team.is_empty() {
            return;
        }
        if let Some(a) = self.api.clone() {
            self.run("categories", async move {
                let list = a.categories(&team).await?;
                Ok(Reply::Extra(Update::Categories(team, list)))
            })
        }
    }
    pub fn tracked(&mut self) {
        let team = self.chat.team.clone();
        if team.is_empty() || !self.chat.extra.crt {
            return;
        }
        if let Some(a) = self.api.clone() {
            self.run("tracked", async move {
                let items = a.tracked_page(&team, None, PAGE).await?;
                Ok(Reply::Extra(Update::Tracked(team, None, items)))
            })
        }
    }
    pub fn read_discussion(&mut self, root: String, at: i64) {
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        self.run("readthread", async move {
            a.read_thread(&team, &root, at).await?;
            Ok(Reply::Work(WorkReply::ReadAll(team)))
        })
    }
    pub fn more_discussions(&mut self) {
        if self.running("more_discussions") || !self.chat.extra.more_tracked {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let Some(last) = self.chat.extra.tracked.last() else {
            return;
        };
        let team = self.chat.team.clone();
        let cursor = last.id.clone();
        self.run("more_discussions", async move {
            let items = a.tracked_page(&team, Some(&cursor), PAGE).await?;
            Ok(Reply::Extra(Update::Tracked(team, Some(cursor), items)))
        })
    }
    pub fn thread_page(&mut self, older: bool) {
        let Panel::Thread(id) = self.chat.panel.clone() else {
            return;
        };
        let cursor = if older {
            self.chat
                .results
                .iter()
                .find(|p| p.id != id)
                .map(|p| (p.id.clone(), p.create_at))
        } else {
            None
        };
        if let Some(a) = self.api.clone() {
            self.run("panel", async move {
                let list = a
                    .thread_page(&id, cursor.as_ref().map(|(p, t)| (p.as_str(), *t)))
                    .await?;
                Ok(Reply::Extra(Update::Thread(id, older, list)))
            })
        }
    }
    pub fn next_custom(&mut self) {
        if let Some(page) = self.chat.extra.more_custom
            && !self.running("custom")
            && let Some(a) = self.api.clone()
        {
            self.run("custom", async move {
                Ok(Reply::Extra(Update::Custom(
                    page,
                    a.custom_emoji(page).await?,
                )))
            });
        }
    }
    pub(super) fn update_extra(&mut self, u: Update) {
        match u {
            Update::CallState(channel, info) => {
                if self.chat.current == channel && matches!(self.chat.panel, Panel::Info) {
                    self.chat.extra.call_state = Some((channel, info))
                }
            }
            Update::Plugins(names) => {
                if matches!(self.chat.panel, Panel::Books)
                    && !names.iter().any(|id| id == "playbooks")
                {
                    self.dismiss()
                }
                self.chat.extra.plugins = names;
            }
            Update::Books(team, runs, page, details, data) => {
                if self.chat.team == team && matches!(self.chat.panel, Panel::Books) {
                    self.chat.extra.books = Some((runs, page, details, data));
                }
            }
            Update::Avatar => {
                // Avatar texture keys include last_picture_update.
                self.reload_me()
            }
            Update::Trigger(resp, c) => {
                self.chat.extra.trigger = resp["trigger_id"]
                    .as_str()
                    .map(|k| (k.into(), Instant::now()));
                if let Some(v) = self.chat.extra.waiting_form.take() {
                    self.dialog_event(v)
                }
                self.update_extra(Update::Changed(c, None))
            }
            Update::Form(res) => {
                let ex = &mut self.chat.extra;
                if res["error"].as_str().is_some_and(|s| !s.is_empty())
                    || res["errors"].as_object().is_some_and(|v| !v.is_empty())
                {
                    ex.form_errors = res
                } else {
                    if res["form"].is_object() {
                        if let Some(v) = &mut ex.form {
                            v["dialog"] = res["form"].clone()
                        }
                    } else {
                        ex.form = None
                    }
                    ex.form_errors = Value::Null;
                    ex.submission = serde_json::json!({});
                }
            }
            Update::Settings(p, c) => {
                let ex = &mut self.chat.extra;
                ex.cfg = c;
                ex.prefs = p;
                let pref = ex.pref("display_settings", "collapsed_reply_threads");
                let crt = match ex.cfg["CollapsedThreads"].as_str() {
                    Some("always_on") => true,
                    Some("default_on") => pref != Some("off"),
                    Some("default_off") => pref == Some("on"),
                    _ => false,
                };
                let changed = crt != ex.crt;
                ex.crt = crt;
                if ex.cfg["EnableCustomEmoji"] != "false"
                    && let Some(a) = self.api.clone()
                {
                    self.run("custom", async move {
                        let items = a.custom_emoji(0).await?;
                        Ok(Reply::Extra(Update::Custom(0, items)))
                    })
                }
                if changed {
                    self.chat.extra.cache.clear();
                    self.chat.extra.snippets.clear();
                    if !self.chat.current.is_empty() {
                        self.open(self.chat.current.clone())
                    }
                    self.tracked()
                }
            }
            Update::Clipboard(bytes, ch) => {
                if self.chat.valid_slot(&ch) {
                    let files = self.chat.attached.entry(ch).or_default();
                    if files.len() < 10 {
                        files.push(Attachment {
                            path: "Clipboard.png".into(),
                            uploaded: None,
                            image: Some(Arc::new(bytes)),
                        })
                    }
                }
            }
            Update::Categories(t, list) => {
                if t == self.chat.team {
                    self.chat.extra.categories = list
                }
            }
            Update::Custom(page, items) => {
                let ex = &mut self.chat.extra;
                if page == 0 {
                    ex.emoji.clear();
                    // Existing textures are keyed by emoji id. Keep unrelated previews and avatars.
                    self.chat.desk.more_emoji.clear();
                }
                if page == 0 || ex.more_custom == Some(page) {
                    ex.more_custom = (items.len() >= 200 && page < 49).then_some(page + 1);
                    ex.emoji.extend(items);
                    ex.emoji.sort_by(|a, b| a.name.cmp(&b.name));
                    ex.emoji.dedup_by(|a, b| a.name == b.name);
                }
            }
            Update::Presence(list) => {
                for p in list {
                    self.chat.extra.presence.insert(p.user_id, p.status);
                }
            }
            Update::Me(u) => {
                if !self.chat.extra.editor.dirty {
                    self.chat.extra.editor.reset(&u)
                }
                self.chat.users.insert(u.id.clone(), (*u).clone());
                self.chat.me = *u
            }
            Update::Profile(u) => {
                if u.id == self.chat.me.id {
                    self.chat.me = (*u).clone();
                    if !self.chat.extra.editor.dirty {
                        self.chat.extra.editor.reset(&u)
                    }
                }
                self.chat.users.insert(u.id.clone(), *u);
            }
            Update::Members(page, users) => {
                self.presence(users.iter().map(|u| u.id.clone()).collect());
                self.chat.extra.members_page = page;
                self.chat.found.extend(users)
            }
            Update::Directory(ch) => self.chat.extra.directory = ch,
            Update::Files(f) => self.chat.extra.files = f,
            Update::Tracked(team, cursor, t) => {
                if team != self.chat.team {
                    return;
                }
                let ex = &mut self.chat.extra;
                let batch = t.threads.unwrap_or_default();
                for item in &batch {
                    if self
                        .chat
                        .desk
                        .previews
                        .get(&item.id)
                        .and_then(Option::as_ref)
                        .is_none_or(|p| p.create_at < item.last_reply_at)
                    {
                        self.chat.desk.previews.remove(&item.id);
                    }
                }
                let full = batch.len() >= PAGE;
                if let Some(id) = cursor {
                    if !(matches!(self.chat.panel, Panel::Tracked)
                        || self.chat.desk.page == crate::controller::planner::Shelf::Discussion)
                        || ex.tracked.last().is_none_or(|v| v.id != id)
                    {
                        return;
                    }
                    let prev = ex.tracked.len();
                    for thread in batch {
                        if !ex.tracked.iter().any(|v| v.id == thread.id) {
                            ex.tracked.push(thread)
                        }
                    }
                    if ex.tracked.len() > prev {
                        ex.result_page = prev / PAGE;
                    } else {
                        ex.more_tracked = false;
                        return;
                    }
                } else {
                    ex.tracked = batch;
                    if matches!(self.chat.panel, Panel::Tracked) {
                        ex.result_page = 0;
                    }
                }
                ex.more_tracked = full
                    && ex.tracked.len() < LIMIT
                    && t.total.is_none_or(|n| n > ex.tracked.len());
                ex.unread_threads = t.total_unread_threads;
                self.replay_reactions();
                self.profiles()
            }
            Update::Thread(root, older, posts) => {
                if !matches!(&self.chat.panel,Panel::Thread(id) if *id==root) {
                    return;
                }
                let ch = &self.chat.current;
                let mut merged = std::mem::take(&mut self.chat.results);
                let previous = merged.len();
                let full = posts.len() >= 60;
                for p in posts.into_iter().filter(|p| {
                    &p.channel_id == ch
                        && p.delete_at == 0
                        && (p.id == root && p.root_id.is_empty() || p.root_id == root)
                }) {
                    if let Some(old) = merged.iter_mut().find(|r| r.id == p.id) {
                        if old.update_at <= p.update_at {
                            *old = p
                        }
                    } else {
                        merged.push(p)
                    }
                }
                merged.sort_by(|a, b| {
                    (a.id != root, a.create_at, &a.id).cmp(&(b.id != root, b.create_at, &b.id))
                });
                // A server repeating a full page provides no evidence of completeness.
                self.chat.thread_ui.failed = false;
                self.chat.thread_ui.limited =
                    full && (merged.len() >= LIMIT || (older && merged.len() == previous));
                self.chat.extra.more_thread = full && !self.chat.thread_ui.limited;
                self.chat.results = merged;
                self.replay_reactions();
                if !older
                    && self.chat.extra.crt
                    && let Some(p) = self.chat.results.last()
                    && let Some(a) = self.api.clone()
                {
                    let team = self.chat.team.clone();
                    let t = p.create_at;
                    self.run("readthread", async move {
                        a.read_thread(&team, &root, t).await?;
                        Ok(Reply::Checked)
                    })
                }
                self.profiles()
            }
            Update::MissingOriginal(pid) => {
                self.chat.quotes.removed(&pid);
                self.error = Some(Error::Missing);
            }
            Update::Jump(pid, ch, posts) => {
                if !posts
                    .iter()
                    .any(|p| p.id == pid && p.delete_at == 0 && p.channel_id == ch)
                {
                    self.chat.quotes.removed(&pid);
                    self.error = Some(Error::Missing);
                    return;
                }
                if !self.chat.channels.iter().any(|c| c.id == ch) {
                    self.chat.quotes.removed(&pid);
                    self.error = Some(Error::Forbidden);
                    return;
                }
                self.cancel("panel");
                self.cancel("page");
                self.chat.reset_feed();
                self.chat.current = ch;
                self.chat.parked_chat = false;
                self.chat.desk.page = Shelf::Chat;
                self.chat.feed.page(posts);
                self.replay_reactions();
                self.chat.extra.context = true;
                self.chat.more = true;
                self.chat.extra.jump = Some(pid);
                self.chat.just_opened = false;
                self.profiles()
            }
            Update::Changed(c, channel) => {
                match *c {
                    Command::Custom(_) => {
                        self.chat.extra.editor.dirty = false;
                        self.reload_me()
                    }
                    Command::Profile(_) | Command::Notify(_) => {
                        self.chat.extra.edit_user = None;
                        self.reload_me()
                    }
                    Command::Status(v) => {
                        self.chat.extra.presence.insert(self.chat.me.id.clone(), v);
                    }
                    Command::Pin(id, pinned) => {
                        for p in self
                            .chat
                            .feed
                            .posts
                            .iter_mut()
                            .chain(&mut self.chat.results)
                        {
                            if p.id == id {
                                p.is_pinned = pinned
                            }
                        }
                        self.chat.feed.version += 1;
                    }
                    Command::Preference(cat, key, value) => {
                        if matches!(cat.as_str(), "direct_channel_show" | "group_channel_show")
                            && value.as_deref() == Some("false")
                            && self.chat.active().is_some_and(|c| {
                                c.id == key || c.peer(&self.chat.me.id) == Some(&key)
                            })
                            && let Some(c) = self
                                .chat
                                .channels
                                .iter()
                                .find(|c| c.id != self.chat.current)
                        {
                            self.open(c.id.clone())
                        }
                        self.settings()
                    }
                    Command::Follow(id, yes) => {
                        if let Some(p) = self.chat.results.iter_mut().find(|p| p.id == id) {
                            p.is_following = Some(yes)
                        }
                        self.tracked()
                    }
                    Command::Slash(ch, root, text) => {
                        let ch = slot(&ch, &root);
                        if self.chat.drafts.text(&ch) == &text {
                            self.chat.drafts.clear(&ch)
                        }
                    }
                    Command::Action(..) => {}
                    Command::Order(ids) => {
                        self.chat.order_ack = Some(ids);
                        self.categories()
                    }
                    Command::Move(..) | Command::Category(..) | Command::RemoveCategory(..) => {
                        self.chat.extra.category = None;
                        self.channels()
                    }
                    Command::Join(ch, u, yes) => {
                        if u == self.chat.me.id {
                            if !yes {
                                self.chat.remove(&ch)
                            } else if let Some(c) = self
                                .chat
                                .extra
                                .directory
                                .iter()
                                .find(|c| c.id == ch)
                                .cloned()
                            {
                                self.apply(Reply::Direct(c))
                            }
                        } else {
                            self.members(false)
                        }
                        self.channels()
                    }
                    _ => self.channels(),
                }
                if let Some(c) = channel {
                    self.apply(Reply::Direct(c))
                }
            }
        }
    }
    pub(super) fn replay_reactions(&mut self) {
        let log = &self.chat.extra.reaction_log;
        for p in self
            .chat
            .feed
            .posts
            .iter_mut()
            .chain(&mut self.chat.results)
            .chain(
                self.chat
                    .extra
                    .tracked
                    .iter_mut()
                    .filter_map(|t| t.post.as_mut()),
            )
        {
            for (r, removed) in log {
                if r.post_id == p.id {
                    p.react(r, *removed)
                }
            }
        }
    }
    pub(super) fn reaction(&mut self, r: &Reaction, remove: bool) {
        let log = &mut self.chat.extra.reaction_log;
        log.retain(|(v, _)| v != r);
        log.push_back((r.clone(), remove));
        if log.len() > 256 {
            log.pop_front();
        }
        for t in self
            .chat
            .extra
            .cache
            .values_mut()
            .chain(std::iter::once(&mut self.chat.feed))
        {
            if let Some(p) = t.posts.iter_mut().find(|p| p.id == r.post_id) {
                p.react(r, remove);
                t.version += 1
            }
        }
        for p in self.chat.results.iter_mut().chain(
            self.chat
                .extra
                .tracked
                .iter_mut()
                .filter_map(|t| t.post.as_mut()),
        ) {
            p.react(r, remove)
        }
        if !self.chat.users.contains_key(&r.user_id) {
            self.profiles()
        }
    }
    pub(super) fn merge(&mut self, mut p: Post) {
        self.chat.quotes.changed(&p);
        if p.metadata.is_none()
            && let Some(old) = self.chat.feed.posts.iter().find(|v| v.id == p.id)
        {
            p.metadata.clone_from(&old.metadata)
        }
        if p.file_ids.as_ref().is_some_and(|ids| !ids.is_empty()) && p.files().is_empty() {
            self.refresh_at
                .get_or_insert(Instant::now() + Duration::from_millis(450));
        }
        if let Some(v) = self.chat.results.iter_mut().find(|v| v.id == p.id)
            && v.update_at <= p.update_at
        {
            v.clone_from(&p)
        }

        if !p.root_id.is_empty()
            && self.chat.extra.crt
            && !self.chat.inline(&p.channel_id)
            && !self.chat.extra.context
        {
            if let Some(parent) = self.chat.feed.posts.iter_mut().find(|r| r.id == p.root_id) {
                parent.reply_count = parent.reply_count.max(1);
                self.chat.feed.version += 1
            }
            self.refresh_at
                .get_or_insert(Instant::now() + Duration::from_millis(650));
        } else {
            self.chat.feed.upsert(p)
        }
    }
    pub(super) fn received(&mut self, p: &Post, new: bool) {
        let inline = self.chat.inline(&p.channel_id);
        let summary = self
            .api
            .as_ref()
            .and_then(|a| quote::parse(&self.chat, &a.base, &p.message))
            .map_or(p.message.as_str(), |(_, body)| body)
            .chars()
            .take(105)
            .collect();
        let ch = &p.channel_id;
        let ex = &mut self.chat.extra;
        if let Some(root) = ex
            .tracked
            .iter_mut()
            .find(|t| t.id == p.id)
            .and_then(|t| t.post.as_mut())
            && p.update_at >= root.update_at
        {
            let old = root.metadata.take();
            root.clone_from(p);
            if root.metadata.is_none() {
                root.metadata = old;
            }
        }
        if (!ex.crt || inline || p.root_id.is_empty())
            && self.chat.channels.iter().any(|a| a.id == *ch)
            && ex
                .snippets
                .get(ch)
                .is_none_or(|last| last.create_at <= p.create_at)
        {
            if ex.snippets.len() >= 256
                && !ex.snippets.contains_key(ch)
                && let Some(key) = ex
                    .snippets
                    .iter()
                    .min_by_key(|(_, p)| p.create_at)
                    .map(|(id, _)| id.clone())
            {
                ex.snippets.remove(&key);
            }
            ex.snippets.insert(
                ch.clone(),
                Post {
                    id: p.id.clone(),
                    user_id: p.user_id.clone(),
                    create_at: p.create_at,
                    message: summary,
                    ..Default::default()
                },
            );
        }
        if let Some(t) = ex.cache.get_mut(ch)
            && (!ex.crt || inline || p.root_id.is_empty())
        {
            t.upsert(p.clone())
        }
        if self.chat.current == *ch {
            ex.typing.remove(&p.user_id);
        }
        if !new || p.user_id == self.chat.me.id || ex.seen.contains(&p.id) {
            return;
        }
        ex.seen.push_back(p.id.clone());
        if ex.seen.len() > 2048 {
            ex.seen.pop_front();
        }
        let direct = p.direct_event
            || self
                .chat
                .channels
                .iter()
                .any(|c| c.id == *ch && matches!(c.kind.as_str(), "G" | "D"));
        let mention = ex.mention.as_ref() == Some(&p.id);
        let thread = ex.tracked.iter().any(|t| t.id == p.root_id);
        let m = self.chat.members.get(ch);
        let notify = m
            .and_then(|m| m.notify_props["desktop"].as_str())
            .filter(|v| *v != "default")
            .or_else(|| self.chat.me.notify_props["desktop"].as_str())
            .unwrap_or("mention");
        if let Some(m) = m
            && (m.last_viewed_at >= p.create_at
                || m.notify_props["mark_unread"] == "mention" && !mention)
        {
            return;
        }
        if notify != "none"
            && (p.props["silent_notification"] != true || p.props["force_notification"] == true)
            && p.props["suppress_notifications"] != true
            && p.props["disable_notifications"] != true
            && (mention || thread || direct || notify == "all")
            && ex.presence.get(&self.chat.me.id).is_none_or(|v| v != "dnd")
            && !(ch == &self.chat.current
                && !self.chat.parked_chat
                && self.foreground
                && (!ex.crt
                    || inline
                    || p.root_id.is_empty()
                    || matches!(&self.chat.panel,Panel::Thread(v) if *v==p.root_id)))
        {
            let sensitive = p.props["is_burn_on_read"] == true
                || p.kind.contains("burn_on_read")
                || p.props["is_sensitive"] == true;
            ex.alerts.push_back((
                ch.clone(),
                p.id.clone(),
                Alert {
                    enqueued: Instant::now(),
                    user: p.user_id.clone(),
                    at: p.create_at,
                    channel: ch.clone(),
                    attachment: p.file_ids.as_ref().is_some_and(|v| !v.is_empty())
                        || p.props["attachments"].is_array(),
                    body: if sensitive {
                        String::new()
                    } else {
                        p.message.chars().take(360).collect()
                    },
                    reply: !inline && !p.root_id.is_empty(),
                },
            ));
            if ex.alerts.len() > 32 {
                ex.alerts.pop_front();
            }
        }
        if mention && let Some(m) = self.chat.members.get_mut(ch) {
            m.mention_count += 1
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.cancel("quote");
        self.chat.quotes = Default::default();
        self.close_lookup();
        for key in [
            "restorepoint",
            "reminder",
            "findemoji",
            "worklist",
            "profiles",
            "groups",
            "submit",
            "photo",
            "plugins",
            "tracked",
            "more_discussions",
            "previewreply",
            "jump",
            "panel",
            "presence",
            "categories",
            "download",
            "custom",
            "settings",
            "me",
        ] {
            self.cancel(key)
        }
        self.chat.desk.dialog = None;
        self.chat.desk.more_emoji.clear();
        self.chat.desk.previews.clear();
        self.chat.desk.drafts.clear();
        self.chat.desk.planned.clear();
        self.chat.extra = Default::default();
        self.serial_session += 1;
        self.chat.pending_profiles.clear();
        self.chat.users.clear();
        self.chat
            .users
            .insert(self.chat.me.id.clone(), self.chat.me.clone());
        self.reload_me()
    }
    pub(super) fn tick_extra(&mut self) {
        if self
            .chat
            .extra
            .trigger
            .as_ref()
            .is_some_and(|(_, time)| time.elapsed().as_secs() > 30)
        {
            self.chat.extra.trigger = None;
            self.chat.extra.waiting_form = None
        }

        self.chat
            .extra
            .typing
            .retain(|_, t| t.elapsed().as_secs() < 5);
        if !self.chat.extra.typing.is_empty()
            || self.running("send")
            || self.running("thread-send")
            || self.running("download")
        {
            self.ctx.request_repaint_after(Duration::from_millis(200))
        }
    }
}
pub struct Alert {
    pub enqueued: Instant,
    pub user: String,
    pub channel: String,
    pub at: i64,
    pub body: String,
    pub attachment: bool,
    pub reply: bool,
}
