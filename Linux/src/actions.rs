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
pub struct Invite {
    pub query: String,
    pub hits: Vec<User>,
    pub selected: Vec<User>,
    pub error: Option<Error>,
    pub added: usize,
}
// A delivered notification can outlive its entry in the paginated topic list.
// Keep only the inclusive time of the last covered reply, scoped to this team.
// These receipts never advance message counters or trigger writes to the server.
#[derive(Default)]
pub(super) struct ThreadNotices {
    through: HashMap<String, i64>,
    order: VecDeque<String>,
}

impl ThreadNotices {
    fn confirm(&mut self, root: &str, through: i64) {
        if root.is_empty() || through <= 0 {
            return;
        }
        if let Some(previous) = self.through.get_mut(root) {
            *previous = (*previous).max(through);
            return;
        }
        // Match the maximum size of a validated unread snapshot.
        if self.order.len() >= 10_000 && let Some(id) = self.order.pop_front() {
            self.through.remove(&id);
        }
        self.order.push_back(root.to_owned());
        self.through.insert(root.to_owned(), through);
    }

    pub(super) fn covers(&self, root: &str, at: i64) -> bool {
        self.through.get(root).is_some_and(|&last| at <= last)
    }
}

#[derive(Default)]
pub struct Extra {
    pub(super) thread_notices: ThreadNotices,
    pub panel_error: Option<Error>,
    pub invite: Option<Invite>,
    pub members_more: bool,
    pub roles_partial: bool,
    pub trigger: Option<(String, Instant)>,
    pub waiting_form: Option<Value>,
    pub form: Option<Value>,
    pub submission: Value,
    pub form_errors: Value,
    pub plugins: Vec<String>,
    pub meeting: Option<meeting::Meeting>,
    pub call_state: Option<(String, matterflow::api::CallSnapshot)>,
    pub books: Option<(bool, usize, bool, Value)>,
    pub reaction_log: VecDeque<(Reaction, bool)>,
    pub profile_fields: Vec<(String, String)>,
    pub categories: Vec<Category>,
    pub category_stale: bool,
    pub prefs: Vec<Preference>,
    pref_index: std::sync::OnceLock<HashMap<String, HashMap<String, usize>>>,
    pub presence: HashMap<String, String>,
    pub last_active: HashMap<String, i64>,
    pending_status: HashSet<String>,
    fetching_status: HashSet<String>,
    last_status: HashMap<String, Instant>,
    last_poll: Option<std::time::SystemTime>,
    status_due: Option<Instant>,
    pub emoji: Vec<Emoji>,
    pub recent: Vec<String>,
    pub directory: Vec<Channel>,
    pub files: Vec<FileInfo>,
    pub tracked: Vec<Thread>,
    pub older_unread: Vec<Thread>,
    pending_thread_reads: VecDeque<(String, i64, bool)>,
    pub(super) read_backoff: HashMap<String, Instant>,
    pub unread_threads: i64,
    pub more_tracked: bool,
    pub result_page: usize,
    pub result_next: bool,
    pub result_term: Option<String>,
    pub typing: HashMap<String, (Instant, String)>,
    pub more_thread: bool,
    pub cache: HashMap<String, Timeline>,
    pub snippets: HashMap<String, Post>,
    pub jump: Option<String>,
    pub context: bool,
    pub after: Option<String>,
    pub arrivals: HashSet<String>,
    pub pending_newer: bool,
    pub unread: i64,
    pub crt: bool,
    pub generation: u64,
    pub mention: Option<String>,
    pub alerts: VecDeque<(String, String, Alert)>,
    pub(super) seen: VecDeque<String>,
    last_type: Option<(String, String, Instant)>,
    pub cfg: Value,
    pub edit_user: Option<User>,
    pub editor: matterflow::status::Editor,
    pub group: Vec<String>,
    pub members_page: usize,
    pub new_title: String,
    pub new_slug: String,
    pub private: bool,
    pub category: Option<Category>,
    pub folder_person: Option<Box<User>>,
    pub folder_partial: bool,
    pub folder_focus: bool,
    pub picker: Option<String>,
    pub thread_picker: bool,
    pub picker_query: String,
    pub picker_group: usize,
    pub more_custom: Option<usize>,
    pub tone: usize,
    pub meta_attempts: VecDeque<(String,Instant)>,
    pub viewer_thread: bool,
    pub viewer_lane: Option<ViewerLane>,
    pub viewer: Option<(Vec<FileInfo>, usize, f32)>,
}
impl Extra {
    pub fn topic(&self, id: &str) -> Option<&Thread> {
        self.tracked.iter().chain(&self.older_unread).find(|t| t.id == id)
    }
    pub(super) fn apply_thread_read(&mut self, root: &str, at: i64) {
        // The PUT uses an exclusive cursor. A later reply may already exist
        // or the topic may be off-page when the acknowledgement arrives.
        self.thread_notices.confirm(root, at.saturating_sub(1));
        let mut cleared = false;
        for t in self.tracked.iter_mut().chain(&mut self.older_unread).filter(|t|t.id==root) {
            if at < t.last_viewed_at { continue; }
            t.last_viewed_at = at;
            if at <= t.last_reply_at { continue; }
            cleared |= t.unread_replies > 0 || t.unread_mentions > 0;
            t.unread_mentions = 0;
            t.unread_replies = 0;
        }
        if cleared { self.unread_threads = (self.unread_threads - 1).max(0); }
        self.alerts.retain(|(_,_,a)| a.root != root || a.at >= at);
    }
    pub fn unread_topics(&self) -> impl Iterator<Item = &Thread> {
        self.tracked
            .iter()
            .chain(&self.older_unread)
            .filter(|v| v.unread_replies > 0 || v.unread_mentions > 0)
    }
    pub fn clear_panel(&mut self) {
        self.panel_error = None;
        self.profile_fields.clear();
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
        self.invite = None;
        self.members_more = false;
        self.roles_partial = false;
        self.more_thread = false;
    }
    pub fn team_reset(&mut self) {
        self.pending_status.clear();
        self.fetching_status.clear();
        self.unread=0;
        self.categories.clear();
        self.category_stale = false;
        self.tracked.clear();
        self.older_unread.clear();
        self.thread_notices = Default::default();
        self.pending_thread_reads.clear();
        self.read_backoff.clear();
        self.unread_threads = 0;
        self.more_tracked = false;
        self.cache.clear();
        self.snippets.clear();
        self.alerts.clear();
        self.trigger = None;
        self.form = None;
        self.submission = Value::Null;
        self.category = None;
        self.folder_person = None;
        self.folder_partial = false;
        self.viewer = None;
        self.picker = None;
        self.thread_picker = false;
        self.generation += 1;
    }
    pub fn pref(&self, c: &str, n: &str) -> Option<&str> {
        let index = self.pref_index.get_or_init(|| {
            let mut index: HashMap<String, HashMap<String, usize>> = HashMap::new();
            for (i, p) in self.prefs.iter().enumerate() {
                index
                    .entry(p.category.clone())
                    .or_default()
                    .entry(p.name.clone())
                    .or_insert(i);
            }
            index
        });
        self.prefs
            .get(*index.get(c)?.get(n)?)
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
    UnreadTopics(String, Vec<Thread>),
    ThreadRead(String, String, i64, bool, Result<()>),
    Folder(String, Box<Category>, Option<Error>),
    Trigger(Value, Box<Command>),
    Form(Value),
    Plugins(Vec<String>),
    Meeting(u64,Result<Option<url::Url>>),
    CallState(String, matterflow::api::CallSnapshot),
    Books(String, bool, usize, bool, Value),
    Avatar,
    Categories(String, Vec<Category>),
    Settings(Vec<Preference>, Value),
    Custom(usize, Vec<Emoji>),
    Presence(Vec<Presence>),
    Me(Box<User>),
    ProfileFields(String, Vec<(String, String)>),
    Profile(Box<User>),
    Changed(Box<Command>, Option<Channel>),
    Members(String, matterflow::api::ChannelRoster),
    InviteHits(String, String, Result<Vec<User>>),
    Invited(String, Vec<String>, Option<Error>),
    Directory(Vec<Channel>),
    Files(Vec<FileInfo>),
    Thread(String, bool, Vec<Post>),
    ThreadRange(String,bool,Vec<Post>),
    Tracked(String, Option<String>, Threads),
    Jump(String, String, WindowPage, Option<String>, bool),
    MissingOriginal(String),
    Clipboard(Vec<u8>, String),
}
// Mattermost counts replies with CreateAt > cursor, but mentions with
// CreateAt >= cursor. Use the first millisecond after the visible reply.
pub(super) fn thread_cursor(tail: i64, unread: bool) -> i64 {
    if unread { tail.saturating_sub(1) } else { tail.saturating_add(1) }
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
    pub fn cancel_download(&mut self) {
        self.cancel("download")
    }
    pub fn paste_image(&mut self, ch: String) {
        if self.running("clipboard") {
            return;
        }
        let seq = crate::ui::clipboard_sequence();
        self.run("clipboard", async move {
            let incoming = tokio::task::spawn_blocking(move || crate::ui::read_paste(seq))
                .await
                .map_err(|_| Error::LocalFile)??;
            match incoming {
                crate::ui::Pasted::Files(paths) => Ok(Reply::Picked(ch, Some(paths))),
                crate::ui::Pasted::Image(data) => Ok(Reply::Extra(Update::Clipboard(data, ch))),
            }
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
    pub fn typing(&mut self, root: String) {self.typing_in(self.chat.current.clone(),root)}
    pub fn typing_in(&mut self,channel:String,root:String){
        if self
            .chat
            .extra
            .last_type
            .as_ref()
            .is_some_and(|(ch, id, t)| {
                ch == &channel && id == &root && t.elapsed() < Duration::from_secs(3)
            })
            || self.chat.extra.cfg["EnableUserTypingMessages"] == "false"
        {
            return;
        }
        self.chat.extra.last_type = Some((channel.clone(), root.clone(), Instant::now()));
        if let Some(tx) = &self.typing {
            let _ = tx.try_send((channel.clone(), root));
        }
    }
    pub fn profile_user(&mut self, u: User) {
        if u.id.is_empty() {
            return;
        }
        let id = u.id.clone();
        self.chat.users.insert(id.clone(), u);
        self.profile(&id)
    }
    pub fn profile(&mut self, id: &str) {
        self.dismiss();
        let uid = id.to_owned();
        self.chat.panel = Panel::Profile(uid.clone());
        self.presence(vec![uid.clone()]);
        if let Some(a) = self.api.clone() {
            let own = uid == self.chat.me.id;
            let fields_api = a.clone();
            let target = uid.clone();
            // Starting a panel cancels all jobs belonging to the previous card.
            self.run("panel", async move {
                let u = if own {
                    a.me().await?
                } else {
                    a.profiles(&[uid]).await?.pop().ok_or(Error::Missing)?
                };
                Ok(Reply::Extra(Update::Profile(Box::new(u))))
            });
            // The extension is optional. Its permissions or latency must not block the card.
            self.run("profile-fields", async move {
                let fields = fields_api.profile_fields(&target).await.unwrap_or_default();
                Ok(Reply::Extra(Update::ProfileFields(target, fields)))
            });
        }
    }
    pub fn invite_query(&mut self) {
        self.cancel("invite-search");
        let (Some(a), Some(picker)) = (self.api.clone(), self.chat.extra.invite.as_mut()) else {
            return;
        };
        picker.error = None;
        picker.hits.clear();
        let term = picker.query.trim().to_owned();
        if term.trim_start_matches('@').trim().is_empty() {
            return;
        }
        let Some(channel) = self
            .chat
            .active()
            .filter(|v| matches!(v.kind.as_str(), "O" | "P"))
        else {
            return;
        };
        let team = channel.team_id.clone();
        let ch = channel.id.clone();
        self.run("invite-search", async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let hits = a.invite_candidates(&team, &ch, &term).await;
            if let Err(e @ (Error::Expired | Error::Terms)) = &hits {
                return Err(*e);
            }
            Ok(Reply::Extra(Update::InviteHits(ch, term, hits)))
        })
    }
    pub fn close_invite(&mut self) {
        self.cancel("invite-search");
        self.chat.extra.invite = None;
    }
    pub fn add_selected(&mut self) {
        if self.running("invite-add") || !matches!(self.chat.panel, Panel::Info) {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let Some(channel) = self
            .chat
            .active()
            .filter(|v| matches!(v.kind.as_str(), "O" | "P"))
        else {
            return;
        };
        let (ch, team, me) = (
            channel.id.clone(),
            channel.team_id.clone(),
            self.chat.me.id.clone(),
        );
        let Some(picker) = self.chat.extra.invite.as_ref() else {
            return;
        };
        let ids: Vec<_> = picker.selected.iter().map(|u| u.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        self.cancel("invite-search");
        self.run("invite-add", async move {
            let mut done = Vec::new();
            let mut error = None;
            for uid in ids {
                let cmd = Command::Join(ch.clone(), uid.clone(), true);
                match a.command(&team, &me, &cmd).await {
                    Ok(_) => done.push(uid),
                    Err(e @ (Error::Expired | Error::Terms)) => return Err(e),
                    Err(e) => {
                        error = Some(e);
                        break;
                    }
                }
            }
            Ok(Reply::Extra(Update::Invited(ch, done, error)))
        })
    }
    pub fn members(&mut self, more: bool) {
        if let Some(a) = self.api.clone() {
            if !more {
                self.dismiss();
                self.chat.channel_admins.clear();
                self.chat.panel = Panel::Info
            }
            let page = if more {
                self.chat.extra.members_page + 1
            } else {
                0
            };
            let ch = self.chat.current.clone();
            self.run("panel", async move {
                let list = a.channel_roster(&ch, page).await?;
                Ok(Reply::Extra(Update::Members(ch, list)))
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
    pub(super) fn reload_pins(&mut self) {
        if !matches!(self.chat.panel, Panel::Pinned) {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let ch = self.chat.current.clone();
        self.run("panel", async move {
            let posts = api.pinned(&ch).await?;
            Ok(Reply::Pins(ch, posts))
        });
    }
    pub fn collection(&mut self, panel: Panel) {
        if matches!(panel, Panel::Settings) {
            self.park_thread()
        }
        self.dismiss();
        self.chat.panel = panel;
        match self.chat.panel {
            Panel::Pinned => self.reload_pins(),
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
        self.jump_checked(pid, None)
    }
    pub fn jump_notice(&mut self, pid: String, channel: String) {
        self.jump_checked(pid, Some(channel))
    }
    fn jump_checked(&mut self, pid: String, expected: Option<String>) {
        if self.chat.feed.posts.iter().any(|p| {
            p.id == pid && expected.as_ref().is_none_or(|id| id == &p.channel_id)
                && p.channel_id == self.chat.current
                && p.delete_at == 0
                && (p.root_id.is_empty() || self.chat.inline(&p.channel_id))
        }) && !self.chat.parked_chat
            && matches!(self.chat.desk.page, Shelf::Chat)
        {
            self.cancel("jump");
            self.close_lookup();
            self.dismiss();
            self.chat.extra.jump = Some(pid);
            self.ctx.request_repaint();
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let flat = self
            .chat
            .channels
            .iter()
            .filter(|v| self.chat.inline_channel(v))
            .map(|v| v.id.clone())
            .collect::<HashSet<_>>();
        let known = self
            .chat
            .channels
            .iter()
            .map(|v| v.id.clone())
            .collect::<HashSet<_>>();
        self.run("jump", async move {
            let found = async {
                let p = a.get_post(&pid).await?;
                if p.id != pid || p.delete_at != 0 || expected.as_ref().is_some_and(|id| id != &p.channel_id) {
                    return Err(Error::Missing);
                }
                let ch = p.channel_id.clone();
                if !known.contains(&ch) {
                    return Err(Error::Forbidden);
                }
                let inline = flat.contains(&ch);
                let (center, reply) = if !inline && !p.root_id.is_empty() {
                    let root = a.get_post(&p.root_id).await?;
                    if root.id != p.root_id
                        || !root.root_id.is_empty()
                        || root.channel_id != ch
                        || root.delete_at != 0
                    {
                        return Err(Error::Missing);
                    }
                    (root, Some(pid.clone()))
                } else {
                    (p, None)
                };
                let anchor = center.id.clone();
                let (_, posts) = a.around_center(center, inline).await?;
                Ok(Update::Jump(anchor, ch, posts, reply, inline))
            }
            .await;
            match found {
                Err(Error::Missing | Error::Forbidden) => {
                    Ok(Reply::Extra(Update::MissingOriginal(pid)))
                }
                other => other.map(Reply::Extra),
            }
        });
    }
    pub fn save_folder(&mut self, mut cat: Category) {
        if self.running("command") || cat.display_name.trim().is_empty() {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        let me = self.chat.me.id.clone();
        let person = self.chat.extra.folder_person.clone();
        let retry = self.chat.extra.folder_partial;
        cat.display_name = cat.display_name.trim().to_owned();
        self.error = None;
        self.run("command", async move {
            if !cat.id.is_empty() && !retry {
                let mut fresh = a
                    .categories(&team)
                    .await?
                    .into_iter()
                    .find(|f| f.id == cat.id && f.kind == "custom")
                    .ok_or(Error::Missing)?;
                fresh.display_name = cat.display_name;
                let cmd = Command::Category(fresh);
                a.command(&team, &me, &cmd).await?;
                return Ok(Reply::Extra(Update::Changed(Box::new(cmd), None)));
            }
            if !retry {
                let created = a.new_category(&team, &me, &cat.display_name).await?;
                if created.id.is_empty()
                    || created.team_id != team
                    || created.user_id != me
                    || created.kind != "custom"
                {
                    return Err(Error::Protocol);
                }
                let selected = std::mem::take(&mut cat.channel_ids);
                cat = created;
                cat.channel_ids = selected;
            }
            let result: Result<()> = async {
                if let Some(u) = &person {
                    if u.id == me {
                        return Err(Error::Protocol);
                    }
                    let ch = a.direct(&me, &u.id).await?;
                    if ch.peer(&me) != Some(&u.id) {
                        return Err(Error::Protocol);
                    }
                    cat.channel_ids = vec![ch.id];
                }
                if !cat.channel_ids.is_empty() {
                    let state = Extra {
                        categories: a.categories(&team).await?,
                        ..Default::default()
                    };
                    if !state
                        .categories
                        .iter()
                        .any(|f| f.id == cat.id && f.kind == "custom")
                    {
                        return Err(Error::Missing);
                    }
                    let cmd = state.moved_many(&cat.channel_ids, &cat.id, None);
                    if matches!(&cmd,Command::Move(changes) if !changes.is_empty()) {
                        a.command(&team, &me, &cmd).await?;
                    }
                    if let Some(u) = &person {
                        a.command(
                            &team,
                            &me,
                            &Command::Preference(
                                "direct_channel_show".into(),
                                u.id.clone(),
                                Some("true".into()),
                            ),
                        )
                        .await?;
                    }
                    if !a.categories(&team).await?.iter().any(|f| {
                        f.id == cat.id
                            && cat.channel_ids.iter().all(|id| f.channel_ids.contains(id))
                    }) {
                        return Err(Error::Protocol);
                    }
                }
                Ok(())
            }
            .await;
            Ok(Reply::Extra(Update::Folder(
                team,
                Box::new(cat),
                result.err(),
            )))
        });
    }
    pub fn place_person(&mut self, person: User, key: String, local: bool) {
        if self.running("command") || person.id == self.chat.me.id {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        let me = self.chat.me.id.clone();
        let existing = self
            .chat
            .channels
            .iter()
            .find(|c| c.peer(&me) == Some(&person.id))
            .cloned();
        let show = self.chat.extra.pref("direct_channel_show", &person.id) == Some("false")
            || existing.is_none();
        self.chat.users.insert(person.id.clone(), person.clone());
        self.run("command", async move {
            let ch = match existing {
                Some(c) => c,
                None => api.direct(&me, &person.id).await?,
            };
            if ch.peer(&me) != Some(&person.id) {
                return Err(Error::Protocol);
            }
            if !local {
                let extra = Extra {
                    categories: api.categories(&team).await?,
                    ..Default::default()
                };
                if !extra.categories.iter().any(|v| {
                    v.id == key
                        && matches!(v.kind.as_str(), "custom" | "favorites" | "direct_messages")
                }) {
                    return Err(Error::Forbidden);
                }
                let cmd = extra.moved(&ch.id, &key, None);
                if matches!(&cmd,Command::Move(v) if !v.is_empty()) {
                    api.command(&team, &me, &cmd).await?;
                }
            }
            if show {
                api.command(
                    &team,
                    &me,
                    &Command::Preference(
                        "direct_channel_show".into(),
                        person.id,
                        Some("true".into()),
                    ),
                )
                .await?;
            }
            Ok(Reply::Placed(team, key, ch))
        })
    }
    pub fn command(&mut self, c: Command) {
        if matches!(&c, Command::RemoveCategory(_)) && self.chat.extra.category_stale {
            self.categories();
            return;
        }
        if let Command::RemoveCategory(id) = &c
            && !self.chat.extra.categories.iter().any(|a| {
                a.id == *id
                    && a.user_id == self.chat.me.id
                    && a.team_id == self.chat.team
                    && a.kind == "custom"
            })
        {
            self.error = Some(Error::Forbidden);
            return;
        }
        if matches!(&c,Command::Move(v) if v.is_empty()) {
            return;
        }
        if self.running("command") {
            return;
        }
        if let Command::Order(ids) = &c {
            let unique = ids.iter().collect::<HashSet<_>>();
            if ids.len() != unique.len()
                || ids.len() != self.chat.extra.categories.len()
                || !self.chat.extra.categories.iter().all(|v| {
                    v.user_id == self.chat.me.id
                        && v.team_id == self.chat.team
                        && unique.contains(&v.id)
                })
            {
                self.categories();
                return;
            }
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
        let e = &mut self.chat.extra;
        for id in ids {
            if !id.is_empty()
                && !e.fetching_status.contains(&id)
                && e.last_status
                    .get(&id)
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(8))
            {
                e.pending_status.insert(id);
            }
        }
    }
    pub(super) fn status_event(&mut self, id: String, status: String) {
        if id.is_empty()
            || !matches!(
                status.as_str(),
                "online" | "away" | "offline" | "dnd" | "ooo"
            )
        {
            return;
        }
        let e = &mut self.chat.extra;
        e.fetching_status.remove(&id);
        e.last_active.remove(&id);
        e.last_status.remove(&id);
        if status != "online"
            && (self.chat.users.contains_key(&id) || self.chat.found.iter().any(|u| u.id == id))
        {
            e.pending_status.insert(id.clone());
        }
        e.presence.insert(id, status);
    }
    fn tick_status(&mut self) {
        let now = std::time::SystemTime::now();
        let resumed = self
            .chat
            .extra
            .last_poll
            .replace(now)
            .and_then(|then| now.duration_since(then).ok())
            .is_some_and(|d| d.as_secs() >= 45);
        if !self.chat.online {
            return;
        }
        if resumed {
            self.cancel("presence");
            self.refresh_status();
        }
        if self.running("presence") || self.chat.extra.cfg["EnableUserStatuses"] == "false" {
            return;
        }
        if self.foreground
            && self
                .chat
                .extra
                .status_due
                .is_none_or(|t| t <= Instant::now())
        {
            let c = &self.chat;
            let mut users = vec![c.me.id.clone()];
            if let Panel::Profile(id) = &c.panel {
                users.push(id.clone())
            }
            users.extend(
                c.active()
                    .and_then(|ch| ch.peer(&c.me.id))
                    .map(String::from),
            );
            users.extend(
                c.lookup
                    .people
                    .iter()
                    .chain(&c.found)
                    .take(16)
                    .map(|u| u.id.clone()),
            );
            users.extend(
                c.channels
                    .iter()
                    .filter_map(|ch| ch.peer(&c.me.id).map(String::from))
                    .take(38),
            );
            users.extend(
                c.results
                    .iter()
                    .rev()
                    .take(12)
                    .chain(c.feed.posts.iter().rev().take(26))
                    .map(|p| p.user_id.clone()),
            );
            self.presence(users);
            self.chat.extra.status_due = Some(Instant::now() + Duration::from_secs(15));
        }
        if self.foreground
            && let Some(t) = self.chat.extra.status_due
        {
            self.ctx
                .request_repaint_after(t.saturating_duration_since(Instant::now()));
        }
        let Some(api) = self.api.clone() else { return };
        let e = &mut self.chat.extra;
        e.fetching_status.clear();
        if e.pending_status.is_empty() {
            return;
        }
        let ids = e
            .pending_status
            .iter()
            .take(100)
            .cloned()
            .collect::<Vec<_>>();
        for id in &ids {
            e.pending_status.remove(id);
            e.fetching_status.insert(id.clone());
            e.last_status.insert(id.clone(), Instant::now());
        }
        self.run("presence", async move {
            Ok(Reply::Extra(Update::Presence(api.statuses(&ids).await?)))
        });
    }
    pub(super) fn refresh_status(&mut self) {
        let e = &mut self.chat.extra;
        e.status_due = None;
        e.last_active.clear();
        e.presence.clear();
        e.last_status.clear();
        e.fetching_status.clear();
        e.pending_status.insert(self.chat.me.id.clone());
        e.pending_status.extend(
            self.chat
                .channels
                .iter()
                .filter_map(|ch| ch.peer(&self.chat.me.id).map(String::from))
                .take(250),
        );
        if let Panel::Profile(id) = &self.chat.panel {
            e.pending_status.insert(id.clone());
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
    pub fn categories(&mut self) {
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
    // The unread endpoint has its own cursor. Never replace pages the user
    // has already opened just to update their read positions.
    pub(super) fn sync_thread_counts(&mut self) {
        if self.chat.extra.tracked.len() <= PAGE && !self.running("more_discussions") {
            self.tracked();
            return;
        }
        let team = self.chat.team.clone();
        if team.is_empty() || !self.chat.extra.crt {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        self.read_sync.next_topics =
            Some(Instant::now() + Duration::from_secs(if self.foreground { 30 } else { 120 }));
        self.run("older-unread", async move {
            let unread = api.unread_topics(&team).await?;
            Ok(Reply::Extra(Update::UnreadTopics(team, unread)))
        });
    }
    pub fn tracked(&mut self) {
        self.cancel("older-unread");
        self.cancel("more_discussions");
        let team = self.chat.team.clone();
        if team.is_empty() || !self.chat.extra.crt {
            return;
        }
        if let Some(a) = self.api.clone() {
            self.read_sync.next_topics =
                Some(Instant::now() + Duration::from_secs(if self.foreground { 30 } else { 120 }));
            self.run("tracked", async move {
                let items = a.tracked_page(&team, None, PAGE).await?;
                Ok(Reply::Extra(Update::Tracked(team, None, items)))
            })
        }
    }
    // run() replaces an existing job with the same key. Serialize writes so
    // opening another conversation never cancels a previous read.
    pub fn read_discussion(&mut self, root: String, tail: i64, unread: bool) {
        if self.api.is_none() || self.chat.team.is_empty() || tail <= 0 { return; }
        if unread && matches!(&self.chat.panel, Panel::Thread(id) if id==&root) {
            // Do not immediately undo an explicit "unread" in a visible thread.
            self.receipts.thread = Some((root.clone(), tail));
        }
        let queue = &mut self.chat.extra.pending_thread_reads;
        if let Some((_, time, intent)) = queue.iter_mut().find(|(id,_,_)| id == &root) {
            *time = if !unread && !*intent { tail.max(*time) } else { tail };
            *intent = unread;
        } else {
            queue.push_back((root, tail, unread));
        }
        self.next_thread_read();
    }
    fn next_thread_read(&mut self) {
        if self.running("readthread") { return; }
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        while let Some((root, tail, unread)) = self.chat.extra.pending_thread_reads.pop_front() {
            if !unread && self.chat.extra.topic(&root).is_some_and(|t| t.last_viewed_at > tail) {
                continue;
            }
            self.run("readthread", async move {
                let at = thread_cursor(tail, unread);
                let result = a.read_thread(&team, &root, at).await;
                Ok(Reply::Extra(Update::ThreadRead(team, root, at, unread, result)))
            });
            break;
        }
    }
    pub(super) fn set_following(&mut self, id: &str, yes: bool) {
        for p in self.chat.results.iter_mut().chain(&mut self.chat.feed.posts).filter(|p| p.id==id) {
            p.is_following = Some(yes);
        }
        if !yes {
            let ex = &mut self.chat.extra;
            if ex.unread_topics().any(|t|t.id==id) {
                ex.unread_threads = (ex.unread_threads-1).max(0);
            }
            ex.tracked.retain(|t| t.id!=id);
            ex.older_unread.retain(|t| t.id!=id);
            ex.pending_thread_reads.retain(|(root,_,_)|root!=id);
            ex.alerts.retain(|(_,_,a)| a.root!=id || a.explicit);
        }
        self.tracked();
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
    pub fn next_replies(&mut self){
        if self.running("panel") || !self.chat.thread_ui.after{return}
        let Panel::Thread(id)=self.chat.panel.clone()else{return};
        let Some(p) = self.chat.thread_cursor_before_gap(&id) else {
            // Deleting every row in the old window also removes its cursor.
            self.latest_replies();
            return;
        };
        let (pid,ts)=(p.id.clone(),p.create_at);
        if let Some(a)=self.api.clone(){
            self.chat.thread_ui.during_fetch = Default::default();
            self.chat.thread_ui.fetching_newer = true;
            self.chat.thread_ui.check.begin();
            self.run("panel", async move {
                let page = a.thread_since(&id, ts, Some(&pid)).await?;
                Ok(Reply::Extra(Update::ThreadRange(id, false, page)))
            })
        }
    }
    pub fn thread_page(&mut self, older: bool) {
        if older && self.chat.thread_ui.failed && self.chat.thread_ui.fetching_newer {
            self.next_replies();
            return;
        }
        self.chat.thread_ui.fetching_newer = false;
        self.chat.thread_ui.during_fetch = Default::default();
        let Panel::Thread(id) = self.chat.panel.clone() else {
            return;
        };
        if !older {
            self.chat.check_thread_tail(0);
            self.chat.thread_ui.check.begin();
        }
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
            let view=&self.chat.thread_ui;
            let from=self.chat.thread_history.get(&id).map(|p|p.2.saturating_sub(1)).or_else(||(view.unread>=30).then_some(view.edge));
            let start=!older && view.opening;
            self.run("panel", async move {
                if start && let Some(edge)=from.filter(|t|*t>0)
                    && let Ok(mut list)=a.thread_since(&id,edge,None).await
                    && list.iter().any(|p|p.root_id==id && p.create_at>edge){
                    if let Some(first)=list.iter().find(|p|p.root_id==id).map(|p|(p.id.clone(),p.create_at))
                        && let Ok(before)=a.thread_page(&id,Some((&first.0,first.1))).await{
                        list.extend(before);
                    }
                    return Ok(Reply::Extra(Update::ThreadRange(id,true,list)))
                }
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
            Update::Folder(team, cat, err) => {
                if team != self.chat.team {
                    return;
                }
                let ex = &mut self.chat.extra;
                // The create endpoint has already acknowledged the category, even if a
                // subsequent move failed. Never paint a failed move as accepted.
                if !ex.categories.iter().any(|v| v.id == cat.id) {
                    let mut entry = (*cat).clone();
                    if err.is_some() {
                        entry.channel_ids.clear();
                    }
                    ex.categories.push(entry);
                }
                ex.folder_partial = err.is_some();
                ex.category = err.map(|_| *cat);
                if err.is_none() {
                    ex.folder_person = None;
                }
                self.error = err;
                self.channels();
                self.settings();
            }
            Update::CallState(channel, info) => {
                if self.chat.current == channel && matches!(self.chat.panel, Panel::Info) {
                    self.chat.extra.call_state = Some((channel, info))
                }
            }
            Update::Meeting(epoch,result) => {
                if let Some(m)=self.chat.extra.meeting.as_mut()
                    && epoch==self.serial_session && m.session==epoch && matches!(m.stage,meeting::Stage::Pending) {
                    m.stage=match result {Ok(url)=>meeting::Stage::Created(url),Err(e)=>meeting::Stage::Failed(e)};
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
                self.activity.update(&c);
                ex.cfg = c;
                ex.prefs = p;
                ex.pref_index.take();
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
                    self.cancel("split-page");
                    self.chat.split.loaded=false;
                    self.chat.split.error=None;
                    self.chat.extra.cache.clear();
                    self.chat.extra.snippets.clear();
                    self.chat.preview = Default::default();
                    if !self.chat.current.is_empty() {
                        self.open(self.chat.current.clone())
                    }
                    self.tracked()
                }
            }
            Update::Clipboard(bytes, ch) => {
                if self.chat.valid_slot(&ch) && !self.chat.outbox.contains_key(&ch) {
                    let files = self.chat.attached.entry(ch.clone()).or_default();
                    if files.len() < 10 {
                        files.push(Attachment {
                            stamp: None,
                            _lease: None,
                            id: rand::random(),
                            path: "Clipboard.png".into(),
                            uploaded: None,
                            image: Some(Arc::new(bytes)),
                        });
                        self.chat.drafts.file_added(&ch);
                    } else {
                        self.error = Some(Error::TooLarge);
                    }
                }
            }
            Update::Categories(t, list) => {
                if t == self.chat.team {
                    self.chat.extra.category_stale = false;
                    self.chat.extra.categories = list
                        .into_iter()
                        .filter(|f| f.user_id == self.chat.me.id && f.team_id == t)
                        .collect()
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
                let ex = &mut self.chat.extra;
                for p in list {
                    if ex.fetching_status.remove(&p.user_id) {
                        ex.last_active.remove(&p.user_id);
                        if p.status != "online" && p.last_activity_at > 0 {
                            ex.last_active.insert(p.user_id.clone(), p.last_activity_at);
                        }
                        if matches!(
                            p.status.as_str(),
                            "away" | "online" | "offline" | "dnd" | "ooo"
                        ) {
                            ex.presence.insert(p.user_id, p.status);
                        }
                    }
                }
                for id in ex.fetching_status.drain() {
                    ex.last_active.remove(&id);
                    ex.presence.remove(&id);
                }
            }
            Update::Me(mut u) => {
                if u.id != self.chat.me.id {
                    self.error = Some(Error::Protocol);
                    return;
                }
                self.ad.attach(&mut u);
                if !self.chat.extra.editor.dirty {
                    self.chat.extra.editor.reset(&u)
                }
                self.chat.users.insert(u.id.clone(), (*u).clone());
                self.chat.me = *u
            }
            Update::ProfileFields(id, rows) => {
                if matches!(&self.chat.panel,Panel::Profile(current) if current==&id) {
                    self.chat.extra.profile_fields = rows;
                }
            }
            Update::Profile(mut u) => {
                self.ad.attach(&mut u);
                if u.id == self.chat.me.id {
                    self.chat.me = (*u).clone();
                    if !self.chat.extra.editor.dirty {
                        self.chat.extra.editor.reset(&u)
                    }
                }
                self.chat.users.insert(u.id.clone(), *u);
            }
            Update::InviteHits(ch, term, result) => {
                if self.chat.current != ch || !matches!(self.chat.panel, Panel::Info) { return }
                let Some(picker) = self.chat.extra.invite.as_mut() else {return};
                if picker.query.trim() != term {return}
                match result {
                    Ok(mut hits) => {
                        hits.retain(|u| u.id != self.chat.me.id && !self.chat.found.iter().any(|m|m.id==u.id));
                        self.ad.decorate(&mut hits);
                        picker.hits = hits;
                    }
                    Err(e) => picker.error = Some(e),
                }
            }
            Update::Invited(ch, done, error) => {
                if self.chat.current != ch {return}
                if !done.is_empty() { self.room_stats(true) }
                if !matches!(self.chat.panel,Panel::Info) {return}
                let mut pending = self.chat.extra.invite.take();
                if let Some(p) = pending.as_mut() {
                    p.added += done.len();
                    p.selected.retain(|u| !done.contains(&u.id));
                    p.hits.retain(|u| !done.contains(&u.id));
                    p.error = error;
                }
                if !done.is_empty() {self.members(false)}
                if error.is_some() {self.chat.extra.invite = pending}
            }
            Update::Members(ch, mut list) => {
                if self.chat.current != ch || !matches!(self.chat.panel,Panel::Info) {return}
                self.chat.channel_admins.extend(list.admins);
                let mut known: HashSet<_> = self.chat.found.iter().map(|u|u.id.clone()).collect();
                list.users.retain(|u|known.insert(u.id.clone()));
                self.ad.decorate(&mut list.users);
                self.presence(list.users.iter().map(|u| u.id.clone()).collect());
                self.chat.extra.members_page = list.page;
                self.chat.extra.members_more = list.more && !list.users.is_empty();
                self.chat.extra.roles_partial |= list.incomplete;
                self.chat.found.extend(list.users);
                self.chat.found.sort_by_key(|u|!self.chat.channel_admins.contains(&u.id));
            }
            Update::Directory(ch) => self.chat.extra.directory = ch,
            Update::Files(f) => self.chat.extra.files = f,
            Update::ThreadRead(team, root, at, unread, result) => {
                if team == self.chat.team {
                    let ex = &mut self.chat.extra;
                    if let Err(e) = result {
                        self.receipts.thread = None;
                        let wait = Duration::from_secs(if e.uncertain() { 5 } else { 60 });
                        ex.read_backoff.retain(|_,t| *t > Instant::now());
                        ex.read_backoff.insert(root, Instant::now()+wait);
                        self.ctx.request_repaint_after(wait);
                        if matches!(e, Error::Unauthorized | Error::Expired | Error::Terms) {
                            self.error("readthread", e);
                            return;
                        }
                        self.error = Some(e);
                    } else {
                        ex.read_backoff.remove(&root);
                        if !unread { ex.apply_thread_read(&root, at); }
                        self.tracked();
                    }
                }
                self.next_thread_read();
            }
            Update::UnreadTopics(team, more) => {
                if team == self.chat.team {
                    let ex = &mut self.chat.extra;
                    // Only a complete, validated unread snapshot reaches this point.
                    let mut rows: HashMap<_, _> = more
                        .into_iter()
                        .filter(|t| !self.chat.removals.contains(&t.id))
                        .map(|t| (t.id.clone(), t))
                        .collect();
                    ex.unread_threads = rows.len() as i64;
                    // Disappearing from a complete unread list covers only
                    // the last known reply, never a later socket arrival.
                    for old in &ex.older_unread {
                        if !rows.contains_key(&old.id) {
                            ex.thread_notices.confirm(&old.id, old.last_reply_at);
                        }
                    }
                    for item in &mut ex.tracked {
                        if let Some(row) = rows.remove(&item.id) {
                            item.unread_replies = row.unread_replies;
                            item.unread_mentions = row.unread_mentions;
                            item.last_viewed_at = row.last_viewed_at;
                            item.last_reply_at = item.last_reply_at.max(row.last_reply_at);
                        } else {
                            if item.unread_replies > 0 || item.unread_mentions > 0 {
                                ex.thread_notices.confirm(&item.id, item.last_reply_at);
                            }
                            item.unread_replies = 0;
                            item.unread_mentions = 0;
                        }
                    }
                    ex.older_unread = rows.into_values().collect();
                    ex.older_unread
                        .sort_by_key(|t| std::cmp::Reverse(t.last_reply_at));
                    self.chat.check_thread_tail(0);
                }
            }
            Update::Tracked(team, cursor, t) => {
                if team != self.chat.team {
                    return;
                }
                let ex = &mut self.chat.extra;
                let mut batch = t.threads.unwrap_or_default();
                batch.retain(|t|!self.chat.removals.contains(&t.id)&&t.post.as_ref().is_none_or(|p|p.delete_at==0&&!self.chat.removals.contains(&p.id)));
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
                    if full && ex.tracked.len() > PAGE && t.total.is_some_and(|total| total > PAGE)
                    {
                        let count = ex.tracked.len().min(t.total.unwrap_or(PAGE));
                        let ids = batch.iter().map(|v| v.id.clone()).collect::<HashSet<_>>();
                        batch.extend(
                            ex.tracked
                                .drain(..)
                                .filter(|v| !ids.contains(&v.id))
                                .take(count - PAGE),
                        );
                    }
                    ex.tracked = batch;
                    if matches!(self.chat.panel, Panel::Tracked) {
                        ex.result_page = ex
                            .result_page
                            .min(ex.tracked.len().saturating_sub(1) / PAGE);
                    }
                }
                ex.more_tracked = full
                    && ex.tracked.len() < LIMIT
                    && t.total.is_none_or(|n| n > ex.tracked.len());
                ex.unread_threads = t.total_unread_threads;
                let fresh = ex
                    .tracked
                    .iter()
                    .filter(|t| t.unread_replies > 0 || t.unread_mentions > 0)
                    .count() as i64;
                ex.older_unread
                    .retain(|v| !ex.tracked.iter().any(|t| t.id == v.id));
                // A tracked page alone cannot tell which older topics were
                // read. Validate the full unread set before retiring notices.
                if (fresh < ex.unread_threads || !ex.older_unread.is_empty())
                    && !self.running("older-unread")
                    && let Some(a) = self.api.clone()
                {
                    self.run("older-unread", async move {
                        let v = a.unread_topics(&team).await?;
                        Ok(Reply::Extra(Update::UnreadTopics(team, v)))
                    });
                }
                self.chat.check_thread_tail(0);
                self.replay_reactions();
                self.profiles()
            }
            Update::ThreadRange(root, initial, mut posts) => {
                if !matches!(&self.chat.panel, Panel::Thread(id) if *id == root) {
                    return;
                }
                let cursor = |posts: &[Post]| posts.iter().rev()
                    .find(|p| p.root_id == root).map(|p| (p.create_at, p.id.clone()));
                let before = self.chat.thread_cursor_before_gap(&root)
                    .map(|p| (p.create_at, p.id.clone()));
                let full = posts.iter().filter(|p| p.root_id == root).count() >= 59;
                // A captured websocket tail must not certify a missing range.
                self.chat.thread_ui.range_edge = Some(
                    posts
                        .iter()
                        .filter(|p| p.root_id == root && p.channel_id == self.chat.current)
                        .map(|p| (p.create_at, p.id.clone()))
                        .max()
                        .unwrap_or_default(),
                );
                let pending = self.chat.thread_ui.during_fetch.finish(&mut posts, !full);
                let prev = self.chat.extra.more_thread;
                if (initial || self.chat.thread_ui.check.blocked()) && full
                    && let Some(end) = posts.iter().filter(|p| p.root_id == root)
                    .map(|p| (p.create_at, &p.id)).max()
                {
                    // A socket tail may arrive before the first history response.
                    // Do not advance the forward cursor across the unseen gap.
                    self.chat.results.retain(|p| p.id == root || (p.create_at, &p.id) <= end);
                }
                self.update_extra(Update::Thread(root.clone(), false, posts));
                // The response may itself contain a deleted root.
                if !matches!(&self.chat.panel, Panel::Thread(id) if *id == root) {
                    return;
                }
                let next = cursor(&self.chat.results);
                // At capacity, progression is determined by the cursor, not the
                // number of retained posts. Do not retry a stalled cursor forever.
                let advanced = next.is_some() && (initial || next > before);
                let view = &mut self.chat.thread_ui;
                view.after = (full || pending) && next.is_some();
                if (full || pending) && !advanced {
                    view.limited = true;
                    view.failed = true;
                    view.fetching_newer = view.after;
                }
                if !initial {
                    self.chat.extra.more_thread = prev || self.chat.results.len() >= LIMIT;
                }
            }
            Update::Thread(root, older, mut posts) => {
                // A tombstone consumes a row in the response even though it
                // is no longer present in the list of renderable posts.
                let full = posts.len() >= 60;
                let from_cursor =
                    self.chat.thread_ui.fetching_newer && self.chat.thread_ui.range_edge.is_some();
                let (delivered, cursor) =
                    self.chat.thread_ui.range_edge.take().unwrap_or_else(|| {
                        posts
                            .iter()
                            .filter(|p| p.root_id == root && p.channel_id == self.chat.current)
                            .map(|p| (p.create_at, p.id.clone()))
                            .max()
                            .unwrap_or_default()
                    });
                let tail = !older && self.chat.thread_ui.fetching_tail;
                let pending = self.chat.thread_ui.during_fetch.finish(&mut posts, tail);
                self.chat.clean_page(&mut posts);
                if !matches!(&self.chat.panel,Panel::Thread(id) if *id==root) {
                    return;
                }
                let ch = &self.chat.current;
                let mut merged = std::mem::take(&mut self.chat.results);
                if !older && std::mem::take(&mut self.chat.thread_ui.fetching_tail) {
                    // A disjoint tail is a new window. Never glue it to older replies.
                    merged.retain(|p|p.id==root);
                    let thread=&mut self.chat.thread_ui;
                    thread.smooth_tail = !pending;
                    thread.after = pending;
                    thread.opening=true;
                    thread.edge=0;
                    thread.unread=0;
                    thread.jump=None;
                }
                let previous = merged.len();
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
                let view = &mut self.chat.thread_ui;
                view.received_page = true;
                view.fetching_newer = false;
                view.failed = false;
                // Keep one bounded window, including the root. When paging
                // backwards, expose the opposite cursor for returning to now.
                view.limited = full && older && merged.len() == previous;
                self.chat.extra.more_thread = full && !view.limited;
                if merged.len() > LIMIT {
                    if older {
                        merged.truncate(LIMIT);
                        view.after = true;
                    } else {
                        let start = usize::from(merged[0].id == root);
                        let excess = merged.len() - LIMIT;
                        merged.drain(start..start + excess);
                        self.chat.extra.more_thread = true;
                    }
                }
                if self.chat.thread_ui.opening && self.chat.thread_ui.edge==0 && self.chat.thread_ui.unread>0 && let Some(first)=merged.iter().filter(|p|p.id!=root).rev().take(self.chat.thread_ui.unread).last(){self.chat.thread_ui.edge=first.create_at.saturating_sub(1);}
                self.chat.results = merged;
                if !older {
                    if delivered > 0 && delivered >= self.chat.thread_ui.check.confirmed {
                        self.chat.thread_ui.cursor_id = cursor;
                    }
                    self.chat.check_thread_tail(delivered);
                    // A terminal response containing only the root after a
                    // confirmed cursor can be valid if its sole successor
                    // was deleted. Never advance to an unconfirmed live row.
                    let check = &mut self.chat.thread_ui.check;
                    let edge = if from_cursor && delivered == 0 {
                        check.confirmed
                    } else {
                        delivered
                    };
                    check.finish_page(edge, !full && !pending);
                }
                self.replay_reactions();
                // The visible thread viewport, not a history fetch, advances the read marker.
                self.profiles()
            }
            Update::MissingOriginal(pid) => {
                self.chat.quotes.removed(&pid);
                self.error = Some(Error::Missing);
            }
            Update::Jump(pid, ch, mut window, reply, flat) => {
                self.chat.clean_page(&mut window.posts);
                if reply.as_ref().is_some_and(|id|self.chat.removals.contains(id)){self.error=Some(Error::Missing);return}
                let posts = &window.posts;
                if flat != self.chat.inline(&ch) {
                    self.jump(reply.unwrap_or(pid));
                    return;
                }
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
                self.activate_channel(ch, true);
                self.chat.install_window(window);
                self.receipts.progress.wake(false);
                self.chat.reading.loaded = true;
                self.replay_reactions();
                self.chat.extra.jump = Some(pid.clone());
                if let Some(target) = reply {
                    self.thread(pid);
                    self.chat.navigator.pending = Some(target);
                }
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
                        self.status_event(self.chat.me.id.clone(), v);
                    }
                    Command::Pin(id, pinned) => {
                        self.room_stats(true);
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
                        if matches!(self.chat.panel, Panel::Pinned) {
                            if !pinned {
                                self.chat.results.retain(|p| p.id != id);
                            }
                            if pinned || self.running("panel") {
                                self.reload_pins();
                            }
                        }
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
                    Command::Follow(id, yes) => self.set_following(&id, yes),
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
                    Command::RemoveCategory(id) => {
                        self.chat.extra.category = None;
                        self.chat.extra.categories.retain(|v| v.id != id);
                        self.categories()
                    }
                    Command::Move(..) | Command::Category(..) => {
                        self.chat.extra.category = None;
                        self.channels()
                    }
                    Command::ChatSound(ch, mode) => {
                        if let Some(m) = self.chat.members.get_mut(&ch) {
                            m.notify_props["desktop_sound"] = mode.into();
                        }
                        self.channels()
                    }
                    Command::ChatAlerts(ch, mode) => {
                        if let Some(m) = self.chat.members.get_mut(&ch) {
                            m.notify_props["desktop"] = mode.into();
                        }
                        self.channels()
                    }
                    Command::Mute(ch, mute) => {
                        if let Some(m) = self.chat.members.get_mut(&ch) {
                            m.notify_props["mark_unread"] =
                                if mute { "mention" } else { "all" }.into();
                        }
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
                        } else if self.chat.current == ch {
                            self.room_stats(true);
                            if matches!(self.chat.panel, Panel::Info) {self.members(false)}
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
    // A pin can be collapsed into a narrow strip. Only suppress alerts for
    // an actual conversation, drawn in this account in the last root frame.
    pub(crate) fn open_chat_suppresses(&self, channel: &str, root: &str) -> bool {
        let c = &self.chat;
        if c.signals.active || !self.foreground || c.parked_chat {
            return false;
        }
        let in_feed = root.is_empty() || !c.extra.crt || c.inline(channel);
        if channel == c.current {
            return in_feed || matches!(&c.panel, Panel::Thread(id) if id == root);
        }
        in_feed && c.pinned(channel) && c.split.loaded && !c.split.closing
            && !c.split.reconnecting && c.split.error.is_none()
            && c.desk.page == Shelf::Chat
            && c.extra.cache.get(channel).is_some_and(|t| t.newer.is_none())
            && c.split.last_visible_frame.is_some_and(|frame| {
                self.ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT).saturating_sub(frame) <= 1
            })
    }
    pub(super) fn reaction(&mut self, r: &Reaction, remove: bool) {
        if !remove&&r.user_id!=self.chat.me.id&&self.chat.signals.rules[alerts::REACTION]>0
 && !self.chat.extra.reaction_log.iter().rev().find(|(v,_)|v==r).is_some_and(|(_,deleted)|!*deleted)
 && let Some(p)=self.chat.feed.posts.iter().chain(self.chat.extra.cache.values().flat_map(|t|t.posts.iter())).chain(&self.chat.results).find(|p| p.id==r.post_id&&p.user_id==self.chat.me.id&&p.delete_at==0)
 && !self.open_chat_suppresses(&p.channel_id, "")
 && self.chat.extra.presence.get(&self.chat.me.id).is_none_or(|v|v!="dnd")
 && self.chat.members.get(&p.channel_id).is_some_and(|m|m.notify_props["desktop"]!="none"&&m.notify_props["mark_unread"]!="mention")
 && self.chat.me.notify_props["desktop"]!="none" && self.chat.extra.alerts.len()<32{
 self.chat.extra.alerts.push_back((p.channel_id.clone(),p.id.clone(),Alert{root:if p.root_id.is_empty(){p.id.clone()}else{p.root_id.clone()},event:alerts::REACTION,explicit:false,audible:false,enqueued:Instant::now(),user:r.user_id.clone(),channel:p.channel_id.clone(),at:alerts::now(),body:String::new(),attachment:None,reply:false}));
 }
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
    pub(super) fn merge(&mut self, p: Post) {
        self.merge_event(p, true);
    }
    pub(super) fn merge_event(&mut self, mut p: Post, new: bool) {
        if p.delete_at>0{self.chat.deleted_at(matterflow::removals::Position::from_post(&p));return}
        if self.chat.removals.contains(&p.id){return}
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

        if !p.root_id.is_empty() && !self.chat.inline(&p.channel_id) {
            if let Some(parent) = self.chat.feed.posts.iter_mut().find(|r| r.id == p.root_id) {
                parent.reply_count = parent.reply_count.max(1);
                self.chat.feed.version += 1
            }
            self.refresh_at
                .get_or_insert(Instant::now() + Duration::from_millis(650));
        } else {
            if !new && !self.chat.feed.posts.iter().any(|old| old.id == p.id) {
                // An edit outside the current range must never create a new
                // first row separated from the loaded page by a history gap.
                self.chat.feed.note_edit(&p);
                return;
            }
            if self.chat.extra.context
                && self
                    .chat
                    .feed
                    .posts
                    .last()
                    .is_some_and(|last| last.create_at < p.create_at)
                && !self.chat.feed.posts.iter().any(|q| q.id == p.id)
            {
                if self.chat.extra.arrivals.len() < 1000 {
                    self.chat.extra.arrivals.insert(p.id.clone());
                }
                self.chat.extra.pending_newer = true;
            } else {
                if self.chat.browsing && p.user_id!=self.chat.me.id && self.chat.extra.arrivals.len()<1000 && self.chat.feed.posts.last().is_some_and(|last|last.create_at<p.create_at){self.chat.extra.arrivals.insert(p.id.clone());}
                self.chat.feed.upsert(p)
            }
        }
    }
    pub(super) fn received(&mut self, p: &Post, new: bool) {
        let inline = self.chat.inline(&p.channel_id);
        if self.chat.peek.is_some() && (inline || p.root_id.is_empty()) {
            let pending = self.running("peek");
            if let Some(peek) = &mut self.chat.peek {
                peek.receive(p, new, pending);
            }
        }
        self.remember_preview(p);
        self.chat.track_signal(p);
        let ch = &p.channel_id;
        let fetching_side = self.chat.split.id == *ch && self.running("split-page");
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
        if let Some(t) = ex.cache.get_mut(ch)
            && (inline || p.root_id.is_empty())
        {
            if (new && (t.newer.is_none() || t.refreshing())) || t.posts.iter().any(|old| old.id == p.id) {
                t.upsert(p.clone());
            } else if (!new && fetching_side)
                || (t.newer.is_some() && self.chat.split.id == *ch && self.chat.split.advancing)
            {
                self.chat.split.during_fetch.observe(p, new);
            } else if !new {
                t.note_edit(p);
            }
        }
        if self.chat.current == *ch {
            ex.typing.remove(&p.user_id);
        }
        if !new || p.delete_at!=0 || p.user_id == self.chat.me.id || ex.seen.contains(&p.id) {
            return;
        }
        self.notify_post(p, false);
    }

    // Recovery uses the same notification policy, without applying a live
    // post twice to history, mention counters, or the user's read position.
    pub(super) fn notify_post(&mut self, p: &Post, recovered: bool) {
        let ch = &p.channel_id;
        let inline = self.chat.inline(ch);
        let classification = self.chat.classify(p);
        let kind = self
            .chat
            .channels
            .iter()
            .find(|c| c.id == p.channel_id)
            .map_or("", |ch| ch.kind.as_str());
        let tagged =
            self.chat.signals.accepts(classification) || self.chat.signals.dm_at && kind == "D";
        let suppress_open = self.open_chat_suppresses(ch, &p.root_id);
        let already_read = self
            .chat
            .notice_seen(&p.channel_id, &p.root_id, p.create_at);
        let ex = &mut self.chat.extra;
        if ex.seen.contains(&p.id) {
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
        if !inline
            && self
                .chat
                .signals
                .thread_quiet(&self.chat.dm_scope, &p.root_id)
        {
            return;
        }
        let mention = if recovered {
            tagged
                && self
                    .chat
                    .members
                    .get(ch)
                    .is_some_and(|m| m.mention_count > 0)
        } else {
            ex.mention.as_ref() == Some(&p.id)
        };
        let thread = !p.root_id.is_empty() && ex.topic(&p.root_id).is_some();
        let m = self.chat.members.get(ch);
        let notify = m
            .and_then(|m| m.notify_props["desktop"].as_str())
            .filter(|v| *v != "default")
            .or_else(|| self.chat.me.notify_props["desktop"].as_str())
            .unwrap_or("mention");
        if already_read || m.is_some_and(|m| m.muted()) {
            return;
        }
        if notify != "none"
            && (p.props["silent_notification"] != true || p.props["force_notification"] == true)
            && p.props["suppress_notifications"] != true
            && p.props["disable_notifications"] != true
            && (mention || thread || direct || notify == "all")
            && ex.presence.get(&self.chat.me.id).is_none_or(|v| v != "dnd")
            && !suppress_open
        {
            let sensitive = p.props["is_burn_on_read"] == true
                || p.kind.contains("burn_on_read")
                || p.props["is_sensitive"] == true;
            ex.alerts.push_back((
                ch.clone(),
                p.id.clone(),
                Alert {
                    root: if inline { String::new() } else { p.root_id.clone() },
 event:if p.system_notice(){alerts::SYSTEM}
 else if !inline&&!p.root_id.is_empty()&&tagged{alerts::THREAD_AT}
 else if classification!=alerts::CHANNEL{classification}
 else if thread&&!inline{alerts::FOLLOW}
 else if kind=="G"{alerts::GROUP}
 else if direct{alerts::DM}else{alerts::CHANNEL},
 explicit:tagged,audible:false,
                    enqueued: Instant::now(),
                    user: p.user_id.clone(),
                    at: p.create_at,
                    channel: ch.clone(),
                    attachment: if sensitive {
                        None
                    } else {
                        AttachmentType::for_post(p)
                    },
                    body: if sensitive {
                        String::new()
                    } else {
                        p.message.chars().take(360).collect()
                    },
                    reply: !inline && !p.root_id.is_empty(),
                },
            ));

        }
        if !recovered
            && mention
            && let Some(m) = self.chat.members.get_mut(ch)
        {
            m.mention_count += 1;
            if p.root_id.is_empty()
                && let Some(n) = &mut m.mention_count_root
            {
                *n += 1;
            }
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.cancel("catch-notices");
        self.cancel("link");
        self.chat.pending_link = None;
        self.reset_receipts();
        self.cancel("quote");
        self.chat.quotes = Default::default();
        self.close_lookup();
        for key in [
            "restorepoint",
            "reminder",
            "findemoji",
            "worklist",
            "schedule-list",
            "profiles",
            "groups",
            "submit",
            "photo",
            "plugins",
            "ktalk",
            "tracked",
            "older-unread",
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
        self.chat.desk.reset_queue();
        self.cancel("previews");
        self.chat.preview = Default::default();
        self.chat.extra = Default::default();
        self.chat.navigator = Default::default();
        self.cancel("missed");
        self.cancel("reference-groups");
        self.cancel("reference-members");
        self.serial_session += 1;
        self.chat.pending_profiles.clear();
        self.chat.users.clear();
        self.chat
            .users
            .insert(self.chat.me.id.clone(), self.chat.me.clone());
        self.reload_me()
    }
    pub(super) fn tick_extra(&mut self) {
        self.tick_status();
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
            .retain(|_, (t, _)| t.elapsed().as_secs() < 5);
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
    pub root: String,
 pub event:usize,pub explicit:bool,pub audible:bool,
    pub enqueued: Instant,
    pub user: String,
    pub channel: String,
    pub at: i64,
    pub body: String,
    pub attachment: Option<AttachmentType>,
    pub reply: bool,
}

#[test]
fn channel21_late_results_and_partial_invites() {
    let mut s = Controller::new(egui::Context::default(), false);
    s.chat.current = "one".into();
    s.chat.panel = Panel::Info;
    let user = |id: &str| User {
        id: id.into(),
        username: id.into(),
        ..Default::default()
    };
    s.chat.extra.invite = Some(Invite {
        query: "new".into(),
        selected: vec![user("a"), user("b")],
        ..Default::default()
    });
    for (ch, term) in [("two", "new"), ("one", "old")] {
        s.update_extra(Update::InviteHits(
            ch.into(),
            term.into(),
            Ok(vec![user("x")]),
        ));
        assert!(s.chat.extra.invite.as_ref().unwrap().hits.is_empty());
    }
    s.chat.found.push(user("existing"));
    s.update_extra(Update::InviteHits(
        "one".into(),
        "new".into(),
        Ok(vec![user("b"), user("existing")]),
    ));
    assert_eq!(s.chat.extra.invite.as_ref().unwrap().hits.len(), 1);
    s.update_extra(Update::Invited(
        "one".into(),
        vec!["a".into()],
        Some(Error::Forbidden),
    ));
    let p = s.chat.extra.invite.as_ref().unwrap();
    assert_eq!(p.error, Some(Error::Forbidden));
    assert_eq!(p.added, 1);
    assert_eq!(p.selected.len(), 1);
    assert_eq!(p.selected[0].id, "b");
    s.dismiss();
    assert!(s.chat.extra.invite.is_none());
}

#[derive(Clone, Copy)]
pub enum ViewerLane { Peek(u64), Pinned(u64) }

#[test]
fn macos_side_chat_alerts_follow_actual_visibility() {
    let ctx = egui::Context::default();
    let mut s = Controller::new(ctx.clone(), false);
    s.isolated = true;
    s.foreground = true;
    let c = &mut s.chat;
    c.me.id = "me".into();
    c.current = "main".into();
    c.signals.active = false;
    c.channels.push(Channel { id: "side".into(), kind: "D".into(), ..Default::default() });
    c.members.insert("side".into(), Membership::default());
    c.extra.cache.entry("side".into()).or_default();
    s.pin_side("side".into());
    s.chat.split.loaded = true;
    let send = |s: &mut Controller, n: i64| {
        s.received(&Post {
            id: n.to_string(), channel_id: "side".into(), user_id: "other".into(),
            message: "test".into(), create_at: n, ..Default::default()
        }, true);
        s.chat.extra.alerts.pop_front().is_some()
    };
    assert!(send(&mut s, 1));
    s.chat.split.last_visible_frame = Some(ctx.cumulative_frame_nr());
    assert!(!send(&mut s, 2));
    s.chat.signals.active = true;
    assert!(send(&mut s, 3));
    s.chat.signals.active = false;
    s.foreground = false;
    assert!(send(&mut s, 4));
    s.foreground = true;
    for _ in 0..2 {
        let _ = ctx.run(Default::default(), |_| {});
    }
    assert!(send(&mut s, 5));
}
