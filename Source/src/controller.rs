#[path = "conversation.rs"]
pub mod conversation;
#[path = "planner.rs"]
pub mod planner;
#[path = "quote.rs"]
pub mod quote;
use planner::*;
#[path = "actions.rs"]
mod actions;
pub use actions::Alert;
use actions::*;
use eframe::egui;
use matterflow::{
    api::{Api, Error, PAGE, Result, Session, Site},
    model::*,
    realtime::{self, Event},
    timeline::{Drafts, LIMIT, Timeline},
    vault,
};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc, task::JoinHandle};
use zeroize::Zeroizing;

#[derive(Default)]
pub struct Form {
    pub address: String,
    pub name: String,
    pub password: Zeroizing<String>,
    pub code: Zeroizing<String>,
    pub remember: bool,
    pub site: Option<Site>,
    pub busy: bool,
    pub saved: bool,
    pub mfa: bool,
    pub oauth: bool,
    pub client_id: String,
    pub callback: String,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Delivery {
    Uploading,
    Sending,
    Retry,
    Failed(Error),
    Unknown,
}
#[derive(Clone)]
pub struct Attachment {
    pub path: std::path::PathBuf,
    pub image: Option<std::sync::Arc<Vec<u8>>>,
    pub uploaded: Option<String>,
}
pub struct Pending {
    pub quote: Option<String>,
    pub wire: String,
    pub started: Instant,
    pub file: Option<Vec<Attachment>>,
    pub text: String,
    pub key: String,
    pub root: String,
    pub state: Delivery,
}
#[derive(Default, Clone)]
pub enum Panel {
    #[default]
    Closed,
    Search,
    Thread(String),
    People,
    Profile(String),
    Info,
    Settings,
    Directory,
    Files,
    Tracked,
    Books,
    Pinned,
    Saved,
}
pub fn slot(ch: &str, root: &str) -> String {
    if root.is_empty() {
        ch.into()
    } else {
        format!("{ch}:{root}")
    }
}
#[derive(Default)]
pub struct ThreadUi {
    pub failed: bool,
    pub search: bool,
    pub query: String,
    pub author: String,
    pub focus: bool,
    pub expanded: bool,
    pub detached: bool,
    pub full_root: bool,
    pub jump: Option<String>,
    pub selected: Option<String>,
    pub limited: bool,
    pub editor_focus: bool,
    pub preview: bool,
    pub hits: Vec<String>,
    pub signature: u64,
}
#[derive(Default)]
pub struct Chat {
    pub dm_scope: String,
    pub inline_dm: bool,
    pub guard_read: bool,
    pub parked_threads: HashMap<String, (String, bool)>,
    pub reminder: Option<Plan>,
    pub reminder_error: Option<Error>,
    pub reminder_ack: Option<(String, i64, Instant)>,
    pub quotes: quote::Cache,
    pub parked_chat: bool,
    pub retired_alerts: Vec<(String, Option<String>)>,
    pub list_focus: bool,
    pub pending_edit: Option<(String, String)>,
    pub thread_ui: ThreadUi,
    pub lookup: Lookup,
    pub order_ack: Option<Vec<String>>,
    pub desk: Desk,
    pub extra: Extra,
    pub me: User,
    pub teams: Vec<Team>,
    pub team: String,
    pub channels: Vec<Channel>,
    pub members: HashMap<String, Membership>,
    pub users: HashMap<String, User>,
    pending_profiles: HashSet<String>,
    pub attached: HashMap<String, Vec<Attachment>>,
    pub saved_file: Option<String>,
    pub downloads: matterflow::downloads::History,
    pub current: String,
    pub feed: Timeline,
    pub drafts: Drafts,
    pub outbox: HashMap<String, Pending>,
    pub epoch: u64,
    pub more: bool,
    pub loading: bool,
    pub listing: bool,
    pub online: bool,
    pub ws_error: Option<(Error, u64)>,
    pub panel: Panel,
    pub results: Vec<Post>,
    pub found: Vec<User>,
    pub query: String,
    pub filter: String,
    pub edit: Option<(String, String)>,
    pub delete: Option<String>,
    pub anchor: Option<(String, f32)>,
    pub just_opened: bool,
    pub confirmed: Option<Instant>,
    pub last_visible: Option<(String, f32)>,
    pub go_end: bool,
}
impl Chat {
    pub fn unread_count(&self, ch: &Channel) -> i64 {
        self.members.get(&ch.id).map_or(0, |m| {
            let pending = if self.collapsed(ch) {
                ch.total_msg_count_root.saturating_sub(m.msg_count_root)
            } else {
                ch.total_msg_count.saturating_sub(m.msg_count)
            };
            pending.max(m.mention_count).max(0)
        })
    }
    pub fn active(&self) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == self.current)
    }
    pub fn name(&self, id: &str) -> String {
        self.users
            .get(id)
            .map(User::title)
            .unwrap_or_else(|| format!("@{}", short(id)))
    }
    pub fn valid_slot(&self, key: &str) -> bool {
        if let Some((ch, root)) = key.split_once(':') {
            self.current == ch
                && !root.is_empty()
                && matches!(&self.panel,Panel::Thread(id) if id==root)
                && self.results.iter().any(|p| {
                    p.id == root && p.root_id.is_empty() && p.channel_id == ch && p.delete_at == 0
                })
        } else {
            key == self.current && !key.is_empty()
        }
    }
    pub fn close(&mut self) {
        if matches!(&self.panel,Panel::Profile(id) if *id==self.me.id) && self.extra.editor.dirty {
            self.extra.editor.reset(&self.me)
        }
        self.thread_ui = Default::default();
        self.panel = Panel::Closed;
        self.extra.clear_panel();
        self.results.clear();
        self.found.clear();
        self.query.clear()
    }
    fn reset_feed(&mut self) {
        self.guard_read = false;
        self.extra.jump = None;
        self.extra.typing.clear();
        self.extra.context = false;
        self.epoch = self.epoch.wrapping_add(1);
        self.current.clear();
        self.feed = Timeline::default();
        self.more = false;
        self.loading = false;
        self.anchor = None;
        self.last_visible = None;
        self.go_end = false;
        self.close();
        self.edit = None;
        self.delete = None;
        self.confirmed = None;
    }
    fn remove(&mut self, id: &str) {
        self.parked_threads.remove(id);
        self.reminder = None;
        self.pending_edit = None;
        self.quotes = Default::default();
        self.retired_alerts.push((id.into(), None));
        let prefix = format!("{id}:");
        self.drafts.clear_threads(&prefix);
        self.outbox.retain(|key, _| !key.starts_with(&prefix));
        self.attached.retain(|key, _| !key.starts_with(&prefix));
        self.desk.drafts.retain(|p| p.channel_id != id);
        self.desk.planned.retain(|p| p.channel_id != id);
        self.desk.last_channels.retain(|ch| ch != id);
        self.desk.anchors.remove(id);
        self.desk.previews.clear();
        if self
            .desk
            .dialog
            .as_ref()
            .is_some_and(|d| d.post.channel_id == id)
        {
            self.desk.dialog = None;
        }
        self.extra.viewer = None;
        self.extra.alerts.retain(|(ch, _, _)| ch != id);
        self.extra.cache.remove(id);
        self.extra.snippets.remove(id);
        self.extra
            .tracked
            .retain(|t| t.post.as_ref().is_some_and(|p| p.channel_id != id));
        self.clamp_tracked_page();
        self.extra.generation += 1;
        self.channels.retain(|c| c.id != id);
        self.members.remove(id);
        self.results.retain(|p| p.channel_id != id);
        self.attached.remove(id);
        self.drafts.clear(id);
        self.outbox.remove(id);
        if self.current == id {
            self.reset_feed()
        }
    }
    fn clamp_tracked_page(&mut self) {
        if matches!(self.panel, Panel::Tracked) {
            self.extra.result_page = self
                .extra
                .result_page
                .min(self.extra.tracked.len().saturating_sub(1) / PAGE);
        }
    }
    fn reconcile(&mut self, posts: &[Post]) {
        if self.outbox.is_empty() {
            return;
        }
        for p in posts {
            if p.user_id == self.me.id && !p.id.is_empty() && !p.pending_post_id.is_empty() {
                self.confirm(&slot(&p.channel_id, &p.root_id), &p.pending_post_id)
            }
        }
    }
    fn confirm(&mut self, ch: &str, key: &str) {
        if self.outbox.get(ch).is_some_and(|p| p.key == key) {
            self.outbox.remove(ch);
            if ch == self.current {
                self.confirmed = Some(Instant::now());
                self.go_end = true;
            }
        }
    }
    fn deleted(&mut self, ch: &str, id: &str) {
        self.quotes.removed(id);
        self.retired_alerts.push((ch.into(), Some(id.into())));
        if self.pending_edit.as_ref().is_some_and(|p| p.0 == id) {
            self.pending_edit = None;
        }
        if self.current == ch {
            self.feed.delete(id.into());
        }
        if self.extra.snippets.get(ch).is_some_and(|p| p.id == id) {
            self.extra.snippets.remove(ch);
        }
        if let Some(feed) = self.extra.cache.get_mut(ch) {
            feed.delete(id.to_owned())
        }
        self.extra.viewer = None;
        self.extra.alerts.retain(|(_, p, _)| p != id);
        self.extra.tracked.retain(|t| t.id != id);
        self.clamp_tracked_page();
        self.extra.generation += 1;
        self.results.retain(|p| p.id != id);
        self.lookup.posts.retain(|p| p.id != id);
        self.lookup.files.retain(|p| p.post_id != id);
        if self.edit.as_ref().is_some_and(|(key, _)| key == id) {
            self.edit = None
        }
        if matches!(&self.panel,Panel::Thread(key) if key==id) {
            self.close()
        }
        let key = slot(ch, id);
        self.drafts.clear(&key);
        self.attached.remove(&key);
        self.outbox.remove(&key);
    }
}
#[derive(Default)]
pub struct Lookup {
    pub active: bool,
    pub focus: bool,
    pub scope: Option<String>,
    pub kind: usize,
    pub people: Vec<User>,
    pub channels: Vec<Channel>,
    pub posts: Vec<Post>,
    pub files: Vec<FileInfo>,
    pub next: bool,
    pub page: usize,
    pub failed: bool,
}
const LOOKUPS: [&str; 4] = [
    "lookup-people",
    "lookup-channels",
    "lookup-posts",
    "lookup-files",
];
enum Reply {
    Reminder,
    Quote(String, quote::State),
    LookupPeople(Vec<User>),
    LookupChannels(Vec<Channel>),
    LookupPosts(Vec<Post>, bool, usize),
    LookupFiles(Vec<FileInfo>),
    Work(WorkReply),
    Extra(Update),
    Restore(Option<(Api, User)>),
    Site(Site),
    Auth(Api, User, bool),
    Logout(bool),
    Teams(Vec<Team>),
    Channels(String, Vec<Channel>, Vec<Membership>),
    Profiles(Vec<User>),
    Page(String, bool, Vec<Post>),
    Sent(String, String, Result<Post>),
    Edited(Post),
    Deleted(String, String),
    Reacted(Reaction, bool),
    Viewed(String, i64),
    Results(Vec<Post>, usize, bool, Option<String>),
    People(Vec<User>),
    Direct(Channel),
    Checked,
    Picked(String, Option<Vec<std::path::PathBuf>>),
    Uploaded(String, String, Result<Vec<String>>),
    Saved(Option<matterflow::downloads::Record>),
}
type Envelope = (&'static str, u64, Result<Reply>);
pub struct Controller {
    pub isolated: bool,
    pub slot: u8,
    pub progress: Progress,
    pub thread_progress: Progress,
    pub saving: Progress,
    typing: Option<mpsc::Sender<(String, String)>>,
    pub serial_session: u64,
    pub form: Form,
    pub chat: Chat,
    pub api: Option<Api>,
    pub error: Option<Error>,
    pub confirm_logout: bool,
    ctx: egui::Context,
    pub rt: Runtime,
    tx: mpsc::Sender<Envelope>,
    rx: mpsc::Receiver<Envelope>,
    jobs: HashMap<&'static str, (u64, JoinHandle<()>)>,
    serial: u64,
    live: Option<(mpsc::Receiver<Event>, JoinHandle<()>)>,
    refresh_at: Option<Instant>,
    list_at: Option<Instant>,
    check_at: Instant,
    pub remote_logout_failed: bool,
    pub saved_ok: bool,
    pub paused: bool,
    pub foreground: bool,
    pub last_read: String,
}
impl Controller {
    pub fn new(ctx: egui::Context, restore: bool) -> Self {
        let (tx, rx) = mpsc::channel(64);
        let mut s = Self {
            isolated: !restore,
            slot: 0,
            progress: Default::default(),
            thread_progress: Default::default(),
            saving: Default::default(),
            typing: None,
            serial_session: 0,
            ctx,
            rt: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(3)
                .enable_all()
                .build()
                .unwrap(),
            tx,
            rx,
            jobs: Default::default(),
            serial: 0,
            form: Form {
                remember: true,
                ..Default::default()
            },
            chat: Default::default(),
            api: None,
            error: None,
            confirm_logout: false,
            live: None,
            refresh_at: None,
            list_at: None,
            check_at: Instant::now(),
            remote_logout_failed: false,
            saved_ok: false,
            paused: false,
            foreground: true,
            last_read: String::new(),
        };
        if restore {
            s.restore()
        }
        s
    }
    fn run(
        &mut self,
        key: &'static str,
        work: impl Future<Output = Result<Reply>> + Send + 'static,
    ) {
        self.cancel(key);
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.serial += 1;
        let serial = self.serial;
        let job = self.rt.spawn(async move {
            let result = work.await;
            if tx.send((key, serial, result)).await.is_ok() {
                ctx.request_repaint()
            }
        });
        self.jobs.insert(key, (serial, job));
    }
    pub fn running(&self, key: &str) -> bool {
        self.jobs.contains_key(key)
    }
    fn cancel(&mut self, key: &str) {
        if key == "panel" {
            for other in ["directory-people", "directory-channels", "directory-files"] {
                self.cancel(other);
            }
        }

        if let Some((_, job)) = self.jobs.remove(key) {
            job.abort()
        }
    }
    pub fn restore(&mut self) {
        self.form.busy = true;
        self.error = None;
        if self.isolated {
            self.form.busy = false;
            return;
        }
        let slot = self.slot;
        self.form.saved = true;
        self.run("auth", async move {
            let Some(s) = vault::load(slot)? else {
                return Ok(Reply::Restore(None));
            };
            Self::resume(s).await
        })
    }
    async fn resume(s: Session) -> Result<Reply> {
        let api = Api::restore(&s)?;
        let me = api.me().await?;
        if me.id != s.user_id {
            return Err(Error::Expired);
        }
        Ok(Reply::Restore(Some((api, me))))
    }
    pub fn probe(&mut self) {
        let base = self.form.address.clone();
        self.form.busy = true;
        self.error = None;
        self.run("auth", async move {
            Ok(Reply::Site(Api::new(&base)?.probe().await?))
        })
    }
    pub fn cancel_oauth(&mut self) {
        if self.form.oauth && self.form.busy {
            self.cancel("auth");
            self.form.busy = false;
        }
    }
    pub fn login(&mut self) {
        let Some(site) = &self.form.site else { return };
        let base = site.base.clone();
        let name = self.form.name.trim().to_owned();
        let oauth = self.form.oauth && site.public_oauth && !self.isolated;
        let client = self.form.client_id.trim().to_owned();
        let callback = self.form.callback.trim().to_owned();
        let ctx = self.ctx.clone();
        let pw = std::mem::take(&mut self.form.password);
        let mfa = std::mem::take(&mut self.form.code);
        let slot = self.slot;
        let remember = self.form.remember && !self.isolated;
        self.form.remember = remember;
        self.form.busy = true;
        self.error = None;
        self.ctx.memory_mut(|m| m.data.clear());
        self.run("auth", async move {
            let api = Api::new(&base)?;
            let (api, me) = if oauth {
                api.public_login(&client, &callback, move |url| {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                    ctx.request_repaint()
                })
                .await?
            } else {
                api.login(&name, &pw, &mfa).await?
            };
            let written = !remember || vault::save(slot, &api.session(&me)).is_ok();
            Ok(Reply::Auth(api, me, written))
        })
    }
    fn connected(&mut self, api: Api, me: User) {
        self.form = Form::default();
        self.api = Some(api.clone());
        self.chat = Chat::default();
        self.chat.users.insert(me.id.clone(), me.clone());
        self.chat.dm_scope = conversation::scope(&api.base, &me.id);
        self.chat.me = me;
        if self.saved_ok && !self.isolated {
            self.chat.downloads =
                matterflow::downloads::History::restore(self.slot, &self.chat.dm_scope)
                    .unwrap_or_default();
        }
        if self.saved_ok
            && !self.isolated
            && let Some(drafts) =
                matterflow::drafts::restore(self.slot, &api.base, &self.chat.me.id)
        {
            self.chat.drafts = drafts
        }
        self.error = None;
        self.serial_session += 1;
        self.settings();
        self.start_live();
        self.teams();
        self.check_at = Instant::now() + Duration::from_secs(240);
        tracing::info!("session ready");
    }
    fn start_live(&mut self) {
        if let Some((_, h)) = self.live.take() {
            h.abort()
        }
        let Some(api) = self.api.clone() else { return };
        let (tx, rx) = mpsc::channel(256);
        let ctx = self.ctx.clone();
        let (sender, receiver) = mpsc::channel(2);
        self.typing = Some(sender);
        self.live = Some((
            rx,
            self.rt.spawn(realtime::listen_active(
                api,
                self.chat.me.id.clone(),
                tx,
                move || ctx.request_repaint(),
                receiver,
            )),
        ));
    }
    pub fn restrict_site(&mut self, policy: &matterflow::policy::Policy) {
        if self.api.as_ref().is_some_and(|a| !policy.allows(&a.base))
            || self
                .form
                .site
                .as_ref()
                .is_some_and(|site| !policy.allows(&site.base))
        {
            self.stop();
            self.form = Form::default();
            self.error = Some(Error::Address);
        }
    }
    fn store_drafts(&self) {
        if self.saved_ok
            && !self.isolated
            && let Some(api) = &self.api
            && matterflow::drafts::save(self.slot, &api.base, &self.chat.me.id, &self.chat.drafts)
                .is_none()
        {
            tracing::warn!("Failed to protect text drafts");
        }
    }
    fn stop(&mut self) {
        if let Some((_, job)) = self.live.take() {
            job.abort()
        }
        for (_, (_, job)) in self.jobs.drain() {
            job.abort()
        }
        self.serial_session += 1;
        self.typing = None;
        self.refresh_at = None;
        self.list_at = None;
        self.last_read.clear();
        self.chat = Chat::default();
        self.api = None;
        self.confirm_logout = false;
        self.ctx.memory_mut(|m| *m = Default::default());
    }
    pub fn logout(&mut self, reason: Option<Error>) {
        self.paused = false;
        let api = self.api.take();
        let address = api.as_ref().map(|a| a.base.clone()).unwrap_or_default();
        let slot = self.slot;
        let clear = !self.isolated && (self.saved_ok || self.form.saved);
        if clear {
            matterflow::downloads::clear(self.slot);
            matterflow::drafts::clear(self.slot)
        }
        if self.running("exit") {
            return;
        }
        self.stop();
        self.error = reason;
        self.saved_ok = false;
        self.form = Form {
            address,
            busy: true,
            remember: true,
            ..Default::default()
        };
        self.run("exit", async move {
            let erased = !clear || vault::forget(slot).is_ok();
            let remote = if let Some(api) = api.filter(|_| reason != Some(Error::Expired)) {
                matches!(api.logout().await, Ok(()) | Err(Error::Expired))
            } else {
                true
            };
            if !erased {
                return Err(Error::Vault);
            }
            Ok(Reply::Logout(remote))
        })
    }
    pub fn teams(&mut self) {
        if let Some(a) = self.api.clone() {
            self.run("teams", async move { Ok(Reply::Teams(a.teams().await?)) })
        }
    }
    pub fn team(&mut self, id: String) {
        self.close_lookup();
        self.cancel("worklist");
        self.cancel("more_discussions");
        self.cancel("previewreply");
        self.chat.desk = Desk::default();
        self.cancel("page");
        self.cancel("panel");
        self.cancel("profiles");
        self.cancel("groups");
        self.cancel("suggest");
        self.cancel("presence");
        self.chat.reset_feed();
        self.chat.extra.team_reset();
        self.cancel("jump");
        self.cancel("categories");
        self.cancel("tracked");
        self.chat.team = id;
        self.chat.channels.clear();
        self.chat.members.clear();
        self.chat.filter.clear();
        self.error = None;
        self.channels();
    }
    fn channels(&mut self) {
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        self.categories();
        if self.chat.extra.tracked.is_empty() {
            self.tracked()
        }
        self.chat.listing = true;
        self.run("channels", async move {
            let (list, members) = tokio::join!(a.channels(&team), a.members(&team));
            let members = match members {
                Err(Error::Expired) => return Err(Error::Expired),
                other => other.unwrap_or_default(),
            };
            Ok(Reply::Channels(team, list?, members))
        })
    }
    fn profiles(&mut self) {
        if self.running("profiles") {
            return;
        }
        let chat = &self.chat;
        let Some(a) = self.api.clone() else { return };
        if chat.users.len() >= 4096 && chat.pending_profiles.is_empty() {
            return;
        }
        let ids: HashSet<_> = chat
            .feed
            .posts
            .iter()
            .rev()
            .chain(chat.results.iter())
            .chain(chat.extra.tracked.iter().filter_map(|t| t.post.as_ref()))
            .flat_map(|p| {
                std::iter::once(p.user_id.as_str())
                    .chain(p.reactions().iter().map(|r| r.user_id.as_str()))
            })
            .chain(chat.channels.iter().filter_map(|c| c.peer(&chat.me.id)))
            .chain(chat.extra.alerts.iter().map(|(_, _, a)| a.user.as_str()))
            .filter(|k| !k.is_empty() && !chat.users.contains_key(*k))
            .map(str::to_owned)
            .collect::<HashSet<_>>()
            .into_iter()
            .take(100)
            .collect();
        let mut ids = ids;
        if !self.chat.pending_profiles.is_empty() {
            ids = self
                .chat
                .pending_profiles
                .iter()
                .take(100)
                .cloned()
                .collect();
            self.chat.pending_profiles.retain(|id| !ids.contains(id));
        }
        if ids.is_empty() {
            return;
        }
        self.run("profiles", async move {
            Ok(Reply::Profiles(
                a.profiles(&ids.into_iter().collect::<Vec<_>>()).await?,
            ))
        })
    }
    pub fn open(&mut self, id: String) {
        self.close_lookup();
        self.chat.desk.search_at = None;
        if self.chat.parked_chat {
            self.chat.parked_chat = false;
            if self.chat.current == id {
                self.dismiss();
                self.chat.anchor = self.chat.last_visible.clone();
                return;
            }
        }
        self.cancel("restorepoint");
        self.chat.desk.restore = None;
        self.chat.desk.page = Shelf::Chat;
        if !self.chat.current.is_empty() && id != self.chat.current {
            let d = &mut self.chat.desk;
            if d.last_channels.len() > 24 {
                d.last_channels.remove(0);
            }
            d.last_channels.push(self.chat.current.clone());
            if let Some(point) = self.chat.last_visible.clone() {
                d.anchors.insert(self.chat.current.clone(), point);
            }
        }
        self.cancel("panel");
        self.cancel("page");
        self.cancel("suggest");
        self.cancel("jump");
        let old = self.chat.current.clone();
        if !old.is_empty()
            && old != id
            && !self.chat.extra.context
            && !self.chat.feed.posts.is_empty()
        {
            if self.chat.extra.cache.len() >= 4 {
                self.chat.extra.cache.clear()
            }
            self.chat
                .extra
                .cache
                .insert(old, std::mem::take(&mut self.chat.feed));
        }
        self.chat.reset_feed();
        self.chat.extra.unread = self.chat.members.get(&id).map_or(0, |m| m.last_viewed_at);
        self.chat.feed = self.chat.extra.cache.remove(&id).unwrap_or_default();
        if let Some(c) = self.chat.channels.iter().find(|v| v.id == id)
            && matches!(c.kind.as_str(), "G" | "D")
        {
            let pref = if c.kind == "G" {
                "group_channel_show"
            } else {
                "direct_channel_show"
            };
            let key = c.peer(&self.chat.me.id).unwrap_or(&id).to_owned();
            if self.chat.extra.pref(pref, &key) == Some("false") {
                self.command(Command::Preference(pref.into(), key, Some("true".into())))
            }
        }
        self.chat.anchor = self.chat.desk.anchors.get(&id).cloned();
        self.chat.current = id;
        self.chat.just_opened = self.chat.anchor.is_none();
        self.error = None;
        self.last_read.clear();
        self.page(false)
    }
    pub fn page(&mut self, older: bool) {
        let Some(a) = self.api.clone() else { return };
        let ch = self.chat.current.clone();
        if ch.is_empty() || self.chat.loading {
            return;
        }
        let before = if older {
            self.chat.feed.posts.first().map(|p| p.id.clone())
        } else {
            None
        };
        let crt = self.chat.extra.crt && !self.chat.inline(&ch);
        self.chat.loading = true;
        self.run("page", async move {
            Ok(Reply::Page(
                ch.clone(),
                older,
                a.channel_page(&ch, before.as_deref(), crt).await?,
            ))
        })
    }
    pub fn mark_read(&mut self) {
        let Some(a) = self.api.clone() else { return };
        if self.chat.parked_chat
            || self.chat.guard_read
            || matches!(self.chat.panel, Panel::Settings)
            || self.chat.extra.context
            || self.running("view")
            || self.chat.loading
        {
            return;
        }
        let ch = self.chat.current.clone();
        let Some(last) = self.chat.feed.posts.last() else {
            return;
        };
        if last.id == self.last_read {
            return;
        }
        self.last_read = last.id.clone();
        let at = last.create_at;
        self.run("view", async move {
            a.view(&ch).await?;
            Ok(Reply::Viewed(ch, at))
        })
    }
    pub fn attach_to(&mut self, ch: String, path: std::path::PathBuf) {
        if !self.chat.valid_slot(&ch) {
            return;
        }
        if !ch.is_empty() && !self.chat.outbox.contains_key(&ch) {
            let v = self.chat.attached.entry(ch).or_default();
            if v.len() < 10 && !v.iter().any(|f| f.path == path) {
                v.push(Attachment {
                    path,
                    uploaded: None,
                    image: None,
                })
            } else if v.len() >= 10 {
                self.error = Some(Error::TooLarge)
            }
        }
    }
    #[cfg(windows)]
    pub fn pick(&mut self, ch: String) {
        self.run("pick", async move {
            let path = tokio::task::spawn_blocking(|| rfd::FileDialog::new().pick_files())
                .await
                .map_err(|_| Error::LocalFile)?;
            Ok(Reply::Picked(ch, path))
        })
    }
    #[cfg(windows)]
    pub fn download(&mut self, info: FileInfo) {
        let Some(a) = self.api.clone() else { return };
        if self.running("download") {
            return;
        }
        self.chat.saved_file = None;
        let progress = self.saving.reset();
        self.run("download", async move {
            let name = matterflow::files::safe_name(&info.name);
            let path = tokio::task::spawn_blocking(move || {
                rfd::FileDialog::new().set_file_name(name).save_file()
            })
            .await
            .map_err(|_| Error::LocalFile)?;
            if let Some(path) = path {
                a.download_path(&info, &path, move |n, m| progress.set(n, m))
                    .await?;
                return Ok(Reply::Saved(matterflow::downloads::Record::new(
                    info.id, path,
                )));
            }
            Ok(Reply::Saved(None))
        })
    }
    pub fn reveal(&mut self, id: &str) {
        let Some(row) = self.chat.downloads.get(id).cloned() else {
            return;
        };
        self.run("show-folder", async move {
            tokio::task::spawn_blocking(move || row.reveal())
                .await
                .ok()
                .filter(|ok| *ok)
                .map(|_| Reply::Checked)
                .ok_or(Error::LocalFile)
        });
    }
    pub fn cancel_upload(&mut self, ch: String) {
        if self
            .chat
            .outbox
            .get(&ch)
            .is_some_and(|p| p.state == Delivery::Uploading)
        {
            self.cancel(if ch.contains(':') {
                "thread-send"
            } else {
                "send"
            });
            self.recover(ch)
        }
    }
    pub fn send_to(&mut self, ch: String, retry: bool) {
        let (channel, root) = ch.split_once(':').unwrap_or((&ch, ""));
        let lane = if root.is_empty() {
            "send"
        } else {
            "thread-send"
        };
        if self.running(lane) || !self.chat.valid_slot(&ch) {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let channel = channel.to_owned();
        if !retry {
            if self.chat.outbox.contains_key(&ch)
                || (self.chat.drafts.text(&ch).trim().is_empty()
                    && !self.chat.attached.contains_key(&ch))
            {
                return;
            }
            let wire = match self.chat.outgoing(
                &a.base,
                self.chat.drafts.1.get(&ch).map(String::as_str),
                self.chat.drafts.get(&ch),
            ) {
                Ok(wire) => wire,
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            };
            let quote = self.chat.drafts.1.remove(&ch);
            let text = std::mem::take(self.chat.drafts.text(&ch));
            let key = format!("{}:{:032x}", self.chat.me.id, rand::random::<u128>());
            let root = root.to_owned();
            let file = self.chat.attached.remove(&ch);
            self.chat.outbox.insert(
                ch.clone(),
                Pending {
                    quote,
                    wire,
                    started: Instant::now(),
                    file,
                    text,
                    key,
                    root,
                    state: Delivery::Sending,
                },
            );
        }
        let Some(p) = self.chat.outbox.get_mut(&ch) else {
            return;
        };
        if retry {
            if !matches!(p.state, Delivery::Failed(_)) {
                return;
            }
            p.state = Delivery::Retry
        }
        if let Some(attachments) = p
            .file
            .as_ref()
            .filter(|v| v.iter().any(|f| f.uploaded.is_none()))
        {
            let files = attachments.clone();
            let key = p.key.clone();
            p.state = Delivery::Uploading;
            let status = if p.root.is_empty() {
                self.progress.reset()
            } else {
                self.thread_progress.reset()
            };
            self.run(lane, async move {
                let result = async {
                    let mut ids = Vec::new();
                    for file in files {
                        let progress = status.clone();
                        let id = if let Some(id) = file.uploaded {
                            id
                        } else if let Some(b) = file.image {
                            a.upload(&channel, "Clipboard.png", (*b).clone()).await?
                        } else {
                            a.upload_path(&channel, &file.path, move |n, m| progress.set(n, m))
                                .await?
                        };
                        ids.push(id)
                    }
                    Ok(ids)
                }
                .await;
                Ok(Reply::Uploaded(ch, key, result))
            })
        } else {
            self.submit(ch, a)
        }
    }
    fn submit(&mut self, ch: String, a: Api) {
        let Some(p) = self.chat.outbox.get_mut(&ch) else {
            return;
        };
        if p.state == Delivery::Uploading {
            p.state = Delivery::Sending
        }
        let files: Vec<_> = p
            .file
            .iter()
            .flatten()
            .filter_map(|v| v.uploaded.clone())
            .collect();
        let (key, text, root) = (p.key.clone(), p.wire.clone(), p.root.clone());
        self.error = None;
        let channel = ch.split(':').next().unwrap_or_default().to_owned();
        if slot(&channel, &root) != ch || channel.is_empty() {
            p.state = Delivery::Failed(Error::Forbidden);
            return;
        }
        self.run(
            if root.is_empty() {
                "send"
            } else {
                "thread-send"
            },
            async move {
                let result = a.post_files(&channel, &text, &key, &root, &files).await;
                Ok(Reply::Sent(ch, key, result))
            },
        )
    }
    pub fn recover(&mut self, ch: String) {
        if let Some(p) = self.chat.outbox.remove(&ch) {
            if let Some(id) = p.quote {
                self.chat.drafts.1.entry(ch.clone()).or_insert(id);
            }
            if let Some(file) = p.file {
                self.chat
                    .attached
                    .entry(ch.clone())
                    .or_default()
                    .extend(file);
            }
            let draft = self.chat.drafts.text(&ch);
            if !draft.is_empty() {
                draft.insert(0, '\n')
            }
            draft.insert_str(0, &p.text);
        }
    }
    pub fn edit(&mut self, id: String, text: String) {
        let Some(a) = self.api.clone() else { return };
        self.run("change", async move {
            Ok(Reply::Edited(a.edit(&id, &text).await?))
        })
    }
    pub fn delete(&mut self, id: String) {
        let Some(a) = self.api.clone() else { return };
        let ch = self.chat.current.clone();
        self.run("change", async move {
            a.delete(&id).await?;
            Ok(Reply::Deleted(ch, id))
        })
    }
    pub fn react(&mut self, post: String, emoji: String, remove: bool) {
        let Some(a) = self.api.clone() else { return };
        if self.running("reaction") {
            return;
        }
        let user = self.chat.me.id.clone();
        self.run("reaction", async move {
            a.react(&user, &post, &emoji, remove).await?;
            Ok(Reply::Reacted(
                Reaction {
                    emoji_name: emoji,
                    user_id: user,
                    post_id: post,
                },
                remove,
            ))
        })
    }
    pub fn discussion(&mut self, ch: String, id: String) {
        self.dismiss();
        if self.chat.current != ch {
            self.open(ch.clone())
        }
        if self.chat.inline(&ch) {
            self.jump(id);
            return;
        }
        self.thread(id.clone());
        self.chat.desk.page = Shelf::Discussion;
    }
    pub fn thread(&mut self, id: String) {
        if self.chat.inline(&self.chat.current) {
            self.jump(id);
            return;
        }
        self.chat.desk.page = Shelf::Chat;
        self.chat.close();
        self.chat.panel = Panel::Thread(id.clone());
        self.chat.extra.more_thread = false;
        self.chat.thread_ui.editor_focus = true;
        if let Some(p) = self
            .chat
            .feed
            .posts
            .iter()
            .find(|p| p.id == id && p.channel_id == self.chat.current && p.root_id.is_empty())
        {
            self.chat.results.push(p.clone())
        }
        self.thread_page(false);
    }
    pub fn close_lookup(&mut self) {
        for key in LOOKUPS {
            self.cancel(key)
        }
        self.chat.lookup = Lookup::default();
        self.chat.filter.clear();
    }
    pub fn global(&mut self, channel: bool) {
        self.close_lookup();
        let scope = channel
            .then(|| self.chat.current.clone())
            .filter(|s| !s.is_empty());
        self.chat.lookup = Lookup {
            active: true,
            focus: true,
            kind: if scope.is_some() { 4 } else { 0 },
            scope,
            ..Default::default()
        };
        self.ctx.request_repaint()
    }
    pub fn looking(&self) -> bool {
        LOOKUPS.iter().any(|key| self.running(key))
    }
    pub fn lookup(&mut self, page: usize) {
        for key in LOOKUPS {
            self.cancel(key)
        }
        let c = &mut self.chat;
        let q = c.filter.trim().to_owned();
        let scope = c.lookup.scope.clone();
        if page == 0 {
            let kind = c.lookup.kind;
            c.lookup = Lookup {
                active: true,
                kind,
                scope: scope.clone(),
                ..Default::default()
            };
        }
        let Some(api) = self.api.clone() else { return };
        if q.is_empty() {
            return;
        }
        let team = c.team.clone();
        let mut terms = planner::search_terms(&q);
        if let Some(ch) = scope
            .as_ref()
            .and_then(|id| c.channels.iter().find(|ch| &ch.id == id))
        {
            let name = ch
                .peer(&c.me.id)
                .and_then(|id| c.users.get(id))
                .map(|u| format!("@{}", u.username))
                .unwrap_or_else(|| ch.name.clone());
            if !name.is_empty() && ch.kind != "G" {
                terms = format!("in:{name} {terms}")
            }
        }
        let delay = Duration::from_millis(if page == 0 { 255 } else { 0 });
        if page == 0 && scope.is_none() {
            let a = api.clone();
            let q2 = q.clone();
            self.run(LOOKUPS[0], async move {
                tokio::time::sleep(delay).await;
                let mut users = a.people(&q2).await?;
                users.truncate(100);
                Ok(Reply::LookupPeople(users))
            });
            if !team.is_empty() {
                let a = api.clone();
                let t = team.clone();
                self.run(LOOKUPS[1], async move {
                    tokio::time::sleep(delay).await;
                    let mut list = a.directory(&t, &q).await?;
                    list.truncate(100);
                    Ok(Reply::LookupChannels(list))
                });
                let a = api.clone();
                let t = team.clone();
                let f = terms.clone();
                self.run(LOOKUPS[3], async move {
                    tokio::time::sleep(delay).await;
                    let mut list = a.search_files(&t, &f).await?;
                    list.truncate(100);
                    Ok(Reply::LookupFiles(list))
                });
            }
        }
        self.run(LOOKUPS[2], async move {
            tokio::time::sleep(delay).await;
            let (mut list, next) = api.search_page(&team, &terms, page).await?;
            if let Some(ch) = scope {
                list.retain(|p| p.channel_id == ch)
            }
            list.truncate(PAGE);
            Ok(Reply::LookupPosts(list, next, page))
        });
    }
    pub fn people_changed(&mut self) {
        self.chat.results.clear();
        self.chat.extra.directory.clear();
        self.chat.extra.files.clear();
        self.chat.extra.result_term = None;
        self.chat.extra.result_next = false;
        self.chat.extra.result_page = 0;
        self.cancel("panel");
        self.chat.found.clear();
        self.chat.desk.people_cursor = 0;
        self.chat.desk.search_at = Some(Instant::now() + Duration::from_millis(260));
        self.ctx.request_repaint_after(Duration::from_millis(265))
    }
    pub fn search(&mut self) {
        self.chat.desk.search_at = None;
        let Some(a) = self.api.clone() else { return };
        let q = self.chat.query.trim().to_owned();
        if let Some(path) = q.strip_prefix(&a.base).and_then(|s| s.strip_prefix('/')) {
            if let Some((_, id)) = path.rsplit_once("/pl/")
                && id.len() == 26
            {
                self.jump(id.into());
                return;
            }
            if let Some((_, name)) = path.rsplit_once("/channels/")
                && let Some(c) = self.chat.channels.iter().find(|c| c.name == name)
            {
                self.open(c.id.clone());
                return;
            }
        }
        self.cancel("panel");
        self.chat.results.clear();
        self.chat.found.clear();
        self.chat.extra.directory.clear();
        self.chat.extra.files.clear();
        self.chat.extra.result_term = None;
        self.chat.extra.result_page = 0;
        self.chat.extra.result_next = false;
        if q.is_empty() {
            return;
        }
        let team = self.chat.team.clone();
        if matches!(self.chat.panel, Panel::Directory) {
            self.run("panel", async move {
                Ok(Reply::Extra(Update::Directory(
                    a.directory(&team, &q).await?,
                )))
            });
            return;
        }
        if matches!(self.chat.panel, Panel::Files) {
            self.run("panel", async move {
                Ok(Reply::Extra(Update::Files(
                    a.search_files(&team, &planner::search_terms(&q)).await?,
                )))
            });
            return;
        }
        if matches!(self.chat.panel, Panel::People) {
            self.run(
                "panel",
                async move { Ok(Reply::People(a.people(&q).await?)) },
            );
        } else {
            self.result_page(0);
            if matches!(self.chat.panel, Panel::Search) && !q.is_empty() {
                let (api, term) = (a.clone(), q.clone());
                self.run("directory-people", async move {
                    Ok(Reply::People(api.people(&term).await?))
                });
                if !team.is_empty() {
                    let (api, term, tid) = (a.clone(), q.clone(), team.clone());
                    self.run("directory-channels", async move {
                        let mut list = api.directory(&tid, &term).await?;
                        list.truncate(100);
                        Ok(Reply::Extra(Update::Directory(list)))
                    });
                    self.run("directory-files", async move {
                        Ok(Reply::Extra(Update::Files(
                            a.search_files(&team, &planner::search_terms(&q)).await?,
                        )))
                    });
                }
            }
        }
    }
    pub fn direct(&mut self, user: User) {
        let Some(a) = self.api.clone() else { return };
        let id = user.id.clone();
        self.chat.users.insert(id.clone(), user);
        let me = self.chat.me.id.clone();
        self.run("panel", async move {
            Ok(Reply::Direct(a.direct(&me, &id).await?))
        })
    }
    pub fn dismiss(&mut self) {
        self.cancel("panel");
        self.cancel("callstate");
        self.chat.close();
        self.chat.desk.page = Shelf::Chat;
        self.chat.desk.search_at = None;
    }
    fn error(&mut self, key: &str, e: Error) {
        if matches!(e, Error::Expired | Error::Terms) && (self.api.is_some() || self.form.saved) {
            self.logout(Some(e));
            return;
        }
        match key {
            k if LOOKUPS.contains(&k) && e != Error::Unauthorized => {
                self.chat.lookup.failed = true;
                return;
            }
            "findemoji" | "restorepoint" => return,
            "reminder" => {
                self.chat.reminder_error = Some(e);
                return;
            }
            "worklist" => self.chat.desk.failed = true,
            "suggest" | "plugins" | "presence" | "custom" | "tracked" | "readthread" | "groups"
                if e != Error::Unauthorized =>
            {
                return;
            }
            "auth" | "exit" => {
                self.form.busy = false;
                if e == Error::Mfa {
                    self.form.mfa = true
                }
            }
            "page" => {
                self.chat.loading = false;
                if matches!(e, Error::Forbidden | Error::Missing) {
                    let id = self.chat.current.clone();
                    self.chat.remove(&id);
                    self.cancel("download");
                    self.cancel("jump");
                    self.cancel("panel")
                }
            }
            "channels" | "teams" => {
                self.chat.listing = false;
                if matches!(e, Error::Forbidden | Error::Missing) {
                    self.invalidate();
                    self.chat.reset_feed();
                    self.chat.channels.clear();
                    self.cancel("page");
                    self.cancel("panel");
                }
            }
            "panel"
                if matches!(self.chat.panel, Panel::Thread(_))
                    && (e.uncertain() || matches!(e, Error::Rate(_))) =>
            {
                self.chat.thread_ui.failed = true;
                // Keep the readable page and its cursor so the same page can be retried.
                self.chat.extra.more_thread = true;
            }
            "panel" => {
                self.chat.results.clear();
                self.chat.found.clear()
            }
            "view" | "profiles" if e != Error::Unauthorized => return,
            _ => {}
        }
        if matches!(e, Error::Unauthorized) && self.api.is_some() {
            self.chat.reset_feed();
            self.cancel("page");
            self.cancel("panel");
        }
        self.error = Some(e)
    }
    fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::LookupPeople(v) => self.chat.lookup.people = v,
            Reply::LookupChannels(v) => self.chat.lookup.channels = v,
            Reply::LookupPosts(v, n, i) => {
                self.chat.lookup.posts = v;
                self.chat.lookup.next = n;
                self.chat.lookup.page = i;
            }
            Reply::LookupFiles(v) => self.chat.lookup.files = v,
            Reply::Work(w) => self.completed_work(w),
            Reply::Extra(v) => self.update_extra(v),
            Reply::Logout(remote) => {
                self.form.busy = false;
                self.remote_logout_failed = !remote
            }
            Reply::Restore(v) => {
                self.form.busy = false;
                self.form.saved = false;
                if let Some((a, u)) = v {
                    self.saved_ok = true;
                    self.connected(a, u)
                }
            }
            Reply::Site(site) => {
                self.form.address = site.base.clone();
                self.form.site = Some(site);
                self.form.busy = false;
                self.remote_logout_failed = false
            }
            Reply::Auth(a, u, ok) => {
                self.saved_ok = ok && self.form.remember;
                self.connected(a, u);
                if !ok {
                    self.error = Some(Error::Vault)
                }
            }
            Reply::Teams(teams) => {
                self.chat.teams = teams;
                if !self.chat.team.is_empty()
                    && self.chat.teams.iter().any(|t| t.id == self.chat.team)
                {
                    self.channels()
                } else {
                    let id = self
                        .chat
                        .teams
                        .first()
                        .map(|t| t.id.clone())
                        .unwrap_or_default();
                    self.team(id)
                }
            }
            Reply::Channels(team, mut channels, members) => {
                if self.chat.team != team {
                    return;
                }
                self.chat.listing = false;
                channels.retain(|c| {
                    c.delete_at == 0
                        && (c.team_id == team
                            || matches!(c.kind.as_str(), "G" | "D")
                            || team.is_empty())
                });
                channels.sort_by_key(|c| std::cmp::Reverse(c.last_post_at));
                let valid: HashSet<_> = channels.iter().map(|c| &c.id).collect();
                let removed: Vec<_> = self
                    .chat
                    .channels
                    .iter()
                    .filter(|c| !valid.contains(&c.id))
                    .map(|c| c.id.clone())
                    .collect();
                for id in removed {
                    if self.chat.current == id {
                        self.cancel("panel");
                        self.cancel("page")
                    }
                    self.chat.remove(&id)
                }
                self.chat.channels = channels;
                self.group_profiles();
                self.chat.members = members
                    .into_iter()
                    .map(|m| (m.channel_id.clone(), m))
                    .collect();
                if !self.chat.current.is_empty() && self.chat.active().is_none() {
                    let id = self.chat.current.clone();
                    self.chat.remove(&id);
                    self.cancel("page");
                    self.cancel("panel");
                }
                if !self.chat.current.is_empty()
                    && !self.chat.loading
                    && self.chat.feed.posts.is_empty()
                    && self.chat.active().is_some()
                {
                    self.page(false)
                }
                if self.chat.current.is_empty()
                    && let Some(c) = self.chat.channels.first()
                {
                    self.open(c.id.clone())
                }
                self.restore_context();
                self.profiles()
            }
            Reply::Quote(id, state) => {
                if let quote::State::Found(p) = &state
                    && !self.chat.users.contains_key(&p.user_id)
                {
                    self.chat.pending_profiles.insert(p.user_id.clone());
                }
                self.chat.quotes.finish(id, state)
            }
            Reply::Profiles(users) => {
                self.presence(users.iter().map(|u| u.id.clone()).collect());
                let old = self.chat.users.len();
                for u in users {
                    for entry in self
                        .chat
                        .found
                        .iter_mut()
                        .chain(&mut self.chat.lookup.people)
                        .filter(|e| e.id == u.id)
                    {
                        *entry = u.clone()
                    }
                    if self.chat.users.len() < 4096 || self.chat.users.contains_key(&u.id) {
                        self.chat.users.insert(u.id.clone(), u);
                    }
                }
                if self.chat.users.len() > old || !self.chat.pending_profiles.is_empty() {
                    self.profiles()
                }
            }
            Reply::Page(ch, older, posts) => {
                if self.chat.current != ch {
                    return;
                }
                let count = posts.len();
                self.chat.loading = false;
                if older {
                    self.chat.anchor = self.chat.last_visible.clone()
                }
                if older || self.chat.feed.posts.len() <= PAGE {
                    self.chat.more = count >= PAGE
                }
                if !older
                    && self.chat.feed.posts.len() > PAGE
                    && posts.last().is_some_and(|p| {
                        self.chat
                            .feed
                            .posts
                            .last()
                            .is_some_and(|q| q.id != p.id && q.create_at < p.create_at)
                    })
                {
                    self.chat.more = true;
                }
                self.chat.reconcile(&posts);
                self.chat.feed.page(posts);
                self.replay_reactions();
                self.chat.more &= self.chat.feed.posts.len() < LIMIT;
                self.profiles()
            }
            Reply::Sent(ch, key, result) => match result {
                Ok(p) => {
                    if p.id.is_empty()
                        || p.user_id != self.chat.me.id
                        || slot(&p.channel_id, &p.root_id) != ch
                    {
                        if let Some(v) = self.chat.outbox.get_mut(&ch).filter(|v| v.key == key) {
                            v.state = Delivery::Unknown
                        }
                        return;
                    }
                    self.chat.confirm(&ch, &key);
                    if self.chat.current == p.channel_id {
                        if !p.root_id.is_empty()
                            && matches!(&self.chat.panel,Panel::Thread(root) if root==&p.root_id)
                            && !self.chat.results.iter().any(|v| v.id == p.id)
                        {
                            self.chat.thread_ui.jump = Some(p.id.clone());
                            self.chat.results.push(p.clone())
                        }
                        self.merge(p)
                    }
                }
                Err(e) => {
                    if let Some(p) = self.chat.outbox.get_mut(&ch).filter(|p| p.key == key) {
                        p.state = if e.uncertain() {
                            self.refresh_at = Some(Instant::now() + Duration::from_secs(2));
                            Delivery::Unknown
                        } else {
                            Delivery::Failed(e)
                        };
                    }
                    if matches!(e, Error::Expired | Error::Terms | Error::Unauthorized) {
                        self.error("send", e)
                    }
                }
            },
            Reply::Edited(p) => {
                if p.channel_id == self.chat.current {
                    self.chat.edit = None;
                    if let Some(r) = self.chat.results.iter_mut().find(|r| r.id == p.id) {
                        *r = p.clone()
                    }
                    self.merge(p)
                }
            }
            Reply::Deleted(ch, id) => {
                self.chat.deleted(&ch, &id);

                self.chat.delete = None;
            }
            Reply::Reacted(r, remove) => {
                if !remove {
                    let list = &mut self.chat.extra.recent;
                    list.retain(|v| v != &r.emoji_name);
                    list.insert(0, r.emoji_name.clone());
                    list.truncate(24);
                }
                self.reaction(&r, remove)
            }
            Reply::Viewed(ch, at) => {
                if let Some(c) = self
                    .chat
                    .channels
                    .iter()
                    .find(|c| c.id == ch && c.last_post_at <= at)
                    && let Some(m) = self.chat.members.get_mut(&ch)
                {
                    m.msg_count = c.total_msg_count;
                    m.mention_count = 0;
                    m.msg_count_root = c.total_msg_count_root;
                    m.last_viewed_at = at;
                }
            }
            Reply::People(users) => {
                self.presence(users.iter().map(|u| u.id.clone()).collect());
                self.chat.desk.people_cursor = 0;
                self.chat.found = users
            }
            Reply::Results(mut posts, page, next, term) => {
                self.chat.reconcile(&posts);
                if term.as_ref().is_some_and(|q| {
                    q != self.chat.query.trim() || !matches!(self.chat.panel, Panel::Search)
                }) {
                    return;
                }
                posts.retain(|p| p.delete_at == 0);
                posts.reverse();
                self.chat.extra.result_page = page;
                self.chat.extra.result_next = next;
                self.chat.extra.result_term = term;
                self.chat.results = posts;
                self.replay_reactions();
                self.profiles()
            }
            Reply::Direct(c) => {
                let id = c.id.clone();
                if !self.chat.channels.iter().any(|v| v.id == id) {
                    self.chat.channels.insert(0, c)
                }
                self.open(id)
            }
            Reply::Picked(ch, path) => {
                if self.chat.valid_slot(&ch)
                    && let Some(path) = path
                {
                    for f in path {
                        self.attach_to(ch.clone(), f)
                    }
                }
            }
            Reply::Saved(done) => {
                if let Some(row) = done {
                    self.chat.saved_file = Some(row.id.clone());
                    self.chat.downloads.add(row);
                    if self.saved_ok && !self.isolated {
                        let _ = self.chat.downloads.save(self.slot, &self.chat.dm_scope);
                    }
                }
            }
            Reply::Uploaded(ch, key, result) => {
                let Some(p) = self.chat.outbox.get_mut(&ch).filter(|p| p.key == key) else {
                    return;
                };
                match result {
                    Ok(id) => {
                        if let Some(f) = &mut p.file {
                            for (file, k) in f.iter_mut().zip(id) {
                                file.uploaded = Some(k)
                            }
                        }
                        if let Some(a) = self.api.clone() {
                            self.submit(ch, a)
                        }
                    }
                    Err(e) => {
                        p.state = Delivery::Failed(e);
                        if matches!(e, Error::Expired | Error::Terms | Error::Unauthorized) {
                            self.error("send", e)
                        }
                    }
                }
            }
            Reply::Reminder => {
                self.chat.reminder = None;
                self.chat.reminder_error = None;
            }
            Reply::Checked => {}
        }
    }
    fn live_event(&mut self, event: Event) {
        match event {
            Event::Online => {
                let reconnect = self.chat.ws_error.take().is_some();
                self.chat.online = true;
                if reconnect {
                    let id = self.chat.current.clone();
                    let thread = if let Panel::Thread(id) = &self.chat.panel {
                        Some(id.clone())
                    } else {
                        None
                    };
                    self.chat.desk.restore =
                        Some((id.clone(), thread, self.chat.last_visible.clone()));
                    let crt = self.chat.extra.crt;
                    self.invalidate();
                    self.chat.extra.crt = crt;
                    self.settings();
                    self.chat.reset_feed();
                    self.chat.channels.clear();
                    self.chat.members.clear();
                    self.chat.current = id;
                    self.teams();
                } else if !self.chat.current.is_empty() {
                    self.refresh_at = Some(Instant::now());
                }
            }
            Event::Offline(e, d) => {
                self.chat.online = false;
                self.chat.ws_error = Some((e, d));
                if matches!(e, Error::Expired | Error::Terms) {
                    self.logout(Some(e))
                } else if matches!(e, Error::Unauthorized | Error::Forbidden) {
                    self.cancel("panel");
                    self.cancel("page");
                    self.chat.reset_feed();
                }
            }
            Event::PersonalReminder(ch, at) => {
                self.chat.reminder_ack = Some((ch, at, Instant::now()));
            }
            Event::Post(p, new) => {
                self.chat.quotes.changed(&p);
                self.received(&p, new);
                if new
                    && !self.chat.users.contains_key(&p.user_id)
                    && self
                        .chat
                        .extra
                        .alerts
                        .back()
                        .is_some_and(|(_, id, _)| id == &p.id)
                {
                    self.profiles()
                }
                if !p.id.is_empty() && p.user_id == self.chat.me.id {
                    self.chat
                        .confirm(&slot(&p.channel_id, &p.root_id), &p.pending_post_id)
                }
                if new {
                    if let Some(i) = self.chat.channels.iter().position(|c| c.id == p.channel_id) {
                        let c = &mut self.chat.channels[i];
                        if c.last_post_at < p.create_at {
                            let root = p.root_id.is_empty();
                            if root {
                                c.total_msg_count_root = c.total_msg_count_root.saturating_add(1);
                            }
                            c.last_post_at = p.create_at;
                            c.total_msg_count = c.total_msg_count.saturating_add(1);
                            // An echo from any session contributes to channel activity, but
                            // never increases our unread delta. Preserve earlier incoming
                            // messages and mentions until a real read or server refresh.
                            if !self.chat.me.id.is_empty()
                                && p.user_id == self.chat.me.id
                                && let Some(m) = self.chat.members.get_mut(&p.channel_id)
                            {
                                if m.msg_count < c.total_msg_count {
                                    m.msg_count += 1;
                                }
                                if root && m.msg_count_root < c.total_msg_count_root {
                                    m.msg_count_root += 1;
                                }
                            }
                        }
                        if i > 0 {
                            let c = self.chat.channels.remove(i);
                            self.chat.channels.insert(0, c);
                        }
                    } else {
                        self.list_at
                            .get_or_insert(Instant::now() + Duration::from_millis(800));
                    }
                }
                if self.chat.results.iter().any(|r| r.id == p.id) {
                    for r in &mut self.chat.results {
                        if r.id == p.id && r.update_at <= p.update_at {
                            r.clone_from(&p)
                        }
                    }
                }
                if self.chat.current == p.channel_id {
                    if new
                        && self.chat.results.len() < LIMIT
                        && matches!(&self.chat.panel,Panel::Thread(id) if *id==p.root_id)
                        && !self.chat.results.iter().any(|r| r.id == p.id)
                    {
                        self.chat.results.push((*p).clone())
                    }
                    let unknown = !self.chat.users.contains_key(&p.user_id);
                    self.merge(*p);
                    if unknown {
                        self.profiles()
                    }
                }
            }
            Event::Deleted(ch, id) => {
                self.cancel("quote");
                self.chat.deleted(&ch, &id);
                self.cancel("panel")
            }
            Event::Removed(ch) => {
                self.cancel("quote");
                self.close_lookup();
                self.cancel("download");
                if self.chat.current == ch {
                    self.cancel("page")
                }
                self.cancel("panel");
                self.cancel("jump");
                self.cancel("tracked");
                self.chat.extra.viewer = None;
                self.chat.extra.picker = None;
                self.chat.remove(&ch);
                self.channels()
            }
            Event::Revoked => {
                self.cancel("quote");
                self.chat.quotes = Default::default();
                self.chat.pending_edit = None;
                self.invalidate();
                self.settings();
                self.cancel("download");
                self.cancel("page");
                self.cancel("panel");
                self.cancel("channels");
                self.chat.reset_feed();
                self.chat.channels.clear();
                self.chat.teams.clear();
                self.chat.attached.clear();
                self.chat.drafts = Default::default();
                self.chat.outbox.clear();
                self.cancel("send");
                self.teams()
            }
            Event::Reload => {
                self.list_at
                    .get_or_insert(Instant::now() + Duration::from_millis(650));
            }
            Event::Dialog(v) => self.dialog_event(v),
            Event::Reaction(r, remove) => self.reaction(&r, remove),
            Event::Profile(u) => {
                if !u.id.is_empty() {
                    if u.id == self.chat.me.id {
                        self.reload_me()
                    } else if self.chat.users.contains_key(&u.id)
                        || self
                            .chat
                            .found
                            .iter()
                            .chain(&self.chat.lookup.people)
                            .any(|e| e.id == u.id)
                        || self
                            .chat
                            .channels
                            .iter()
                            .any(|c| c.peer(&self.chat.me.id) == Some(&u.id))
                    {
                        // Partial user_updated payloads must never erase an existing status.
                        self.chat.pending_profiles.insert(u.id.clone());
                    }
                }
            }
            Event::Presence(u, v) => {
                self.chat.extra.presence.insert(u, v);
            }
            Event::Typing(ch, u) => {
                if ch == self.chat.current && u != self.chat.me.id {
                    self.chat.extra.typing.insert(u, Instant::now());
                }
            }
            Event::Work(scheduled) => {
                if self.chat.desk.page
                    == if scheduled {
                        Shelf::Scheduled
                    } else {
                        Shelf::Drafts
                    }
                {
                    self.chat.desk.reload = Some(Instant::now() + Duration::from_millis(320));
                    self.ctx.request_repaint_after(Duration::from_millis(330));
                }
            }
            Event::Settings => self.settings(),
            Event::Threads => self.tracked(),
            Event::Mention(p) => self.chat.extra.mention = Some(p),
        }
    }
    pub fn suspend_native(&mut self) -> bool {
        if self.paused {
            return true;
        }
        if self.form.busy
            || !self.chat.outbox.is_empty()
            || [
                "worksave", "change", "download", "upload", "command", "photo", "submit", "send",
            ]
            .iter()
            .any(|k| self.running(k))
        {
            return false;
        }
        if let Some((_, job)) = self.live.take() {
            job.abort()
        }
        for (_, (_, job)) in self.jobs.drain() {
            job.abort()
        }
        self.typing = None;
        self.chat.online = false;
        self.chat.loading = false;
        self.chat.listing = false;
        self.chat.extra.alerts.clear();
        self.paused = true;
        true
    }
    pub fn resume_native(&mut self) {
        self.paused = false;
        if self.api.is_some() {
            self.check_at = Instant::now();
            self.invalidate();
            self.start_live();
            self.settings();
            self.teams();
            self.page(false)
        } else if !self.form.busy {
            self.restore()
        }
    }
    pub fn erase_local(&mut self) {
        if !self.isolated {
            matterflow::downloads::clear(self.slot);
            matterflow::drafts::clear(self.slot)
        }
        self.paused = false;
        self.stop();
        self.saved_ok = false;
        self.form = Form {
            remember: true,
            ..Default::default()
        };
        if !self.isolated && vault::forget(self.slot).is_err() {
            self.error = Some(Error::Vault)
        }
    }
    pub fn tick(&mut self) {
        if self.paused {
            return;
        }
        let ctx = self.ctx.clone();
        self.chat
            .downloads
            .tick(&self.rt, move || ctx.request_repaint());
        self.work_tick();
        self.quote_tick();
        self.tick_extra();
        for _ in 0..64 {
            let Ok((key, n, result)) = self.rx.try_recv() else {
                break;
            };
            if self.jobs.get(key).is_none_or(|(id, _)| *id != n) {
                continue;
            }
            self.jobs.remove(key);
            match result {
                Ok(reply) => self.apply(reply),
                Err(e) => self.error(key, e),
            }
        }
        for i in 0..64 {
            let Some(e) = self.live.as_mut().and_then(|(rx, _)| rx.try_recv().ok()) else {
                break;
            };
            self.live_event(e);
            if i == 63 {
                self.ctx.request_repaint()
            }
        }
        if !self.chat.pending_profiles.is_empty() {
            self.profiles()
        }
        if let Some(api) = self.api.clone() {
            let now = Instant::now();
            if self.check_at <= now {
                self.check_at = now + Duration::from_secs(240);
                let user = self.chat.me.id.clone();
                self.run("check", async move {
                    if api.me().await?.id != user {
                        return Err(Error::Expired);
                    }
                    Ok(Reply::Checked)
                })
            }
            if self.refresh_at.is_some_and(|d| d <= now) && !self.chat.loading {
                self.refresh_at = None;
                self.page(false)
            }
            if self.list_at.is_some_and(|d| d <= now) && !self.running("channels") {
                self.list_at = None;
                self.teams()
            }
            for at in [self.refresh_at, self.list_at, Some(self.check_at)]
                .into_iter()
                .flatten()
                .filter(|d| *d > now)
            {
                self.ctx.request_repaint_after(at - now)
            }
        }
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.store_drafts();
        self.stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn create() -> Controller {
        Controller::new(egui::Context::default(), false)
    }
    #[test]
    fn other_session_post_keeps_incoming_badge_and_preview() {
        for kind in ["D", "G", "O", "P"] {
            let mut s = create();
            s.chat.me.id = "me".into();
            s.chat.current = "elsewhere".into();
            s.chat.channels.push(Channel {
                id: "elsewhere".into(),
                ..Default::default()
            });
            s.chat.channels.push(Channel {
                id: "room".into(),
                kind: kind.into(),
                name: "me__other".into(),
                total_msg_count: 12,
                total_msg_count_root: 8,
                last_post_at: 10,
                ..Default::default()
            });
            s.chat.members.insert(
                "room".into(),
                Membership {
                    channel_id: "room".into(),
                    msg_count: 12,
                    msg_count_root: 8,
                    last_viewed_at: 10,
                    ..Default::default()
                },
            );
            let echo = |s: &mut Controller, t: i64, author: &str, root: &str| {
                s.live_event(Event::Post(
                    Box::new(Post {
                        id: format!("p{t}"),
                        channel_id: "room".into(),
                        create_at: t,
                        user_id: author.into(),
                        root_id: root.into(),
                        message: format!("text{t}"),
                        ..Default::default()
                    }),
                    true,
                ))
            };
            let count = |s: &Controller| s.chat.unread_count(&s.chat.channels[0]);
            for _ in 0..2 {
                echo(&mut s, 11, "me", "");
            }
            assert_eq!(s.chat.channels[0].id, "room");
            assert_eq!(s.chat.channels[0].total_msg_count, 13);
            assert_eq!(s.chat.channels[0].total_msg_count_root, 9);
            assert_eq!(s.chat.extra.snippets["room"].message, "text11");
            assert_eq!(count(&s), 0);
            assert!(s.chat.extra.alerts.is_empty());
            s.live_event(Event::Mention("p12".into()));
            echo(&mut s, 12, "other", "");
            echo(&mut s, 13, "me", "");
            assert_eq!(count(&s), 1);
            let m = &s.chat.members["room"];
            assert_eq!((m.last_viewed_at, m.mention_count), (10, 1));
            assert_eq!(s.chat.channels[0].total_msg_count - m.msg_count, 1);
            assert_eq!(
                s.chat.channels[0].total_msg_count_root - m.msg_count_root,
                1
            );
            echo(&mut s, 14, "other", "p12");
            echo(&mut s, 15, "me", "p12");
            assert_eq!(count(&s), 2);
            s.chat.extra.crt = true;
            assert_eq!(count(&s), 1);
            s.chat.inline_dm = true;
            assert_eq!(count(&s), if kind == "D" { 2 } else { 1 });
            assert_eq!(s.chat.members["room"].msg_count_root, 10);
            s.apply(Reply::Viewed("room".into(), 15));
            assert_eq!(count(&s), 0);
            echo(&mut s, 16, "me", "p12");
            assert_eq!(count(&s), 0);
            assert_eq!(s.chat.members["room"].last_viewed_at, 15);
        }
    }

    #[test]
    fn self_echo_does_not_double_count_a_membership_refresh() {
        let mut s = create();
        s.chat.me.id = "me".into();
        s.chat.channels.push(Channel {
            id: "room".into(),
            ..Default::default()
        });
        s.chat.members.insert(
            "room".into(),
            Membership {
                channel_id: "room".into(),
                msg_count: 1,
                msg_count_root: 1,
                last_viewed_at: 1,
                ..Default::default()
            },
        );
        for (t, user) in [(1, "me"), (1, "me"), (2, "other")] {
            s.live_event(Event::Post(
                Box::new(Post {
                    channel_id: "room".into(),
                    user_id: user.into(),
                    create_at: t,
                    id: format!("msg-{t}"),
                    ..Default::default()
                }),
                true,
            ))
        }
        let ch = &s.chat.channels[0];
        assert_eq!(s.chat.unread_count(ch), 1);
        s.chat.extra.crt = true;
        assert_eq!(s.chat.unread_count(ch), 1);
    }

    #[test]
    fn repeated_page_marks_search_partial() {
        let mut c = create();
        c.chat.current = "a".into();
        c.thread("r".into());
        let page: Vec<_> = (0..60)
            .map(|i| Post {
                id: i.to_string(),
                channel_id: "a".into(),
                root_id: "r".into(),
                ..Default::default()
            })
            .collect();
        c.apply(Reply::Extra(Update::Thread(
            "r".into(),
            false,
            page.clone(),
        )));
        assert!(c.chat.extra.more_thread);
        c.apply(Reply::Extra(Update::Thread("r".into(), true, page)));
        assert_eq!(c.chat.results.len(), 60);
        assert!(c.chat.thread_ui.limited && !c.chat.extra.more_thread);
    }
    #[test]
    fn editors_require_live_channel_and_matching_root() {
        let mut c = create();
        c.chat.current = "a".into();
        c.thread("r".into());
        assert!(!c.chat.valid_slot("a:r"));
        c.chat.results.push(Post {
            id: "r".into(),
            channel_id: "a".into(),
            ..Default::default()
        });
        c.global(false);
        c.close_lookup();
        c.error("panel", Error::Timeout);
        assert!(c.chat.valid_slot("a:r") && c.chat.valid_slot("a"));
        assert!(!c.chat.valid_slot("a:q") && !c.chat.valid_slot("b:r"));
        c.chat.results[0].root_id = "nested".into();
        assert!(!c.chat.valid_slot("a:r"));
        c.chat.results[0].root_id.clear();
        c.chat.results[0].delete_at = 42;
        assert!(!c.chat.valid_slot("a:r"));
        c.chat.results[0].delete_at = 0;
        c.chat.results[0].channel_id = "b".into();
        assert!(!c.chat.valid_slot("a:r"));
        c.error("panel", Error::Forbidden);
        assert!(c.chat.results.is_empty());
    }
    #[test]
    fn late_history_is_discarded() {
        let mut c = create();
        c.chat.current = "second".into();
        c.apply(Reply::Page("first".into(), false, vec![Post::default()]));
        assert!(c.chat.feed.posts.is_empty());
    }
    #[test]
    fn revoked_channel_forgets_text() {
        let mut c = create();
        c.chat.current = "channel".into();
        c.chat.feed.upsert(Post::default());
        c.chat.drafts.text("channel").push_str("private");
        c.live_event(Event::Removed("channel".into()));
        assert!(
            c.chat.feed.posts.is_empty()
                && !c.chat.drafts.has("channel")
                && c.chat.current.is_empty()
        )
    }
    #[test]
    fn thread_drafts_restore_and_purge_on_revocation() {
        let mut c = Controller::new(egui::Context::default(), false);
        c.chat.current = "abc".into();
        *c.chat.drafts.text("abc") = "channel".into();
        c.discussion("abc".into(), "thread1".into());
        assert_eq!(c.chat.drafts.get("abc"), "channel");
        *c.chat.drafts.text("abc:thread1") = "answer".into();
        c.discussion("abc".into(), "thread2".into());
        assert!(!c.chat.drafts.has("abc:thread2"));
        c.dismiss();
        assert_eq!(c.chat.drafts.get("abc"), "channel");
        c.discussion("abc".into(), "thread1".into());
        assert_eq!(c.chat.drafts.get("abc:thread1"), "answer");
        c.chat.remove("abc");
        assert!(!c.chat.drafts.has("abc"));
        assert!(!c.chat.drafts.has("abc:thread1"))
    }
    #[test]
    fn pending_text_survives_timeout_and_second_draft() {
        let mut c = create();
        c.chat.current = "room".into();
        c.chat.outbox.insert(
            "room".into(),
            Pending {
                quote: None,
                wire: String::new(),
                started: Instant::now(),
                text: "first".into(),
                file: None,
                key: "key".into(),
                root: String::new(),
                state: Delivery::Sending,
            },
        );
        c.chat.drafts.text("room").push_str("second");
        c.apply(Reply::Sent(
            "room".into(),
            "key".into(),
            Err(Error::Timeout),
        ));
        assert!(matches!(c.chat.outbox["room"].state, Delivery::Unknown));
        c.recover("room".into());
        assert_eq!(c.chat.drafts.text("room"), "first\nsecond");
    }
    #[test]
    fn delivery_uses_identity_and_preserves_a_later_draft() {
        for echo_first in [true, false] {
            let mut c = create();
            c.chat.me.id = "me".into();
            c.chat.current = "room".into();
            c.chat.outbox.insert(
                "room".into(),
                Pending {
                    quote: None,
                    wire: "same".into(),
                    started: Instant::now(),
                    file: None,
                    text: "same".into(),
                    key: "second".into(),
                    root: String::new(),
                    state: Delivery::Sending,
                },
            );
            *c.chat.drafts.text("room") = "next".into();
            let post = Post {
                id: "post".into(),
                pending_post_id: "second".into(),
                message: "same".into(),
                channel_id: "room".into(),
                user_id: "me".into(),
                ..Default::default()
            };
            for (user, root, key) in [
                ("me", "", "first"),
                ("me", "thread", "second"),
                ("other", "", "second"),
            ] {
                c.chat.reconcile(&[Post {
                    user_id: user.into(),
                    root_id: root.into(),
                    pending_post_id: key.into(),
                    ..post.clone()
                }]);
                assert!(c.chat.outbox.contains_key("room") && c.chat.confirmed.is_none());
            }
            if echo_first {
                c.live_event(Event::Post(Box::new(post.clone()), true))
            }
            c.apply(Reply::Sent(
                "room".into(),
                "second".into(),
                Ok(post.clone()),
            ));
            for _ in 0..2 {
                c.live_event(Event::Post(Box::new(post.clone()), true))
            }
            assert!(c.chat.outbox.is_empty() && c.chat.confirmed.is_some());
            assert_eq!(c.chat.feed.posts.len(), 1);
            assert_eq!(c.chat.drafts.get("room"), "next");
        }
    }
    #[test]
    fn echo_is_authoritative_even_if_rest_is_lost() {
        let mut c = create();
        c.chat.me.id = "me".into();
        c.chat.current = "room".into();
        c.chat.outbox.insert(
            "room".into(),
            Pending {
                quote: None,
                wire: String::new(),
                started: Instant::now(),
                text: "text".into(),
                file: None,
                key: "key".into(),
                root: String::new(),
                state: Delivery::Sending,
            },
        );
        let post = Post {
            id: "confirmed-post".into(),
            pending_post_id: "key".into(),
            channel_id: "room".into(),
            user_id: "me".into(),
            ..Default::default()
        };
        c.live_event(Event::Post(Box::new(post), true));
        c.apply(Reply::Sent(
            "room".into(),
            "key".into(),
            Err(Error::Timeout),
        ));
        assert!(
            c.chat.outbox.is_empty() && c.chat.confirmed.is_some() && c.chat.feed.posts.len() == 1
        );
    }

    #[test]
    fn reactions_reach_old_posts_in_both_views_once() {
        let mut c = create();
        c.chat.current = "room".into();
        let p = Post {
            id: "p".into(),
            channel_id: "room".into(),
            ..Default::default()
        };
        c.chat.feed.upsert(p.clone());
        c.chat.results.push(p.clone());
        c.chat.extra.tracked.push(Thread {
            last_reply_at: 0,
            participants: None,
            id: p.id.clone(),
            post: Some(p.clone()),
            unread_mentions: 0,
            unread_replies: 0,
            reply_count: 0,
        });
        for i in 1..95 {
            c.chat.feed.upsert(Post {
                id: i.to_string(),
                create_at: i,
                ..Default::default()
            })
        }
        let r = Reaction {
            post_id: "p".into(),
            user_id: "u".into(),
            emoji_name: "rocket".into(),
        };
        c.live_event(Event::Reaction(r.clone(), false));
        c.apply(Reply::Reacted(r.clone(), false));
        c.apply(Reply::Page("room".into(), true, vec![p]));
        assert_eq!(c.chat.feed.posts[0].reactions().len(), 1);
        assert_eq!(c.chat.results[0].reactions().len(), 1);
        assert_eq!(
            c.chat.extra.tracked[0]
                .post
                .as_ref()
                .unwrap()
                .reactions()
                .len(),
            1
        );
        c.live_event(Event::Reaction(r, true));
        assert!(
            c.chat.extra.tracked[0]
                .post
                .as_ref()
                .unwrap()
                .reactions()
                .is_empty()
        );
        assert!(c.chat.feed.posts[0].reactions().is_empty());
        assert!(c.chat.results[0].reactions().is_empty());
    }
    #[test]
    fn active_web_tab_does_not_silence_native_alerts() {
        let mut c = create();
        c.chat.me.id = "self".into();
        c.chat.current = "dm".into();
        c.chat.channels.push(Channel {
            id: "dm".into(),
            kind: "D".into(),
            ..Default::default()
        });
        for (i, front) in [true, false, false].into_iter().enumerate() {
            c.foreground = front;
            c.live_event(Event::Post(
                Box::new(Post {
                    id: if i == 0 { "read" } else { "new" }.into(),
                    user_id: "other".into(),
                    channel_id: "dm".into(),
                    create_at: i as i64 + 1,
                    ..Default::default()
                }),
                true,
            ))
        }
        assert_eq!(c.chat.extra.alerts.len(), 1);
        assert_eq!(c.chat.extra.alerts[0].1, "new");
    }
    #[test]
    fn first_dm_silent_then_normal() {
        let mut c = create();
        c.chat.me.id = "self".into();
        for silent in [true, false] {
            c.live_event(Event::Post(
                Box::new(Post {
                    direct_event: true,
                    id: silent.to_string(),
                    channel_id: "pending".into(),
                    user_id: "new".into(),
                    create_at: 1,
                    props: serde_json::json!({"silent_notification":silent}),
                    ..Default::default()
                }),
                true,
            ));
        }
        assert_eq!(c.chat.extra.alerts.len(), 1);
        assert_eq!(c.chat.extra.alerts[0].1, "false");
    }
    #[test]
    fn notification_groups_and_mutes() {
        let mut c = create();
        c.chat.me.id = "self".into();
        for (i, (kind, who, mode, mention, muted, expected)) in [
            ("G", "other", "mention", false, false, true),
            ("G", "self", "all", false, false, false),
            ("D", "other", "none", true, false, false),
            ("O", "other", "all", false, false, true),
            ("O", "other", "mention", false, false, false),
            ("O", "other", "mention", true, false, true),
            ("P", "other", "all", false, true, false),
        ]
        .into_iter()
        .enumerate()
        {
            let channel = format!("c{i}");
            let pid = format!("p{i}");
            c.chat.channels.push(Channel {
                id: channel.clone(),
                kind: kind.into(),
                ..Default::default()
            });
            c.chat.members.insert(channel.clone(),Membership{notify_props:serde_json::json!({"desktop":mode,"mark_unread":if muted{"mention"}else{"all"}}),..Default::default()});
            c.chat.extra.mention = mention.then_some(pid.clone());
            let count = c.chat.extra.alerts.len();
            c.live_event(Event::Post(
                Box::new(Post {
                    id: pid,
                    channel_id: channel,
                    user_id: who.into(),
                    create_at: 1,
                    ..Default::default()
                }),
                true,
            ));
            assert_eq!(c.chat.extra.alerts.len(), count + usize::from(expected));
        }
    }
    #[test]
    fn notification_filters() {
        let mut c = create();
        c.chat.me.id = "self".into();
        c.chat.channels.push(Channel {
            id: "dm".into(),
            kind: "D".into(),
            ..Default::default()
        });
        c.chat.members.insert(
            "dm".into(),
            Membership {
                last_viewed_at: 20,
                ..Default::default()
            },
        );
        for (n, status) in [(1, "online"), (30, "dnd"), (50, "online"), (50, "online")] {
            c.chat.extra.presence.insert("self".into(), status.into());
            c.live_event(Event::Post(
                Box::new(Post {
                    id: n.to_string(),
                    user_id: "other".into(),
                    channel_id: "dm".into(),
                    create_at: n,
                    ..Default::default()
                }),
                true,
            ))
        }
        assert_eq!(c.chat.extra.alerts.len(), 1);
        assert_eq!(c.chat.extra.alerts[0].1, "50");
    }
    #[test]
    fn search_drops_late_results_and_clears_the_page_on_close() {
        let mut c = create();
        c.chat.panel = Panel::Search;
        c.chat.query = "second".into();
        c.apply(Reply::Results(
            vec![Post::default()],
            1,
            true,
            Some("first".into()),
        ));
        assert!(c.chat.results.is_empty());
        c.apply(Reply::Results(
            vec![Post::default()],
            1,
            true,
            Some("second".into()),
        ));
        assert_eq!(c.chat.results.len(), 1);
        assert_eq!(c.chat.extra.result_page, 1);
        c.dismiss();
        assert_eq!(c.chat.extra.result_page, 0);
        assert!(!c.chat.extra.result_next);
        assert!(c.chat.extra.result_term.is_none());
    }
    #[test]
    fn tracked_pages_drop_invalid_cursors_and_count_server_unread() {
        let mut c = create();
        c.chat.team = "team".into();
        c.chat.panel = Panel::Tracked;
        let batch = |start: usize, end: usize| Threads {
            threads: Some(
                (start..end)
                    .map(|id| Thread {
                        last_reply_at: 0,
                        participants: None,
                        id: id.to_string(),
                        post: None,
                        unread_replies: 0,
                        unread_mentions: 0,
                        reply_count: 1,
                    })
                    .collect(),
            ),
            total: Some(PAGE + 1),
            total_unread_threads: 7,
        };
        c.update_extra(Update::Tracked("team".into(), None, batch(0, PAGE)));
        assert_eq!(c.chat.extra.unread_threads, 7);
        assert!(c.chat.extra.more_tracked);
        c.update_extra(Update::Tracked(
            "team".into(),
            Some("stale".into()),
            batch(PAGE, PAGE + 1),
        ));
        assert_eq!(c.chat.extra.tracked.len(), PAGE);
        c.update_extra(Update::Tracked(
            "team".into(),
            Some((PAGE - 1).to_string()),
            batch(PAGE, PAGE + 1),
        ));
        assert_eq!(c.chat.extra.result_page, 1);
        assert!(!c.chat.extra.more_tracked);
        c.chat.extra.tracked.pop();
        c.chat.clamp_tracked_page();
        assert_eq!(c.chat.extra.result_page, 0);
    }
    #[test]
    fn reconnect_invalidates_noncurrent_data() {
        let mut c = create();
        c.chat.current = "a".into();
        c.chat.extra.cache.insert("old".into(), Timeline::default());
        c.chat.feed.upsert(Post::default());
        c.chat.results.push(Post::default());
        c.live_event(Event::Offline(Error::Network, 1));
        c.live_event(Event::Online);
        assert!(
            c.chat.extra.cache.is_empty()
                && c.chat.feed.posts.is_empty()
                && c.chat.results.is_empty()
        )
    }
    #[test]
    fn dialog_requires_matching_trigger() {
        let mut c = create();
        c.chat.extra.trigger = Some(("valid".into(), Instant::now()));
        c.live_event(Event::Dialog(serde_json::json!({"trigger_id":"other"})));
        assert!(c.chat.extra.form.is_none());
        c.live_event(Event::Dialog(
            serde_json::json!({"trigger_id":"valid","dialog":{"elements":[]}}),
        ));
        assert!(c.chat.extra.form.is_some());
        assert!(c.chat.extra.trigger.is_none())
    }
    #[test]
    fn access_loss_removes_cached_media_and_other_channels_history() {
        let mut c = create();
        c.chat
            .extra
            .cache
            .insert("secure".into(), Timeline::default());
        c.chat.extra.viewer = Some((vec![FileInfo::default()], 0, 1.));
        c.chat.extra.picker = Some("post".into());
        c.live_event(Event::Removed("secure".into()));
        assert!(
            c.chat.extra.cache.is_empty()
                && c.chat.extra.viewer.is_none()
                && c.chat.extra.picker.is_none()
        );
    }
}
