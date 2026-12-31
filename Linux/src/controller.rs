#[path = "alerts.rs"]
pub mod alerts;
#[path = "conversation.rs"]
pub mod conversation;
#[cfg(test)]
#[path = "delivery_checks.rs"]
mod delivery_checks;
#[path = "jira_people.rs"]
pub mod jira_people;
#[path = "links.rs"]
pub(crate) mod links;
#[path = "meeting.rs"]
pub mod meeting;
#[path = "navigation.rs"]
pub mod navigation;
#[path = "planner.rs"]
pub mod planner;
#[path = "previews.rs"]
mod previews;
#[path = "quick.rs"]
pub mod quick;
#[path = "quote.rs"]
pub mod quote;
#[path = "read_sync.rs"]
mod read_sync;
#[path = "reading.rs"]
mod reading;
#[path = "split.rs"]
pub mod split;
use planner::*;
#[path = "actions.rs"]
mod actions;
#[path = "receipts.rs"]
pub mod receipts;
pub use actions::{Alert, ViewerLane};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentType {
    Photo,
    Video,
    File,
}
impl AttachmentType {
    fn for_post(p: &Post) -> Option<Self> {
        let files = p
            .metadata
            .as_ref()
            .and_then(|v| v.files.as_deref())
            .unwrap_or_default();
        if files.is_empty()
            && p.file_ids.as_ref().is_none_or(|v| v.is_empty())
            && !p.props["attachments"].is_array()
        {
            return None;
        }
        if !files.is_empty() && files.iter().all(FileInfo::picture) {
            Some(Self::Photo)
        } else if !files.is_empty() && files.iter().all(FileInfo::video) {
            Some(Self::Video)
        } else {
            Some(Self::File)
        }
    }
}
use actions::*;
use eframe::egui;
use matterflow::{
    api::{Api, CertificateIssue, Error, PAGE, Result, Session, Site, WindowPage},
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

/// Metadata for a failed resume. No session secret enters form state.
#[derive(Clone)]
pub struct SavedConnection {
    slot: u8,
    pub base: String,
    user_id: String,
    pub enabled: bool,
}
impl SavedConnection {
    fn matches(&self, slot: u8, session: &Session) -> bool {
        self.slot == slot && self.base == session.base && self.user_id == session.user_id
    }
}
#[derive(Default)]
pub struct Form {
    pub confirm_forget: bool,
    pub forget_pending: bool,
    pub temporary: bool,
    pub(crate) loaded_trust: HashSet<String>,
    pub(crate) system_only_for: HashSet<String>,
    pub verified: Option<Api>,
    pub certificate: Option<CertificateIssue>,
    pub recovery: Option<SavedConnection>,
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
impl Form {
    pub(crate) fn trust_base(&self) -> Option<String> {
        matterflow::api::normalize(&self.address).ok().filter(|v| v.starts_with("https://"))
    }

    pub(crate) fn load_trust(&mut self, slot: u8, base: &str) -> Result<()> {
        if self.loaded_trust.insert(base.to_owned()) {
            let restricted = vault::system_only(slot, base);
            if restricted != Ok(false) {
                self.system_only_for.insert(base.to_owned());
            }
            restricted?;
        }
        Ok(())
    }

    pub(crate) fn automatic_ca(&self, base: Option<&str>) -> bool {
        base.is_some_and(|url| !self.system_only_for.contains(url))
    }

    pub(crate) fn choose_ca(&mut self, base: String, automatic: bool) {
        if automatic {
            self.system_only_for.remove(&base);
        } else {
            self.system_only_for.insert(base);
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Delivery {
    Uploading,
    Sending,
    Retry,
    Failed(Error),
    Reselect(usize),
    Unknown,
    Recovered(bool),
    Cancelled,
}

#[derive(Clone, Copy)]
pub enum RecoveryQuote {
    Earlier,
    Current,
}
#[derive(Clone)]
pub struct Attachment {
    pub(crate) _lease: Option<std::sync::Arc<crate::ui::relay::Lease>>,
    pub id: u64,
    pub path: std::path::PathBuf,
    pub image: Option<std::sync::Arc<Vec<u8>>>,
    pub uploaded: Option<String>,
    pub stamp: Option<matterflow::files::FileStamp>,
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
/// New posts that arrived *after* a server may have taken its snapshot.
/// Only used during a forward/tail request. Overflow keeps the cursor open
/// rather than claiming that a discontinuous set of replies has been read.
#[derive(Default)]
struct TailEvents {
    rows: Vec<Post>,
    edits_only: HashSet<String>,
    overflow: bool,
}
impl TailEvents {
    fn observe(&mut self, p: &Post, new: bool) {
        if new {
            self.edits_only.remove(&p.id);
        }
        if let Some(old) = self.rows.iter_mut().find(|old| old.id == p.id) {
            if old.update_at <= p.update_at {
                old.clone_from(p);
            }
        } else if self.rows.len() < PAGE {
            if !new {
                self.edits_only.insert(p.id.clone());
            }
            self.rows.push(p.clone());
        } else if new {
            self.overflow = true;
        }
    }

    fn finish(&mut self, rows: &mut Vec<Post>, at_tail: bool) -> bool {
        let pending = std::mem::take(self);
        for event in pending.rows {
            if let Some(old) = rows.iter_mut().find(|p| p.id == event.id) {
                if old.delete_at == 0 && old.update_at <= event.update_at
                    && old.channel_id == event.channel_id && old.root_id == event.root_id
                {
                    *old = event;
                }
            } else if at_tail && !pending.overflow && !pending.edits_only.contains(&event.id) {
                rows.push(event);
            }
        }
        at_tail && pending.overflow
    }

    fn remove(&mut self, id: &str) {
        self.edits_only.remove(id);
        self.rows.retain(|p| p.id != id);
    }
}

#[derive(Default)]
pub struct ThreadUi {
    check: reading::TailCheck,
    range_edge: Option<(i64, String)>,
    cursor_id: String,
    pub received_page: bool,
    pub smooth_tail:bool,
    pub fetching_tail:bool,
    pub fetching_newer: bool,
    during_fetch: TailEvents,
    pub edge:i64,
    pub opening:bool,
    pub after:bool,
    pub unread:usize,
    pub resume:Option<(String,f32)>,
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
// Keep unsent work out of the editor and draft list while permissions are
// being refreshed. Only a fresh membership response can restore it.
struct HeldDraft {
    missing: usize,
    team: Option<String>,
    text: String,
    quote: Option<String>,
    files: Option<Vec<Attachment>>,
    pending: Option<Pending>,
}

#[derive(Default)]
pub struct Chat {
    pub signals: alerts::Config,
    pub evidence: alerts::Index,
    pub room_stats:HashMap<String,(u64,Option<u64>,Instant)>,
    pub channel_admins:HashSet<String>,
    pub forward:Option<(String,String)>,
    pub keep_unread:bool,
    manual_side_unread: Option<(u64, i64)>,
    // A chain of socket deliveries starts beyond the last trusted server
    // boundary. Deduplicate by ID, even when timestamps arrive out of order.
    counted_posts: std::collections::VecDeque<(String, String, i64, i64)>,
    pub view:contacts::queue::View,
    pub dictionary:std::sync::Arc<std::collections::BTreeSet<String>>,
    pub dict_dirty:bool,
    pub conveniences:bool,
    dict_flush:Option<Instant>,
    pub removals:matterflow::removals::Journal,
    pub jira_people: jira_people::Directory,
    pub navigator: navigation::Navigator,
    pub dm_scope: String,
    pub quick: quick::Quick,
    pub hide_quick:bool,
    reaction_queue: std::collections::VecDeque<(String, String, bool)>,
    pending_link: Option<links::Destination>,
    pub drag_nonce: u64,
    pub split: split::Pin,
    pub peek: Option<split::Peek>,
    pub folder_ack: Option<(String, String)>,
    pub inline_dm: bool,
    pub guard_read: bool,
    pub parked_threads: HashMap<String, (String, bool)>,
    pub reminder: Option<Plan>,
    pub reminder_error: Option<Error>,
    pub reminder_ack: Option<(String, i64, Instant)>,
    pub quotes: quote::Cache,
    pub parked_chat: bool,
    pub retired_alerts: Vec<(String, Option<String>)>,
    pending_reads: std::collections::VecDeque<reading::ManualRead>,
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
    pub saved_file: Option<(String, Instant)>,
    pub download_error: Option<Error>,
    pub downloads: matterflow::downloads::History,
    pub current: String,
    pub feed: Timeline,
    pub drafts: Drafts,
    held_drafts: HashMap<String, HeldDraft>,
    // Session-local alternatives. Never combine them with a newer editor state.
    recovered_drafts: HashMap<String, Vec<HeldDraft>>,
    // True only when the newly displayed content was restored automatically.
    restored_editors: HashMap<String, bool>,
    pub outbox: HashMap<String, Pending>,
    work_teams: HashMap<String, String>,
    pub epoch: u64,
    reading: reading::Reading,
    preview: previews::Store,
    pub history_failed: bool,
    pub history_error: Option<Error>,
    pub loading: bool,
    pub listing: bool,
    pub online: bool,
    pub ws_error: Option<(Error, u64)>,
    pub panel: Panel,
    pub results: Vec<Post>,
    pub found: Vec<User>,
    pub found_partial:bool,
    pub query: String,
    pub filter: String,
    pub edit: Option<(String, String)>,
    pub delete: Option<String>,
    pub anchor: Option<(String, f32)>,
    pub just_opened: bool,
    pub browsing:bool,
    pub thread_history:HashMap<String,(String,f32,i64)>,
    pub confirmed: Option<Instant>,
    pub arrival_motion: [Option<(String,Instant)>;2],
    pub last_visible: Option<(String, f32)>,
    pub go_end: bool,
    pub smooth_tail: bool,
}
impl Chat {
    fn work_scope(&self) -> HashMap<String, String> {
        let keys: HashSet<&str> = self
            .drafts
            .entries()
            .map(|(key, _)| key)
            .chain(self.drafts.1.keys())
            .chain(self.drafts.2.keys())
            .chain(self.attached.keys())
            .chain(self.outbox.keys())
            .chain(self.held_drafts.keys())
            .chain(self.recovered_drafts.keys())
            .map(|k| k.split(':').next().unwrap_or_default())
            .collect();
        let mut teams: HashMap<_, _> = self
            .work_teams
            .iter()
            .filter(|(k, _)| keys.contains(k.as_str()))
            .map(|(k, t)| (k.clone(), t.clone()))
            .collect();
        if !keys.is_empty() {
            for ch in &self.channels {
                if keys.contains(ch.id.as_str())
                    && (!ch.team_id.is_empty() || matches!(ch.kind.as_str(), "D" | "G"))
                {
                    teams.insert(ch.id.clone(), ch.team_id.clone());
                }
            }
        }
        teams
    }
    fn capture_thread_event(&mut self, p: &Post, new: bool, loading: bool) {
        if (self.thread_ui.fetching_newer || self.thread_ui.fetching_tail || (!new && loading))
            && p.delete_at == 0
            && matches!(&self.panel, Panel::Thread(root) if root == &p.root_id)
        {
            self.thread_ui.during_fetch.observe(p, new);
        }
    }

    fn thread_cursor_before_gap(&self, root: &str) -> Option<&Post> {
        // Live arrivals beyond an unresolved gap must not advance fromPost.
        self.results.iter().rev().find(|p| {
            let view = &self.thread_ui;
            p.root_id == root
                && view.check.allows_cursor(p.create_at)
                && (!view.check.blocked()
                    || p.create_at < view.check.confirmed
                    || view.cursor_id.is_empty()
                    || p.id == view.cursor_id)
        })
    }

    fn insert_thread_reply(&mut self, p: &Post, sent: bool) {
        if p.root_id.is_empty() || p.delete_at != 0 || self.thread_ui.after
            || self.thread_ui.failed && !self.thread_ui.received_page
            || !matches!(&self.panel, Panel::Thread(root) if root == &p.root_id)
            || self.results.iter().any(|r| r.id == p.id)
        {
            return;
        }
        let i = self.results.partition_point(|r| {
            r.id == p.root_id || (r.create_at, &r.id) < (p.create_at, &p.id)
        });
        // Do not evict the user's reading position. Fetch the next page on
        // demand when they scroll to the end or jump to the latest reply.
        if !sent && self.results.len() >= LIMIT && i == self.results.len()
            && self.thread_history.contains_key(&p.root_id)
        {
            self.thread_ui.after = true;
            return;
        }
        self.results.insert(i, p.clone());
        if self.results.len() > LIMIT {
            let first = usize::from(self.results[0].id == p.root_id);
            self.results.remove(first);
            self.extra.more_thread = true;
        }
        if sent && !self.thread_ui.smooth_tail {
            self.thread_ui.jump = Some(p.id.clone());
        }
    }

    // A collapsed discussion has its own read cursor. A channel /view
    // must not withdraw a reply, and an older topic cannot cover a new alert.
    pub(crate) fn notice_seen(&self, channel: &str, root: &str, at: i64) -> bool {
        if at <= 0 {
            return false;
        }
        if !root.is_empty() && self.extra.crt && !self.inline(channel) {
            if let Some(t) = self.extra.topic(root) {
                if t.post.as_ref().is_some_and(|p| p.channel_id != channel) {
                    return false;
                }
                if t.last_viewed_at > at
                    || (t.last_reply_at >= at && t.unread_replies == 0 && t.unread_mentions == 0)
                {
                    return true;
                }
            }
            return self.extra.thread_notices.covers(root, at);
        }
        self.members
            .get(channel)
            .is_some_and(|m| m.last_viewed_at >= at)
    }
    pub(crate) fn has_local_text(&self) -> bool {
        self.drafts.entries().next().is_some() || !self.drafts.1.is_empty()
            || !self.outbox.is_empty() || !self.held_drafts.is_empty()
    }
    pub(crate) fn volatile_work(&self) -> bool {
        self.attached.values().any(|v| !v.is_empty())
            || self
                .outbox
                .values()
                .any(|v| v.file.as_ref().is_some_and(|files| !files.is_empty()))
            || self
                .held_drafts
                .values()
                .any(|v| v.files.is_some() || v.pending.as_ref().is_some_and(|p| p.file.is_some()))
            || !self.recovered_drafts.is_empty()
            || self
                .desk
                .dialog
                .as_ref()
                .is_some_and(|d| d.post.message != d.original)
    }
    pub fn unread_count(&self, ch: &Channel) -> i64 {
        self.members.get(&ch.id).map_or(0, |m| self.unread_values(ch, m).0)
    }
    pub fn download_notice(&mut self, now: Instant) -> Option<(String, Duration)> {
        let (id, at) = self.saved_file.as_ref()?;
        let remain = Duration::from_secs(3).saturating_sub(now.saturating_duration_since(*at));
        if remain.is_zero() {
            self.saved_file = None;
            None
        } else {
            Some((id.clone(), remain))
        }
    }
    pub fn typing_names(&self, root: &str) -> Option<String> {
        let mut names: Vec<_> = self
            .extra
            .typing
            .iter()
            .filter(|(_, (_, id))| id == root)
            .map(|(u, _)| self.name(u))
            .collect();
        if names.is_empty() {
            return None;
        }
        names.sort();
        Some(names.join(", "))
    }
    pub fn unread_summary(&self, ch: &Channel) -> (i64, i64, bool) {
        let Some(m) = self.members.get(&ch.id) else {
            return (0, 0, false);
        };
        let (n, mentions) = self.unread_values(ch, m);
        (n, mentions, m.muted())
    }
    fn unread_values(&self, ch: &Channel, m: &Membership) -> (i64, i64) {
        let (pending, mentions) = if self.collapsed(ch) {
            (
                ch.total_msg_count_root.saturating_sub(m.msg_count_root),
                m.mention_count_root.unwrap_or(m.mention_count),
            )
        } else {
            (
                ch.total_msg_count.saturating_sub(m.msg_count),
                m.mention_count,
            )
        };
        (pending.max(mentions).max(0), mentions)
    }
    pub fn moderate(&self,ch:&str)->bool{
        self.channels.iter().any(|v|v.id==ch && matches!(v.kind.as_str(),"O"|"P"))
            && self.members.get(ch).is_some_and(|m|m.scheme_admin ||
                m.roles.split_whitespace().any(|role|role=="channel_admin") ||
                self.me.roles.split_whitespace().any(|role|role=="system_admin"))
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
            !key.is_empty() && (key == self.current || self.pinned(key))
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
    pub(super) fn install_window(&mut self, mut w: WindowPage) {
        self.clean_page(&mut w.posts);
        self.feed = Timeline::default();
        self.epoch = self.epoch.wrapping_add(1);
        self.feed.page(w.posts);
        self.restore_markers();
        self.feed.before = w.before;
        self.history_failed = false;
        self.history_error = None;
        self.extra.after = w.after;
        self.extra.context = self.extra.after.is_some();
        self.extra.pending_newer = false;
        self.extra.arrivals.clear();
        self.reading.opened = None;
        self.reading.check = Default::default();
    }
    fn reset_feed(&mut self) {
        self.extra.after = None;
        self.extra.arrivals.clear();
        self.extra.pending_newer = false;
        self.reading = Default::default();
        self.guard_read = false;
        self.browsing=false;
        self.extra.jump = None;
        self.extra.typing.clear();
        self.saved_file = None;
        self.download_error = None;
        self.extra.context = false;
        self.desk.queue_view = None;
        self.epoch = self.epoch.wrapping_add(1);
        self.current.clear();
        self.feed = Timeline::default();
        self.history_failed = false;
        self.history_error = None;
        self.loading = false;
        self.anchor = None;
        self.last_visible = None;
        self.go_end = false;
        self.smooth_tail = false;
        self.close();
        self.edit = None;
        self.delete = None;
        self.confirmed = None;
        self.arrival_motion = Default::default();
    }
    fn occupied(&self, key: &str) -> bool {
        self.drafts.has(key) || self.attached.get(key).is_some_and(|files| !files.is_empty())
            || self.outbox.contains_key(key)
    }
    pub fn can_recover_draft(&self, key: &str) -> bool {
        let channel = key.split(':').next().unwrap_or(key);
        self.recovered_drafts.contains_key(key) && self.valid_slot(key)
            && (self.team.is_empty() || self.members.contains_key(channel))
            && !self.held_drafts.contains_key(key) && !self.occupied(key)
    }
    pub fn recover_draft(&mut self, key: &str) {
        if self.can_recover_draft(key)
            && let Some(history) = self.recovered_drafts.get_mut(key)
            && let Some(old) = history.pop()
        {
            if history.is_empty() { self.recovered_drafts.remove(key); }
            self.restore_editor(key, old, false);
        }
    }
    // A keystroke or paste can arrive with the very reply that restores a
    // previously empty editor. Preserve the old draft before TextEdit runs.
    pub fn begin_editor_frame(&mut self, key: &str, incoming: bool) -> bool {
        let Some(automatic) = self.restored_editors.remove(key) else { return false };
        if automatic && incoming && (self.drafts.has(key) || self.attached.contains_key(key)) {
            let previous = HeldDraft {
                team: Some(self.team.clone()),
                text: std::mem::take(self.drafts.text(key)),
                quote: self.drafts.1.remove(key),
                missing: self.drafts.2.remove(key).unwrap_or_default(),
                files: self.attached.remove(key),
                // A transmission in flight stays in its own lane.
                pending: None,
            };
            self.recovered_drafts.entry(key.into()).or_default().push(previous);
        }
        true
    }
    fn restore_editor(&mut self, key: &str, old: HeldDraft, automatic: bool) {
        self.restored_editors.insert(key.into(), automatic);
        *self.drafts.text(key) = old.text;
        if old.missing > 0 { self.drafts.2.insert(key.into(), old.missing); }
        if let Some(id) = old.quote { self.drafts.1.insert(key.into(), id); }
        if let Some(files) = old.files { self.attached.insert(key.into(), files); }
        if let Some(p) = old.pending { self.outbox.insert(key.into(), p); }
    }
    // Bytes and paths stay in memory. Only attachment counts survive restart.
    fn local_drafts(&self) -> Drafts {
        let mut saved = Drafts::default();
        for (key, text) in self.drafts.entries() {
            *saved.text(key) = text.clone();
        }
        saved.1.clone_from(&self.drafts.1);
        saved.2.clone_from(&self.drafts.2);
        for (key, held) in &self.held_drafts {
            if !self.occupied(key) {
                if !held.text.is_empty() { *saved.text(key) = held.text.clone(); }
                if held.missing > 0 { saved.2.insert(key.clone(), held.missing); }
                if let Some(id) = &held.quote {
                    saved.1.insert(key.clone(), id.clone());
                }
            }
        }
        saved
    }

    fn hold_drafts(&mut self, only: Option<&str>) {
        self.hold_matching_drafts(only.is_some(), |id| only.is_none_or(|ch| ch == id));
    }
    fn hold_matching_drafts(&mut self, current_team: bool, matches: impl Fn(&str) -> bool) {
        let mut keys: HashSet<_> = self.drafts.entries().map(|(k, _)| k.clone()).collect();
        keys.extend(self.drafts.1.keys().cloned());
        keys.extend(self.drafts.2.keys().cloned());
        keys.extend(self.attached.keys().cloned());
        keys.extend(self.outbox.keys().cloned());
        let active: HashSet<_> = self.channels.iter().map(|ch| ch.id.as_str()).collect();
        for key in keys {
            let channel = key.split(':').next().unwrap_or(&key);
            if !matches(channel) { continue; }
            // Rendering an empty editor can itself create an entry in Drafts.
            if !self.occupied(&key) && !self.attached.contains_key(&key) { continue; }
            let mut pending = self.outbox.remove(&key);
            if let Some(p) = pending.as_mut() {
                p.state = match p.state {
                    Delivery::Uploading => Delivery::Failed(Error::Network),
                    Delivery::Failed(e) => Delivery::Failed(e),
                    Delivery::Recovered(_) | Delivery::Reselect(_) | Delivery::Cancelled => p.state,
                    _ => Delivery::Unknown,
                };
            }
            let held = HeldDraft {
                team: (current_team || active.contains(channel)).then(|| self.team.clone()),
                text: std::mem::take(self.drafts.text(&key)),
                quote: self.drafts.1.remove(&key),
                missing: self.drafts.2.remove(&key).unwrap_or_default(),
                files: self.attached.remove(&key),
                pending,
            };
            self.drafts.clear(&key);
            if let Some(previous) = self.held_drafts.insert(key.clone(), held) {
                self.recovered_drafts.entry(key).or_default().push(previous);
            }
        }
    }

    fn restore_confirmed_drafts(&mut self, listed: &HashSet<&str>, joined: &HashSet<String>) {
        let team = self.team.as_str();
        self.recovered_drafts.retain(|key, history| {
            let channel = key.split(':').next().unwrap_or(key);
            if !listed.contains(channel) && !joined.contains(channel) {
                history.retain(|draft| draft.team.as_deref() != Some(team));
            }
            !history.is_empty()
        });
        for (key, mut held) in std::mem::take(&mut self.held_drafts) {
            let channel = key.split(':').next().unwrap_or(&key);
            // Without a team there is no separate membership endpoint.
            if !listed.contains(channel) || (!self.team.is_empty() && !joined.contains(channel)) {
                // Inconsistent snapshots neither confirm nor revoke access.
                if held.team.as_ref() != Some(&self.team) || listed.contains(channel) || joined.contains(channel) {
                    self.held_drafts.insert(key, held);
                }
            } else if self.occupied(&key) {
                // Never combine a new message with any part of the old one.
                held.team = Some(self.team.clone());
                self.restored_editors.insert(key.clone(), false);
                self.recovered_drafts.entry(key).or_default().push(held);
            } else {
                self.restore_editor(&key, held, true);
            }
        }
    }

    fn remove(&mut self, id: &str) {
        self.evict_channel(id, true);
    }
    fn purge_work(&mut self, id: &str) {
        let prefix = format!("{id}:");
        self.work_teams.remove(id);
        self.restored_editors
            .retain(|k, _| k != id && !k.starts_with(&prefix));
        self.held_drafts
            .retain(|k, _| k != id && !k.starts_with(&prefix));
        self.recovered_drafts
            .retain(|k, _| k != id && !k.starts_with(&prefix));
        // Schedule a fresh protected snapshot at the next tick.

        self.drafts.clear_threads(&prefix);
        self.outbox
            .retain(|key, _| key != id && !key.starts_with(&prefix));
        self.attached
            .retain(|key, _| key != id && !key.starts_with(&prefix));
        self.drafts.clear(id);
    }
    fn evict_channel(&mut self, id: &str, access_lost: bool) {
        self.evidence.remove(id);
        if self.split.id == id {
            self.split = Default::default();
        }
        if self.peek.as_ref().is_some_and(|peek| peek.id == id) {
            self.peek = None;
        }
        self.removals.forget(id);
        self.parked_threads.remove(id);
        self.reminder = None;
        self.pending_edit = None;
        self.quotes = Default::default();
        self.retired_alerts.push((id.into(), None));
        if access_lost {
            self.purge_work(id);
        } else {
            self.hold_drafts(Some(id));
        }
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
        self.preview.forget(id);
        self.extra
            .tracked
            .retain(|t| t.post.as_ref().is_some_and(|p| p.channel_id != id));
        self.clamp_tracked_page();
        self.extra.generation += 1;
        self.channels.retain(|c| c.id != id);
        self.members.remove(id);
        self.results.retain(|p| p.channel_id != id);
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
        if self.outbox.is_empty() && self.held_drafts.is_empty() && self.recovered_drafts.is_empty() {
            return;
        }
        for p in posts {
            if p.user_id == self.me.id && !p.id.is_empty() && !p.pending_post_id.is_empty() {
                self.confirm(&slot(&p.channel_id, &p.root_id), &p.pending_post_id, p)
            }
        }
    }
    // Only animate live, visible sends. An edit, a history page or a
    // confirmation from another device must never replay a transition.
    fn arriving_motion(&mut self, p:&Post, local:Option<&str>) {
        if p.channel_id!=self.current || p.id.is_empty() || p.delete_at!=0 || p.system_notice() || p.message.trim().is_empty(){return}
        let thread=!p.root_id.is_empty()&&!self.inline(&p.channel_id);
        if thread && !matches!(&self.panel,Panel::Thread(id) if id==&p.root_id){return}
        let posts=if thread{&self.results}else{&self.feed.posts};
        if posts.iter().rev().take(8).any(|o|o.id==p.id){return}
        if let Some(token)=local {
            let ch=slot(&p.channel_id,&p.root_id);
            if !self.outbox.get(&ch).is_some_and(|o|o.key==token){return}
        }else if !self.extra.typing.get(&p.user_id).is_some_and(|(t,r)|r==&p.root_id&&t.elapsed()<Duration::from_secs(6))
            || self.extra.seen.contains(&p.id){return}
        self.arrival_motion[usize::from(thread)]=Some((p.id.clone(),Instant::now()));
    }
    fn confirm(&mut self, ch: &str, key: &str, post: &Post) {
        if key.is_empty() {
            return;
        }
        let complete = |p: &mut Pending| {
            if p.key != key {
                return false;
            }
            if p.file.iter().flatten().any(|file| {
                file.uploaded.as_ref().is_none_or(|id| {
                    !post.file_ids.as_ref().is_some_and(|ids| ids.contains(id))
                        && !post.files().iter().any(|meta| &meta.id == id)
                })
            }) {
                p.state = Delivery::Unknown;
                return false;
            }
            true
        };
        let keep = |held: &mut HeldDraft| {
            if held.pending.as_mut().is_some_and(complete) {
                held.pending = None;
            }
            held.missing > 0 || held.pending.is_some() || !held.text.is_empty() || held.quote.is_some()
                || held.files.as_ref().is_some_and(|v| !v.is_empty())
        };
        if let Some(history) = self.recovered_drafts.get_mut(ch) {
            history.retain_mut(keep);
            if history.is_empty() { self.recovered_drafts.remove(ch); }
        }
        if self.held_drafts.get_mut(ch).is_some_and(|held| !keep(held)) {
            self.held_drafts.remove(ch);
        }
        if self.outbox.get_mut(ch).is_some_and(complete) {
            self.outbox.remove(ch);
            if ch == self.split.id && ch != self.current { self.split.tail=true; }
            if ch == self.current {
                self.confirmed = Some(Instant::now());
                self.go_end = true;
                self.smooth_tail = true;
            } else if let Panel::Thread(root) = &self.panel
                && ch == slot(&self.current,root) {
                self.thread_ui.smooth_tail = true;
            } else if self.inline(&self.current)
                && ch.strip_prefix(&self.current).is_some_and(|s|s.starts_with(':')) {
                self.go_end = true;
                self.smooth_tail = true;
            }
        }
    }
    fn clean_page(&mut self,posts:&mut Vec<Post>){
        for p in posts.iter(){
            if p.delete_at>0||self.removals.find(&p.id).is_some_and(|v|v.channel_id==p.channel_id&&((v.create_at<=0&&p.create_at>0)||(v.author.is_empty()&&!p.user_id.is_empty()))){
                self.deleted_at(matterflow::removals::Position::from_post(p));
            }
        }
        posts.retain(|p|!self.removals.contains(&p.id)&&p.delete_at==0);
    }
    fn restore_markers(&mut self){
        for pos in self.removals.for_channel(&self.current){self.feed.mark(&pos.id,pos.create_at,&pos.root_id);}
    }
    pub fn deleted_tail(&self,ch:&Channel)->Option<i64>{
        let direct=self.peer_dialog(ch);
        let last=self.removals.tail(&ch.id,direct)?;
        let clock=if direct{ch.last_post_at}else{ch.last_root_post_at};
        (last>=clock && self.preview_post(ch).is_none_or(|p|p.create_at<last)).then_some(last)
    }
    fn deleted(&mut self,ch:&str,id:&str){
        let item=self.feed.posts.iter().chain(&self.results).chain(self.extra.snippets.get(ch))
            .chain(self.extra.cache.get(ch).into_iter().flat_map(|t|t.posts.iter())).find(|p|p.id==id&&p.channel_id==ch);
        let pos=item.map(matterflow::removals::Position::from_post).unwrap_or_else(||matterflow::removals::Position{id:id.into(),channel_id:ch.into(),..Default::default()});
        self.deleted_at(pos);
    }
    fn deleted_at(&mut self,mut pos:matterflow::removals::Position){
 self.evidence.forget(&pos.id);
        if (pos.author.is_empty() || pos.create_at <= 0)
            && let Some(p) = self.feed.posts.iter().chain(&self.results)
                .chain(self.extra.cache.get(&pos.channel_id).into_iter().flat_map(|f| f.posts.iter()))
                .chain(self.extra.snippets.get(&pos.channel_id))
                .find(|p| p.id == pos.id && p.channel_id == pos.channel_id)
        {
            if pos.author.is_empty() { pos.author = p.user_id.clone(); }
            if pos.create_at <= 0 { pos.create_at = p.create_at; }
            if pos.root_id.is_empty() { pos.root_id = p.root_id.clone(); }
        }
        let ch=pos.channel_id.as_str();let id=pos.id.as_str();
        self.preview.deleted(ch,id);
        self.thread_ui.during_fetch.remove(id);
        self.split.during_fetch.remove(id);
        if let Some(peek)=self.peek.as_mut().filter(|v|v.id==ch){peek.remove_post(id);}
        self.quotes.removed(id);
        self.desk.previews.retain(|root,p|root!=id&&p.as_ref().is_none_or(|p|p.id!=id));
        self.retired_alerts.push((ch.into(), Some(id.into())));
        if self.pending_edit.as_ref().is_some_and(|p| p.0 == id) {self.pending_edit = None;}
        if self.current == ch {
            self.navigator.remove(id);
            self.extra.arrivals.remove(id);
            self.feed.mark(id,pos.create_at,&pos.root_id);
        }
        if self.extra.snippets.get(ch).is_some_and(|p| p.id == id) {
            self.extra.snippets.remove(ch);
        }
        if let Some(feed) = self.extra.cache.get_mut(ch) {
            feed.mark(id,pos.create_at,&pos.root_id)
        }
        if self.extra.viewer.as_ref().is_some_and(|(files, index, _)|
            files.get(*index).is_some_and(|file| file.post_id == id))
        {
            self.extra.viewer = None;
        }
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
        self.held_drafts.remove(&key);
        self.recovered_drafts.remove(&key);
        self.restored_editors.remove(&key);
        self.attached.remove(&key);
        self.outbox.remove(&key);
        if ch == self.current {
            if self.reading.check.blocked() { self.check_main_tail(0); }
            if self.thread_ui.check.blocked() { self.check_thread_tail(0); }
        }
        if ch == self.split.id && self.split.check.blocked() { self.check_side_tail(0); }
        self.removals.record(pos);
    }
}
#[derive(Default)]
pub struct Lookup {
    pub people_partial:bool,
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
    other_failure: bool,
}
const LOOKUPS: [&str; 4] = [
    "lookup-people",
    "lookup-channels",
    "lookup-posts",
    "lookup-files",
];
enum Reply {
    CatchNotices(String, Vec<(i64, Post)>),
    ReadSync(
        String,
        HashMap<String, read_sync::Edge>,
        Result<Vec<Membership>>,
    ),
    Evidence(String, String, Option<Vec<Post>>),
    RoomStats(String, u64, Option<u64>),
    UnreadTail(String, Membership),
    RemovedSince(String, i64, Option<Vec<matterflow::removals::Position>>),
    JiraBatch(u64, Vec<String>, Result<Vec<User>>),
    JiraPerson(String, u64, bool, Box<Result<User>>),
    Groups(String, Vec<GroupRef>, HashSet<String>),
    GroupPeople(String, Option<Vec<User>>),
    Missed(String, Vec<navigation::Target>),
    Certificate(CertificateIssue),
    RestoreFailed(SavedConnection, Error, Option<CertificateIssue>),
    PersonLink(Box<User>, bool),
    ThreadLink(String, String),
    Reminder,
    Quote(String, quote::State),
    LookupPeople(Vec<User>,bool),
    LookupChannels(Vec<Channel>),
    LookupPosts(Vec<Post>, bool, usize),
    LookupFiles(Vec<FileInfo>),
    Work(WorkReply),
    Extra(Update),
    Restore(Option<(Api, User, bool, matterflow::peer_progress::Journal)>),
    Site(Site, Api),
    Trust(Api, String),
    Auth(Api, User, bool, matterflow::peer_progress::Journal),
    Logout(bool),
    Teams(Vec<Team>),
    Channels(String, Vec<Channel>, Option<Vec<Membership>>),
    Profiles(Vec<User>),
    Window(String, bool, WindowPage),
    RepairFiles(u64, String, String, Option<Box<Post>>),
    Peek(u64, String, Result<WindowPage>),
    SplitPage(u64, String, bool, Result<WindowPage>),
    RawPage(String, WindowPage),
    Pins(String, Vec<Post>),
    Sent(String, String, Result<Post>),
    Edited(Post),
    Deleted(String, String),
    Reacted(Reaction, bool),
    Receipts(receipts::Response),
    Viewed(reading::Snapshot, Result<Option<i64>>),
    ManualRead(reading::ManualRead, Result<()>, Result<()>),
    Previews(Vec<previews::Entry>),
    Results(Vec<Post>, usize, bool, Option<String>),
    People(Vec<User>,bool),
    Direct(Channel),
    Placed(String, String, Channel),
    Checked,
    Picked(String, Option<Vec<std::path::PathBuf>>),
    Reselected(String, String, Vec<Attachment>),
    Uploaded(String, String, Vec<String>, Result<()>),
    Saved(Option<matterflow::downloads::Record>),
}
type Envelope = (&'static str, u64, Result<Reply>);
#[path="contacts.rs"] pub mod contacts;
#[path="recovery.rs"]
mod recovery;
pub struct Controller {

    pub draft_error: bool,
    pub drafts_unreadable: bool,
    pub draft_conflict: bool,
    temporary_login: bool,
    snapshot: matterflow::drafts::Snapshot,
    snapshot_at: Instant,
    pub ad: contacts::Directory,
    pub isolated: bool,
    pub slot: u8,
    pub progress: Progress,
    pub thread_progress: Progress,
    pub saving: Progress,
    pub relay:crate::ui::relay::Relay,

    activity: matterflow::activity::Settings,
    typing: Option<mpsc::Sender<(String, String)>>,
    pub serial_session: u64,
    pub form: Form,
    pub chat: Chat,
    pub api: Option<Api>,
    pub error: Option<Error>,
    pub confirm_logout: bool,
    ctx: egui::Context,
    pub rt: std::sync::Arc<Runtime>,
    tx: mpsc::Sender<Envelope>,
    rx: mpsc::Receiver<Envelope>,
    jobs: HashMap<&'static str, (u64, JoinHandle<()>)>,
    // Independent of the dialog, which is dismissed during reconnects.
    work_owner: Option<(String, std::sync::Arc<()>)>,
    serial: u64,
    page_session: u64,
    live: Option<(mpsc::Receiver<Event>, JoinHandle<()>)>,
    refresh_at: Option<Instant>,
    list_at: Option<Instant>,
    read_sync: read_sync::ReadSync,
    check_at: Instant,
    pub remote_logout_failed: bool,
    pub saved_ok: bool,
    pub paused: bool,
    pub foreground: bool,
    pub receipts: receipts::Book,
    history_writer: receipts::Writer,
}
impl Controller {
    pub fn new(ctx: egui::Context, restore: bool) -> Self {
        Self::with_runtime(
            ctx,
            restore,
            std::sync::Arc::new(
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(3)
                    .enable_all()
                    .build()
                    .unwrap(),
            ),
        )
    }
    pub fn with_runtime(ctx: egui::Context, restore: bool, rt: std::sync::Arc<Runtime>) -> Self {
        let (tx, rx) = mpsc::channel(64);
        let mut s = Self {
            draft_error: false, drafts_unreadable: false, draft_conflict: false, temporary_login: false,
            snapshot: Default::default(), snapshot_at:Instant::now(),
            ad:Default::default(), isolated: !restore,
            history_writer: Default::default(),
            slot: 0,
            progress: Default::default(),
            thread_progress: Default::default(),
            saving: Default::default(),
            relay:Default::default(),

            activity: Default::default(),
            typing: None,
            serial_session: rand::random::<u64>() >> 1,
            ctx,
            rt,
            tx,
            rx,
            jobs: Default::default(),
            work_owner: None,
            serial: 0,
            page_session: 0,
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
            read_sync: Default::default(),
            check_at: Instant::now(),
            remote_logout_failed: false,
            saved_ok: false,
            paused: false,
            foreground: true,
            receipts: Default::default(),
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
        if key == "worksave" {
            let Some(plan) = self.chat.desk.dialog.as_mut() else {
                return;
            };
            self.work_owner = Some((
                plan.post.channel_id.clone(),
                std::mem::take(&mut plan.permit),
            ));
        }
        if key == "page" {
            self.page_session = self.serial_session;
        }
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
            for other in [
                "profile-fields",
                "invite-search",
                "directory-people",
                "directory-channels",
                "directory-files",
            ] {
                self.cancel(other);
            }
        }

        if key == "worksave" {
            self.work_owner = None;
        }
        if let Some((_, job)) = self.jobs.remove(key) {
            job.abort()
        }
    }
    pub fn restore(&mut self) {
        self.restore_with(None)
    }
    pub fn retry_restore(&mut self) {
        self.restore_with(self.form.recovery.clone())
    }
    fn restore_with(&mut self, choice: Option<SavedConnection>) {
        self.form.busy = true;
        self.form.recovery = None;
        self.form.certificate = None;
        self.error = None;
        if self.isolated {
            self.form.busy = false;
            return;
        }
        let slot = self.slot;
        self.form.saved = true;
        if vault::pending(slot)==Ok(true) {
            self.form.forget_pending=true;
            self.form.busy=false;
            return;
        }
        self.run("auth", async move {
            let Some(s) = vault::load(slot)? else {
                return Ok(Reply::Restore(None));
            };
            Self::resume(slot, s, choice).await
        })
    }
    async fn resume(slot: u8, mut s: Session, choice: Option<SavedConnection>) -> Result<Reply> {
        let stored = s.system_only;
        s.system_only |= vault::system_only(slot, &s.base)?;
        let before = s.system_only;
        if let Some(selected) = choice.filter(|v| v.matches(slot, &s)) {
            s.system_only = !selected.enabled;
        }
        let failure = |e, issue| {
            let issue = if let Error::Certificate(reason) = e { Some(reason) } else { issue };
            Reply::RestoreFailed(SavedConnection {
                slot,
                base: s.base.clone(),
                user_id: s.user_id.clone(),
                enabled: !s.system_only,
            }, e, issue)
        };
        let api = match Api::restore(&s) {
            Ok(api) => api,
            Err(e @ Error::Certificate(_)) => return Ok(failure(e, None)),
            Err(e) => return Err(e),
        };
        // Disabling a trust anchor must survive even a failed retry. An opt-in,
        // on the other hand, is saved only after confirming the account via /me.
        if !stored && s.system_only {
            s.embedded_root = false;
            vault::save_trust(slot, &s)?;
        }
        let (api, me) = match api.with_system_first(s.system_only, Api::me).await {
            Ok(pair) => pair,
            Err((e @ (Error::Network | Error::Timeout | Error::ProxyAuth | Error::ClientCertificate | Error::ProxyIpv6 | Error::TlsHandshake | Error::Certificate(_)), issue)) => {
                return Ok(failure(e, issue));
            }
            Err((e, _)) => return Err(e),
        };
        if me.id != s.user_id {
            return Err(Error::Expired);
        }
        // Never persist a rejected connection or a choice made for a different account.
        let changed = before && !s.system_only;
        let journal = Self::read_history(slot, &api, &me).await;
        Ok(Reply::Restore(Some((api, me, changed, journal))))
    }
    pub fn set_ca(&mut self, on: bool) {
        let Some(api) = self.api.as_ref() else { return };
        let api = api.clone();
        self.cancel("trust");
        if on {
            self.run("trust", async move {
                let (a, me) = api
                    .with_system_first(false, Api::me)
                    .await
                    .map_err(|(e, _)| e)?;
                Ok(Reply::Trust(a, me.id))
            });
        } else {
            match api.system_client() {
                Ok(a) => self.accept_trust(a),
                Err(e) => self.error = Some(e),
            }
        }
    }
    fn accept_trust(&mut self, a: Api) {
        if self.saved_ok
            && !self.isolated
            && vault::save_trust(self.slot, &a.session(&self.chat.me)).is_err()
        {
            self.error = Some(Error::Vault);
            return;
        }
        if self.saved_ok && !self.isolated {
            let result = if a.system_only {
                vault::restrict_trust(self.slot, &a.base)
            } else {
                vault::clear_restriction(self.slot, &a.base)
            };
            if let Err(e) = result { self.error = Some(e); }
        }
        self.api = Some(a);
        if !self.paused {
            self.start_live();
        }
    }
    pub fn probe(&mut self) {
        let base = self.form.address.clone();
        let off = !self.form.automatic_ca(self.form.trust_base().as_deref());
        self.form.verified = None;
        self.form.certificate = None;
        self.form.busy = true;
        self.error = None;
        self.run("auth", async move {
            let api = match Api::new(&base) {
                Ok(api) => api,
                Err(Error::Certificate(reason)) => return Ok(Reply::Certificate(reason)),
                Err(e) => return Err(e),
            };
            match api.with_system_first(off, Api::probe).await {
                Ok((a, site)) => Ok(Reply::Site(site, a)),
                Err((_, Some(reason))) => Ok(Reply::Certificate(reason)),
                Err((e, None)) => Err(e),
            }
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
        let verified = self.form.verified.clone().filter(|a| a.base == base);
        let name = self.form.name.trim().to_owned();
        let oauth = self.form.oauth && site.public_oauth && !self.isolated;
        let client = self.form.client_id.trim().to_owned();
        let callback = self.form.callback.trim().to_owned();
        let ctx = self.ctx.clone();
        let pw = std::mem::take(&mut self.form.password);
        let mfa = std::mem::take(&mut self.form.code);
        let slot = self.slot;
        let remember = self.form.remember && !self.isolated && !self.form.temporary;
        self.form.remember = remember;
        self.form.busy = true;
        self.error = None;
        self.ctx.memory_mut(|m| m.data.clear());
        self.run("auth", async move {
            let api = match verified {
                Some(v) => v,
                None => Api::new(&base)?,
            };

            let result = if oauth {
                api.public_login(&client, &callback, move |url| {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                    ctx.request_repaint()
                })
                .await
            } else {
                api.login(&name, &pw, &mfa).await
            };
            let (api, me) = result?;
            let written = !remember || vault::save(slot, &api.session(&me)).is_ok();
            let journal = if remember && written {
                Self::read_history(slot, &api, &me).await
            } else {
                Default::default()
            };
            Ok(Reply::Auth(api, me, written, journal))
        })
    }
    async fn read_history(slot: u8, api: &Api, me: &User) -> matterflow::peer_progress::Journal {
        let scope = conversation::scope(&api.base, &me.id);
        tokio::task::spawn_blocking(move || matterflow::peer_progress::Journal::load(slot, &scope))
            .await
            .ok()
            .flatten()
            .unwrap_or_default()
    }
    fn connected(&mut self, api: Api, me: User, journal: matterflow::peer_progress::Journal) {
        self.cancel("worksave");
        self.form = Form::default();
        self.api = Some(api.clone());
        self.reset_receipts();
        self.chat = Chat::default();
        self.chat.users.insert(me.id.clone(), me.clone());
        self.chat.drag_nonce = rand::random();
        self.chat.dm_scope = conversation::scope(&api.base, &me.id);
        self.chat.me = me;
        self.receipts.progress.journal = journal;
        if self.saved_ok && !self.isolated {
            self.chat.removals=matterflow::removals::Journal::restore(self.slot,&self.chat.dm_scope);
            self.chat.dictionary=matterflow::dictionary::words(self.slot,&self.chat.dm_scope);
            self.chat.downloads =
                matterflow::downloads::History::restore(self.slot, &self.chat.dm_scope)
                    .unwrap_or_default();
        }
        self.read_drafts();
        self.error = None;
        self.relay.cancel();
        self.serial_session += 1;
        self.settings();
        self.start_live();
        self.teams();
        self.check_at = Instant::now() + Duration::from_secs(240);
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
            self.rt.spawn(realtime::listen_with_presence(
                self.activity.clone(),
                api,
                self.chat.me.id.clone(),
                tx,
                move || ctx.request_repaint(),
                receiver,
            )),
        ));
    }
    pub fn restrict_site(&mut self, policy: &matterflow::policy::Policy) {
        let denied = |api: &Api| !policy.allows(&api.base)
            || (api.embedded_root && !policy.embedded_root);
        if self.api.as_ref().is_some_and(denied)
            || self.form.verified.as_ref().is_some_and(denied)
            || self
                .form
                .site
                .as_ref()
                .is_some_and(|site| !policy.allows(&site.base))
        {
            self.stop();
            self.form = Form::default();
            self.error = Some(Error::Policy);
        }
    }
    fn flush_local(&mut self){
        if self.saved_ok && !self.isolated {self.chat.removals.flush(self.slot,&self.chat.dm_scope,true);}
        if self.saved_ok && !self.isolated && self.chat.dict_dirty{
            self.chat.dict_dirty=!matterflow::dictionary::save_words(self.slot,&self.chat.dm_scope,&self.chat.dictionary);
        }
    }
    fn stop(&mut self) {
        self.store_drafts();
        self.snapshot=Default::default();

        self.draft_error=false;
        self.drafts_unreadable=false;
        self.draft_conflict=false;
        self.temporary_login=false;
        self.cancel("worksave");
        self.flush_local();
        self.history_writer.flush();
        if let Some((_, job)) = self.live.take() {
            job.abort()
        }
        for (_, (_, job)) in self.jobs.drain() {
            job.abort()
        }
        self.relay.cancel();
        self.serial_session += 1;
        self.typing = None;
        self.refresh_at = None;
        self.list_at = None;
        self.read_sync=Default::default();
        self.reset_receipts();
        self.chat = Chat::default();
        self.api = None;
        self.activity = Default::default();
        self.confirm_logout = false;
        // UI caches are invalidated for this session only by the window owner.
    }
    pub fn logout(&mut self, reason: Option<Error>) {
        if self.running("exit") {return}
        let slot=self.slot;
        let clear=!self.isolated && (self.saved_ok || self.form.saved);
        if clear && vault::begin_forget(slot).is_err(){
            self.error=Some(Error::Vault);
            return;
        }
        self.ad=Default::default();
        self.paused=false;
        let api=self.api.clone();
        let address=api.as_ref().map(|a| a.base.clone()).unwrap_or_default();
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
            let erased = if !clear { Ok(()) }
                else if matches!(reason, Some(Error::Expired | Error::Terms)) { vault::finish_expired(slot) }
                else { vault::finish_forget(slot) };
            let remote = if let Some(api) = api.filter(|_| reason != Some(Error::Expired)) {
                matches!(api.logout().await, Ok(()) | Err(Error::Expired))
            } else {
                true
            };
            erased?;
            Ok(Reply::Logout(remote))
        })
    }
    pub fn teams(&mut self) {
        if let Some(a) = self.api.clone() {
            self.run("teams", async move { Ok(Reply::Teams(a.teams().await?)) })
        }
    }
    pub fn team(&mut self, id: String) {
        self.chat.work_teams = self.chat.work_scope();
        self.unpin_side();
        self.close_peek();
        self.cancel("alert-evidence");
        if self.chat.team != id {
            self.chat.evidence = Default::default();
        } else {
            self.chat.evidence.reconnect();
        }
        self.close_invite();
        for key in ["restorepoint", "room-stats", "photo", "callstate", "older-unread", "removed-since"] {
            self.cancel(key);
        }
        self.chat.order_ack=None;
        self.chat.pending_profiles.clear();
        self.chat.room_stats.clear();
        self.chat.list_focus=false;
        self.chat.parked_chat=false;
        self.chat.just_opened=false;
        self.chat.reminder=None;
        self.chat.pending_edit=None;
        self.chat.pending_link = None;
        self.cancel("link");
        self.close_lookup();
        self.cancel("worklist");
        self.cancel("schedule-list");
        self.cancel("worksave");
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
        self.cancel("catch-notices");
        self.chat.extra.team_reset();
        self.chat.forward=None;
        self.chat.keep_unread=false;
        self.chat.channel_admins.clear();
        self.chat.navigator = Default::default();
        self.cancel("missed");
        self.cancel("reference-members");
        self.cancel("previews");
        self.chat.preview = Default::default();
        self.cancel("jump");
        self.cancel("categories");
        self.chat.folder_ack = None;
        self.cancel("tracked");
        self.cancel("read-sync");
        self.read_sync=Default::default();
        self.chat.team = id;
        self.fetch_groups();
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
        self.read_sync.during_list.clear();
        self.run("channels", async move {
            let (list, members) = tokio::join!(a.channels(&team), a.members(&team));
            let members = match members {
                Ok(list) => Some(list),
                Err(e @ (Error::Expired | Error::Unauthorized | Error::Terms)) => return Err(e),
                // A failed endpoint, including a 403 for the whole list, is not
                // evidence of removal from every channel.
                Err(_) => None,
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
            .chain(chat.peek.iter().flat_map(|p| p.posts.iter()))
            .chain(chat.extra.cache.get(&chat.split.id).into_iter().flat_map(|t|t.posts.iter().rev().take(80)))
            .chain(chat.extra.snippets.values())
            .chain(chat.extra.tracked.iter().filter_map(|t| t.post.as_ref()))
            .flat_map(|p| {
                std::iter::once(p.user_id.as_str())
                .chain(p.event_target().map(|(id,_)|id).filter(|id| id.len()==26 && id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit())))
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
    fn room_stats(&mut self,force:bool){
        let Some(ch)=self.chat.active().filter(|ch|matches!(ch.kind.as_str(),"O"|"P"|"G"))else{return};
        if !force && self.chat.room_stats.get(&ch.id).is_some_and(|v|v.2.elapsed()<Duration::from_secs(90)){return}
        let Some(api)=self.api.clone()else{return};
        let id=ch.id.clone();
        self.run("room-stats",async move{
            tokio::time::sleep(Duration::from_millis(260)).await;
            let (n,p)=api.room_stats(&id).await?;
            Ok(Reply::RoomStats(id,n,p))
        })
    }
    pub fn open(&mut self, id: String) {
        if self.ad.active() && let Some(uid)=self.chat.channels.iter().find(|c|c.id==id&&c.kind=="D").and_then(|c|c.peer(&self.chat.me.id)){ self.ad.want(uid); }
        self.activate_channel(id, false);
    }
    pub fn latest_chat(&mut self){
        let id=self.chat.current.clone();
        self.chat.desk.anchors.remove(&id);
        self.chat.go_end=true;
        self.open(id);
        self.chat.go_end=true;
        self.chat.smooth_tail=true;
    }
    fn activate_channel(&mut self, id: String, context: bool) {
        let force_tail=self.chat.go_end && self.chat.current==id && !context;
        self.cancel("receipt-peer");
        self.receipts.opened();
        self.close_lookup();
        self.chat.desk.search_at = None;
        if self.chat.parked_chat && !context {
            self.chat.parked_chat = false;
            if self.chat.current == id && !self.chat.extra.context {
                self.dismiss();
                self.chat.anchor = self.chat.last_visible.clone();
                self.began_reading();
                return;
            }
        }
        self.cancel("restorepoint");
        self.chat.desk.restore = None;
        self.chat.parked_chat = false;
        self.chat.desk.page = Shelf::Chat;
        if !self.chat.current.is_empty() && id != self.chat.current {
            let d = &mut self.chat.desk;
            if d.last_channels.len() > 24 {
                d.last_channels.remove(0);
            }
            d.last_channels.push(self.chat.current.clone());
            d.anchors.remove(&self.chat.current);
            if self.chat.browsing && let Some(point) = self.chat.last_visible.clone() {
                d.anchors.insert(self.chat.current.clone(), point);
            }
        }
        self.cancel("panel");
        self.cancel("page");
        self.cancel("suggest");
        self.cancel("jump");
        let old = self.chat.current.clone();
        if id!=old && self.chat.pinned(&id) && self.chat.side_candidate(&old){
            self.chat.split.return_to=Some(old.clone());
        }
        if !old.is_empty()
            && old != id
            && !self.chat.extra.context
            && !self.chat.feed.posts.is_empty()
        {
            if self.chat.extra.cache.len() >= 4 {
                self.chat.extra.cache.retain(|id,_|*id==self.chat.split.id)
            }
            self.chat
                .extra
                .cache
                .insert(old, std::mem::take(&mut self.chat.feed));
        }
        self.chat.reset_feed();
        self.chat.navigator.channel.clear();
        self.chat.go_end=force_tail;
        self.chat.extra.unread = self.chat.members.get(&id).map_or(0, |m| m.last_viewed_at);
        self.chat.feed = self.chat.extra.cache.remove(&id)
            .filter(|t| t.newer.is_none()).unwrap_or_default();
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
        let changed = self.chat.current != id;
        self.chat.current = id;
        if changed && !context {
            self.remember_chat();
        }
        if self.chat.split.id == self.chat.current {self.chat.split.loaded=false;self.cancel("split-page");}
        self.chat.keep_unread=false;
        self.room_stats(false);
        self.chat.restore_markers();
        if let Some(peer) = self.chat.active().and_then(|c| c.peer(&self.chat.me.id)) {
            self.presence(vec![peer.to_owned()]);
        }
        self.chat.just_opened = self.chat.anchor.is_none();
        self.error = None;
        if context {
            self.chat.feed = Timeline::default();
            self.chat.restore_markers();
            self.chat.anchor = None;
            self.chat.extra.context = true;
            self.chat.just_opened = false;
            self.checkpoint();
        } else {
            self.began_reading();
            self.page(false)
        }
    }
    pub fn newer(&mut self) {
        if self.chat.loading || !self.chat.extra.context {
            return;
        }
        let (Some(a), Some(edge)) = (self.api.clone(), self.chat.extra.after.clone()) else {
            return;
        };
        let ch = self.chat.current.clone();
        let crt = !self.chat.inline(&ch);
        self.chat.loading = true;
        self.chat.extra.pending_newer = false;
        self.run("page", async move {
            Ok(Reply::Window(
                ch.clone(),
                true,
                a.window_page(&ch, Some(&edge), true, crt).await?,
            ))
        })
    }
    pub fn page(&mut self, older: bool) {
        let Some(a) = self.api.clone() else { return };
        let ch = self.chat.current.clone();
        if ch.is_empty() || self.chat.loading {
            return;
        }
        if !older && self.chat.extra.context {
            return;
        }
        let before = if older {
            let Some(cursor) = self.chat.feed.before.clone() else {
                return;
            };
            Some(cursor)
        } else {
            None
        };
        let crt = !self.chat.inline(&ch);
        if !older {
            self.chat.check_main_tail(0);
            self.chat.reading.check.begin();
            self.chat.feed.begin_refresh();
            self.chat.reading.fetching = self.chat.activity(&ch);
        }
        let resume=if !older && !self.chat.reading.loaded {self.chat.anchor.clone().filter(|(id,_)|!self.chat.feed.posts.iter().any(|p|p.id==*id))}else{None};
        let edge=self.chat.extra.unread;
        let around=!older && self.chat.just_opened && edge>0 && !self.chat.go_end &&
            self.chat.active().is_some_and(|c|self.chat.unread_count(c)>=PAGE as i64/2);
        self.chat.loading = true;
        self.run("page", async move {
            if let Some((pid,_))=resume && let Ok((channel,w))=a.around_mode(&pid,!crt).await && channel==ch {
                return Ok(Reply::RawPage(ch,w))
            }
            if around && let Ok(w)=a.unread_window(&ch,crt,edge).await{
                return Ok(Reply::RawPage(ch,w))
            }
            let part = a.window_page(&ch, before.as_deref(), false, crt).await?;
            if older {
                Ok(Reply::Window(ch, false, part))
            } else {
                Ok(Reply::RawPage(ch, part))
            }
        })
    }
    pub fn attach_to(&mut self, ch: String, path: std::path::PathBuf) {
        if !self.chat.valid_slot(&ch) {
            return;
        }
        let Ok(stamp) = matterflow::files::FileStamp::selected(&path) else {
            self.error = Some(Error::LocalFile);
            return;
        };
        if !ch.is_empty() && !self.chat.outbox.contains_key(&ch) {
            let v = self.chat.attached.entry(ch.clone()).or_default();
            if v.len() < 10 && !v.iter().any(|f| f.path == path) {
                v.push(Attachment {
                    stamp: Some(stamp),
                    _lease: None,
                    id: rand::random(),
                    path,
                    uploaded: None,
                    image: None,
                });
                self.chat.drafts.file_added(&ch);
            } else if v.len() >= 10 {
                self.error = Some(Error::TooLarge)
            }
        }
    }
    pub fn pick(&mut self, ch: String) {
        let missing = self.chat.outbox.get(&ch).and_then(|p| match p.state {
            Delivery::Reselect(n) => Some((p.key.clone(), n)),
            _ => None,
        });
        self.run("pick", async move {
            tokio::task::spawn_blocking(move || {
                let paths = rfd::FileDialog::new().pick_files();
                let Some((key,n))=missing else {return Ok(Reply::Picked(ch, paths))};
                let Some(paths)=paths else {return Ok(Reply::Picked(ch,None))};
                if paths.len()!=n || n>10 || paths.iter().collect::<HashSet<_>>().len()!=n {
                    return Err(Error::AttachmentCount(n));
                }
                let files=paths.into_iter().map(|path| {
                    let stamp=matterflow::files::FileStamp::selected(&path)?;
                    Ok(Attachment { stamp:Some(stamp), _lease:None, id:rand::random(),
                        path, image:None, uploaded:None })
                }).collect::<Result<Vec<_>>>()?;
                Ok(Reply::Reselected(ch,key,files))
            }).await.map_err(|_|Error::LocalFile)?
        })
    }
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
            if let Some(p) = self.chat.outbox.get_mut(&ch) {
                p.state = Delivery::Cancelled;
            }
            self.recover(ch)
        }
    }
    pub fn send_to(&mut self, ch: String, retry: bool) {
        if self.relay.pending(&ch){return}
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
                || self.chat.drafts.2.contains_key(&ch)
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
                // Keep successful IDs even when the next file fails.
                let mut ids = Vec::new();
                let result = async {
                    for file in files {
                        let progress = status.clone();
                        let id = if let Some(id) = file.uploaded {
                            id
                        } else if let Some(b) = file.image {
                            a.upload(
                                &channel,
                                if file.path.to_str() == Some("Clipboard.png") {
                                    "Clipboard.png"
                                } else {
                                    "Edited.png"
                                },
                                (*b).clone(),
                            )
                            .await?
                        } else {
                            a.upload_selected(&channel, &file.path, file.stamp, move |n, m| progress.set(n, m))
                                .await?
                        };
                        ids.push(id)
                    }
                    Ok(())
                }
                .await;
                Ok(Reply::Uploaded(ch, key, ids, result))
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
    pub fn recovery_needs_quote(&self, ch: &str) -> bool {
        self.chat
            .outbox
            .get(ch)
            .and_then(|p| p.quote.as_ref())
            .zip(self.chat.drafts.1.get(ch))
            .is_some_and(|(earlier, current)| earlier != current)
    }

    pub fn recover(&mut self, ch: String) {
        self.recover_with_quote(ch, None)
    }

    pub fn recover_with_quote(&mut self, ch: String, choice: Option<RecoveryQuote>) {
        // One draft supports one reply target. Preserve both records until
        // the user explicitly picks the target of the combined text.
        if self.recovery_needs_quote(&ch) && choice.is_none() {
            return;
        }
        if let Some(p) = self.chat.outbox.remove(&ch) {
            if let Some(id) = p.quote {
                if matches!(choice, Some(RecoveryQuote::Earlier)) {
                    self.chat.drafts.1.insert(ch.clone(), id);
                } else {
                    self.chat.drafts.1.entry(ch.clone()).or_insert(id);
                }
            }
            if let Some(file) = p.file {
                self.chat
                    .attached
                    .entry(ch.clone())
                    .or_default()
                    .extend(file);
            }
            if !p.text.is_empty() {
                let draft = self.chat.drafts.text(&ch);
                if !draft.is_empty() && !p.text.ends_with('\n') && !draft.starts_with('\n') {
                    draft.insert(0, '\n')
                }
                draft.insert_str(0, &p.text);
            }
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
            let q = &mut self.chat.reaction_queue;
            q.retain(|(p, e, _)| p != &post || e != &emoji);
            if q.len() < 48 {
                q.push_back((post, emoji, remove))
            } else {
                self.error = Some(Error::Rate(1))
            }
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
    pub fn latest_replies(&mut self) {
        let Panel::Thread(root) = &self.chat.panel else {
            return;
        };
        if self.chat.thread_ui.fetching_tail || self.api.is_none() {
            return;
        }
        self.chat.thread_history.remove(root);
        self.chat.thread_ui.fetching_tail = true;
        self.chat.thread_ui.smooth_tail = false;
        self.chat.thread_ui.opening = false;
        self.chat.thread_ui.resume = None;
        self.chat.navigator.pending = None;
        self.thread_page(false);
    }
    pub fn thread(&mut self, id: String) {
        if self.chat.inline(&self.chat.current) {
            self.jump(id);
            return;
        }
        self.chat.desk.page = Shelf::Chat;
        self.chat.close();
        self.chat.navigator.pending = None;
        self.chat.panel = Panel::Thread(id.clone());
        self.chat.extra.more_thread = false;
        self.chat.thread_ui.editor_focus = true;
        self.receipts.thread = None;
        self.chat.thread_ui.opening=true;
        if let Some(t)=self.chat.extra.topic(&id).filter(|t| t.unread_replies>0 || t.unread_mentions>0){
            self.chat.thread_ui.edge=t.last_viewed_at;
            self.chat.thread_ui.unread=t.unread_replies.max(t.unread_mentions) as usize;
        }
        if let Some((pid,d,_))=self.chat.thread_history.get(&id){
            self.chat.thread_ui.resume=Some((pid.clone(),*d));
        }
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
        if self.chat.lookup.active {self.ad.close_search();}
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
        if q.is_empty() {
            return;
        }
        if page == 0 && scope.is_none() {
            c.lookup.people = contacts::private_hits(c, &q);
        }
        let Some(api) = self.api.clone() else { return };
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
                let (mut users,partial)=a.people_page(&q2).await?;
                users.truncate(100);
                Ok(Reply::LookupPeople(users,partial))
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
        for key in ["directory-people","directory-channels","directory-files"] {self.cancel(key)}
        self.chat.found=contacts::private_hits(&self.chat,&self.chat.query);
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
        self.chat.found_partial=false;
        self.cancel("directory-people");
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
        if matches!(self.chat.panel,Panel::People|Panel::Search){
          let hits=contacts::private_hits(&self.chat,&q);
          self.chat.found=hits;
        }
        if matches!(self.chat.panel, Panel::People) {
            self.run(
                "panel",
                async move {let (users,partial)=a.people_page(&q).await?; Ok(Reply::People(users,partial)) },
            );
        } else {
            self.result_page(0);
            if matches!(self.chat.panel, Panel::Search) && !q.is_empty() {
                let (api, term) = (a.clone(), q.clone());
                self.run("directory-people", async move {
                    let (users,partial)=api.people_page(&term).await?; Ok(Reply::People(users,partial))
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
        if self.chat.extra.panel_error.take().is_some_and(|e| self.error == Some(e)) {
            self.error = None;
        }
        self.cancel("panel");
        self.cancel("callstate");
        self.chat.close();
        self.chat.desk.page = Shelf::Chat;
        self.chat.desk.search_at = None;
    }
    fn error(&mut self, key: &str, e: Error) {
        if key == "panel" {
            self.chat.thread_ui.fetching_tail = false;
            self.chat.thread_ui.during_fetch = Default::default();
        }
        if key=="directory-people"||key=="panel"&&matches!(self.chat.panel,Panel::People){self.chat.found_partial=true;}
        if key == "command" && (e.uncertain() || matches!(e, Error::Missing | Error::Rejected(409)))
        {
            self.chat.extra.category_stale = true;
            self.channels();
        }
        if matches!(e, Error::Expired | Error::Terms) && (self.api.is_some() || self.form.saved) {
            self.logout(Some(e));
            return;
        }
        match key {
            k if LOOKUPS.contains(&k) && e != Error::Unauthorized => {
                self.chat.lookup.failed = true;
                self.chat.lookup.other_failure |= key != LOOKUPS[2];
                if key==LOOKUPS[0]{self.chat.lookup.people_partial=true;}
                return;
            }
            "room-stats" | "findemoji" | "restorepoint" => return,
            "download" if e != Error::Unauthorized => {
                self.chat.download_error = Some(e);
                return;
            }
            "reminder" => {
                self.chat.reminder_error = Some(e);
                return;
            }
            "schedule-list" => {
                self.chat.desk.schedule_issue = Some(e);
                self.chat.desk.schedule_at = None;
                return;
            }
            "worksave" if self.chat.desk.dialog.as_ref().is_some_and(|p| p.scheduled) => {
                self.chat.desk.observe_schedule(250);
            }
            "worklist" => self.chat.desk.failed = true,
            "suggest" | "plugins" | "presence" | "custom" | "tracked" | "readthread" | "groups"
                if e != Error::Unauthorized =>
            {
                return;
            }
            "auth" | "exit" => {
                if key=="exit" {
                    self.form.saved=true;
                    self.form.forget_pending=true;
                }
                self.form.busy = false;
                if e == Error::Mfa {
                    self.form.mfa = true
                }
            }
            "page" => {
                self.chat.history_failed = true;
                // Only a failed request for the current tail invalidates that boundary.
                // A failed prepend must not block reading fresh websocket arrivals.
                if self.chat.reading.fetching.take().is_some() {
                    self.chat.reading.loaded = false;
                    self.chat.reading.check.failed(e);
                }
                self.chat.loading = false;
                if matches!(e, Error::Forbidden | Error::Missing) {
                    let id = self.chat.current.clone();
                    self.stop_delivery(Some(&id));
                    self.chat.remove(&id);
                    self.cancel("download");
                    self.cancel("jump");
                    self.cancel("panel")
                } else if e != Error::Unauthorized {
                    // A retry can finish after a different operation failed.
                    // Keep the history banner local to this conversation.
                    self.chat.history_error = Some(e);
                    return;
                }
            }
            "channels" | "teams" => {
                self.chat.listing = false;
                if e.uncertain() || matches!(e, Error::Rate(_)) {
                    self.read_sync.list_failure(key == "teams", e);
                } else {
                    self.read_sync.membership_result(true);
                    self.read_sync.list_error = None;
                }
                if matches!(e, Error::Forbidden | Error::Missing) {
                    self.stop_delivery(None);
                    self.invalidate();
                    self.chat.reset_feed();
                    self.chat.work_teams = self.chat.work_scope();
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
            "panel" if matches!(self.chat.panel, Panel::Thread(_)) => {
                // In particular a 403/404 is not a successful empty page.
                // Discard inaccessible data and keep the retry affordance.
                self.chat.results.clear();
                self.chat.extra.more_thread = false;
                let view = &mut self.chat.thread_ui;
                view.failed = true;
                view.fetching_newer = false;
                view.received_page = false;
                view.after = false;
                view.limited = false;
                view.opening = true;
                view.smooth_tail = false;
                view.jump = None;
            }
            "panel"
                if (e.uncertain() || matches!(e, Error::Rate(_)))
                    && matches!(self.chat.panel, Panel::Info | Panel::Search | Panel::Saved) =>
            {
                // Paging doesn't commit the new index until success. Keep the
                // previous page visible and the pager usable on transport errors.
            }
            "panel" => {
                let retryable = e.uncertain() || matches!(e, Error::Rate(_));
                if retryable && matches!(self.chat.panel, Panel::Info | Panel::Search | Panel::Saved | Panel::Tracked) {
                    // The page and its cursor form one snapshot. Keep both for retry.
                    self.chat.extra.panel_error = Some(e);
                } else {
                    self.chat.extra.panel_error = None;
                    self.chat.results.clear();
                    self.chat.found.clear();
                    self.chat.extra.members_page = 0;
                    self.chat.extra.members_more = false;
                    self.chat.extra.result_page = 0;
                    self.chat.extra.result_next = false;
                    self.chat.extra.result_term = None;
                    if matches!(self.chat.panel, Panel::Info) {
                        self.chat.channel_admins.clear();
                    }
                }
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
    #[cfg(test)]
    pub(crate) fn fixture_team(&mut self, team: String, n:usize) {
        let list=(0..n).map(|i|Channel {
            id:format!("{}{:022}",&team[..4],i),team_id:team.clone(),
            kind:"O".into(),display_name:format!("Секция {i}"),..Default::default()
        }).collect();
        self.apply(Reply::Channels(team,list,Some(vec![])));
    }
    fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::LookupPeople(mut v,partial) => {
                self.chat.lookup.people_partial=partial;
                v.retain(|u|u.contactable()&&u.id!=self.chat.me.id);
                self.ad.decorate_hits(&mut v,&self.chat.filter);
                self.presence(v.iter().map(|u| u.id.clone()).collect());
                contacts::queue::merge(&mut self.chat.lookup.people,v);
            }
            Reply::LookupChannels(v) => self.chat.lookup.channels = v,
            Reply::RemovedSince(ch,edge,items)=>{
                if self.chat.channels.iter().any(|c|c.id==ch){
                    if let Some(items)=items { for item in items{self.chat.deleted_at(item);} }
                    else {self.chat.removals.retry(&ch,edge);self.ctx.request_repaint_after(Duration::from_secs(60));}
                }
            }
            Reply::LookupPosts(mut v, n, i) => {
                self.chat.clean_page(&mut v);
                self.chat.lookup.posts = v;
                self.chat.lookup.next = n;
                self.chat.lookup.page = i;
                self.chat.lookup.failed = self.chat.lookup.other_failure;
            }
            Reply::LookupFiles(mut v) => {v.retain(|f|!self.chat.removals.contains(&f.post_id));self.chat.lookup.files = v},
            Reply::Work(w) => self.completed_work(w),
            Reply::RoomStats(ch,n,p)=>{if self.chat.channels.iter().any(|c|c.id==ch){self.chat.room_stats.insert(ch,(n,p,Instant::now()));}}
            Reply::UnreadTail(team,m)=>self.finish_unread(team,m),
            Reply::Extra(v) => self.update_extra(v),
            Reply::Logout(remote) => {
                self.form.busy = false;
                self.remote_logout_failed = !remote
            }
            Reply::RestoreFailed(connection, e, issue) => {
                self.form.busy = false;
                self.form.recovery = Some(connection);
                self.form.certificate = issue;
                self.error = Some(e);
            }
            Reply::Restore(v) => {
                self.form.busy = false;
                self.form.saved = false;
                if let Some((a, u, changed, journal)) = v {
                    let write_failed = changed
                        && !self.isolated
                        && vault::save_trust(self.slot, &a.session(&u))
                            .and_then(|_| vault::clear_restriction(self.slot, &a.base)).is_err();
                    self.saved_ok = true;
                    self.connected(a, u, journal);
                    if write_failed {
                        self.error = Some(Error::Vault);
                    }
                }
            }
            Reply::Evidence(scope,id,posts)=>{if scope==self.chat.dm_scope {
 if let Some(posts)=posts{for p in posts{if self.chat.members.contains_key(&p.channel_id){self.chat.track_signal(&p)}}}
 else{self.chat.evidence.failed(&id)}
 }}
 Reply::Groups(team, groups, mine) => {
                if team == self.chat.team {
                    if self.chat.navigator.member!=mine {self.chat.evidence.clear_checks();}
 self.chat.navigator.member = mine;
                    self.chat.navigator.groups = groups
                        .into_iter()
                        .filter(|g| g.allow_reference)
                        .filter_map(|g| Some((g.name.as_ref()?.to_lowercase(), g)))
                        .collect();
                }
            }
            Reply::GroupPeople(name, items) => {
                let n = &mut self.chat.navigator;
                if n.group.as_ref() == Some(&name) {
                    n.group_denied = items.is_none();
                    if let Some(batch) = items {
                        n.group_page += 1;
                        let before = n.people.len();
                        let count = batch.len();
                        let mut seen: HashSet<_> = n.people.iter().map(|u| u.id.clone()).collect();
                        n.people.extend(
                            batch
                                .into_iter()
                                .filter(|u| !u.id.is_empty() && seen.insert(u.id.clone())),
                        );
                        n.group_more = count == 60 && n.people.len() > before;
                    }
                }
            }
            Reply::Missed(ch, targets) => {
                let n = &mut self.chat.navigator;
                if ch == n.channel {
                    n.loading = false;
                    n.merge(targets);
                }
            }
            Reply::Certificate(issue) => {
                self.form.busy = false;
                // Return to the trust controls. The verified site must be probed again.
                self.form.site = None;
                self.form.mfa = false;
                self.form.certificate = Some(issue);
                self.error = Some(Error::Network);
            }
            Reply::Trust(a, user) => {
                if self.api.as_ref().is_some_and(|v| v.base == a.base) && user == self.chat.me.id {
                    self.accept_trust(a)
                }
            }
            Reply::Site(site, api) => {
                self.form.verified = Some(api);
                self.form.address = site.base.clone();
                self.form.site = Some(site);
                self.form.busy = false;
                self.remote_logout_failed = false
            }
            Reply::Auth(a, u, ok, journal) => {
                self.temporary_login = !self.form.remember;
                self.saved_ok = ok && self.form.remember;
                let clear_failed = self.saved_ok && !self.isolated && !a.system_only
                    && vault::clear_restriction(self.slot, &a.base).is_err();
                self.connected(a, u, journal);
                if clear_failed { self.error = Some(Error::LocalFile); }
                if !ok {
                    self.error = Some(Error::Vault)
                }
            }
            Reply::Teams(teams) => {
                self.chat.teams = teams;
                // An account with DMs only can reconnect to the same empty
                // team. Calling team("") here would discard the saved gap.
                let same_dm_scope = self.chat.team.is_empty()
                    && self.chat.teams.is_empty()
                    && !self.read_sync.gap.is_empty();
                if same_dm_scope || (!self.chat.team.is_empty()
                    && self.chat.teams.iter().any(|t| t.id == self.chat.team))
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
            Reply::CatchNotices(team, posts) => {
                if self.chat.team == team && !self.paused {
                    for (after, p) in posts {
                        self.recover_notice(after, &p);
                    }
                }
            }
            Reply::ReadSync(team, pending, rows) => self.apply_reads(team, pending, rows),
            Reply::Channels(team, mut channels, members) => {
                if self.chat.team != team {
                    return;
                }
                // A foreign membership is not proof of either access or revocation.
                let members = members.filter(|rows| {
                    let mut unique = HashSet::new();
                    rows.iter()
                        .all(|m| m.valid_for(&self.chat.me.id) && unique.insert(&m.channel_id))
                });
                self.chat.listing = false;
                channels.retain(|c| {
                    c.delete_at == 0
                        && (c.team_id == team
                            || matches!(c.kind.as_str(), "G" | "D")
                            || team.is_empty())
                });
                // /channels and /members are concurrent. A newer websocket
                // message can be delivered before the older response arrives.
                let mut lagging = HashSet::new();
                {
                    let prior: HashMap<_, _> = self
                        .chat
                        .channels
                        .iter()
                        .map(|old| (&old.id, old))
                        .collect();
                    for ch in &mut channels {
                        if let Some(old) = prior.get(&ch.id)
                            && (old.last_post_at > ch.last_post_at
                                || (old.last_post_at == ch.last_post_at
                                    && old.total_msg_count > ch.total_msg_count
                                    && self.chat.counted_posts.iter().any(|(id, _, base, total)|
                                        id == &ch.id && *base == ch.last_post_at && *total == old.total_msg_count)))
                            && self
                                .chat
                                .extra
                                .snippets
                                .get(&ch.id)
                                .is_some_and(|p| p.create_at >= old.last_post_at)
                        {
                            // Keep a bounded record of live IDs across overlapping list responses.
                            ch.last_post_at = old.last_post_at;
                            ch.last_root_post_at = old.last_root_post_at;
                            ch.total_msg_count = old.total_msg_count;
                            ch.total_msg_count_root = old.total_msg_count_root;
                            lagging.insert(ch.id.clone());
                        }
                    }
                }
                channels.sort_by_cached_key(|ch| {
                    (std::cmp::Reverse(self.chat.row_time(ch)), ch.id.clone())
                });
                self.chat.work_teams = self.chat.work_scope();
                let valid: HashSet<_> = channels.iter().map(|c| c.id.as_str()).collect();
                let joined: HashSet<_> = members
                    .iter()
                    .flatten()
                    .map(|row| row.channel_id.clone())
                    .collect();
                let mut inconsistent = members.is_none()
                    || !lagging.is_empty()
                    || (!team.is_empty()
                        && (joined.iter().any(|id| !valid.contains(id.as_str()))
                            || channels.iter().any(|ch| !joined.contains(ch.id.as_str()))));
                // Reconnect clears the visible list. Retain only IDs, never stale permissions.
                let mut known = std::mem::take(&mut self.read_sync.previous_channels);
                if !known.is_empty() {
                    self.chat.hold_matching_drafts(true, |id| {
                        known.contains(id) && (!valid.contains(id) || (!team.is_empty() && !joined.contains(id)))
                    });
                }
                known.retain(|id| !valid.contains(id.as_str()) && (members.is_none() || joined.contains(id)));
                inconsistent |= !known.is_empty();
                let mut removed: Vec<_> = self
                    .chat
                    .channels
                    .iter()
                    .filter(|c| !valid.contains(c.id.as_str()))
                    .map(|c| c.id.clone())
                    .collect();
                // Reconnect clears the old list before the new one arrives.
                if !self.chat.current.is_empty() && !valid.contains(self.chat.current.as_str())
                    && !removed.contains(&self.chat.current)
                {
                    removed.push(self.chat.current.clone());
                }
                // A failed /members response hid these chats on the previous
                // pass. Revisit their local work on the next authoritative pair.
                if members.is_some() {
                    for (ch, owner) in &self.chat.work_teams {
                        if (owner.is_empty() || owner == &team || team.is_empty())
                            && !valid.contains(ch.as_str())
                            && !joined.contains(ch.as_str())
                            && !removed.contains(ch)
                        {
                            removed.push(ch.clone());
                        }
                    }
                }
                for id in removed {
                    let confirmed = members.is_some() && !joined.contains(id.as_str());
                    inconsistent |= !confirmed;
                    if !confirmed {
                        known.insert(id.clone());
                    }
                    self.stop_delivery(Some(&id));
                    if self.chat.current == id {
                        self.cancel("panel");
                        self.cancel("page")
                    }
                    self.chat.evict_channel(&id, confirmed);
                }
                self.chat.room_stats.retain(|id,_|valid.contains(id.as_str()));
                self.chat.members.retain(|id, _| valid.contains(id.as_str()));
                if let Some(list) = members {
                    let mut incoming: HashMap<_, _> = list
                        .into_iter()
                        .filter(|m| valid.contains(m.channel_id.as_str()))
                        .map(|m| (m.channel_id.clone(), m))
                        .collect();
                    lagging.extend(self.read_sync.during_list.drain());
                    // A missing membership on the team endpoint can be temporary.
                    // An account without a team uses its own paginated endpoint.
                    if !team.is_empty() {
                        for (id, old) in &self.chat.members {
                            incoming.entry(id.clone()).or_insert_with(|| old.clone());
                        }
                    }
                    for id in lagging {
                        if let Some(previous) = self.chat.members.get(&id)
                            && let Some(next) = incoming.get_mut(&id)
                            && next.last_viewed_at <= previous.last_viewed_at
                        {
                            // Only the counters are stale. A changed role, mute or
                            // notification policy still belongs to the new snapshot.
                            read_sync::Edge::from(previous).write_to(next);
                        }
                    }
                    // A late list response cannot roll back an acknowledged /view.
                    // Restrict this to the identical activity in the open channel.
                    if let Some(ack) = self.chat.reading.last.as_ref()
                        && ack.epoch == self.chat.epoch
                        && let Some(m) = incoming.get_mut(&ack.channel)
                        && let Some(old) = self.chat.members.get(&ack.channel)
                        && old.last_viewed_at >= ack.at
                        && self
                            .chat
                            .reading
                            .acknowledged
                            .is_some_and(|at| at.elapsed() < Duration::from_secs(5))
                        && m.last_viewed_at <= old.last_viewed_at
                        && channels.iter().any(|c| {
                            c.id == ack.channel
                                && c.last_post_at <= ack.at
                                && c.total_msg_count <= ack.total
                                && c.total_msg_count_root <= ack.roots
                        })
                    {
                        m.msg_count = old.msg_count;
                        m.msg_count_root = old.msg_count_root;
                        m.mention_count = old.mention_count;
                        m.mention_count_root = old.mention_count_root;
                        m.last_viewed_at = old.last_viewed_at;
                    }
                    if !self.chat.just_opened && let Some(m)=incoming.get(&self.chat.current)
                    && self.chat.members.get(&self.chat.current).is_some_and(|old|m.last_viewed_at>old.last_viewed_at)
                    && let Some(ch)=channels.iter().find(|c|c.id==self.chat.current) {
                    self.chat.navigator.read_through(m.last_viewed_at,false);
                    let done=if self.chat.collapsed(ch){ch.total_msg_count_root<=m.msg_count_root}else{ch.total_msg_count<=m.msg_count};
                    if done && self.chat.extra.unread>0 {
                        self.chat.extra.unread=0;
                        self.chat.feed.version+=1;
                    }
                    if done { self.chat.keep_unread=false; }
                }
                if self.chat.just_opened && let Some(m)=incoming.get(&self.chat.current)
                        && self.chat.members.get(&self.chat.current).is_some_and(|old|m.last_viewed_at>old.last_viewed_at)
                        && let Some(ch)=channels.iter().find(|c|c.id==self.chat.current){
                        let pending=if self.chat.collapsed(ch){ch.total_msg_count_root>m.msg_count_root}else{ch.total_msg_count>m.msg_count};
                        self.chat.extra.unread=if pending{m.last_viewed_at}else{0};
                        self.chat.navigator.read_through(m.last_viewed_at,false);
                        if !pending{self.chat.go_end=true;}
                    }
                    self.chat.members = incoming;
                    self.chat.restore_confirmed_drafts(&valid, &joined);

                    inconsistent |= self.chat.held_drafts.iter().any(|(slot, d)| {
                        d.team.as_deref().is_none_or(|t| t == team)
                            && joined.contains(slot.split(':').next().unwrap_or(slot))
                    });
                    let side = &self.chat.split.id;
                    self.chat.split.reconnecting = !side.is_empty() && !self.chat.members.contains_key(side)
                        && (joined.contains(side) || valid.contains(side.as_str()) && !team.is_empty());
                }
                if !self.chat.split.id.is_empty() && !valid.contains(self.chat.split.id.as_str())
                    && !self.chat.members.contains_key(&self.chat.split.id) && inconsistent
                    && known.contains(&self.chat.split.id)
                {
                    self.chat.split.reconnecting = true;
                }
                self.read_sync.previous_channels = known;
                self.read_sync.membership_result(!inconsistent);
                if !inconsistent && !joined.is_empty() {
                    self.read_sync.last_check = Some(Instant::now());
                }
                if self
                    .read_sync
                    .list_error
                    .take()
                    .is_some_and(|e| self.error == Some(e))
                {
                    self.error = None;
                }
                self.chat.channels = channels;
                if !inconsistent {
                    self.recover_notices();
                }
                self.chat.check_main_tail(0);
                self.chat.check_side_tail(0);
                // Future incremental counts are relative to this server list.
                if !self.chat.counted_posts.is_empty() {
                    let totals: HashMap<_, _> = self
                        .chat
                        .channels
                        .iter()
                        .map(|ch| (&ch.id, ch.total_msg_count))
                        .collect();
                    self.chat.counted_posts.retain(|(id, _, _, total)| {
                        totals.get(id).is_some_and(|current| total >= current)
                    });
                }
                self.recover_previews();
                self.group_profiles();
                if !self.chat.current.is_empty()
                    && !self.chat.loading
                    && !self.chat.feed.has_page()
                    && !self.chat.reading.loaded
                    && self.chat.active().is_some()
                {
                    self.page(false)
                }
                if self.chat.current.is_empty()
                    && let Some(c) = self.initial_chat()
                {
                    self.open(c.id.clone());
                    self.chat.reading.opened = None;
                }
                self.restore_context();
                if let Some(action) = self.chat.pending_link.take() {
                    self.follow(action)
                }
                self.profiles()
            }
            Reply::Quote(id, state) => {
                if self.chat.removals.contains(&id){self.chat.quotes.removed(&id);return}
                if let quote::State::Found(p) = &state
                    && !self.chat.users.contains_key(&p.user_id)
                {
                    self.chat.pending_profiles.insert(p.user_id.clone());
                }
                self.chat.quotes.finish(id, state)
            }
            Reply::Profiles(mut users) => {
                self.ad.decorate(&mut users);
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
            Reply::Window(ch, forward, mut w) => {
                self.chat.clean_page(&mut w.posts);
                if self.chat.current != ch {
                    return;
                }
                let c = &mut self.chat;
                c.loading = false;
                c.history_failed = false;
                c.history_error = None;
                if c.browsing || forward {c.anchor = c.last_visible.clone();}
                if forward {
                    c.paged_targets(&w.posts);
                    if w.after.is_some() || !c.extra.pending_newer {
                        c.extra.after = w.after;
                    }
                    c.extra.context = c.extra.after.is_some();
                    for p in &w.posts {
                        c.extra.arrivals.remove(&p.id);
                    }
                    if !c.extra.context {
                        c.extra.arrivals.clear();
                        c.reading.loaded = true;
                    }
                } else {
                    // A repeated page must not start a new automatic request each frame.
                    c.history_failed =
                        w.before.is_some() && (w.posts.is_empty() || w.before == c.feed.before);
                    c.feed.before = w.before;
                }
                c.reconcile(&w.posts);
                let arrived = w
                    .posts
                    .iter()
                    .map(|p| p.create_at)
                    .max()
                    .unwrap_or_default();
                if c.feed.merge_window(w.posts, !forward) && !forward {
                    c.extra.after = c.feed.posts.last().map(|p| p.id.clone());
                    c.extra.context = true;
                }
                if forward && !c.extra.context {
                    // An empty &after response may be from a lagging replica.
                    c.check_main_tail(arrived);
                }
                self.receipts.progress.wake(false);
                self.replay_reactions();
                self.profiles();
            }
            Reply::RepairFiles(session,ch,id,p)=>if let Some(p)=p {self.finish_files(session,&ch,&id,&p)},
            Reply::Peek(token,id,result)=>self.finish_peek(token,id,result),
            Reply::SplitPage(token,ch,older,result)=> self.accept_side(token,ch,older,result),
            Reply::RawPage(ch, window) => {
                if ch != self.chat.current {
                    return;
                }
                if self.chat.extra.context {
                    self.chat.loading = false;
                    return;
                }
                if self.chat.reading.check.retry_error.take().is_some_and(|e| self.error == Some(e)) {
                    self.error = None;
                }
                if window.after.is_some() && self.chat.go_end{
                    self.chat.loading=false;self.page(false);return
                }
                if window.after.is_some(){
                    self.chat.loading=false;
                    self.chat.paged_targets(&window.posts);self.chat.install_window(window);self.replay_reactions();self.profiles();return;
                }
                let mut posts = window.posts;
                self.chat.clean_page(&mut posts);
                if let Some(at)=posts.iter().map(|p|p.update_at.max(p.create_at)).max(){self.chat.removals.observe(&ch,at);}
                self.chat.history_failed = false;
                self.chat.history_error = None;
                self.chat.reading.loaded = true;
                self.chat.reading.fetched = self.chat.reading.fetching.take();
                // Decide the row independently of the timeline's DM presentation.
                let roots = self.chat.active().is_none_or(|v| !self.chat.peer_dialog(v));
                if let Some(latest) = posts.iter().rev().find(|p| p.sidebar_post(roots)) {
                    self.remember_preview(latest);
                }
                if !self.chat.inline(&ch) {
                    posts.retain(|p| p.root_id.is_empty());
                }
                self.chat.loading = false;
                self.chat.history_failed = window.before.is_some() && posts.is_empty();
                self.chat
                    .reading
                    .check
                    .guard_refresh(&mut self.chat.feed, &posts);
                self.chat.feed.prepare_recent(&posts, window.before);
                self.chat.reconcile(&posts);
                for p in &posts{self.chat.track_signal(p);}
                let delivered = posts.iter().map(|p| p.create_at).max().unwrap_or_default();
                self.chat.feed.page(posts);
                self.chat.check_main_tail(delivered);
                self.chat
                    .reading
                    .check
                    .finish_page(delivered, !self.chat.history_failed);
                self.receipts.progress.wake(false);
                self.replay_reactions();
                self.profiles()
            }
            Reply::Sent(ch, key, result) => match result {
                Ok(p) => {
                    if p.id.is_empty()
                        || (!p.pending_post_id.is_empty() && p.pending_post_id != key)
                        || p.user_id != self.chat.me.id
                        || (!p.pending_post_id.is_empty() && p.pending_post_id != key)
                        || slot(&p.channel_id, &p.root_id) != ch
                    {
                        if let Some(v) = self.chat.outbox.get_mut(&ch).filter(|v| v.key == key) {
                            v.state = Delivery::Unknown
                        }
                        return;
                    }
                    self.chat.arriving_motion(&p, Some(&key));
                    self.chat.confirm(&ch, &key, &p);
                    if self.chat.removals.contains(&p.id) {
                        return;
                    }

                    if self.chat.current == p.channel_id && p.root_id.is_empty() {
                        self.receipts.progress.wake(true)
                    }
                    self.remember_preview(&p);
                    if self.chat.current == p.channel_id
                        && self.chat.extra.context
                        && (p.root_id.is_empty() || self.chat.inline(&p.channel_id))
                    {
                        self.latest_chat();
                    }
                    if self.chat.current == p.channel_id {
                        self.chat.capture_thread_event(&p, true, false);
                        self.chat.insert_thread_reply(&p, true);
                        self.merge(p)
                    } else if self.chat.pinned(&p.channel_id) && p.root_id.is_empty() {
                        let t = self.chat.extra.cache.entry(p.channel_id.clone()).or_default();
                        if t.newer.is_none() || t.refreshing() {
                            t.upsert(p);
                        } else if self.chat.split.advancing {
                            self.chat.split.during_fetch.observe(&p, true);
                        } else {
                            self.chat.split.loaded = false;
                        }
                    }
                }
                Err(e) => {
                    // A final response can arrive while a membership refresh
                    // has moved the pending send out of the visible editor.
                    let c = &mut self.chat;
                    let pending = c.outbox.get_mut(&ch).into_iter()
                        .chain(c.held_drafts.get_mut(&ch).and_then(|d| d.pending.as_mut()))
                        .chain(c.recovered_drafts.get_mut(&ch).into_iter().flatten()
                            .filter_map(|d| d.pending.as_mut()))
                        .find(|p| p.key == key);
                    if let Some(p) = pending {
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
                if self.chat.removals.contains(&p.id){return}

                self.remember_preview(&p);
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
                self.list_at
                    .get_or_insert(Instant::now() + Duration::from_millis(250));
                self.chat.delete = None;
            }
            Reply::JiraBatch(epoch,names,batch)=>self.jira_batch_answer(epoch,names,batch),
            Reply::JiraPerson(name,epoch,open,answer)=>self.jira_answer(name,epoch,open,*answer),
            Reply::PersonLink(u, direct) => {
                if direct {
                    self.direct(*u)
                } else {
                    self.profile_user(*u)
                }
            }
            Reply::ThreadLink(ch, id) => {
                if self.chat.channels.iter().any(|c| c.id == ch) {
                    self.discussion(ch, id)
                } else {
                    self.error = Some(Error::Forbidden)
                }
            }
            Reply::Reacted(r, remove) => {
                if !remove {
                    self.chat
                        .quick
                        .record(&r.emoji_name, jiff::Timestamp::now().as_second());
                }
                if !remove {
                    let list = &mut self.chat.extra.recent;
                    list.retain(|v| v != &r.emoji_name);
                    list.insert(0, r.emoji_name.clone());
                    list.truncate(24);
                }
                self.reaction(&r, remove)
            }
            Reply::Receipts(r) => self.received_receipts(r),
            Reply::Viewed(stamp, result) => self.viewed(stamp, result),
            Reply::ManualRead(item, channel, threads) => {
                self.finish_manual_read(item, channel, threads)
            }
            Reply::Previews(rows) => self.receive_previews(rows),
            Reply::People(mut users,partial) => {
                self.chat.found_partial=partial;
                users.retain(|u|u.contactable()&&u.id!=self.chat.me.id);
                self.ad.decorate_hits(&mut users,&self.chat.query);
                self.presence(users.iter().map(|u| u.id.clone()).collect());
                self.chat.desk.people_cursor = 0;
                contacts::queue::merge(&mut self.chat.found,users);
            }
            Reply::Pins(channel, mut posts) => {
                if !matches!(self.chat.panel, Panel::Pinned) || channel != self.chat.current {
                    return;
                }
                self.chat.clean_page(&mut posts);
                posts.retain(|p| p.channel_id == channel && p.delete_at == 0 && p.is_pinned);
                if let Some(stats)=self.chat.room_stats.get_mut(&channel){stats.1=Some(posts.len() as u64);}
                posts.sort_by_key(|p| std::cmp::Reverse(p.create_at));
                self.chat.reconcile(&posts);
                self.chat.results = posts;
                self.replay_reactions();
                self.profiles();
            }
            Reply::Results(mut posts, page, next, term) => {
                self.chat.clean_page(&mut posts);
                self.chat.reconcile(&posts);
                if term.as_ref().is_some_and(|q| {
                    q != self.chat.query.trim() || !matches!(self.chat.panel, Panel::Search)
                }) {
                    return;
                }
                posts.retain(|p| p.delete_at == 0);
                posts.reverse();
                if self
                    .error
                    .is_some_and(|e| e.uncertain() || matches!(e, Error::Rate(_)))
                {
                    self.error = None;
                }
                self.chat.extra.result_page = page;
                self.chat.extra.result_next = next;
                self.chat.extra.result_term = term;
                self.chat.results = posts;
                self.replay_reactions();
                self.profiles()
            }
            Reply::Placed(team, key, c) => {
                if self.chat.team == team {
                    let id = c.id.clone();
                    if !self.chat.channels.iter().any(|v| v.id == id) {
                        self.chat.channels.insert(0, c)
                    }
                    self.chat.folder_ack = Some((key, id));
                    self.channels();
                    self.settings();
                }
            }
            Reply::Direct(c) => {
                let id = c.id.clone();
                if !self.chat.channels.iter().any(|v| v.id == id) {
                    self.chat.channels.insert(0, c)
                }
                self.open(id)
            }
            Reply::Reselected(ch,key,files) => {
                // A late picker reply must never restore or attach to a different message.
                if self.chat.valid_slot(&ch) && self.chat.outbox.get(&ch)
                    .is_some_and(|p|p.key==key && p.state==Delivery::Reselect(files.len())) {
                    let existing = self.chat.attached.get(&ch).map_or(0, Vec::len)
                        + self.chat.drafts.2.get(&ch).copied().unwrap_or_default();
                    if existing + files.len() > 10 {
                        self.error = Some(Error::TooLarge);
                        return;
                    }
                    // A second draft might already have its own quote and files.
                    // Keep the new selection with the original pending message
                    // until any quote conflict is explicitly resolved.
                    if let Some(p) = self.chat.outbox.get_mut(&ch) {
                        p.file = Some(files);
                        p.state = Delivery::Unknown;
                    }
                    self.recover(ch);
                    self.error = None;
                }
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
                    self.chat.download_error = None;
                    self.chat.saved_file = Some((row.id.clone(), Instant::now()));
                    self.ctx.request_repaint_after(Duration::from_secs(3));
                    self.chat.downloads.add(row);
                    if self.saved_ok && !self.isolated {
                        let _ = self.chat.downloads.save(self.slot, &self.chat.dm_scope);
                    }
                }
            }
            Reply::Uploaded(ch, key, ids, result) => {
                let Some(p) = self.chat.outbox.get_mut(&ch).filter(|p| p.key == key) else {
                    return;
                };
                // Retain every successful part even when the next one fails.
                // A manual retry must never reopen an already uploaded path.
                if let Some(files) = &mut p.file {
                    for (file, id) in files.iter_mut().zip(ids) {
                        file.uploaded = Some(id);
                    }
                }
                match result {
                    Ok(()) => {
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
            Event::Meeting(channel,root,raw) => self.meeting_event(channel,root,raw),
            Event::Acknowledgement(a, add) => self.acknowledgement(a, add),
            Event::Boundary(ch, reader, at) => self.receipts.event(&self.chat, &ch, &reader, at),
            Event::ReadersChanged(ch, id) => self.receipts.changed(&self.chat, &ch, &id),
            Event::Online => {
                self.cancel("receipt-peer");
                self.receipts.opened();
                let reconnect = self.chat.ws_error.take().is_some();
                if reconnect && matches!(self.error, Some(Error::Network | Error::Timeout)) {
                    self.error = None;
                }
                self.chat.online = true;
                self.cancel("presence");
                self.refresh_status();
                if reconnect {
                    self.list_at = None;
                    // A previous connection's list can arrive before /teams and
                    // look like a removal of a still accessible conversation.
                    self.cancel("channels");
                    self.cancel("read-sync");
                    let mut known = std::mem::take(&mut self.read_sync.previous_channels);
                    known.extend(self.chat.channels.iter().map(|ch| ch.id.clone()));
                    let gap = std::mem::take(&mut self.read_sync.gap);
                    self.read_sync = Default::default();
                    self.read_sync.gap = gap;
                    self.read_sync.previous_channels = known;
                    self.chat.listing = false;
                    self.chat.removals.reconnect();
                    self.chat.split.loaded=false;self.chat.split.error=None;self.cancel("split-page");
                    self.chat.split.reconnecting = !self.chat.split.id.is_empty();
                    self.close_peek();
                    let id = self.chat.current.clone();
                    let thread = if let Panel::Thread(id) = &self.chat.panel {
                        Some(id.clone())
                    } else {
                        None
                    };
                    self.chat.desk.restore =
                        Some((id.clone(), thread, self.chat.last_visible.clone()));
                    let crt = self.chat.extra.crt;
                    self.refresh_connection();
                    self.chat.extra.crt = crt;
                    self.settings();
                    self.chat.reset_feed();
                    self.chat.work_teams = self.chat.work_scope();
                    self.chat.channels.clear();
                    self.chat.members.clear();
                    self.chat.current = id;
                    self.teams();
                } else if !self.chat.current.is_empty() {
                    self.refresh_at = Some(Instant::now());
                }
            }
            Event::Offline(e, d) => {
                if e == Error::Policy {
                    self.restrict_site(&matterflow::policy::Policy::read());
                    if self.api.is_none() {
                        return;
                    }
                }
                self.cancel("catch-notices");
                self.remember_gap();
                // Discard requests from the lost connection. HTTP may still
                // work when the websocket cannot reconnect during first login.
                if self.running("channels") || self.running("teams") {
                    self.list_at.get_or_insert(Instant::now() + Duration::from_secs(2));
                }
                self.cancel("channels");
                self.cancel("teams");
                self.cancel("read-sync");
                self.chat.listing = false;
                self.cancel_reports();
                self.chat.online = false;
                self.cancel("presence");
                self.refresh_status();
                self.chat.ws_error = Some((e, d));
                if matches!(e, Error::Expired | Error::Terms) {
                    self.logout(Some(e))
                } else if matches!(e, Error::Unauthorized | Error::Forbidden) {
                    self.stop_delivery(None);
                    self.cancel("panel");
                    self.cancel("page");
                    self.chat.reset_feed();
                }
            }
            Event::PersonalReminder(ch, at) => {
                self.chat.reminder_ack = Some((ch, at, Instant::now()));
            }
            Event::Post(p, new) => {
                if self.chat.removals.contains(&p.id){return}
                if new && p.delete_at==0 && p.user_id!=self.chat.me.id && self.chat.users.contains_key(&p.user_id) {self.ad.want(&p.user_id);}

                if new
                    && p.user_id == self.chat.me.id
                    && self.chat.desk.planned.iter().any(|j| {
                        j.channel_id == p.channel_id
                            && j.root_id == p.root_id
                            && j.scheduled_at <= p.create_at + 5000
                    })
                {
                    self.chat.desk.observe_schedule(800);
                }
                if self.chat.current == p.channel_id {
                    self.receipts
                        .progress
                        .wake(new && p.user_id == self.chat.me.id && p.root_id.is_empty())
                }
                self.chat.quotes.changed(&p);
                if new {self.chat.arriving_motion(&p,(p.user_id==self.chat.me.id).then_some(p.pending_post_id.as_str()));}
                if new && p.channel_id == self.chat.current && p.user_id != self.chat.me.id
                    && self.chat.reading.opened.as_ref().is_some_and(|s| p.create_at == s.at)
                    && !self.chat.feed.posts.iter().any(|old| old.id == p.id)
                {
                    // Millisecond equality does not prove that the opening
                    // snapshot already included this new post.
                    self.chat.reading.opened = None;
                }
                // A timestamp alone cannot distinguish a second post from a
                // replay. Check the known snapshot before inserting this event.
                let mut distinct_at_edge = false;
                if new && !p.id.is_empty() && p.create_at > 0 && !p.system_notice()
                    && self.chat.channels.iter().any(|ch| ch.id == p.channel_id && ch.last_post_at == p.create_at)
                {
                    let feed = if self.chat.current == p.channel_id {
                        Some(&self.chat.feed)
                    } else {
                        self.chat.extra.cache.get(&p.channel_id)
                    };
                    let mut duplicate = false;
                    if let Some(feed) = feed {
                        for old in feed.posts.iter().rev().take_while(|old| old.create_at >= p.create_at) {
                            if old.create_at == p.create_at {
                                duplicate |= old.id == p.id;
                                distinct_at_edge |= old.id != p.id;
                            }
                        }
                    }
                    distinct_at_edge &= !duplicate;
                    if !duplicate && !self.chat.counted_posts.iter().any(|(_, id, _, _)| id == &p.id) {
                        // Only the server can settle an ambiguous cached boundary.
                        self.list_at.get_or_insert(Instant::now() + Duration::from_millis(800));
                    }
                }
                self.received(&p, new);
                if new {
                    self.arriving(&p);
                }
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
                        .confirm(&slot(&p.channel_id, &p.root_id), &p.pending_post_id, &p)
                }
                if new && !p.system_notice() {
                    if let Some(i) = self.chat.channels.iter().position(|c| c.id == p.channel_id) {
                        let c = &mut self.chat.channels[i];
                        if p.root_id.is_empty() {
                            c.last_root_post_at = c.last_root_post_at.max(p.create_at);
                        }
                        let counted = &mut self.chat.counted_posts;
                        let base = counted.iter().rev()
                            .find(|(channel, _, _, total)| channel == &c.id && *total == c.total_msg_count)
                            .map_or(c.last_post_at, |(_, _, base, _)| *base);
                        let fresh = (p.create_at > base || distinct_at_edge) && !counted.iter().any(|(_, id, _, _)| id == &p.id);
                        if fresh {
                            let root = p.root_id.is_empty();
                            if root {
                                c.total_msg_count_root = c.total_msg_count_root.saturating_add(1);
                            }
                            c.last_post_at = c.last_post_at.max(p.create_at);
                            c.total_msg_count = c.total_msg_count.saturating_add(1);
                            counted.push_back((c.id.clone(), p.id.clone(), base, c.total_msg_count));
                            if counted.len() > 512 {
                                counted.pop_front();
                            }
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
                        // Promote a newly active channel without a second full sort.
                        // Each view derives its own ordering from the selected post.
                        if i > 0 && p.sidebar_post(c.kind != "D") && c.last_post_at <= p.create_at {
                            self.chat.channels[..=i].rotate_right(1);
                        }
                    } else {
                        self.list_at
                            .get_or_insert(Instant::now() + Duration::from_millis(800));
                    }
                }
                if p.channel_id==self.chat.current && !new && (p.is_pinned || self.chat.room_stats.get(&p.channel_id).is_some_and(|v|v.1.unwrap_or(0)>0)){self.room_stats(true);}
                if matches!(self.chat.panel, Panel::Pinned) && p.channel_id == self.chat.current {
                    let old = self.chat.results.iter().find(|r| r.id == p.id);
                    let stale = old.is_some_and(|v| v.update_at > p.update_at);
                    if !stale {
                        if !p.is_pinned || p.delete_at != 0 {
                            self.chat.results.retain(|r| r.id != p.id);
                        } else if old.is_none() {
                            let i = self
                                .chat
                                .results
                                .partition_point(|r| r.create_at > p.create_at);
                            self.chat.results.insert(i, (*p).clone());
                        }
                        if !new && self.running("panel") {
                            self.reload_pins();
                        }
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
                    self.chat.capture_thread_event(&p, new, self.running("panel"));
                    if new {
                        self.chat.insert_thread_reply(&p, false);
                    }
                    let unknown = !self.chat.users.contains_key(&p.user_id) || p.event_target().is_some_and(|(id,_)|!id.is_empty()&&!self.chat.users.contains_key(id));
                    self.merge_event(*p, new);
                    if unknown {
                        self.profiles()
                    }
                }
            }
            event @ (Event::Deleted(_,_)|Event::DeletedAt(_))=>{
                self.cancel("quote");
                let ch=match event{
                    Event::Deleted(ch,id)=>{self.chat.deleted(&ch,&id);ch},
                    Event::DeletedAt(pos)=>{let ch=pos.channel_id.clone();self.chat.deleted_at(pos);ch},
                    _=>unreachable!()
                };
                self.list_at
                    .get_or_insert(Instant::now() + Duration::from_millis(250));
                if ch == self.chat.current {
                    self.room_stats(true);
                    self.refresh_at
                        .get_or_insert(Instant::now() + Duration::from_millis(350));
                    if matches!(self.chat.panel, Panel::Pinned) && self.running("panel") {
                        self.reload_pins()
                    }
                }
            }
            Event::Removed(ch) => {

                self.stop_delivery(Some(&ch));
                self.receipts.progress.remove(&ch);
                if self.saved_ok && !self.isolated {
                    self.history_writer.schedule(
                        self.slot,
                        &self.chat.dm_scope,
                        &self.receipts.progress.journal,
                    );
                }
                self.receipts.edges.remove(&ch);
                self.cancel("quote");
                self.close_lookup();
                self.cancel("download");
                if self.chat.current == ch {
                    self.cancel("page")
                }
                if self.chat.current == ch || !matches!(self.chat.panel, Panel::Thread(_)) {
                    self.cancel("panel");
                }
                self.cancel("jump");
                self.cancel("tracked");
                self.chat.extra.viewer = None;
                self.chat.extra.picker = None;
                self.chat.remove(&ch);
                self.flush_local();
                self.channels()
            }
            Event::Permissions => {
                // A role update is an invalidation, not proof of revocation.
                self.reload_me();
                self.list_at
                    .get_or_insert(Instant::now() + Duration::from_millis(300));
            }
            Event::TeamRemoved(team) => {
                if !team.is_empty() {
                    let lost: HashSet<_> = self
                        .chat
                        .channels
                        .iter()
                        .filter(|ch| ch.team_id == team)
                        .map(|ch| ch.id.clone())
                        .chain(
                            self.chat
                                .work_teams
                                .iter()
                                .filter(|(_, t)| **t == team)
                                .map(|(ch, _)| ch.clone()),
                        )
                        .collect();
                    for id in lost {
                        self.stop_delivery(Some(&id));
                        if team == self.chat.team {
                            self.chat.remove(&id);
                        } else {
                            self.chat.purge_work(&id);
                        }
                    }
                }
                if !team.is_empty() && team == self.chat.team {
                    self.cancel("worksave");
                    self.cancel("page");
                    self.cancel("panel");
                    self.cancel("channels");
                    self.close_peek();
                    self.flush_local();
                }
                self.teams();
            }
            Event::Revoked => {
                // A policy broadcast invalidates access decisions, not all
                // drafts. Stop in-flight transfers and hide server content
                // until channels and memberships have been refreshed.
                self.chat.work_teams = self.chat.work_scope();
                self.stop_delivery(None);
                self.close_peek();
                self.unpin_side();
                self.cancel("read-sync");
                self.read_sync = Default::default();
                self.relay.cancel();self.cancel("removed-since");
                self.chat.removals=Default::default();
                if self.saved_ok && !self.isolated && let Ok(d)=matterflow::updates::local(){let _=std::fs::remove_file(d.join(format!("removed-{}.dat",self.slot)));}
                if self.saved_ok && !self.isolated {
                    self.history_writer.clear(self.slot);
                }
                self.cancel("quote");
                self.chat.quotes = Default::default();
                self.chat.pending_edit = None;
                self.invalidate();
                self.settings();
                self.cancel("download");
                self.cancel("page");
                self.cancel("panel");
                self.cancel("channels");
                self.cancel("send");
                self.cancel("thread-send");
                self.chat.hold_drafts(None);
                self.chat.reset_feed();
                self.chat.channels.clear();
                self.chat.teams.clear();
                self.chat.members.clear();
                self.cancel("pick");
                self.teams()
            }
            Event::Categories => self.categories(),
            Event::ChannelNotify(id, props) => {
                if let Some(member) = self.chat.members.get_mut(&id) {
                    member.notify_props = props;
                }
                // A list started before this event can contain obsolete notification settings.
                if self.running("channels") {
                    self.channels();
                } else {
                    self.list_at.get_or_insert(Instant::now() + Duration::from_millis(650));
                }
            }
            Event::ExplicitUnread(id, at, count) => {
                if self.chat.members.contains_key(&id) {
                    if self.chat.current == id {
                        self.cancel("view");
                        self.chat.reading.last = None;
                    }
                    let now = Instant::now();
                    self.read_sync.confirm.remove(&id);
                    self.read_sync
                        .explicit
                        .insert(id, (at, count, now + Duration::from_secs(15)));
                    self.cancel("read-sync");
                    // Expedite an explicit user action, never a server retry limit.
                    if let Some(t) = &mut self.read_sync.throttle {
                        *t = (*t).min(now + Duration::from_secs(1));
                    }
                    self.read_sync.invalidate(now);
                    self.ctx.request_repaint_after(Duration::from_millis(310));
                } else {
                    self.list_at
                        .get_or_insert(Instant::now() + Duration::from_millis(650));
                }
            }
            Event::Viewed(id) if id.is_empty() || self.chat.members.contains_key(&id) => {
                if !id.is_empty() && self.chat.current==id {self.receipts.progress.wake(false);}
                // A websocket event only invalidates our own view of the counters.
                // Never assume a channel was read on the basis of its ID alone.
                self.read_sync.invalidate(Instant::now());
                self.ctx.request_repaint_after(Duration::from_millis(310));
            }
            Event::Reload | Event::Viewed(_) => {
                self.list_at
                    .get_or_insert(Instant::now() + Duration::from_millis(650));
                self.chat.reading.check.wait_list = self.list_at;
                self.chat.split.check.wait_list = self.list_at;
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
                self.status_event(u, v);
            }
            Event::Typing(ch, u, root) => {
                if !u.is_empty() && ch == self.chat.current && u != self.chat.me.id {
                    let root = if self.chat.inline(&ch) {
                        String::new()
                    } else {
                        root
                    };
                    self.chat.extra.typing.insert(u, (Instant::now(), root));
                }
            }
            Event::Work(true) => {
                self.chat.desk.observe_schedule(320);
                self.ctx.request_repaint_after(Duration::from_millis(330));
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
            Event::ThreadCursors(team) => {
                if team.is_empty() || team == self.chat.team {
                    self.read_sync.topics_dirty = true;
                    self.read_sync.invalidate(Instant::now());
                    self.ctx.request_repaint_after(Duration::from_millis(310));
                }
            }
            Event::Threads => {
                if self.running("more_discussions") || self.running("readthread") {
                    self.read_sync.topics_dirty = true;
                    self.read_sync.invalidate(Instant::now());
                } else {
                    self.tracked()
                }
            }
            Event::ThreadFollow(root, yes) => self.set_following(&root, yes),
            Event::Mention(p) => {
                // The server hint also covers ordinary direct messages.
                self.chat.extra.mention = Some(p)
            }
        }
    }
    pub(crate) fn delivery_busy(&self) -> bool {
        self.running("send")
            || self.running("thread-send")
            || self.chat.outbox.values().any(|p| {
                matches!(
                    p.state,
                    Delivery::Sending | Delivery::Uploading | Delivery::Retry
                )
            })
    }
    fn stop_delivery(&mut self, channel: Option<&str>) {
        if channel.is_none_or(|id| {
            self.work_owner
                .as_ref()
                .is_some_and(|(owner, _)| owner == id)
        }) {
            self.cancel("worksave");
        }
        let (mut main, mut thread) = (false, false);
        for (slot, pending) in &mut self.chat.outbox {
            if channel.is_some_and(|id| slot.split(':').next() != Some(id)) {
                continue;
            }
            match pending.state {
                Delivery::Uploading => pending.state = Delivery::Failed(Error::Forbidden),
                Delivery::Sending | Delivery::Retry => pending.state = Delivery::Unknown,
                _ => continue,
            }
            if pending.root.is_empty() {
                main = true
            } else {
                thread = true
            }
        }
        if main {
            self.cancel("send");
        }
        if thread {
            self.cancel("thread-send");
        }
    }
    pub fn suspend_native(&mut self) -> bool {
        if self.paused {
            return true;
        }
        if self.form.busy
            || self.delivery_busy()
            || [
                "worksave",
                "change",
                "download",
                "upload",
                "command",
                "photo",
                "submit",
                "send",
                "reaction",
                "clipboard",
                "pick",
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
        self.cancel_reports();
        self.close_peek();
        self.chat.reaction_queue.clear();
        self.store_drafts();
        self.paused = true;
        true
    }
    pub fn resume_native(&mut self) {
        self.paused = false;
        if self.api.is_some() {
            self.chat.removals.reconnect();self.check_at = Instant::now();
            self.refresh_connection();
            self.start_live();
            self.settings();
            self.teams();
            self.page(false)
        } else if !self.form.busy {
            self.restore()
        }
    }
    pub fn erase_local(&mut self) -> bool {
        if self.form.busy || (!self.isolated && vault::begin_forget(self.slot).is_err()){
            self.error=Some(Error::Vault);
            return false;
        }
        self.paused=false;
        self.stop();
        self.saved_ok=false;
        self.form=Form{remember:true,..Default::default()};
        if !self.isolated && let Err(e)=vault::finish_forget(self.slot) {
            self.form.saved=true;
            self.form.forget_pending=true;
            self.error=Some(e);
            return false;
        }
        true
    }
    pub fn tick(&mut self) {
        if self.paused { return; }
        if self.saved_ok && !self.isolated {
            if Instant::now() >= self.snapshot_at {
                self.snapshot_at=Instant::now()+Duration::from_millis(450);
                self.store_drafts();
            }
            self.ctx.request_repaint_after(self.snapshot_at.saturating_duration_since(Instant::now()));
        }
        let ctx = self.ctx.clone();
        self.chat
            .downloads
            .tick(&self.rt, move || ctx.request_repaint());
        if self.saved_ok && !self.isolated && self.chat.dict_dirty {
            let due = *self
                .chat
                .dict_flush
                .get_or_insert_with(|| Instant::now() + Duration::from_secs(2));
            if Instant::now() >= due {
                self.flush_local();
                self.chat.dict_flush = None
            } else {
                self.ctx
                    .request_repaint_after(due.saturating_duration_since(Instant::now()))
            }
        }
        if self.saved_ok
            && !self.isolated
            && let Some(delay) = self
                .chat
                .removals
                .flush(self.slot, &self.chat.dm_scope, false)
        {
            self.ctx.request_repaint_after(delay);
        }

        self.check_mentions();
 if self.chat.online&&!self.running("removed-since")&&!self.chat.current.is_empty()
            && let Some(a)=self.api.clone() && let Some(at)=self.chat.removals.since(&self.chat.current){
            let ch=self.chat.current.clone();
            self.run("removed-since",async move{let result=a.removed_since(&ch,at).await.ok();Ok(Reply::RemovedSince(ch,at,result))});
        }
        self.work_tick();
        self.quote_tick();
        self.tick_extra();
        if !self.running("reaction")
            && let Some((p, e, r)) = self.chat.reaction_queue.pop_front()
        {
            self.react(p, e, r)
        }
        if !self.foreground {
            self.receipts.progress.front = false;
            self.cancel_reports();
        }
        for _ in 0..64 {
            let Ok((key, n, result)) = self.rx.try_recv() else {
                break;
            };
            if self.jobs.get(key).is_none_or(|(id, _)| *id != n) {
                continue;
            }
            self.jobs.remove(key);
            if key == "worksave" {
                self.work_owner = None;
            }
            // A delayed HTTP result from before reconnect cannot establish
            // freshness (or an error) for the newly authenticated session.
            if key == "page" && self.page_session != self.serial_session {
                continue;
            }
            match result {
                Ok(reply) => {
                    if key == "panel" && self.chat.extra.panel_error.take().is_some_and(|e| self.error == Some(e)) {
                        self.error = None;
                    }
                    self.apply(reply)
                }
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
            self.probe_missing_tails(now);
            self.sync_reads(now);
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
        // A temporary session has no credential to use for a later logout.
        // On normal close give the network task a bounded chance to revoke it.
        if self.temporary_login && let Some(api) = self.api.clone() {
            let (done,wait) = std::sync::mpsc::channel();
            self.rt.spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(2), api.logout()).await;
                let _ = done.send(());
            });
            let _ = wait.recv_timeout(Duration::from_millis(2100));
        }
        self.stop()
    }
}

#[cfg(test)]
impl Controller {
    pub(crate) fn qa_download(&mut self) {
        self.run("download", std::future::pending());
    }
    pub(crate) fn qa_post(&mut self, p: &Post, http: bool) {
        if http {
            self.apply(Reply::Sent(
                slot(&p.channel_id, &p.root_id),
                p.pending_post_id.clone(),
                Ok(p.clone()),
            ));
        } else {
            self.live_event(Event::Post(Box::new(p.clone()), true));
        }
    }
    pub(crate) fn qa_reconnect(&mut self, p: &Post, old: Post) {
        let channels = self.chat.channels.clone();
        let categories = std::mem::take(&mut self.chat.extra.categories);
        let members = std::mem::take(&mut self.chat.members);
        self.live_event(Event::Offline(Error::Network, 1));
        self.live_event(Event::Online);
        assert!(self.chat.online && self.chat.channels.is_empty());
        self.chat.channels = channels;
        self.chat.members = members;
        self.chat.extra.categories = categories;
        self.recover_previews();
        self.qa_post(p, false);
        let previous = old.id.clone();
        self.apply(Reply::RawPage(
            p.channel_id.clone(),
            WindowPage {
                posts: vec![old],
                ..Default::default()
            },
        ));
        assert!(self.chat.feed.posts.iter().any(|q| q.id == previous));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn create() -> Controller {
        Controller::new(egui::Context::default(), false)
    }
    #[test]
    fn reconnect_discards_old_lists_and_restores_only_verified_drafts() {
        let mut s = create();
        s.isolated = true;
        s.run("channels", std::future::pending());
        s.live_event(Event::Offline(Error::Network, 1));
        s.live_event(Event::Online);
        assert!(!s.running("channels"));

        *s.chat.drafts.text("room:thread") = "reply".into();
        s.chat.channels.push(Channel { id: "other".into(), ..Default::default() });
        *s.chat.drafts.text("other") = "private".into();
        s.live_event(Event::Revoked);
        assert!(!s.chat.drafts.has("room:thread") && !s.chat.drafts.has("other"));
        let ch = Channel { id: "room".into(), ..Default::default() };
        let row = Membership { channel_id: ch.id.clone(), ..Default::default() };
        s.apply(Reply::Channels(String::new(), vec![ch], Some(vec![row])));
        assert_eq!(s.chat.drafts.get("room:thread"), "reply");
        assert!(!s.chat.drafts.has("other") && s.chat.held_drafts.is_empty());
    }

    #[test]
    fn membership_recovery_never_combines_two_drafts() {
        let mut s = create();
        s.isolated = true;
        let chat = &mut s.chat;
        chat.current = "room".into();
        chat.team = "team".into();
        chat.members.insert("room".into(), Membership::default());
        *chat.drafts.text("room") = "original".into();
        chat.drafts.1.insert("room".into(), "quote".into());
        chat.attached.insert(
            "room".into(),
            vec![Attachment {
                stamp: None,
                _lease: None,
                id: 1,
                path: "old.txt".into(),
                image: None,
                uploaded: None,
            }],
        );
        chat.hold_drafts(Some("room"));
        *chat.drafts.text("room") = "new".into();
        chat.restore_confirmed_drafts(&HashSet::from(["room"]), &HashSet::from(["room".into()]));
        chat.recover_draft("room");
        assert_eq!(chat.drafts.text("room"), "new");
        assert!(!chat.attached.contains_key("room") && !chat.drafts.1.contains_key("room"));
        chat.drafts.clear("room");
        assert!(chat.can_recover_draft("room"));
        chat.recover_draft("room");
        assert_eq!(chat.drafts.text("room"), "original");
        assert_eq!(chat.drafts.1["room"], "quote");
        assert_eq!(chat.attached["room"][0].id, 1);
        assert!(chat.recovered_drafts.is_empty());
    }

    #[test]
    fn first_input_on_restore_keeps_every_conflict_separate() {
        let mut c = Chat::default();
        c.team = "team".into();
        c.current = "room".into();
        c.members.insert("room".into(), Membership::default());
        let restore = |chat: &mut Chat| {
            chat.restore_confirmed_drafts(&HashSet::from(["room"]), &HashSet::from(["room".into()]));
        };
        *c.drafts.text("room") = "original".into();
        c.drafts.1.insert("room".into(), "quote".into());
        c.attached.insert(
            "room".into(),
            vec![Attachment {
                stamp: None,
                _lease: None,
                id: 1,
                path: "old.txt".into(),
                image: None,
                uploaded: None,
            }],
        );
        c.hold_drafts(Some("room"));
        restore(&mut c);
        assert!(c.begin_editor_frame("room", true));
        assert!(!c.drafts.has("room") && !c.attached.contains_key("room"));
        *c.drafts.text("room") = "second".into();
        c.hold_drafts(Some("room"));
        *c.drafts.text("room") = "third".into();
        restore(&mut c);
        assert!(c.begin_editor_frame("room", true));
        assert_eq!(c.drafts.get("room"), "third");
        for expected in ["second", "original"] {
            c.drafts.clear("room");
            c.recover_draft("room");
            assert_eq!(c.drafts.get("room"), expected);
        }
        assert_eq!(c.drafts.1["room"], "quote");
        assert_eq!(c.attached["room"][0].id, 1);
        assert!(c.recovered_drafts.is_empty());
    }

    #[test]
    fn roster_retry_preserves_results_until_access_is_denied() {
        let mut s = create();
        s.chat.panel = Panel::Info;
        s.chat.extra.members_more = true;
        s.chat.extra.members_page = 1;
        s.chat.found.push(User::default());
        s.error("panel", Error::Server(503));
        assert_eq!(s.chat.found.len(), 1);
        assert!(s.chat.extra.members_more);
        assert_eq!(s.chat.extra.members_page, 1);
        s.error("panel", Error::Forbidden);
        assert!(s.chat.found.is_empty());
        assert!(!s.chat.extra.members_more);
        assert_eq!(s.chat.extra.members_page, 0);
        assert!(s.chat.extra.panel_error.is_none());
    }

    #[test]
    fn inconsistent_snapshots_preserve_hidden_drafts_through_restart() {
        let mut s = create();
        s.isolated = true;
        s.chat.team = "team".into();
        let channel = || Channel { id: "room".into(), team_id: "team".into(), ..Default::default() };
        let row = || Membership { channel_id: "room".into(), ..Default::default() };
        s.chat.channels.push(channel());
        *s.chat.drafts.text("room") = "message".into();
        *s.chat.drafts.text("room:thread") = "response".into();
        s.chat.drafts.1.insert("room".into(), "quote".into());
        s.chat.attached.insert("room".into(), Vec::new());
        s.apply(Reply::Channels("team".into(), vec![], Some(vec![row()])));
        assert!(!s.chat.drafts.has("room") && s.chat.attached.is_empty());
        let saved = s.chat.local_drafts();
        s.apply(Reply::Channels("team".into(), vec![channel()], None));
        assert!(!s.chat.drafts.has("room:thread"));
        s.apply(Reply::Channels("team".into(), vec![channel()], Some(vec![row()])));
        assert!(s.chat.attached.contains_key("room"));
        let mut restarted = create();
        restarted.isolated = true;
        restarted.chat.team = "team".into();
        restarted.chat.drafts = saved;
        restarted.chat.hold_drafts(None);
        restarted.apply(Reply::Channels("team".into(), vec![channel()], Some(vec![])));
        assert!(!restarted.chat.drafts.has("room"));
        restarted.apply(Reply::Channels("team".into(), vec![channel()], Some(vec![row()])));
        assert_eq!(restarted.chat.drafts.get("room"), "message");
        assert_eq!(restarted.chat.drafts.get("room:thread"), "response");
        assert_eq!(restarted.chat.drafts.1["room"], "quote");
        assert!(restarted.chat.attached.is_empty());
    }

    #[test]
    fn same_millisecond_distinct_post_counts_once() {
        let mut s = create();
        s.isolated = true;
        s.chat.me.id = "me".into();
        s.chat.current = "room".into();
        s.chat.channels.push(Channel {
            id: "room".into(), total_msg_count: 1, total_msg_count_root: 1,
            last_post_at: 20, last_root_post_at: 20, ..Default::default()
        });
        let post = |id: &str| Post {
            id: id.into(), channel_id: "room".into(), user_id: "other".into(),
            create_at: 20, update_at: 20, message: id.into(), ..Default::default()
        };
        s.chat.feed.page(vec![post("first")]);
        for id in ["first", "second", "second", "first"] {
            s.live_event(Event::Post(Box::new(post(id)), true));
        }
        let ch = s.chat.active().unwrap();
        assert_eq!((ch.total_msg_count, ch.total_msg_count_root), (2, 2));
        assert_eq!(s.chat.feed.posts.len(), 2);
    }

    #[test]
    fn team22_stale_results_and_live_events(){
        let mut s=create();
        let a="a".repeat(26);let b="b".repeat(26);
        s.chat.team=a.clone();
        s.chat.me.id="m".repeat(26);
        s.fixture_team(a.clone(),2);
        s.chat.parked_chat=true;
        s.chat.list_focus=true;
        s.chat.order_ack=Some(vec!["old".into()]);
        *s.chat.drafts.text("draft")="still here".into();
        for key in ["restorepoint","room-stats","invite-search","removed-since"] {
            s.run(key,std::future::pending());
        }
        s.team(b.clone());
        s.fixture_team(a.clone(),25);
        assert!(s.chat.channels.is_empty() && s.chat.current.is_empty());
        assert!(!s.chat.parked_chat&&!s.chat.list_focus && s.chat.order_ack.is_none());
        assert!(!s.running("restorepoint")&&!s.running("room-stats")&&!s.running("invite-search")&&!s.running("removed-since"));
        s.fixture_team(b.clone(),1);
        assert_eq!(s.chat.active().unwrap().team_id,b);
        let post = Post{id:"p".repeat(26),user_id:"u".repeat(26),kind:"system_join_channel".into(),
            channel_id:s.chat.current.clone(),create_at:1_765_800_000_000,..Default::default()};
        for _ in 0..2 {s.live_event(Event::Post(Box::new(post.clone()),true));}
        assert_eq!(s.chat.feed.posts.len(),1);
        assert_eq!(s.chat.feed.posts[0].kind,"system_join_channel");
        assert_eq!(s.chat.active().unwrap().total_msg_count,0);
        assert_eq!(s.chat.drafts.get("draft"),"still here");
    }
    #[test]
    fn late_thread_event_is_sorted_without_duplicates() {
        let mut state = create();
        let c = &mut state.chat;
        c.panel = Panel::Thread("root".into());
        c.results.push(Post { id:"root".into(), ..Default::default() });
        for n in [3, 1, 2, 1] {
            c.insert_thread_reply(&Post {
                root_id: "root".into(), id: n.to_string(), create_at: n, ..Default::default()
            }, false);
        }
        assert_eq!(c.results.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["root","1","2","3"]);
    }
    #[test]
    fn scroll22_partial_thread_tail_keeps_draft_and_root() {
        let mut s = create();
        let c = &mut s.chat;
        c.current = "room".into();
        c.panel = Panel::Thread("root".into());
        let reply = |id: &str, at| Post {
            id: id.into(),
            channel_id: "room".into(),
            create_at: at,
            root_id: if id == "root" {
                String::new()
            } else {
                "root".into()
            },
            ..Default::default()
        };
        c.results = vec![reply("root", 1), reply("old", 2)];
        c.thread_ui.after = true;
        c.thread_ui.fetching_tail = true;
        c.thread_ui.detached = true;
        *c.drafts.text("room:root") = "draft".into();
        s.update_extra(actions::Update::Thread(
            "root".into(),
            false,
            vec![reply("latest", 570)],
        ));
        let c = &s.chat;
        assert!(c.thread_ui.smooth_tail && !c.thread_ui.after && !c.thread_ui.fetching_tail);
        assert!(c.thread_ui.detached);
        assert_eq!(c.drafts.get("room:root"), "draft");
        assert_eq!(
            c.results.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["root", "latest"]
        );
    }
    #[test]
    fn position_open_server_window_and_deletion(){
        use std::{net::TcpListener,io::{Read,Write}};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut s=create(); s.check_at=Instant::now()+Duration::from_secs(60);
        let ch="a".repeat(26);let me="m".repeat(26);let id="p".repeat(26);
        s.api=Some(Api::new(&format!("http://{}",listener.local_addr().unwrap())).unwrap());
        s.chat.me.id=me.clone();s.chat.current=ch.clone();s.chat.extra.unread=100;s.chat.just_opened=true;
        s.chat.channels.push(Channel{id:ch.clone(),kind:"O".into(),total_msg_count:1750,total_msg_count_root:1750,last_post_at:1750,..Default::default()});
        s.chat.members.insert(ch.clone(),Membership{channel_id:ch.clone(),last_viewed_at:100,..Default::default()});
        s.page(false);
        s.mark_read(true);
        assert!(s.chat.loading&&!s.running("view"));
        let start=Instant::now();let mut seen=vec![];
        while s.running("page"){
                assert!(start.elapsed()<Duration::from_secs(6));
                if let Ok((mut stream,_))=listener.accept(){
                    stream.set_nonblocking(false).unwrap();stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    let mut buf=[0;4096];let len=stream.read(&mut buf).unwrap();
                    let req=String::from_utf8_lossy(&buf[..len]);let url=req.split_whitespace().nth(1).unwrap_or_default();
                    let post=serde_json::json!({"id":id,"channel_id":ch,"user_id":me,"create_at":101,"message":"Initial"});
                    let body=if url.contains("/posts/unread?"){
                        assert!(url.contains("limit_before=30&limit_after=60"));
                        std::thread::sleep(Duration::from_millis(100));seen.push(1);
                        serde_json::json!({"order":[id],"posts":{(id.clone()):post}})
                    }else{serde_json::json!([])}.to_string();
                    let _=write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body);
                }
                std::thread::sleep(Duration::from_millis(2));s.tick();
            }
        assert!(s.chat.extra.context);s.mark_read(true);assert!(!s.running("view"));
        assert_eq!(seen,[1]);
        s.chat.deleted_at(matterflow::removals::Position::from_post(&s.chat.feed.posts[0]));
        assert!(s.chat.feed.posts.is_empty());
        assert_eq!(s.chat.removals.find(&id).unwrap().author,me);
    }
    #[test]
    fn pinned_feed_thread_routes_and_live_changes() {
        use serde_json::json;
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        for (kind, flat) in [
            ("D", false),
            ("D", true),
            ("G", true),
            ("O", true),
            ("P", true),
        ] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            server.set_nonblocking(true).unwrap();
            let mut s = create();
            s.check_at = Instant::now() + Duration::from_secs(60);
            s.api = Some(Api::new(&format!("http://{}", server.local_addr().unwrap())).unwrap());
            let ch = "a".repeat(26);
            let root = "r".repeat(26);
            let child = "c".repeat(26);
            let me = "m".repeat(26);
            s.chat.current = ch.clone();
            s.chat.me.id = me.clone();
            s.chat.team = "t".repeat(26);
            s.chat.inline_dm = flat;
            s.chat.channels.push(Channel {
                id: ch.clone(),
                kind: kind.into(),
                name: format!("{}__{}", me, "u".repeat(26)),
                ..Default::default()
            });
            let a = json!({"id":root,"message":"Root","create_at":1,"user_id":me,"channel_id":ch,"is_pinned":true});
            let b = json!({"id":child,"message":"Answer","create_at":2,"user_id":me,"channel_id":ch,"is_pinned":true,"root_id":root});
            let data = json!({"order":[child,root],"posts":{(root.clone()):a,(child.clone()):b}});
            let drive = |s: &mut Controller| {
                let now = Instant::now();
                while s.running("panel") || s.running("jump") || s.running("command") {
                    assert!(now.elapsed() < Duration::from_secs(4), "timeout {kind}");
                    if let Ok((mut stream, _)) = server.accept() {
                        stream.set_nonblocking(false).unwrap();
                        stream
                            .set_read_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        let mut buf = [0; 8192];
                        let count = stream.read(&mut buf).unwrap();
                        let req = String::from_utf8_lossy(&buf[..count]);
                        let url = req.split_whitespace().nth(1).unwrap_or_default();
                        let body = if url.ends_with(&format!("channels/{ch}/pinned"))
                            || url.contains("/thread?")
                        {
                            data.clone()
                        } else if url.ends_with(&format!("posts/{child}")) {
                            b.clone()
                        } else if url.ends_with(&format!("posts/{root}")) {
                            a.clone()
                        } else if url.contains("/posts?") {
                            json!({"order":[],"posts":{},"prev_post_id":""})
                        } else if url.ends_with("/unpin") {
                            assert!(req.starts_with("POST "));
                            json!({"status":"OK"})
                        } else {
                            json!([])
                        }
                        .to_string();
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                    }
                    s.tick();
                    std::thread::sleep(Duration::from_millis(3));
                }
            };
            s.collection(Panel::Pinned);
            drive(&mut s);
            assert_eq!(s.chat.results.len(), 2, "{kind}");
            assert_eq!(s.chat.results[0].id, child);
            let mut event = s.chat.results[0].clone();
            event.is_pinned = false;
            s.live_event(Event::Post(Box::new(event.clone()), false));
            assert_eq!(s.chat.results.len(), 1);
            event.is_pinned = true;
            s.live_event(Event::Post(Box::new(event.clone()), false));
            s.live_event(Event::Post(Box::new(event), false));
            assert_eq!(s.chat.results.len(), 2);
            s.command(Command::Pin(root.clone(), false));
            drive(&mut s);
            assert_eq!(s.chat.results.len(), 1);
            s.jump(child.clone());
            drive(&mut s);
            if kind == "D" && flat {
                assert!(matches!(s.chat.panel, Panel::Closed));
                assert_eq!(s.chat.extra.jump.as_ref(), Some(&child));
            } else {
                assert!(matches!(&s.chat.panel,Panel::Thread(v) if *v==root));
                assert!(s.chat.feed.posts.iter().all(|p| p.root_id.is_empty()));
                s.note_visible(true, &[], false);
                assert_eq!(s.chat.thread_ui.jump.as_ref(), Some(&child));
            }
        }
    }
    #[test]
    fn history_cache_keeps_edge_and_read_position() {
        let mut c = create();
        let ch = "a".repeat(26);
        c.chat.current = ch.clone();
        let page = |a: usize, b, more: bool| WindowPage {
            posts: (a..=b)
                .map(|i| Post {
                    id: format!("{i:026}"),
                    channel_id: ch.clone(),
                    create_at: i as i64,
                    ..Default::default()
                })
                .collect(),
            before: more.then(|| format!("{a:026}")),
            after: None,
        };
        c.apply(Reply::RawPage(ch.clone(), page(62, 121, true)));
        let anchor = Some((format!("{:026}", 64), 3.5));
        // feed_view records the first visible row even at the bottom. Only
        // readers who scrolled up should pin it across a prepend.
        c.chat.last_visible = anchor.clone();
        c.chat.browsing = true;
        c.apply(Reply::Window(ch.clone(), false, page(2, 61, true)));
        assert_eq!(c.chat.anchor, anchor);
        c.open("b".repeat(26));
        c.open(ch.clone());
        assert_eq!(c.chat.anchor, anchor);
        c.apply(Reply::RawPage(ch.clone(), page(62, 121, true)));
        assert_eq!(c.chat.feed.before, Some(format!("{:026}", 2)));
        c.apply(Reply::Window(ch.clone(), false, page(1, 1, false)));
        c.apply(Reply::RawPage(ch.clone(), page(62, 121, true)));
        assert_eq!(c.chat.feed.posts.len(), 121);
        assert!(c.chat.feed.before.is_none());
    }
    #[test]
    fn history_prefetch_at_bottom_does_not_pin_first_visible_row() {
        let mut c = create();
        c.isolated = true;
        let ch = "a".repeat(26);
        c.chat.current = ch.clone();
        let post = |i| Post {
            id: format!("{i:026}"), channel_id: ch.clone(), create_at: i,
            ..Default::default()
        };
        c.chat.feed.page(vec![post(2), post(3)]);
        c.chat.browsing = false;
        c.chat.last_visible = Some((post(2).id, 3.5));
        c.apply(Reply::Window(ch.clone(), false, WindowPage {
            posts: vec![post(1)], before: None, after: None,
        }));
        assert!(c.chat.anchor.is_none());
        assert_eq!(c.chat.feed.posts.last().unwrap().id, post(3).id);
    }
    #[test]
    fn repeated_window_does_not_discard_the_tail() {
        for n in [0, 1, LIMIT - 1, LIMIT] {
            let mut s = create();
            s.isolated = true;
            s.chat.current = "x".into();
            let make = |i: usize| Post {
                id: i.to_string(),
                channel_id: "x".into(),
                create_at: i as i64,
                ..Default::default()
            };
            s.chat.feed.page((1..=n).map(make).collect());
            s.apply(Reply::Window(
                "x".into(),
                false,
                WindowPage {
                    posts: (1..=n.min(3)).map(make).collect(),
                    before: Some("cursor".into()),
                    after: None,
                },
            ));
            assert_eq!(s.chat.feed.posts.len(), n);
            assert!(!s.chat.extra.context);
        }
    }
    #[test]
    fn deleted_sparse_backfill_only_reply(){
        let mut s=create();s.isolated=true;s.chat.current="room".into();
        s.live_event(Event::DeletedAt(matterflow::removals::Position{id:"gone".into(),channel_id:"room".into(),..Default::default()}));
        let mut page=vec![Post{id:"gone".into(),user_id:"author".into(),root_id:"root".into(),channel_id:"room".into(),create_at:124,message:"discard".into(),..Default::default()}];
        s.chat.clean_page(&mut page);assert!(page.is_empty());
        s.chat.restore_markers();
        assert_eq!(s.chat.removals.find("gone").unwrap().author,"author");
        assert_eq!(s.chat.feed.markers(Some("root"),false).collect::<Vec<_>>(),[124]);
        assert_eq!(s.chat.feed.markers(None,false).count(),0);
    }
    #[test]
    fn removed_stays_redacted_through_late_history_and_thread(){
      for kind in ["D","G","P","O"]{
        let mut s=create();s.isolated=true;
        s.chat.channels.push(Channel{id:"room".into(),kind:kind.into(),..Default::default()});
        s.chat.current="room".into();
        let post=Post{id:"p".into(),channel_id:"room".into(),message:"private".into(),create_at:100,..Default::default()};
        s.chat.feed.upsert(post.clone());
        s.apply(Reply::Deleted("room".into(),"p".into()));
        s.chat.install_window(WindowPage{posts:vec![post.clone()],..Default::default()});
        s.live_event(Event::Post(Box::new(post.clone()),false));
        assert!(s.chat.feed.posts.is_empty());
        assert_eq!(s.chat.feed.markers(None,false).collect::<Vec<_>>(),[100]);
        let reply=Post{id:"r".into(),root_id:"other".into(),create_at:135,..post.clone()};
        s.chat.panel=Panel::Thread("other".into());
        s.live_event(Event::DeletedAt(matterflow::removals::Position::from_post(&reply)));
        s.apply(Reply::Extra(Update::Thread("other".into(),false,vec![reply])));
        assert!(s.chat.results.is_empty());
        assert_eq!(s.chat.feed.markers(Some("other"),false).collect::<Vec<_>>(),[135]);
        assert_eq!(s.chat.feed.markers(None,false).count(),1);
      }
    }
    #[test]
    fn repeated_delete_does_not_restore_sidebar_secret() {
        let mut s = create();
        s.isolated = true;
        s.chat.channels.push(Channel {
            id: "x".into(),
            kind: "O".into(),
            ..Default::default()
        });
        s.chat.deleted("x", "gone");
        for _ in 0..=512 {
            s.chat.deleted("x", "different");
        }
        s.remember_preview(&Post {
            id: "gone".into(),
            channel_id: "x".into(),
            message: "removed".into(),
            create_at: 1,
            ..Default::default()
        });
        assert!(s.chat.preview_post(&s.chat.channels[0]).is_none());
    }
    #[test]
    fn trust_choice_is_per_normalized_base_within_the_form() {
        let mut f = Form::default();
        for address in ["https://CHAT.test:443/mm/", "chat.test/alternative"] {
            f.address = address.into();
            let base = f.trust_base().unwrap();
            assert!(f.automatic_ca(Some(&base)));
            f.choose_ca(base, false);
        }
        for address in ["https://", "chat.test/mm", "https://chat.test/alternative//"] {
            f.address = address.into();
            assert!(!f.automatic_ca(f.trust_base().as_deref()));
        }
        f.address = "chat.test/mm".into();
        f.choose_ca(f.trust_base().unwrap(), true);
        assert!(f.automatic_ca(f.trust_base().as_deref()));
        assert!(!f.automatic_ca(Some("https://chat.test/alternative")));
        assert!(Form::default().automatic_ca(Some("https://chat.test/alternative")));
    }
    #[test]
    fn saved_retry_scopes_choice_and_keeps_session_after_network_error() {
        let session: Session = serde_json::from_str(
            r#"{"base":"https://chat.test:9443/team","user_id":"user1","token":"only-synthetic"}"#,
        )
        .unwrap();
        assert!(!session.embedded_root);
        let mut connection = SavedConnection {
            slot: 2,
            base: session.base.clone(),
            user_id: session.user_id.clone(),
            enabled: false,
        };
        assert!(connection.matches(2, &session));
        assert!(!connection.matches(1, &session));
        for other in [
            "https://chat.test/team",
            "https://chat.test:9443",
            "https://chat.test.fake:9443/team",
        ] {
            let mut s = session.clone();
            s.base = other.into();
            assert!(!connection.matches(2, &s));
        }
        let mut other = session.clone();
        other.user_id = "user2".into();
        assert!(!connection.matches(2, &other));
        let mut c = create();
        c.form.saved = true;
        c.form.busy = true;
        c.apply(Reply::RestoreFailed(
            connection.clone(),
            Error::Network,
            Some(CertificateIssue::EmbeddedRoot),
        ));
        assert!(c.form.saved && !c.form.busy && !c.form.recovery.as_ref().unwrap().enabled);
        assert!(c.api.is_none());
        connection.enabled = true;
        c.apply(Reply::RestoreFailed(connection, Error::Timeout, None));
        assert!(c.form.saved && c.form.recovery.as_ref().unwrap().enabled);
        assert!(c.form.certificate.is_none() && !session.embedded_root);
    }
    #[test]
    fn preview_capacity_preserves_offscreen_clock_and_ignores_earlier_page() {
        let mut s = create();
        for i in 1..=2049 {
            s.chat.channels.push(Channel {
                id: i.to_string(),
                kind: "O".into(),
                last_root_post_at: i + 5000,
                ..Default::default()
            });
            s.remember_preview(&Post {
                id: format!("p{i}"),
                channel_id: i.to_string(),
                create_at: i,
                ..Default::default()
            });
        }
        assert_eq!(s.chat.extra.snippets.len(), 2048);
        assert!(!s.chat.extra.snippets.contains_key("1"));
        assert_eq!(s.chat.row_time(&s.chat.channels[0]), 1);
        let id = "b".repeat(26);
        let reply = Post {
            id: "p2".into(),
            channel_id: "1".into(),
            create_at: 5200,
            message: format!("> [Replying to Bob](/_redirect/pl/{id})\n> old\n>\n\nbody"),
            props: serde_json::json!({"mattermost_qt_reply_to_post_id":id,"unrelated":"secret"}),
            ..Default::default()
        };
        s.remember_preview(&reply);
        s.remember_preview(&Post {
            id: "p".into(),
            channel_id: "1".into(),
            create_at: 5000,
            ..Default::default()
        });
        let cached = s.chat.preview_post(&s.chat.channels[0]).unwrap();
        assert_eq!(cached.create_at, 5200);
        assert!(cached.props["unrelated"].is_null());
        assert_eq!(
            quote::display(&s.chat, "https://demo.invalid", cached, true)
                .unwrap()
                .1,
            "body"
        );
    }
    #[test]
    fn preview_dm_persists_across_layout_and_late_page() {
        let mut s = create();
        s.chat.me.id = "me".into();
        s.chat.current = "d".into();
        s.chat.channels.push(Channel {
            id: "d".into(),
            kind: "D".into(),
            name: "me__peer".into(),
            ..Default::default()
        });
        let p = Post {
            id: "p".into(),
            channel_id: "d".into(),
            user_id: "peer".into(),
            create_at: 3,
            message: "root".into(),
            ..Default::default()
        };
        let q = Post {
            id: "q".into(),
            root_id: "p".into(),
            create_at: 5,
            message: "reply".into(),
            ..p.clone()
        };
        s.apply(Reply::RawPage(
            "d".into(),
            WindowPage {
                posts: vec![p.clone(), q],
                ..Default::default()
            },
        ));
        assert_eq!(s.chat.feed.posts.len(), 1);
        s.chat.current = "another".into();
        for on in [true, false, true] {
            s.set_inline_dm(on);
            s.remember_preview(&p);
            assert_eq!(
                s.chat.preview_post(&s.chat.channels[0]).unwrap().message,
                "reply"
            );
        }
    }
    #[test]
    fn single_post_clock_keeps_eligible_preview() {
        let mut s = create();
        s.chat.me.id = "me".into();
        s.chat.current = "else".into();
        let put = |s: &mut Controller, i: usize, at: i64, root: &str, kind: &str| {
            let p = Post {
                id: format!("p{i}-{at}"),
                channel_id: i.to_string(),
                user_id: "peer".into(),
                create_at: at,
                message: format!("m{at}"),
                root_id: root.into(),
                kind: kind.into(),
                ..Default::default()
            };
            s.live_event(Event::Post(Box::new(p), true));
        };
        for (i, k) in ["P", "O", "G", "D"].into_iter().enumerate() {
            s.chat.channels.push(Channel {
                id: i.to_string(),
                kind: k.into(),
                name: "me__peer".into(),
                ..Default::default()
            });
            put(&mut s, i, [1, 3, 4, 2][i], "", "custom_bot");
        }
        let order = |s: &Controller| {
            let mut list: Vec<_> = s.chat.channels.iter().collect();
            list.sort_by_cached_key(|ch| std::cmp::Reverse(s.chat.row_time(ch)));
            list.into_iter()
                .map(|ch| ch.id.as_str())
                .collect::<String>()
        };
        put(&mut s, 0, 9, "", "system_leave_channel");
        put(&mut s, 1, 8, "r", "");
        put(&mut s, 3, 5, "r", "");
        assert_eq!(order(&s), "3210");
        put(&mut s, 1, 10, "", "");
        assert_eq!(order(&s), "1320");
        put(&mut s, 0, 11, "r", "");
        put(&mut s, 2, 12, "", "");
        assert_eq!(order(&s), "2130");
        put(&mut s, 2, 6, "", "");
        put(&mut s, 0, 20, "", "system_rename_channel");
        assert_eq!(order(&s), "2130");
        let mut edit = s.chat.extra.snippets["1"].clone();
        edit.message = "edited".into();
        edit.edit_at = 20;
        s.live_event(Event::Post(Box::new(edit), false));
        assert_eq!(s.chat.extra.snippets["1"].message, "edited");
        assert_eq!(order(&s), "2130");
        s.chat.deleted("2", "p2-12");
        put(&mut s, 2, 12, "", "");
        assert!(!s.chat.extra.snippets.contains_key("2"));
        put(&mut s, 2, 4, "", "");
        assert_eq!(order(&s), "1320");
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
            s.apply(Reply::Viewed(
                s.chat.activity("room").unwrap(),
                Ok(Some(15)),
            ));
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
    fn pending_edits_require_confirmation_and_respect_deletions() {
        let post = |n: usize, at: i64| Post {
            id: n.to_string(), channel_id: "room".into(), update_at: at, ..Default::default()
        };
        let mut events = TailEvents::default();
        for n in 0..PAGE {
            events.observe(&post(n, 2), false);
        }
        events.observe(&post(0, 3), false);
        events.observe(&post(0, 1), false);
        events.observe(&post(2, 1), true);
        let mut rows = vec![post(0, 1), Post { delete_at: 4, ..post(1,1) }];
        assert!(!events.finish(&mut rows, true));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].update_at, 3);
        assert_eq!(rows[1].delete_at, 4);
        assert_eq!(rows[2].id, "2");
        assert_eq!(rows[2].update_at, 2);
    }

    #[test]
    fn page_edits_hydrate_only_confirmed_side_and_thread_rows() {
        let mut s = create();
        let side = "side".to_owned();
        s.chat.channels.push(Channel { id: side.clone(), ..Default::default() });
        s.chat.members.insert(side.clone(), Membership { channel_id: side.clone(), ..Default::default() });
        s.pin_side(side.clone());
        s.chat.extra.cache.entry(side.clone()).or_default();
        s.chat.split.advancing = true;
        s.run("split-page", std::future::pending());
        s.chat.current = "room".into();
        s.chat.panel = Panel::Thread("root".into());
        s.chat.thread_ui.fetching_newer = true;
        s.chat.thread_ui.after = true;
        let post = |thread: bool, n: usize, at: i64| Post {
            id: format!("{thread}-{n}"), user_id: "sender".into(),
            channel_id: if thread { "room".into() } else { side.clone() },
            root_id: if thread { "root".into() } else { String::new() },
            create_at: 1, update_at: at, ..Default::default()
        };
        for thread in [true, false] {
            for n in [1,2] {
                s.live_event(Event::Post(Box::new(post(thread,n,3)), false));
            }
        }
        s.cancel("split-page");
        let page = WindowPage { posts: vec![post(false,1,1)], ..Default::default() };
        s.accept_side(s.chat.split.token, side.clone(), false, Ok(page));
        s.update_extra(Update::ThreadRange("root".into(), false, vec![post(true,1,1)]));
        for rows in [&s.chat.results, &s.chat.extra.cache[&side].posts] {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].update_at, 3);
            assert!(rows[0].id.ends_with("-1"));
        }
    }

    #[test]
    fn history_retry_clears_only_the_current_rooms_banner() {
        let mut s = create();
        s.chat.current = "room".into();
        s.error("page", Error::Server(503));
        assert_eq!(s.chat.history_error, Some(Error::Server(503)));
        assert_eq!(s.error, None);
        s.apply(Reply::RawPage("other".into(), WindowPage::default()));
        assert!(s.chat.history_error.is_some());
        s.error("command", Error::Server(503));
        s.apply(Reply::RawPage("room".into(), WindowPage::default()));
        assert!(!s.chat.history_failed && s.chat.history_error.is_none());
        assert_eq!(s.error, Some(Error::Server(503)));
        s.error("page", Error::Network);
        s.apply(Reply::Window("room".into(), false, WindowPage::default()));
        assert!(!s.chat.history_failed && s.chat.history_error.is_none());
    }
    #[test]
    fn pre_reconnect_page_cannot_certify_the_new_connection() {
        let mut s = create();
        s.isolated = true;
        s.chat.current = "room".into();
        s.run("page", std::future::pending());
        let seq = s.jobs["page"].0;
        s.live_event(Event::Offline(Error::Network, 1));
        s.live_event(Event::Online);
        let old_page = WindowPage {
            posts: vec![Post {
                id: "stale".into(),
                channel_id: "room".into(),
                create_at: 20,
                ..Default::default()
            }],
            ..Default::default()
        };
        let reply = Reply::RawPage("room".into(), old_page);
        assert!(s.tx.try_send(("page", seq, Ok(reply))).is_ok());
        s.tick();
        assert!(!s.chat.feed.has_page() && !s.chat.reading.loaded);
        assert!(s.chat.feed.posts.is_empty());
    }

    #[test]
    fn thread_fetch_replays_live_arrivals_before_advancing_read_boundary() {
        for jump in [false, true] {
            let mut s = create();
            let c = &mut s.chat;
            c.current = "room".into();
            c.panel = Panel::Thread("root".into());
            c.thread_ui.after = true;
            c.thread_ui.fetching_newer = !jump;
            c.thread_ui.fetching_tail = jump;
            let post = |n: i64| Post {
                id: n.to_string(),
                user_id: "sender".into(),
                root_id: "root".into(),
                channel_id: "room".into(),
                create_at: n,
                update_at: n,
                ..Default::default()
            };
            c.results.push(post(1));
            s.qa_post(&post(3), false);
            s.qa_post(&post(3), false);
            s.qa_post(&post(4), false);
            s.live_event(Event::Deleted("room".into(), "4".into()));
            s.update_extra(if jump {
                Update::Thread("root".into(), false, vec![post(2)])
            } else {
                Update::ThreadRange("root".into(), false, vec![post(2)])
            });
            assert_eq!(s.chat.results.last().unwrap().id, "3");
            assert_eq!(s.chat.results.iter().filter(|p| p.id == "3").count(), 1);
            assert!(!s.chat.thread_ui.after);
        }
    }

    #[test]
    fn pinned_last_page_replays_the_interleaved_socket_post() {
        let mut s = create();
        let id = "room".to_owned();
        s.chat.channels.push(Channel { id: id.clone(), ..Default::default() });
        s.chat.members.insert(id.clone(), Membership { channel_id: id.clone(), ..Default::default() });
        s.pin_side(id.clone());
        let post = |n: i64| Post {
            id: n.to_string(), user_id: "sender".into(), channel_id: id.clone(),
            create_at: n, update_at: n, ..Default::default()
        };
        let t = s.chat.extra.cache.entry(id.clone()).or_default();
        t.page(vec![post(1)]);
        t.newer = Some("1".into());
        s.chat.split.advancing = true;
        s.qa_post(&post(2), false);
        s.accept_side(s.chat.split.token, id.clone(), false, Ok(WindowPage::default()));
        let t = &s.chat.extra.cache[&id];
        assert_eq!(t.posts.last().unwrap().id, "2");
        assert!(t.newer.is_none() && s.chat.split.loaded);
    }

    #[test]
    fn late_socket_deliveries_count_once_and_edits_do_not_prepend_history() {
        let mut s = create();
        s.chat.current = "room".into();
        s.chat.channels.push(Channel {
            id: "room".into(),
            last_post_at: 2,
            last_root_post_at: 2,
            ..Default::default()
        });
        s.chat.members.insert("room".into(), Membership::default());
        let post = |n: i64| Post {
            id: n.to_string(), user_id: "sender".into(), channel_id: "room".into(),
            create_at: n, update_at: n, ..Default::default()
        };
        for n in [4, 3, 3] {
            s.qa_post(&post(n), false);
        }
        s.live_event(Event::Post(Box::new(post(1)), false));
        assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), 2);
        assert_eq!(s.chat.feed.posts.len(), 2);
        assert_eq!(s.chat.feed.posts[0].id, "3");
        assert_eq!(s.chat.feed.posts[1].id, "4");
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
        c.apply(Reply::RawPage(
            "first".into(),
            WindowPage {
                posts: vec![Post::default()],
                ..Default::default()
            },
        ));
        assert!(c.chat.feed.posts.is_empty());
    }
    #[test]
    fn drafts27_ambiguous_snapshot_hides_server_content_but_preserves_local_work() {
        for members in [
            None,
            Some(vec![Membership {
                channel_id: "room".into(),
                ..Default::default()
            }]),
        ] {
            let mut s = create();
            s.chat.current = "room".into();
            s.chat.channels.push(Channel {
                id: "room".into(),
                ..Default::default()
            });
            s.chat.feed.upsert(Post {
                id: "post".into(),
                message: "cached".into(),
                ..Default::default()
            });
            *s.chat.drafts.text("room:thread") = "draft".into();
            s.apply(Reply::Channels(s.chat.team.clone(), vec![], members));
            assert!(s.chat.current.is_empty() && s.chat.feed.posts.is_empty());
            assert!(!s.chat.drafts.has("room:thread"));
            assert_eq!(s.chat.local_drafts().get("room:thread"), "draft");
            s.live_event(Event::Removed("room".into()));
            assert!(!s.chat.local_drafts().has("room:thread"));
        }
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
    fn drafts27_restores_unconfirmed_text_without_replaying() {
        let mut c = create();
        let k = "room:thread";
        *c.chat.drafts.text(k) = "next".into();
        c.chat.outbox.insert(
            k.into(),
            Pending {
                key: "key".into(),
                root: "thread".into(),
                text: "previous".into(),
                wire: "must not be saved".into(),
                file: Some(Vec::new()),
                started: Instant::now(),
                state: Delivery::Sending,
                quote: None,
            },
        );
        let data = c.chat.draft_snapshot();
        let mut other = create();
        other.chat.restore_drafts(data);
        assert!(!other.chat.outbox.contains_key(k) && !other.chat.drafts.has(k));
        other.chat.restore_confirmed_drafts(&HashSet::from(["room"]), &HashSet::new());
        let p = &other.chat.outbox[k];
        assert!(p.state == Delivery::Reselect(1) && p.wire.is_empty() && p.file.is_none());
        assert_eq!(other.chat.drafts.get(k), "next");
        other.recover(k.into());
        assert_eq!(other.chat.drafts.get(k), "previous\nnext");
    }
    #[test]
    fn recover27_keeps_both_reply_targets_until_explicit_choice() {
        for (choice, target) in [
            (RecoveryQuote::Earlier, "first"),
            (RecoveryQuote::Current, "second"),
        ] {
            let mut s = create();
            let ch = "room:thread";
            *s.chat.drafts.text(ch) = "next".into();
            s.chat.drafts.1.insert(ch.into(), "second".into());
            s.chat.outbox.insert(
                ch.into(),
                Pending {
                    key: "attempt".into(),
                    root: "thread".into(),
                    text: "previous".into(),
                    wire: String::new(),
                    file: None,
                    quote: Some("first".into()),
                    started: Instant::now(),
                    state: Delivery::Recovered(false),
                },
            );
            s.recover(ch.into());
            assert!(s.recovery_needs_quote(ch));
            assert_eq!(s.chat.outbox[ch].text, "previous");
            assert_eq!(s.chat.drafts.get(ch), "next");
            assert_eq!(s.chat.drafts.1[ch], "second");
            s.recover_with_quote(ch.into(), Some(choice));
            assert_eq!(s.chat.drafts.get(ch), "previous\nnext");
            assert_eq!(s.chat.drafts.1[ch], target);
            assert!(!s.chat.outbox.contains_key(ch));
            assert!(!s.running("thread-send"));
        }
    }

    #[test]
    fn recover27_cancel_upload_without_blank_line_or_lost_reply() {
        let mut s = create();
        let ch = "room";
        *s.chat.drafts.text(ch) = "keep".into();
        s.chat.drafts.1.insert(ch.into(), "second".into());
        s.chat.outbox.insert(
            ch.into(),
            Pending {
                key: "k".into(),
                root: String::new(),
                text: String::new(),
                wire: String::new(),
                file: Some(Vec::new()),
                quote: Some("first".into()),
                started: Instant::now(),
                state: Delivery::Uploading,
            },
        );
        s.cancel_upload(ch.into());
        assert!(s.chat.outbox[ch].state == Delivery::Cancelled);
        s.chat.drafts.1.remove(ch);
        s.recover(ch.into());
        assert_eq!(s.chat.drafts.get(ch), "keep");
        assert_eq!(s.chat.drafts.1[ch], "first");
        assert!(s.chat.attached.contains_key(ch));
        assert!(!s.running("send"));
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
    fn motion22_requires_same_typing_lane_and_own_confirmation() {
        let mut c = create();
        c.chat.me.id = "self".into();
        c.chat.current = "room".into();
        let mut p = Post {
            id: "p1".into(),
            user_id: "peer".into(),
            channel_id: "room".into(),
            message: "Привет".into(),
            ..Default::default()
        };
        c.chat.arriving_motion(&p, None);
        assert!(c.chat.arrival_motion[0].is_none());
        c.chat
            .extra
            .typing
            .insert("peer".into(), (Instant::now(), "root".into()));
        c.chat.arriving_motion(&p, None);
        assert!(c.chat.arrival_motion[0].is_none());
        p.root_id = "root".into();
        c.chat.panel = Panel::Thread("root".into());
        c.chat.arriving_motion(&p, None);
        assert_eq!(c.chat.arrival_motion[1].as_ref().unwrap().0, "p1");
        c.chat.arrival_motion[1] = None;
        c.chat.results.push(p.clone());
        c.chat.arriving_motion(&p, None);
        assert!(c.chat.arrival_motion[1].is_none());
        p.root_id.clear();
        p.user_id = "self".into();
        c.chat.arriving_motion(&p, Some("another-device"));
        assert!(c.chat.arrival_motion[0].is_none());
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
            c.apply(Reply::Sent("room".into(), "second".into(), Ok(Post {
                pending_post_id: "first".into(), ..post.clone()
            })));
            assert!(matches!(c.chat.outbox["room"].state, Delivery::Unknown));
            assert!(c.chat.feed.posts.is_empty());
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
            last_viewed_at:0,last_reply_at: 0,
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
        c.apply(Reply::Window(
            "room".into(),
            false,
            WindowPage {
                posts: vec![p],
                ..Default::default()
            },
        ));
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
    fn beta25_local_thread_mute_does_not_unfollow_or_mute_other_accounts() {
        let mut s = create();
        s.foreground = false;
        s.chat.me.id = "self".into();
        s.chat.dm_scope = "owner".into();
        s.chat.extra.crt = true;
        s.chat.extra.tracked.push(serde_json::from_value(serde_json::json!({
            "id":"root", "last_reply_at":202, "unread_mentions":1, "unread_replies":2
        })).unwrap());
        s.chat.extra.unread_threads = 1;
        s.chat.signals.toggle_thread("owner","root");
        let saved = serde_json::to_string(&s.chat.signals).unwrap();
        s.chat.signals = serde_json::from_str(&saved).unwrap();
        assert!(!s.chat.signals.thread_quiet("other","root"));
        assert!(!s.chat.signals.thread_quiet("owner","other"));
        let reply = |id:&str| Post {id:id.into(), root_id:"root".into(), channel_id:"room".into(),
            user_id:"peer".into(),create_at:202,..Default::default()};
        s.received(&reply("first"),true);
        assert!(s.chat.extra.alerts.is_empty());
        assert_eq!(s.chat.extra.unread_topics().count(),1);
        s.chat.signals.toggle_thread("owner","root");
        s.received(&reply("second"),true);
        assert_eq!(s.chat.extra.alerts.len(),1);
        s.apply(Reply::Extra(Update::ThreadRead(s.chat.team.clone(),"root".into(),201,false,Ok(()))));
        assert_eq!(s.chat.extra.unread_topics().count(),1);
        s.live_event(Event::ThreadFollow("root".into(),false));
        assert!(s.chat.extra.alerts.is_empty());
        assert!(s.chat.extra.topic("root").is_none());
        s.received(&reply("third"),true);
        assert!(s.chat.extra.alerts.is_empty());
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
    fn remote_mute_preserves_read_progress() {
        let mut c = create();
        c.chat.members.insert("c".into(), Membership { msg_count: 7, ..Default::default() });
        for mode in ["mention", "all"] {
            c.live_event(Event::ChannelNotify("c".into(),
                serde_json::json!({"mark_unread":mode,"desktop":"none"})));
            let m = &c.chat.members["c"];
            assert_eq!(m.msg_count, 7);
            assert_eq!(m.muted(), mode=="mention");
            assert!(c.list_at.is_some());
        }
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
            ("O", "other", "all", true, true, false),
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
                        last_viewed_at:0,last_reply_at: 0,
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
        c.chat.extra.tracked[PAGE].unread_replies = 2;
        c.update_extra(Update::Tracked("team".into(), None, batch(0, PAGE)));
        assert_eq!(c.chat.extra.result_page, 1);
        assert_eq!(c.chat.extra.tracked[PAGE].unread_replies, 2);
        c.update_extra(Update::UnreadTopics("team".into(), Vec::new()));
        assert_eq!(c.chat.extra.tracked[PAGE].unread_replies, 0);
        assert_eq!(c.chat.extra.result_page, 1);
        assert_eq!(c.chat.extra.unread_threads, 0);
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

    #[test]
    fn profile_field_request_survives_panel_load() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut c = create();
        c.api = Some(Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap());
        let target = "a".repeat(26);
        c.profile(&target);
        assert!(c.running("profile-fields"));
        let start = Instant::now();
        while c.running("profile-fields") && start.elapsed() < std::time::Duration::from_secs(4) {
            if let Ok((mut stream, _)) = listener.accept() {
                // On Windows an accepted socket can inherit the nonblocking listener mode.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                    .unwrap();
                let mut buf = [0; 8192];
                let mut count = 0;
                while !buf[..count].windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf[count..]).unwrap();
                    assert!(n > 0, "missing or oversized HTTP headers");
                    count += n;
                }
                let req = String::from_utf8_lossy(&buf[..count]);
                let body = if req.contains("/custom_profile_attributes/fields ") {
                    r#"[{"id":"a","name":"Локация"},{"id":"b","name":"Дивизион"},{"id":"c","name":"Компания"},{"id":"d","name":"Департамент"},{"id":"e","name":"Должность"}]"#
                } else if req.contains(&format!("/users/{target}/custom_profile_attributes ")) {
                    r#"{"a":"Город","b":"Технологии","c":"Пример","d":"ИТ","e":"Инженер"}"#
                } else {
                    "[]"
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
            }
            c.tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(c.chat.extra.profile_fields.len(), 5);
        assert_eq!(c.chat.extra.profile_fields[4].1, "Инженер");
        c.profile(&"b".repeat(26));
        assert!(c.chat.extra.profile_fields.is_empty());
        c.dismiss();
        assert!(!c.running("profile-fields"));
    }
}
